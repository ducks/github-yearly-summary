use std::collections::{BTreeMap, HashMap};
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, FixedOffset, NaiveDate};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::reach::{self, Reach};

const ENDPOINT: &str = "https://api.github.com/graphql";
const RATE_LIMIT: &str = "https://api.github.com/rate_limit";
const HISTORY_BATCH: usize = 8;

pub struct Activity {
    pub login: String,
    /// The token cannot see private contributions, so nothing here includes them.
    pub public_only: bool,
    /// Everything GitHub counts: commits, issues, PRs, reviews, new repos.
    pub total: u32,
    pub issues: u32,
    pub pull_requests: u32,
    pub merged_pull_requests: u32,
    pub reviews: u32,
    pub days: Vec<Day>,
    pub repos: Vec<Repo>,
    pub contributed: Vec<Contributed>,
    pub reach: Reach,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Day {
    pub date: NaiveDate,
    #[serde(rename = "contributionCount")]
    pub count: u32,
}

pub struct Repo {
    pub id: String,
    pub name: String,
    pub private: bool,
    pub language: Option<String>,
    /// Commit contributions as GitHub counts them.
    pub commits: u32,
    /// Commits authored on the default branch.
    pub log: Vec<Commit>,
}

/// A repository with commits, pull requests, issues and reviews added up.
pub struct Contributed {
    pub name: String,
    pub private: bool,
    pub count: u32,
}

pub struct Commit {
    pub date: DateTime<FixedOffset>,
    /// None when withheld because the repository is private.
    pub headline: Option<String>,
}

impl Activity {
    pub fn redact_private(&mut self) {
        for repo in self.repos.iter_mut().filter(|r| r.private) {
            repo.name = "a private repo".into();
            for commit in &mut repo.log {
                commit.headline = None;
            }
        }
        for repo in self.contributed.iter_mut().filter(|r| r.private) {
            repo.name = "a private repo".into();
        }
    }
}

#[derive(Deserialize)]
struct Count {
    #[serde(rename = "totalCount")]
    total: u32,
}

#[derive(Deserialize)]
struct Overview {
    user: Option<OverviewUser>,
    merged: SearchCount,
}

#[derive(Deserialize)]
struct SearchCount {
    #[serde(rename = "issueCount")]
    count: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OverviewUser {
    id: String,
    login: String,
    contributions_collection: Totals,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Totals {
    total_issue_contributions: u32,
    total_pull_request_contributions: u32,
    total_pull_request_review_contributions: u32,
    contribution_calendar: Calendar,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Calendar {
    total_contributions: u32,
    weeks: Vec<Week>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Week {
    contribution_days: Vec<Day>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MonthRepos {
    total_repositories_with_contributed_commits: usize,
    commit_contributions_by_repository: Vec<RepoCommits>,
}

#[derive(Deserialize)]
struct RepoCommits {
    repository: RepoNode,
    contributions: Count,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RepoNode {
    id: String,
    name_with_owner: String,
    is_private: bool,
    primary_language: Option<Language>,
}

#[derive(Deserialize)]
struct Language {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct History {
    page_info: PageInfo,
    nodes: Vec<CommitNode>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageInfo {
    pub has_next_page: bool,
    pub end_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommitNode {
    message_headline: String,
    author: CommitAuthor,
}

#[derive(Deserialize)]
struct CommitAuthor {
    date: DateTime<FixedOffset>,
}

pub struct Client {
    agent: ureq::Agent,
    token: String,
}

impl Client {
    pub fn new(token: String) -> Self {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .into();
        Self { agent, token }
    }

    /// Returns the raw `{data, errors}` body, retrying GitHub's transient 5xx responses.
    fn post(&self, query: &str, variables: Value) -> Result<Value> {
        let body = json!({ "query": query, "variables": variables });
        let mut attempt = 0;
        loop {
            attempt += 1;
            let mut response = self
                .agent
                .post(ENDPOINT)
                .header("Authorization", &format!("Bearer {}", self.token))
                .header("User-Agent", "github-yearly-summary")
                .send_json(&body)
                .context("calling GitHub")?;
            let status = response.status();
            if status.is_success() {
                return response
                    .body_mut()
                    .read_json()
                    .context("reading GitHub's response");
            }
            if status.is_server_error() && attempt < 4 {
                sleep(Duration::from_secs(2 * attempt));
                continue;
            }
            let text = response.body_mut().read_to_string().unwrap_or_default();
            bail!("GitHub returned {status}: {}", text.trim());
        }
    }

    pub fn query<T: DeserializeOwned>(&self, query: &str, variables: Value) -> Result<T> {
        let mut body = self.post(query, variables)?;
        if let Some(message) = error_message(&body) {
            bail!("GitHub query failed: {message}");
        }
        Ok(serde_json::from_value(body["data"].take())?)
    }

    /// GitHub silently drops private contributions unless the token has `read:user`.
    fn sees_private(&self) -> Result<bool> {
        let response = self
            .agent
            .get(RATE_LIMIT)
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("User-Agent", "github-yearly-summary")
            .call()
            .context("checking token scopes")?;
        if !response.status().is_success() {
            bail!("GitHub rejected the token: {}", response.status());
        }
        let scopes = response
            .headers()
            .get("x-oauth-scopes")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        Ok(has_user_scope(scopes))
    }

    pub fn fetch(&self, user: Option<&str>, year: i32) -> Result<Activity> {
        let login = match user {
            Some(login) => login.to_string(),
            None => {
                let data: Value = self.query("{ viewer { login } }", json!({}))?;
                data["viewer"]["login"]
                    .as_str()
                    .ok_or_else(|| anyhow!("GitHub did not say who this token belongs to"))?
                    .to_string()
            }
        };

        let public_only = !self.sees_private()?;
        if public_only {
            eprintln!(
                "warning: token lacks the read:user scope, so only public activity is counted.\n\
                 To include private work: gh auth refresh -s read:user"
            );
        }
        let visibility = if public_only { " is:public" } else { "" };

        eprintln!("Fetching {year} for {login}...");
        let overview: Overview = self.query(
            "query($login: String!, $from: DateTime!, $to: DateTime!, $merged: String!) {
               user(login: $login) {
                 id login
                 contributionsCollection(from: $from, to: $to) {
                   totalIssueContributions
                   totalPullRequestContributions
                   totalPullRequestReviewContributions
                   contributionCalendar {
                     totalContributions
                     weeks { contributionDays { date contributionCount } }
                   }
                 }
               }
               merged: search(type: ISSUE, query: $merged) { issueCount }
             }",
            json!({
                "login": login,
                "from": format!("{year}-01-01T00:00:00Z"),
                "to": format!("{year}-12-31T23:59:59Z"),
                "merged": format!("author:{login} is:pr merged:{year}-01-01..{year}-12-31{visibility}"),
            }),
        )?;
        let user = overview
            .user
            .ok_or_else(|| anyhow!("no GitHub user named {login}"))?;

        let mut repos = self.fetch_repos(&user.login, year)?;
        let contributed = self.fetch_contributed(&user.login, year, &repos)?;
        let reach = std::thread::scope(|scope| {
            let reach = scope.spawn(|| reach::fetch(self, &user.login, year));
            self.fetch_logs(&user.id, year, &mut repos)?;
            if !reach.is_finished() {
                eprintln!("Counting stars, forks and downloads...");
            }
            reach
                .join()
                .map_err(|_| anyhow!("fetching stars and downloads panicked"))?
        })?;

        let totals = user.contributions_collection;
        Ok(Activity {
            login: user.login,
            public_only,
            total: totals.contribution_calendar.total_contributions,
            issues: totals.total_issue_contributions,
            pull_requests: totals.total_pull_request_contributions,
            merged_pull_requests: overview.merged.count,
            reviews: totals.total_pull_request_review_contributions,
            days: totals
                .contribution_calendar
                .weeks
                .into_iter()
                .flat_map(|w| w.contribution_days)
                .collect(),
            repos,
            contributed,
            reach,
        })
    }

    /// GitHub returns at most 100 repositories per range, so ask month by month and merge.
    fn fetch_repos(&self, login: &str, year: i32) -> Result<Vec<Repo>> {
        let mut query = String::from("query($login: String!) { user(login: $login) {");
        for month in 1..=12 {
            let next = NaiveDate::from_ymd_opt(year, month, 1)
                .and_then(|d| d.checked_add_months(chrono::Months::new(1)))
                .context("invalid month")?;
            let last = next.pred_opt().context("invalid month")?;
            query.push_str(&format!(
                " m{month}: contributionsCollection(
                    from: \"{year}-{month:02}-01T00:00:00Z\", to: \"{last}T23:59:59Z\") {{
                  totalRepositoriesWithContributedCommits
                  commitContributionsByRepository(maxRepositories: 100) {{
                    repository {{ id nameWithOwner isPrivate primaryLanguage {{ name }} }}
                    contributions {{ totalCount }}
                  }}
                }}"
            ));
        }
        query.push_str("} }");

        #[derive(Deserialize)]
        struct Months {
            user: BTreeMap<String, MonthRepos>,
        }
        let months: Months = self.query(&query, json!({ "login": login }))?;

        let mut repos: BTreeMap<String, Repo> = BTreeMap::new();
        for (month, data) in months.user {
            let returned = data.commit_contributions_by_repository.len();
            if returned < data.total_repositories_with_contributed_commits {
                eprintln!(
                    "warning: {month}: GitHub returned {returned} of {} repositories",
                    data.total_repositories_with_contributed_commits
                );
            }
            for entry in data.commit_contributions_by_repository {
                let node = entry.repository;
                repos
                    .entry(node.id.clone())
                    .or_insert_with(|| Repo {
                        id: node.id,
                        name: node.name_with_owner,
                        private: node.is_private,
                        language: node.primary_language.map(|l| l.name),
                        commits: 0,
                        log: Vec::new(),
                    })
                    .commits += entry.contributions.total;
            }
        }
        Ok(repos.into_values().collect())
    }

    /// Adds pull requests, issues and reviews to the commit counts already fetched.
    fn fetch_contributed(
        &self,
        login: &str,
        year: i32,
        repos: &[Repo],
    ) -> Result<Vec<Contributed>> {
        #[derive(Deserialize)]
        struct Data {
            user: User,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct User {
            contributions_collection: HashMap<String, Vec<RepoCommits>>,
        }
        const FIELDS: &str = "(maxRepositories: 100) {
            repository { id nameWithOwner isPrivate primaryLanguage { name } }
            contributions { totalCount }
          }";
        let data: Data = self.query(
            &format!(
                "query($login: String!, $from: DateTime!, $to: DateTime!) {{
                   user(login: $login) {{ contributionsCollection(from: $from, to: $to) {{
                     pullRequestContributionsByRepository{FIELDS}
                     issueContributionsByRepository{FIELDS}
                     pullRequestReviewContributionsByRepository{FIELDS}
                   }} }}
                 }}"
            ),
            json!({
                "login": login,
                "from": format!("{year}-01-01T00:00:00Z"),
                "to": format!("{year}-12-31T23:59:59Z"),
            }),
        )?;

        let mut totals: HashMap<String, Contributed> = repos
            .iter()
            .map(|r| {
                let total = Contributed {
                    name: r.name.clone(),
                    private: r.private,
                    count: r.commits,
                };
                (r.id.clone(), total)
            })
            .collect();
        for entry in data.user.contributions_collection.into_values().flatten() {
            let node = entry.repository;
            totals
                .entry(node.id)
                .or_insert(Contributed {
                    name: node.name_with_owner,
                    private: node.is_private,
                    count: 0,
                })
                .count += entry.contributions.total;
        }
        Ok(totals.into_values().collect())
    }

    /// Commit search stops at 1000 results, so page through each repository's history.
    fn fetch_logs(&self, author: &str, year: i32, repos: &mut [Repo]) -> Result<()> {
        let mut pending: Vec<(usize, Option<String>)> =
            (0..repos.len()).map(|i| (i, None)).collect();
        let mut fetched = 0;

        while !pending.is_empty() {
            let batch = pending.split_off(pending.len().saturating_sub(HISTORY_BATCH));
            let mut query =
                String::from("query($author: ID!, $since: GitTimestamp!, $until: GitTimestamp!) {");
            for (index, cursor) in &batch {
                query.push_str(&format!(
                    " r{index}: node(id: {}) {{ ... on Repository {{ defaultBranchRef {{ target {{
                       ... on Commit {{
                         history(first: 100, after: {}, author: {{id: $author}}, since: $since, until: $until) {{
                           pageInfo {{ hasNextPage endCursor }}
                           nodes {{ messageHeadline author {{ date }} }}
                         }}
                       }} }} }} }} }}",
                    json!(repos[*index].id),
                    json!(cursor),
                ));
            }
            query.push('}');

            let mut body = self.post(
                &query,
                json!({
                    "author": author,
                    "since": format!("{year}-01-01T00:00:00Z"),
                    "until": format!("{year}-12-31T23:59:59Z"),
                }),
            )?;
            // One unreadable repository (SSO, deleted) should not sink the rest.
            if let Some(message) = error_message(&body) {
                if !body["data"].is_object() {
                    bail!("GitHub query failed: {message}");
                }
                eprintln!("warning: some commit history is unavailable: {message}");
            }

            for (index, _) in batch {
                let history =
                    body["data"][format!("r{index}")]["defaultBranchRef"]["target"]["history"]
                        .take();
                if history.is_null() {
                    continue;
                }
                let history: History = serde_json::from_value(history)?;
                fetched += history.nodes.len();
                repos[index]
                    .log
                    .extend(history.nodes.into_iter().map(|c| Commit {
                        date: c.author.date,
                        headline: Some(c.message_headline),
                    }));
                if history.page_info.has_next_page {
                    pending.push((index, history.page_info.end_cursor));
                }
            }
            eprint!("\r{fetched} commits, {} repos to go   ", pending.len());
        }
        eprintln!();
        Ok(())
    }
}

fn has_user_scope(scopes: &str) -> bool {
    scopes
        .split(',')
        .any(|s| matches!(s.trim(), "read:user" | "user"))
}

fn error_message(body: &Value) -> Option<String> {
    let errors = body["errors"].as_array()?;
    let messages: Vec<&str> = errors
        .iter()
        .filter_map(|e| e["message"].as_str())
        .collect();
    Some(messages.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_profile_scopes_reveal_private_contributions() {
        assert!(has_user_scope("gist, read:user, repo"));
        assert!(has_user_scope("user"));
        assert!(!has_user_scope("gist, read:org, repo, user:email"));
        assert!(!has_user_scope(""));
    }
}
