//! What other people did with the work: stars, forks, downloads, and PRs merged elsewhere.

use std::collections::HashMap;

use anyhow::Result;
use chrono::{DateTime, Datelike, Utc};
use serde::Deserialize;
use serde_json::json;

use crate::github::{Client, PageInfo};

const BATCH: usize = 8;

#[derive(Default, Clone)]
pub struct Reach {
    pub repos: Vec<RepoReach>,
    pub total_stars: u32,
    /// Paging stopped early, so the count is a lower bound.
    pub stars_capped: bool,
    pub forks_capped: bool,
    pub merged_elsewhere: u32,
    pub projects: Vec<Project>,
}

#[derive(Default, Clone)]
pub struct RepoReach {
    pub name: String,
    pub stars: u32,
    pub forks: u32,
    pub releases: u32,
    pub downloads: u32,
}

/// Someone else's repository that merged the user's pull requests.
#[derive(Clone)]
pub struct Project {
    pub name: String,
    pub stars: u32,
    pub merged: u32,
}

#[derive(Clone, Copy)]
enum Kind {
    Stars,
    Forks,
    Releases,
}

impl Kind {
    /// Pages of 100 can only be read one after another, so a repository with six-figure
    /// forks would take minutes. Stars get more room: they are the headline.
    fn max_pages(self) -> usize {
        match self {
            Kind::Stars | Kind::Releases => 100,
            Kind::Forks => 10,
        }
    }

    /// Newest first, aliased so every connection deserializes as a `Page`.
    fn selection(self, after: &Option<String>) -> String {
        let after = json!(after);
        let (field, order, size, items) = match self {
            Kind::Stars => (
                "stargazers",
                "STARRED_AT",
                100,
                "edges { at: starredAt by: node { login } }",
            ),
            Kind::Forks => ("forks", "CREATED_AT", 100, "nodes { at: createdAt }"),
            Kind::Releases => (
                "releases",
                "CREATED_AT",
                20,
                "nodes { at: publishedAt assets: releaseAssets(first: 50) { nodes { name downloadCount } } }",
            ),
        };
        format!(
            "page: {field}(first: {size}, after: {after}, orderBy: {{field: {order}, direction: DESC}}) {{
               pageInfo {{ hasNextPage endCursor }} items: {items} }}"
        )
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    page_info: PageInfo,
    items: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    /// None for draft releases.
    at: Option<DateTime<Utc>>,
    by: Option<Login>,
    assets: Option<Assets>,
}

#[derive(Deserialize)]
struct Login {
    login: String,
}

#[derive(Deserialize)]
struct Assets {
    nodes: Vec<Asset>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Asset {
    name: String,
    download_count: u32,
}

impl RepoReach {
    fn count(&mut self, kind: Kind, item: &Item, owner: &str) {
        match kind {
            Kind::Stars => {
                let own = item
                    .by
                    .as_ref()
                    .is_some_and(|b| b.login.eq_ignore_ascii_case(owner));
                self.stars += u32::from(!own);
            }
            Kind::Forks => self.forks += 1,
            Kind::Releases => {
                self.releases += 1;
                self.downloads += item
                    .assets
                    .iter()
                    .flat_map(|a| &a.nodes)
                    .filter(|a| !is_checksum(&a.name))
                    .map(|a| a.download_count)
                    .sum::<u32>();
            }
        }
    }
}

/// Installers fetch these next to the real file, which would double the count.
fn is_checksum(name: &str) -> bool {
    let name = name.to_lowercase();
    [
        ".sha256", ".sha512", ".md5", ".asc", ".sig", ".minisig", "sums", "sums.txt",
    ]
    .iter()
    .any(|suffix| name.ends_with(suffix))
}

/// Pages are newest first, so stop once one reaches back past the year.
fn wants_more(page: &Page, year: i32) -> bool {
    page.page_info.has_next_page
        && !page
            .items
            .iter()
            .any(|i| i.at.is_some_and(|d| d.year() < year))
}

pub fn history(client: &Client, login: &str, years: &[i32]) -> Result<HashMap<i32, Reach>> {
    let first = *years
        .iter()
        .min()
        .ok_or_else(|| anyhow::anyhow!("no years"))?;
    let mut reach = Reach::default();
    let mut pending = Vec::new();
    let mut stars_hidden = false;
    list_repos(client, login, &mut reach, &mut pending)?;

    let mut results: HashMap<_, _> = years.iter().map(|&year| (year, reach.clone())).collect();
    while !pending.is_empty() {
        let batch = pending.split_off(pending.len().saturating_sub(BATCH));
        let mut query = String::from("{");
        for (slot, job) in batch.iter().enumerate() {
            query.push_str(&format!(
                " j{slot}: node(id: {}) {{ ... on Repository {{ {} }} }}",
                json!(job.id),
                job.kind.selection(&job.after)
            ));
        }
        query.push('}');

        #[derive(Deserialize)]
        struct Node {
            page: Page,
        }
        let mut data: HashMap<String, Option<Node>> = client.query(&query, json!({}))?;
        for (slot, job) in batch.into_iter().enumerate() {
            let Some(Node { page }) = data.remove(&format!("j{slot}")).flatten() else {
                anyhow::bail!("Incomplete repository response, retry generation");
            };
            // GitHub answers with an empty list, not an error, for repositories the
            // token has no access to. A job only exists if there are stars to list.
            if matches!(job.kind, Kind::Stars) && job.page == 1 && page.items.is_empty() {
                stars_hidden = true;
            }
            for item in &page.items {
                if let Some(reach) = item.at.and_then(|d| results.get_mut(&d.year())) {
                    reach.repos[job.repo].count(job.kind, item, login);
                }
            }
            if wants_more(&page, first) {
                if job.page >= job.kind.max_pages() {
                    for (&year, reach) in &mut results {
                        if wants_more(&page, year) {
                            match job.kind {
                                Kind::Stars => reach.stars_capped = true,
                                Kind::Forks => reach.forks_capped = true,
                                Kind::Releases => {}
                            }
                        }
                    }
                    continue;
                }
                pending.push(Job {
                    after: page.page_info.end_cursor,
                    page: job.page + 1,
                    ..job
                });
            }
        }
    }

    if stars_hidden {
        eprintln!(
            "warning: GitHub hides who starred {login}'s repositories, so new stars are left out"
        );
        for repo in results.values_mut().flat_map(|r| &mut r.repos) {
            repo.stars = 0;
        }
    }

    Ok(results)
}

struct Job {
    repo: usize,
    id: String,
    kind: Kind,
    after: Option<String>,
    page: usize,
}

/// Public, non-fork repositories the user owns, with a job per connection worth reading.
fn list_repos(
    client: &Client,
    login: &str,
    reach: &mut Reach,
    pending: &mut Vec<Job>,
) -> Result<()> {
    #[derive(Deserialize)]
    struct Data {
        user: User,
    }
    #[derive(Deserialize)]
    struct User {
        repositories: Repositories,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Repositories {
        page_info: PageInfo,
        nodes: Vec<Node>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Node {
        id: String,
        name_with_owner: String,
        stargazer_count: u32,
        fork_count: u32,
        releases: Releases,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Releases {
        total_count: u32,
    }

    let mut after = None;
    loop {
        let data: Data = client.query(
            "query($login: String!, $after: String) { user(login: $login) {
               repositories(first: 100, after: $after, ownerAffiliations: OWNER, privacy: PUBLIC, isFork: false) {
                 pageInfo { hasNextPage endCursor }
                 nodes { id nameWithOwner stargazerCount forkCount releases { totalCount } }
               } } }",
            json!({ "login": login, "after": after }),
        )?;
        let page = data.user.repositories;
        for node in page.nodes {
            reach.total_stars += node.stargazer_count;
            for (kind, total) in [
                (Kind::Stars, node.stargazer_count),
                (Kind::Forks, node.fork_count),
                (Kind::Releases, node.releases.total_count),
            ] {
                if total > 0 {
                    pending.push(Job {
                        repo: reach.repos.len(),
                        id: node.id.clone(),
                        kind,
                        after: None,
                        page: 1,
                    });
                }
            }
            reach.repos.push(RepoReach {
                name: node.name_with_owner,
                ..Default::default()
            });
        }
        if !page.page_info.has_next_page {
            return Ok(());
        }
        after = page.page_info.end_cursor;
    }
}

/// Always public-only: naming a private project here would leak it.
pub fn fetch_projects(client: &Client, login: &str, year: i32, reach: &mut Reach) -> Result<()> {
    #[derive(Deserialize)]
    struct Data {
        search: Search,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Search {
        issue_count: u32,
        page_info: PageInfo,
        nodes: Vec<PullRequest>,
    }
    #[derive(Deserialize)]
    struct PullRequest {
        repository: Repository,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Repository {
        name_with_owner: String,
        stargazer_count: u32,
    }

    let filter =
        format!("author:{login} -user:{login} is:pr is:public merged:{year}-01-01..{year}-12-31");
    let mut projects: HashMap<String, Project> = HashMap::new();
    let mut seen = 0;
    let mut after = None;
    loop {
        let data: Data = client.query(
            "query($filter: String!, $after: String) {
               search(type: ISSUE, first: 100, after: $after, query: $filter) {
                 issueCount
                 pageInfo { hasNextPage endCursor }
                 nodes { ... on PullRequest { repository { nameWithOwner stargazerCount } } }
               } }",
            json!({ "filter": filter, "after": after }),
        )?;
        let search = data.search;
        reach.merged_elsewhere = search.issue_count;
        seen += search.nodes.len();
        for PullRequest { repository } in search.nodes {
            projects
                .entry(repository.name_with_owner.clone())
                .or_insert(Project {
                    name: repository.name_with_owner,
                    stars: repository.stargazer_count,
                    merged: 0,
                })
                .merged += 1;
        }
        if !search.page_info.has_next_page {
            break;
        }
        after = search.page_info.end_cursor;
    }
    if seen < reach.merged_elsewhere as usize {
        eprintln!(
            "warning: project breakdown covers {seen} of {} pull requests merged elsewhere",
            reach.merged_elsewhere
        );
    }
    reach.projects = projects.into_values().collect();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(json: serde_json::Value) -> Page {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn paging_stops_at_the_previous_year_but_not_at_drafts() {
        let more = json!({ "hasNextPage": true, "endCursor": "x" });
        let old = page(
            json!({ "pageInfo": more, "items": [{ "at": "2026-01-01T00:00:00Z" }, { "at": "2025-12-31T23:59:59Z" }] }),
        );
        let draft = page(
            json!({ "pageInfo": more, "items": [{ "at": null }, { "at": "2026-01-01T00:00:00Z" }] }),
        );
        assert!(!wants_more(&old, 2026));
        assert!(wants_more(&draft, 2026));
    }

    #[test]
    fn own_stars_and_checksums_do_not_count() {
        let p = page(json!({
            "pageInfo": { "hasNextPage": false, "endCursor": null },
            "items": [
                { "at": "2026-01-01T00:00:00Z", "by": { "login": "Octocat" } },
                { "at": "2026-01-01T00:00:00Z", "by": { "login": "friend" } },
                { "at": "2026-01-01T00:00:00Z", "assets": { "nodes": [
                    { "name": "app.tar.gz", "downloadCount": 5 },
                    { "name": "app.tar.gz.sha256", "downloadCount": 5 },
                    { "name": "SHA256SUMS", "downloadCount": 5 }
                ] } }
            ]
        }));
        let mut repo = RepoReach::default();
        repo.count(Kind::Stars, &p.items[0], "octocat");
        repo.count(Kind::Stars, &p.items[1], "octocat");
        repo.count(Kind::Releases, &p.items[2], "octocat");
        assert_eq!((repo.stars, repo.releases, repo.downloads), (1, 1, 5));
    }
}
