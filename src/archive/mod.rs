//! Annual stories are the portable source for the index. No raw API data on disk.
mod config;
#[cfg(test)]
mod tests;
mod view;

use crate::{
    Args,
    github::{Account, Activity, Client},
    reach, render,
    stats::{self, Summary},
};
use anyhow::{Context, Result, ensure};
use chrono::{Datelike, NaiveDate};
use config::Config;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const VERSION: u32 = 1;
const START: &str = r#"<script type="application/json" id="archive-year">"#;
const INDEX: &str = "<!doctype html><!-- github-yearly-summary archive -->";
type Years = BTreeMap<i32, Report>;

#[derive(Serialize, Deserialize)]
struct Report {
    version: u32,
    account: Account,
    generated: NaiveDate,
    summary: Summary,
}
impl Report {
    fn new(account: &Account, mut activity: Activity, year: i32, today: NaiveDate) -> Result<Self> {
        ensure!(
            activity.login == account.login && activity.public_only == account.public_only,
            "account changed during generation"
        );
        if !account.show_private {
            activity.redact_private();
        }
        activity.days.sort_by_key(|day| day.date);
        let summary = stats::summarize(&activity, year, today);
        let report = Self {
            version: VERSION,
            account: account.clone(),
            generated: today,
            summary,
        };
        report.validate(year)?;
        Ok(report)
    }
    fn validate(&self, year: i32) -> Result<()> {
        let s = &self.summary;
        ensure!(
            self.version == VERSION
                && s.year == year
                && s.login == self.account.login
                && s.public_only == self.account.public_only
                && year >= self.account.joined.year()
                && year <= self.generated.year(),
            "incompatible archive summary"
        );
        let through = self.generated.min(end(year));
        ensure!(
            s.days.len() == through.ordinal() as usize
                && s.days
                    .iter()
                    .enumerate()
                    .all(|(i, (d, _))| d.year() == year && d.ordinal() as usize == i + 1)
                && s.active_days == s.days.iter().filter(|(_, n)| *n > 0).count(),
            "incomplete contribution calendar for {year}"
        );
        Ok(())
    }
    fn read(html: &str, year: i32) -> Result<Self> {
        let data = html
            .split_once(START)
            .and_then(|(_, tail)| tail.split_once("</script>"))
            .context("no archive summary")?
            .0;
        let report: Self = serde_json::from_str(data)?;
        report.validate(year)?;
        Ok(report)
    }
    fn html(&self, years: &Years) -> Result<String> {
        let s = &self.summary;
        let y = s.year;
        let link = |year: Option<&i32>, left: bool| {
            year.map(|n| {
                let text = if left {
                    format!("← {n}")
                } else {
                    format!("{n} →")
                };
                format!(r#"<a href="../{n}/index.html">{text}</a>"#)
            })
            .unwrap_or_default()
        };
        let prev = link(years.range(..y).next_back().map(|(n, _)| n), true);
        let next = link(years.range(y + 1..).next().map(|(n, _)| n), false);
        let data = serde_json::to_string(self)?.replace('<', "\\u003c");
        let extra = format!(
            r#"<style>
#years{{position:fixed;top:36px;left:0;right:0;display:grid;grid-template-columns:1fr auto 1fr;z-index:1;text-align:center}}
#years a{{display:inline-block;color:inherit;padding:10px;font-size:15px}}
section{{padding-top:92px}}
#years a:focus-visible{{outline:3px solid var(--peak)}}
svg.heat{{display:block;width:100%}}
.h0{{fill:var(--c0)}}.h1{{fill:var(--c1)}}.h2{{fill:var(--c2)}}.h3{{fill:var(--c3)}}.h4{{fill:var(--c4)}}
.h5,.h6{{fill:none;stroke:var(--c0)}}.h6{{stroke-dasharray:1 1}}
</style>
<div id="years" role="navigation" aria-label="Annual reports"><span>{prev}</span><a href="../index.html">All years</a><span>{next}</span></div>
<noscript><style>body{{overflow:auto;padding:100px 6%}}nav,main{{display:none}}</style><h2>{y} on GitHub</h2><p>{} contributions · {} commits · {} active days · {} pull requests · {} issues · {} reviews</p>{}</noscript>
{START}{data}</script>"#,
            s.total,
            s.commits,
            s.active_days,
            s.pull_requests,
            s.issues,
            s.reviews,
            view::heat(self, self.generated)
        );
        Ok(render::TEMPLATE
            .replace(
                "__DATA__",
                "JSON.parse(document.getElementById('archive-year').textContent).summary",
            )
            .replacen("<body>", &format!("<body>{extra}"), 1))
    }
}
fn end(year: i32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, 12, 31).unwrap()
}
fn path(root: &Path, year: i32) -> PathBuf {
    root.join(year.to_string()).join("index.html")
}

fn write(path: &Path, html: &str) -> Result<()> {
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    if path.exists() && fs::read_to_string(path)? == html {
        return Ok(());
    }
    let mut temp = tempfile::Builder::new()
        .permissions({
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::Permissions::from_mode(0o644)
            }
            #[cfg(not(unix))]
            {
                fs::metadata(dir)?.permissions()
            }
        })
        .tempfile_in(dir)?;
    temp.write_all(html.as_bytes())?;
    temp.persist(path)?;
    Ok(())
}

fn load(root: &Path, args: &Args) -> Result<Years> {
    let mut years = Years::new();
    if args.json && !root.try_exists()? {
        return Ok(years);
    }
    if !args.json {
        fs::create_dir_all(root)?;
    }
    let index = root.join("index.html");
    if index.try_exists()? {
        ensure!(
            fs::read_to_string(index)?.starts_with(INDEX),
            "{} already contains an unrelated index. Choose a dedicated archive directory.",
            root.display()
        );
    }
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        let Ok(year) = name.to_string_lossy().parse::<i32>() else {
            continue;
        };
        if !(2008..=9999).contains(&year) || name != year.to_string().as_str() {
            continue;
        }
        ensure!(
            !entry.file_type()?.is_symlink(),
            "refusing symlink for year {year}"
        );
        let file = path(root, year);
        if !file.try_exists()? {
            continue;
        }
        let html = fs::read_to_string(&file)?;
        if !html.contains(START) {
            continue;
        }
        let report = Report::read(&html, year).with_context(|| {
            format!(
                "Invalid {year} summary. Move its directory aside and regenerate with --update."
            )
        })?;
        ensure!(
            report.account.show_private == args.show_private
                && args
                    .user
                    .as_ref()
                    .is_none_or(|u| u.eq_ignore_ascii_case(&report.account.login)),
            "Different user or --show-private setting. Use a separate archive directory."
        );
        if let Some(first) = years.values().next() {
            ensure!(
                first.account == report.account,
                "mixed authorization contexts. Use a separate archive directory."
            );
        }
        years.insert(year, report);
    }
    Ok(years)
}

fn requested(
    args: &Args,
    account: &Account,
    today: NaiveDate,
) -> Result<std::ops::RangeInclusive<i32>> {
    let from = args.from.unwrap_or(account.joined.year());
    let to = args.to.unwrap_or(today.year());
    ensure!(
        from >= account.joined.year(),
        "account created in {}, choose a later start",
        account.joined.year()
    );
    ensure!(
        from <= to && to <= today.year(),
        "invalid range, choose --from <= --to through {}",
        today.year()
    );
    Ok(from..=to)
}

fn collect<F: FnMut(i32) -> Result<Activity>>(
    root: &Path,
    years: &mut Years,
    account: &Account,
    args: &Args,
    today: NaiveDate,
    prepare: impl FnOnce(&[i32]) -> Result<F>,
) -> Result<()> {
    ensure!(
        years.values().all(|r| &r.account == account),
        "different account, token or scopes. Generate into a new directory to avoid mixing snapshots."
    );
    let range = requested(args, account, today)?;
    eprintln!(
        "Generating archive for @{} ({}–{})",
        account.login,
        range.start(),
        range.end()
    );
    let mut missing = vec![];
    for year in range {
        if let Some(report) = years.get(&year) {
            if !args.refresh && year < today.year() && report.generated > end(year) {
                eprintln!("{year}    cached");
                continue;
            }
        } else {
            ensure!(
                !path(root, year).try_exists()?,
                "unrelated {year}/index.html exists, choose another output directory"
            );
        }
        missing.push(year);
    }
    if missing.is_empty() {
        return Ok(());
    }
    eprintln!("Fetching repository history for {} years", missing.len());
    let mut fetch = prepare(&missing)?;
    for year in missing {
        let activity = fetch(year)
            .with_context(|| format!("Fetching {year}. Retry with --update to resume."))?;
        let report = Report::new(account, activity, year, today)?;
        if !args.json {
            let html = report.html(years)?;
            write(&path(root, year), &html)?;
        }
        years.insert(year, report);
        eprintln!("{year}    complete");
    }
    Ok(())
}

fn publish(root: &Path, years: &Years, config: &Config, today: NaiveDate) -> Result<PathBuf> {
    ensure!(
        !years.is_empty(),
        "No compatible reports. Generate an archive with --all first."
    );
    let index = root.join("index.html");
    for (&year, r) in years {
        write(&path(root, year), &r.html(years)?)?;
    }
    write(&index, &view::index(years, config, today))?;
    eprintln!("{} reports available", years.len());
    Ok(index)
}

#[derive(Serialize)]
struct Export<'a> {
    version: u32,
    login: &'a str,
    joined: NaiveDate,
    public_only: bool,
    show_private: bool,
    years: Vec<&'a Summary>,
}

fn export<'a>(years: &'a Years, args: &Args) -> Result<Export<'a>> {
    let account = &years
        .values()
        .next()
        .context("No compatible reports to export")?
        .account;
    let range = args.from.unwrap_or(2008)..=args.to.unwrap_or(9999);
    Ok(Export {
        version: 1,
        login: &account.login,
        joined: account.joined,
        public_only: account.public_only,
        show_private: account.show_private,
        years: years.range(range).map(|(_, r)| &r.summary).collect(),
    })
}

pub fn run(args: &Args, today: NaiveDate) -> Result<Option<PathBuf>> {
    let root = args.output.as_deref().unwrap_or(Path::new("github"));
    let config = Config::load(args)?;
    ensure!(
        args.from <= args.to && args.to.is_none_or(|y| y <= today.year()),
        "invalid range, choose --from <= --to through {}",
        today.year()
    );
    let mut years = load(root, args)?;
    if !args.index_only {
        let client = Client::new(crate::token()?);
        let account = client.account(args.user.as_deref(), args.show_private)?;
        collect(root, &mut years, &account, args, today, |missing| {
            let mut history = reach::history(&client, &account.login, missing)?;
            let client = &client;
            let account = &account;
            Ok(move |year| client.fetch(account, year, history.remove(&year).unwrap(), true))
        })?;
    }
    if args.json {
        crate::print_json(&export(&years, args)?)?;
        return Ok(None);
    }
    publish(root, &years, &config, today).map(Some)
}
