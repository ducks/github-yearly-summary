use super::*;
use crate::github::{Contributed, Day, Repo};
use clap::Parser;

fn today() -> NaiveDate {
    "2026-12-25".parse().unwrap()
}
fn args(flags: &str) -> Args {
    Args::parse_from(std::iter::once("test").chain(flags.split_whitespace()))
}
fn account() -> Account {
    Account {
        login: "demo.invalid".into(),
        joined: "2011-06-07".parse().unwrap(),
        public_only: true,
        show_private: false,
        context: "synthetic".into(),
    }
}

// Synthetic calendars and repositories. Never read credentials or call GitHub.
fn activity(a: &Account, y: i32, scenario: &str) -> Activity {
    let (commits, repos, active): (u32, u32, usize) = match scenario {
        "empty" => (0, 0, 0),
        "languages" => (700, 30, 140),
        "quiet" if y > 2016 => (0, 0, 0),
        "public" => (100, 4, 60),
        "moderate" => (350 + y as u32 % 73, 12, 157),
        "new" => (35, 4, 17),
        _ => [
            (0, 0, 2),
            (0, 0, 0),
            (0, 0, 3),
            (0, 0, 3),
            (1, 1, 5),
            (37, 11, 56),
            (2, 1, 3),
            (1, 1, 2),
            (28, 1, 9),
            (35, 4, 16),
            (0, 0, 1),
            (0, 0, 0),
            (0, 0, 1),
            (33, 3, 18),
            (1680, 41, 158),
            (10004, 165, 324),
        ][(y - 2011) as usize],
    };
    let mut days: Vec<_> = NaiveDate::from_yo_opt(y, 1)
        .unwrap()
        .iter_days()
        .take_while(|d| d.year() == y && *d <= today())
        .map(|date| Day { date, count: 0 })
        .collect();
    let mut slots: Vec<_> = days.iter_mut().filter(|d| d.date >= a.joined).collect();
    let mut seed = y as u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed as usize
    };
    for i in 0..active {
        let j = i + next() % (slots.len() - i);
        slots.swap(i, j);
        slots[i].count = 1;
    }
    let pull_requests = commits / 21;
    let reviews = commits / 42;
    let issues = (commits / 33).max((active as u32).saturating_sub(commits));
    let total = commits + issues + pull_requests + reviews;
    for _ in active..total as usize {
        slots[next() % active].count += 1;
    }
    let mut result = Activity {
        login: a.login.clone(),
        public_only: a.public_only,
        total,
        issues,
        reviews,
        pull_requests,
        merged_pull_requests: pull_requests / 2,
        days,
        repos: vec![],
        contributed: vec![],
        reach: Default::default(),
    };
    let languages = [
        "Rust",
        "Python",
        "Nix",
        "Ruby",
        "Go",
        "JavaScript",
        "C",
        "Shell",
        "TypeScript",
        "Lua",
    ];
    let mut remaining = commits;
    for i in 0..repos {
        let private = !a.public_only && i == 0;
        let name = if private {
            "demo.invalid/hidden-project".into()
        } else if i == 0 && scenario == "long" {
            format!("demo.invalid/{}", "very-long-".repeat(10))
        } else if i == 0 {
            format!(
                "demo.invalid/{}",
                ["trailhead", "paper-crane", "driftwood", "small-hours"][y as usize % 4]
            )
        } else {
            format!("demo.invalid/project-{i}")
        };
        let count = if i == repos - 1 {
            remaining
        } else {
            1 + (remaining - (repos - i)) / 2
        };
        remaining -= count;
        let language = languages[(i as usize + 2026 - y as usize) % languages.len()];
        result.repos.push(Repo {
            id: format!("id{i}"),
            name: name.clone(),
            private,
            language: Some(language.into()),
            commits: count,
            log: vec![],
        });
        result.contributed.push(Contributed {
            name,
            private,
            count,
        });
    }
    result
}
fn fixture(scenario: &str) -> Years {
    let mut a = account();
    a.public_only = scenario != "redacted";
    if scenario == "new" {
        a.joined = "2026-11-20".parse().unwrap();
    }
    (a.joined.year()..=2026)
        .map(|y| {
            (
                y,
                Report::new(&a, activity(&a, y, scenario), y, today()).unwrap(),
            )
        })
        .collect()
}

#[test]
#[ignore = "writes synthetic previews to target"]
fn demo() {
    for scenario in [
        "skewed",
        "moderate",
        "new",
        "quiet",
        "languages",
        "long",
        "public",
        "redacted",
        "empty",
    ] {
        let mut cfg = Config::default();
        cfg.archive.description =
            "Synthetic example · All projects and calendars are fictional.".into();
        let root = Path::new("target/archive-demo").join(if scenario == "skewed" {
            "synthetic"
        } else {
            scenario
        });
        publish(&root, &fixture(scenario), &cfg, today()).unwrap();
    }
}

#[test]
fn ranges_and_conflicts() {
    for flags in [
        "--all -y 2020",
        "--all --from 2011 --to 2015",
        "--from 2012",
        "--index-only --update",
        "--refresh --update",
        "--index-only -y 2014",
    ] {
        assert!(
            Args::try_parse_from(std::iter::once("test").chain(flags.split_whitespace())).is_err()
        );
    }
    for flags in [
        "--from 2009 --to 2015",
        "--from 2026 --to 2020",
        "--from 2020 --to 2027",
    ] {
        assert!(requested(&args(flags), &account(), today()).is_err());
    }
    assert_eq!(
        requested(&args("--all"), &account(), today()).unwrap(),
        2011..=2026
    );
    assert_eq!(
        requested(&args("--from 2025 --to 2025"), &account(), today())
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn calendars_and_streaks() {
    use super::view::position;
    assert_eq!(position("2024-01-01".parse().unwrap()), (0, 1));
    assert_eq!(position(end(2024)), (52, 2));
    assert_eq!(position(end(2028)), (53, 0));
    let years = fixture("skewed");
    assert_eq!(years[&2024].summary.days.len(), 366);
    assert_eq!(years[&2026].summary.days.len(), 359);
    let svg = view::heat(&years[&2026], today());
    assert_eq!(
        svg.split_once("h5\" d=\"")
            .unwrap()
            .1
            .split('"')
            .next()
            .unwrap()
            .matches('M')
            .count(),
        6
    );
    let days = ["2024-12-31", "2025-01-01", "2025-01-03"].map(|d| Day {
        date: d.parse().unwrap(),
        count: 1,
    });
    assert_eq!(stats::longest_streak(&days).unwrap().length, 2);
}

#[test]
fn privacy_and_escaping() {
    let mut a = account();
    a.public_only = false;
    let mut input = activity(&a, 2026, "redacted");
    input.repos[0].log.push(crate::github::Commit {
        date: "2026-01-01T00:00:00Z".parse().unwrap(),
        headline: Some("Secretword never share".into()),
    });
    input.contributed[1].name = "雪&</script><script>alert(1)".into();
    input.contributed[1].count = 7777;
    input.repos[1].language = Some("Unknown</style>".into());
    let report = Report::new(&a, input, 2026, today()).unwrap();
    let years = Years::from([(2026, report)]);
    let html = years[&2026].html(&years).unwrap();
    let index = view::index(&years, &Config::default(), today());
    for page in [&html, &index] {
        assert!(
            !page.contains("hidden-project")
                && !page.to_lowercase().contains("secretword")
                && !page.contains("</script><script>alert")
                && !page.contains("Unknown</style>")
        );
    }
    assert!(index.contains("雪&amp;&lt;") && index.contains("Other") && index.contains("#768f88"));
    assert!(html.contains("a private repo") && html.contains("\\u003c"));
    assert!(Report::read(&html.replace("\"version\":1", "\"version\":2"), 2026).is_err());
    assert!(
        !render::html(&years[&2026].summary)
            .unwrap()
            .contains("All years")
    );
}

#[test]
fn interrupted_update_and_offline_navigation() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = &temp.path().join("projects/github/history");
    let mut options = args("--from 2024 --to 2026 --update");
    let a = account();
    let mut years = load(root, &options)?;
    fs::write(root.join("keep"), "hello")?;
    let run = |years: &mut Years, options: &Args, fail, expected: &[i32]| {
        collect(root, years, &a, options, today(), |missing| {
            assert_eq!(missing, expected);
            Ok(|y| {
                let mut input = activity(&a, y, "skewed");
                if y == fail {
                    input.days.clear();
                }
                Ok(input)
            })
        })
    };
    assert!(run(&mut years, &options, 2025, &[2024, 2025, 2026]).is_err());
    let mut years = load(root, &options)?;
    assert_eq!(years.len(), 1);
    run(&mut years, &options, 0, &[2025, 2026])?;
    publish(root, &years, &Config::default(), today())?;
    run(&mut years, &options, 0, &[2026])?;
    options.refresh = true;
    let valid = fs::read(path(root, 2024))?;
    assert!(run(&mut years, &options, 2024, &[2024, 2025, 2026]).is_err());
    assert_eq!(valid, fs::read(path(root, 2024))?);
    assert!(fs::read_to_string(path(root, 2025))?.contains("../2026/index.html"));
    assert!(load(root, &args("--index-only --show-private")).is_err());
    assert!(load(root, &args("--index-only -u other")).is_err());
    fs::remove_file(path(root, 2025))?;
    fs::remove_file(root.join("index.html"))?;
    let mut offline = args("--index-only");
    offline.output = Some(root.clone());
    super::run(&offline, today())?;
    let html = fs::read_to_string(path(root, 2024))?;
    assert!(!html.contains("../2025/index.html") && html.contains("../2026/index.html"));
    assert!(fs::read_to_string(root.join("index.html"))?.contains("2 calendar years"));
    assert_eq!(fs::read_to_string(root.join("keep"))?, "hello");
    Ok(())
}

#[test]
fn config_and_links() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut options = args("--index-only");
    let file = dir.path().join("archive.toml");
    options.config = Some(file.clone());
    fs::write(
        &file,
        "[[navigation]]\nlabel='Home'\nurl='javascript:alert(1)'",
    )?;
    assert!(Config::load(&options).is_err());
    fs::write(
        &file,
        "[archive]\ntitle='Hello <&>'\n[theme]\nstylesheet='custom.css'",
    )?;
    fs::write(dir.path().join("custom.css"), "body{color:red}")?;
    let html = view::index(&fixture("new"), &Config::load(&options)?, today());
    assert!(
        html.contains("Hello &lt;&amp;&gt;")
            && html.contains("body{color:red}")
            && html.contains("1 calendar year")
    );
    Ok(())
}

#[test]
fn single_year_private_archive_requires_explicit_opt_in() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    let mut a = account();
    a.public_only = false;
    a.show_private = true;
    let options = args("--from 2026 --to 2026 --show-private");
    let mut years = Years::new();
    collect(root, &mut years, &a, &options, today(), |range| {
        assert_eq!(range, &[2026]);
        Ok(|y| Ok(activity(&a, y, "redacted")))
    })?;
    publish(root, &years, &Config::default(), today())?;
    let page = fs::read_to_string(path(root, 2026))?;
    assert!(page.contains("hidden-project"));
    assert!(!page.contains("../2025/index.html"));
    assert!(load(root, &args("--index-only")).is_err());
    let mut loaded = load(root, &options)?;
    a.context = "new credential".into();
    let result = collect(
        root,
        &mut loaded,
        &a,
        &options,
        today(),
        |_| -> Result<fn(i32) -> Result<Activity>> {
            panic!("credential mismatch must stop before fetching")
        },
    );
    assert!(result.is_err());
    Ok(())
}

#[test]
fn language_shares_and_ties() {
    let a = account();
    let mut input = activity(&a, 2024, "skewed");
    for (r, (name, n)) in input
        .repos
        .iter_mut()
        .zip([("Zig", 2), ("Rust", 1), ("Rust", 1)])
    {
        r.language = Some(name.to_string());
        r.commits = n;
    }
    let report = Report::new(&a, input, 2024, today()).unwrap();
    assert_eq!(
        report.summary.languages,
        vec![("Rust".into(), 2), ("Zig".into(), 2)]
    );
    let html = view::index(&Years::from([(2024, report)]), &Config::default(), today());
    assert!(html.contains("Rust 50%") && html.contains("Zig 50%"));
}

#[test]
fn incomplete_snapshot_and_empty_year_are_distinct() {
    let years = fixture("empty");
    let later = end(2027);
    let html = view::index(&years, &Config::default(), later);
    assert_eq!(html.matches("Partial</small>").count(), 2);
    assert!(html.contains("No public commits recorded. 0 contributions."));
    assert!(!html.contains("NaN"));
}

#[test]
fn preserve_existing_indexes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let index = dir.path().join("index.html");
    fs::write(&index, "Existing site")?;
    assert!(load(dir.path(), &args("--all")).is_err());
    assert_eq!(fs::read_to_string(index)?, "Existing site");
    Ok(())
}

#[test]
fn synthetic_archives_do_not_link_to_real_accounts() {
    let mut years = fixture("new");
    let demo = view::index(&years, &Config::default(), today());
    assert!(!demo.contains("https://github.com/"));
    let r = years.get_mut(&2026).unwrap();
    r.account.context = "real".into();
    r.account.login = "octocat".into();
    assert!(
        view::index(&years, &Config::default(), today()).contains("https://github.com/octocat")
    );
}

#[test]
fn appearance_defaults_work_without_scripts() -> Result<()> {
    let years = fixture("new");
    for (mode, media) in [
        ("dark", "all"),
        ("light", "not all"),
        ("system", "(prefers-color-scheme: dark)"),
    ] {
        for style in ["terminal", "editorial", "journal"] {
            let config: Config =
                basic_toml::from_str(&format!("[theme]\nstyle='{style}'\nmode='{mode}'"))?;
            let html = view::index(&years, &config, today());
            assert!(html.contains(&format!(r#"data-style="{style}" data-mode="{mode}""#)));
            assert!(html.contains(&format!(r#"id="night" media="{media}""#)));
        }
    }
    assert!(basic_toml::from_str::<Config>("[theme]\nmode='wrong'").is_err());
    Ok(())
}

#[test]
fn plain_html_and_json_exports() -> Result<()> {
    let years = fixture("redacted");
    let options = args("--index-only --raw");
    let html = view::index(&years, &Config::load(&options)?, today());
    assert!(!html.contains("<script") && !html.contains("<style") && !html.contains("<svg"));
    assert_eq!(html.matches("scope=\"row\"").count(), 16);
    assert!(html.contains("2026/index.html"));
    let data = serde_json::to_value(export(&years, &args("--index-only --json"))?)?;
    assert_eq!(data["years"][15]["commits"], 10004);
    for secret in ["context", "hidden-project", "synthetic"] {
        assert!(!data.to_string().contains(secret));
    }
    let range = export(&years, &args("--from 2024 --to 2025 --json"))?;
    assert_eq!(range.years.len(), 2);
    assert!(Args::try_parse_from(["test", "--all", "--raw", "--json"]).is_err());
    Ok(())
}
