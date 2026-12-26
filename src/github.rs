use std::collections::{BTreeMap, HashMap};
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, FixedOffset, NaiveDate};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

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
    visibility: String,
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

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Account {
    pub login: String,
    pub joined: NaiveDate,
    pub public_only: bool,
    pub context: String,
    pub show_private: bool,
}

pub struct Client {
    agent: ureq::Agent,
    token: String,
    #[cfg(test)]
    mock: Option<fn(&str) -> Value>,
}

impl Client {
    pub fn new(token: String) -> Self {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .into();
        Self {
            agent,
            token,
            #[cfg(test)]
            mock: None,
        }
    }

    /// Returns the raw `{data, errors}` body, retrying GitHub's transient 5xx responses.
    fn post(&self, query: &str, variables: Value) -> Result<Value> {
        #[cfg(test)]
        if let Some(mock) = self.mock {
            return Ok(mock(query));
        }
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
            if matches!(status.as_u16(), 403 | 429) {
                bail!(
                    "GitHub access denied or rate limited. Check scopes, wait for the limit to reset and rerun with --update for archives."
                );
            }
            bail!("GitHub returned {status}");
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
    fn scopes(&self) -> Result<String> {
        #[cfg(test)]
        if self.mock.is_some() {
            return Ok(String::new());
        }
        let response = self
            .agent
            .get(RATE_LIMIT)
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("User-Agent", "github-yearly-summary")
            .call()
            .context("checking token scopes")?;
        if !response.status().is_success() {
            bail!(
                "GitHub scope check failed ({}). Check token permissions or wait for a rate limit reset.",
                response.status()
            );
        }
        let scopes = response
            .headers()
            .get("x-oauth-scopes")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        Ok(scopes.to_owned())
    }

    pub fn account(&self, user: Option<&str>, show_private: bool) -> Result<Account> {
        #[derive(Deserialize)]
        struct Profile {
            id: String,
            login: String,
            #[serde(rename = "createdAt")]
            joined: DateTime<FixedOffset>,
        }
        #[derive(Deserialize)]
        struct Data {
            viewer: Profile,
            user: Option<Profile>,
        }
        let data: Data = match user {
            Some(login) => self.query(
                "query($login: String!) {
                    viewer { id login createdAt }
                    user(login: $login) { id login createdAt }
                }",
                json!({"login":login}),
            )?,
            None => self.query("{viewer{id login createdAt}}", json!({}))?,
        };
        let profile = if user.is_some() {
            data.user.as_ref().context("GitHub user not found")?
        } else {
            &data.viewer
        };
        let scopes = self.scopes()?;
        let public_only = !has_user_scope(&scopes);
        // Separate snapshots even when two credentials have identical coarse scopes.
        let context = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(
                "github-yearly-summary/v1",
                &profile.id,
                &data.viewer.id,
                &scopes,
                &self.token
            ))?)
        );
        if public_only {
            eprintln!(
                "warning: token lacks the read:user scope, so only public activity is counted.\n\
                 To include private work: gh auth refresh -s read:user"
            );
        }
        Ok(Account {
            login: profile.login.clone(),
            joined: profile.joined.date_naive(),
            public_only,
            context,
            show_private,
        })
    }

    pub fn fetch(
        &self,
        account: &Account,
        year: i32,
        mut reach: Reach,
        strict: bool,
    ) -> Result<Activity> {
        let login = &account.login;
        let public_only = account.public_only;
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

        eprintln!("{year}    fetching repositories");
        let mut repos = self.fetch_repos(&user.login, year, strict)?;
        let contributed = self.fetch_contributed(&user.login, year, &mut repos)?;
        std::thread::scope(|scope| {
            let reach = scope.spawn(|| reach::fetch_projects(self, &user.login, year, &mut reach));
            self.fetch_logs(&user.id, year, &mut repos, strict)?;
            if !reach.is_finished() {
                eprintln!("Counting merged projects...");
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
    fn fetch_repos(&self, login: &str, year: i32, strict: bool) -> Result<Vec<Repo>> {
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
                    repository {{ id nameWithOwner isPrivate visibility primaryLanguage {{ name }} }}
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

        if months.user.len() != 12 {
            bail!("Incomplete monthly response");
        }
        let mut repos: BTreeMap<String, Repo> = BTreeMap::new();
        for (month, data) in months.user {
            let returned = data.commit_contributions_by_repository.len();
            if returned < data.total_repositories_with_contributed_commits {
                if strict {
                    bail!(
                        "Incomplete repository counts for {month}. Check permissions or GitHub’s 100 repositories per month limit."
                    );
                }
                eprintln!(
                    "warning: {month}: GitHub returned {returned} of {} repositories",
                    data.total_repositories_with_contributed_commits
                );
            }
            for entry in data.commit_contributions_by_repository {
                let mut node = entry.repository;
                node.is_private |= node.visibility != "PUBLIC";
                repos
                    .entry(node.id.clone())
                    .and_modify(|r| r.private |= node.is_private)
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
        repos: &mut [Repo],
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
            repository { id nameWithOwner isPrivate visibility primaryLanguage { name } }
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

        let groups = &data.user.contributions_collection;
        if ![
            "pullRequestContributionsByRepository",
            "issueContributionsByRepository",
            "pullRequestReviewContributionsByRepository",
        ]
        .iter()
        .all(|k| groups.contains_key(*k))
        {
            bail!("Incomplete contribution breakdown");
        }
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
            let mut node = entry.repository;
            node.is_private |= node.visibility != "PUBLIC";
            totals
                .entry(node.id)
                .and_modify(|r| r.private |= node.is_private)
                .or_insert(Contributed {
                    name: node.name_with_owner,
                    private: node.is_private,
                    count: 0,
                })
                .count += entry.contributions.total;
        }
        for repo in repos {
            repo.private |= totals[&repo.id].private;
        }
        Ok(totals.into_values().collect())
    }

    /// Commit search stops at 1000 results, so page through each repository's history.
    fn fetch_logs(&self, author: &str, year: i32, repos: &mut [Repo], strict: bool) -> Result<()> {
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
                if strict || !body["data"].is_object() {
                    bail!("GitHub query failed: {message}");
                }
                eprintln!("warning: some commit history is unavailable: {message}");
            }

            for (index, cursor) in batch {
                let history =
                    body["data"][format!("r{index}")]["defaultBranchRef"]["target"]["history"]
                        .take();
                if history.is_null() {
                    if strict {
                        bail!("Incomplete commit history. Check repository access and retry.");
                    }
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
                    if history.page_info.end_cursor.is_none()
                        || history.page_info.end_cursor == cursor
                    {
                        bail!("Incomplete commit pagination. Retry generation.");
                    }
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
    if messages
        .iter()
        .any(|m| m.to_lowercase().contains("rate limit"))
    {
        Some("rate limited, wait for reset and retry (use --update for archives)".into())
    } else if errors.is_empty() {
        None
    } else {
        Some("incomplete response, check account and repository permissions".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_github_archive_fetch_and_partial_errors() -> Result<()> {
        let mut client = Client::new("test-only-secret".into());
        client.mock = Some(|query| {
            let page = json!({"hasNextPage":false,"endCursor":null});
            let data = if query.contains("viewer") {
                json!({"viewer":{"id":"1","login":"tester","createdAt":"2023-07-21T00:00:00Z"}})
            } else if query.contains("ownerAffiliations") {
                json!({"user":{"repositories":{"pageInfo":page,"nodes":[{"id":"public","nameWithOwner":"tester/project","stargazerCount":2,"forkCount":0,"releases":{"totalCount":0}}]}}})
            } else if query.contains("stargazers") {
                json!({"j0":{"page":{"pageInfo":page,"items":[{"at":"2024-02-01T00:00:00Z"},{"at":"2023-12-01T00:00:00Z"}]}}})
            } else if query.contains("contributionCalendar") {
                json!({"user":{"id":"1","login":"tester","contributionsCollection":{
                    "totalIssueContributions":0,"totalPullRequestContributions":0,"totalPullRequestReviewContributions":0,
                    "contributionCalendar":{"totalContributions":0,"weeks":[{"contributionDays":[{"date":"2024-01-01","contributionCount":0}]}]}
                }},"merged":{"issueCount":0}})
            } else if query.contains("m1:") {
                let months:BTreeMap<_,_>=(1..=12).map(|m|(format!("m{m}"),json!({"totalRepositoriesWithContributedCommits":0,"commitContributionsByRepository":[]}))).collect();
                json!({"user":months})
            } else if query.contains("issueContributionsByRepository") {
                json!({"user":{"contributionsCollection":{"issueContributionsByRepository":[],"pullRequestContributionsByRepository":[],"pullRequestReviewContributionsByRepository":[]}}})
            } else {
                assert!(query.contains("search"));
                json!({"search":{"issueCount":0,"pageInfo":page,"nodes":[]}})
            };
            json!({"data":data})
        });
        let account = client.account(None, false)?;
        assert_eq!(account.joined.to_string(), "2023-07-21");
        assert!(!serde_json::to_string(&account)?.contains("test-only-secret"));
        let mut reach = reach::history(&client, &account.login, &[2023, 2024])?;
        assert_eq!(reach[&2023].repos[0].stars, 1);
        let activity = client.fetch(&account, 2024, reach.remove(&2024).unwrap(), true)?;
        assert_eq!(activity.reach.repos[0].stars, 1);
        assert_eq!(activity.days.len(), 1);
        client.mock = Some(
            |_| json!({"data":{"r0":null},"errors":[{"message":"private-project rate limit"}]}),
        );
        let mut repos = crate::stats::tests::activity().repos;
        let error = client
            .fetch_logs("1", 2024, &mut repos, true)
            .unwrap_err()
            .to_string();
        assert!(error.contains("rate limited") && !error.contains("private-project"));
        Ok(())
    }

    #[test]
    fn monthly_repositories_merge_by_id_and_keep_strictest_visibility() -> Result<()> {
        let mut client = Client::new("test".into());
        client.mock = Some(|_| {
            let months:BTreeMap<_,_>=(1..=12).map(|month|{
                let visibility=if month==2{"INTERNAL"}else{"PUBLIC"};
                (format!("m{month}"),json!({
                    "totalRepositoriesWithContributedCommits":1,
                    "commitContributionsByRepository":[{
                        "repository":{"id":"same","nameWithOwner":format!("org/name-{month}"),"isPrivate":false,"visibility":visibility,"primaryLanguage":null},
                        "contributions":{"totalCount":month}
                    }]
                }))
            }).collect();
            json!({"data":{"user":months}})
        });
        let repos = client.fetch_repos("tester", 2024, true)?;
        assert_eq!(repos.len(), 1);
        assert_eq!(repos[0].commits, 78);
        assert!(repos[0].private);
        Ok(())
    }

    #[test]
    fn only_profile_scopes_reveal_private_contributions() {
        assert!(has_user_scope("gist, read:user, repo"));
        assert!(has_user_scope("user"));
        assert!(!has_user_scope("gist, read:org, repo, user:email"));
        assert!(!has_user_scope(""));
    }
}
