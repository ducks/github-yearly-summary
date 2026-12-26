use std::cmp::Reverse;
use std::collections::HashMap;

use chrono::{Datelike, NaiveDate, Timelike};
use serde::Serialize;

use crate::github::{Activity, Day};

const TOP: usize = 5;
const TOP_CONTRIBUTED: usize = 10;

#[derive(Serialize)]
pub struct Summary {
    pub login: String,
    pub year: i32,
    pub public_only: bool,
    /// Set when the year is still running.
    pub through: Option<NaiveDate>,
    pub total: u32,
    pub commits: u32,
    pub issues: u32,
    pub pull_requests: u32,
    pub merged_pull_requests: u32,
    pub reviews: u32,
    pub repo_count: usize,
    pub days: Vec<(NaiveDate, u32)>,
    pub active_days: usize,
    pub busiest: Option<(NaiveDate, u32)>,
    pub streak: Option<Streak>,
    pub months: [u32; 12],
    /// Commits by the author's local hour, from default-branch history.
    pub hours: [u32; 24],
    /// Same commits, Monday first.
    pub weekdays: [u32; 7],
    pub logged_commits: usize,
    pub merge_commits: usize,
    pub repos: Vec<(String, u32)>,
    /// By commits, pull requests, issues and reviews together.
    pub contributed: Vec<(String, u32)>,
    pub languages: Vec<(String, u32)>,
    pub words: Vec<(String, u32)>,
    pub persona: Option<&'static str>,
    pub stars: u32,
    pub total_stars: u32,
    pub forks: u32,
    pub releases: u32,
    pub downloads: u32,
    /// The count is a lower bound.
    pub stars_capped: bool,
    pub forks_capped: bool,
    pub starred_repos: Vec<(String, u32)>,
    pub downloaded_repos: Vec<(String, u32)>,
    pub merged_elsewhere: u32,
    pub project_count: usize,
    pub projects: Vec<(String, u32)>,
    /// The most-starred project that merged something.
    pub biggest_project: Option<(String, u32)>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Streak {
    pub length: u32,
    pub start: NaiveDate,
    pub end: NaiveDate,
}

pub fn summarize(activity: &Activity, year: i32, today: NaiveDate) -> Summary {
    let days: Vec<Day> = activity
        .days
        .iter()
        .filter(|d| d.date.year() == year && d.date <= today)
        .cloned()
        .collect();

    let mut months = [0; 12];
    for day in &days {
        months[day.date.month0() as usize] += day.count;
    }

    let mut hours = [0; 24];
    let mut weekdays = [0; 7];
    let mut merge_commits = 0;
    let mut words: HashMap<String, u32> = HashMap::new();
    for commit in activity.repos.iter().flat_map(|r| &r.log) {
        hours[commit.date.hour() as usize] += 1;
        weekdays[commit.date.weekday().num_days_from_monday() as usize] += 1;
        let Some(headline) = &commit.headline else {
            continue;
        };
        if headline.starts_with("Merge ") {
            merge_commits += 1;
        } else if let Some(word) = opening_word(headline) {
            *words.entry(word).or_default() += 1;
        }
    }

    let mut languages: HashMap<String, u32> = HashMap::new();
    for repo in &activity.repos {
        if let Some(language) = &repo.language {
            *languages.entry(language.clone()).or_default() += repo.commits;
        }
    }

    let reach = &activity.reach;
    Summary {
        login: activity.login.clone(),
        year,
        public_only: activity.public_only,
        through: (today.year() == year && today.ordinal() < days_in(year)).then_some(today),
        total: activity.total,
        commits: activity.repos.iter().map(|r| r.commits).sum(),
        issues: activity.issues,
        pull_requests: activity.pull_requests,
        merged_pull_requests: activity.merged_pull_requests,
        reviews: activity.reviews,
        repo_count: activity.repos.len(),
        active_days: days.iter().filter(|d| d.count > 0).count(),
        busiest: days
            .iter()
            .filter(|d| d.count > 0)
            .max_by_key(|d| (d.count, Reverse(d.date)))
            .map(|d| (d.date, d.count)),
        streak: longest_streak(&days),
        days: days.iter().map(|d| (d.date, d.count)).collect(),
        months,
        hours,
        weekdays,
        logged_commits: activity.repos.iter().map(|r| r.log.len()).sum(),
        merge_commits,
        repos: top(
            activity.repos.iter().map(|r| (r.name.clone(), r.commits)),
            TOP,
        ),
        contributed: top(
            activity
                .contributed
                .iter()
                .map(|r| (r.name.clone(), r.count)),
            TOP_CONTRIBUTED,
        ),
        languages: top(languages, TOP),
        words: top(words, TOP),
        persona: persona(&hours),
        stars: reach.repos.iter().map(|r| r.stars).sum(),
        total_stars: reach.total_stars,
        forks: reach.repos.iter().map(|r| r.forks).sum(),
        releases: reach.repos.iter().map(|r| r.releases).sum(),
        downloads: reach.repos.iter().map(|r| r.downloads).sum(),
        stars_capped: reach.stars_capped,
        forks_capped: reach.forks_capped,
        starred_repos: top(reach.repos.iter().map(|r| (r.name.clone(), r.stars)), TOP),
        downloaded_repos: top(
            reach.repos.iter().map(|r| (r.name.clone(), r.downloads)),
            TOP,
        ),
        merged_elsewhere: reach.merged_elsewhere,
        project_count: reach.projects.len(),
        projects: top(
            reach.projects.iter().map(|p| (p.name.clone(), p.merged)),
            TOP,
        ),
        biggest_project: reach
            .projects
            .iter()
            .max_by_key(|p| p.stars)
            .map(|p| (p.name.clone(), p.stars)),
    }
}

fn days_in(year: i32) -> u32 {
    NaiveDate::from_ymd_opt(year, 12, 31).map_or(365, |d| d.ordinal())
}

fn top(counts: impl IntoIterator<Item = (String, u32)>, limit: usize) -> Vec<(String, u32)> {
    let mut counts: Vec<_> = counts.into_iter().filter(|(_, n)| *n > 0).collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    counts.truncate(limit);
    counts
}

fn longest_streak(days: &[Day]) -> Option<Streak> {
    let mut best: Option<Streak> = None;
    let mut run = 0;
    for day in days {
        run = if day.count > 0 { run + 1 } else { 0 };
        if run > best.as_ref().map_or(0, |b| b.length) {
            best = Some(Streak {
                length: run,
                start: day.date - chrono::Days::new(u64::from(run) - 1),
                end: day.date,
            });
        }
    }
    best
}

/// First word of a commit headline, ignoring a conventional-commit prefix.
fn opening_word(headline: &str) -> Option<String> {
    let subject = match headline.split_once(": ") {
        Some((prefix, rest)) if !prefix.contains(' ') => rest,
        _ => headline,
    };
    let word = subject
        .split_whitespace()
        .next()?
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    (word.len() > 1 && word.chars().all(char::is_alphabetic)).then_some(word)
}

/// Names the six-hour block holding the most commits.
fn persona(hours: &[u32; 24]) -> Option<&'static str> {
    let block = |start: usize| -> u32 { (start..start + 6).map(|h| hours[h % 24]).sum() };
    [
        ("Early bird", 5),
        ("Daylight coder", 11),
        ("Evening shift", 17),
        ("Night owl", 23),
    ]
    .into_iter()
    .map(|(name, start)| (name, block(start)))
    .filter(|(_, n)| *n > 0)
    .max_by_key(|(_, n)| *n)
    .map(|(name, _)| name)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::github::{Commit, Contributed, Repo};
    use crate::reach::{Project, Reach, RepoReach};

    fn date(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn day(s: &str, count: u32) -> Day {
        Day {
            date: date(s),
            count,
        }
    }

    fn repo(name: &str, private: bool, language: &str, log: &[(&str, &str)]) -> Repo {
        Repo {
            id: name.into(),
            name: name.into(),
            private,
            language: Some(language.into()),
            commits: log.len() as u32,
            log: log
                .iter()
                .map(|(date, headline)| Commit {
                    date: date.parse().unwrap(),
                    headline: Some((*headline).into()),
                })
                .collect(),
        }
    }

    pub fn activity() -> Activity {
        Activity {
            login: "octocat".into(),
            public_only: false,
            total: 9,
            issues: 1,
            pull_requests: 2,
            merged_pull_requests: 1,
            reviews: 0,
            days: vec![
                day("2025-12-31", 4),
                day("2026-01-01", 1),
                day("2026-01-02", 3),
                day("2026-01-03", 0),
                day("2026-01-04", 3),
                day("2026-02-01", 0),
            ],
            repos: vec![
                repo(
                    "octocat/open",
                    false,
                    "Rust",
                    &[
                        ("2026-01-01T23:30:00-08:00", "feat(cli): Add a flag"),
                        ("2026-01-02T01:00:00-08:00", "Fix </script> escaping"),
                        ("2026-01-02T02:00:00-08:00", "Merge branch 'x'"),
                    ],
                ),
                repo(
                    "octocat/hush",
                    true,
                    "Nix",
                    &[("2026-01-04T12:00:00+00:00", "Codename falcon")],
                ),
            ],
            contributed: vec![
                Contributed {
                    name: "octocat/open".into(),
                    private: false,
                    count: 5,
                },
                Contributed {
                    name: "octocat/hush".into(),
                    private: true,
                    count: 8,
                },
            ],
            reach: Reach {
                repos: vec![
                    RepoReach {
                        name: "octocat/open".into(),
                        stars: 3,
                        downloads: 1,
                        ..Default::default()
                    },
                    RepoReach {
                        name: "octocat/tool".into(),
                        stars: 1,
                        downloads: 9,
                        ..Default::default()
                    },
                ],
                merged_elsewhere: 3,
                projects: vec![
                    Project {
                        name: "small/lib".into(),
                        stars: 2,
                        merged: 2,
                    },
                    Project {
                        name: "big/app".into(),
                        stars: 900,
                        merged: 1,
                    },
                ],
                ..Default::default()
            },
        }
    }

    #[test]
    fn clips_days_to_the_year_and_today() {
        let s = summarize(&activity(), 2026, date("2026-01-04"));
        assert_eq!(s.days.len(), 4);
        assert_eq!(s.active_days, 3);
        assert_eq!(s.months[0], 7);
        assert_eq!(s.through, Some(date("2026-01-04")));
        assert_eq!(
            summarize(&activity(), 2026, date("2027-01-01")).through,
            None
        );
    }

    #[test]
    fn busiest_day_tie_goes_to_the_first() {
        let s = summarize(&activity(), 2026, date("2026-12-31"));
        assert_eq!(s.busiest, Some((date("2026-01-02"), 3)));
    }

    #[test]
    fn streak_breaks_on_an_empty_day_and_ignores_last_year() {
        let s = summarize(&activity(), 2026, date("2026-12-31"));
        assert_eq!(
            s.streak,
            Some(Streak {
                length: 2,
                start: date("2026-01-01"),
                end: date("2026-01-02"),
            })
        );
    }

    #[test]
    fn hours_use_the_authors_own_clock() {
        let s = summarize(&activity(), 2026, date("2026-12-31"));
        assert_eq!(
            (s.hours[23], s.hours[1], s.hours[2], s.hours[12]),
            (1, 1, 1, 1)
        );
        assert_eq!(s.weekdays, [0, 0, 0, 1, 2, 0, 1]);
        assert_eq!(s.persona, Some("Night owl"));
    }

    #[test]
    fn redaction_hides_names_and_words_but_keeps_counts() {
        let mut a = activity();
        a.redact_private();
        let s = summarize(&a, 2026, date("2026-12-31"));
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("hush") && !json.contains("codename"));
        assert_eq!(s.commits, 4);
        assert_eq!(s.logged_commits, 4);
        assert!(s.repos.contains(&("a private repo".into(), 1)));
        assert_eq!(s.contributed[0], ("a private repo".into(), 8));
    }

    #[test]
    fn reach_ranks_each_measure_separately() {
        let s = summarize(&activity(), 2026, date("2026-12-31"));
        assert_eq!((s.stars, s.downloads), (4, 10));
        assert_eq!(s.starred_repos[0].0, "octocat/open");
        assert_eq!(s.downloaded_repos[0].0, "octocat/tool");
        assert_eq!(s.projects[0].0, "small/lib");
        assert_eq!(s.biggest_project, Some(("big/app".into(), 900)));
    }

    #[test]
    fn opening_words() {
        assert_eq!(opening_word("feat(ui): Add x").as_deref(), Some("add"));
        assert_eq!(opening_word("fix!: drop y").as_deref(), Some("drop"));
        assert_eq!(opening_word("Update docs: more").as_deref(), Some("update"));
        assert_eq!(opening_word("20261225.0.0"), None);
        assert_eq!(opening_word(""), None);
    }

    #[test]
    fn an_empty_year_has_no_highlights() {
        let mut a = activity();
        a.days.clear();
        a.repos.clear();
        let s = summarize(&a, 2026, date("2026-12-31"));
        assert!(s.busiest.is_none() && s.streak.is_none() && s.persona.is_none());
    }
}
