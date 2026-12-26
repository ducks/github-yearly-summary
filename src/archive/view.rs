use super::*;
use crate::github::Day;
use std::fmt::Write;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn num(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',')
        }
        out.push(d);
    }
    out
}

pub(super) fn position(day: NaiveDate) -> (u32, u32) {
    let row = day.weekday().num_days_from_sunday();
    ((day.ordinal0() + 6 - row) / 7, row)
}

pub(super) fn heat(r: &Report, today: NaiveDate) -> String {
    let s = &r.summary;
    let mut paths = [const { String::new() }; 7];
    for day in NaiveDate::from_yo_opt(s.year, 1)
        .unwrap()
        .iter_days()
        .take_while(|d| d.year() == s.year)
    {
        let (x, y) = position(day);
        let level = if day > today {
            5
        } else if day < r.account.joined {
            6
        } else {
            match s.days.get(day.ordinal0() as usize).map(|(_, n)| *n) {
                None => 6,
                Some(0) => 0,
                Some(1..=2) => 1,
                Some(3..=7) => 2,
                Some(8..=19) => 3,
                _ => 4,
            }
        };
        write!(paths[level], "M{} {}h5v5h-5Z", x * 6 + 1, y * 6 + 1).unwrap();
    }
    let label = format!(
        "{} contributions on {} active days in {}",
        num(s.total.into()),
        s.active_days,
        s.year
    );
    let mut html = format!(
        r#"<svg class="heat" viewBox="0 0 325 43" role="img" aria-label="{label}"><title>{label}</title>"#
    );
    for (i, d) in paths.iter().enumerate() {
        write!(html, r#"<path class="h{i}" d="{d}"/>"#).unwrap();
    }
    html + "</svg>"
}

// Common Linguist colors. Keep the palette finite and never interpolate GitHub text into CSS.
fn color(language: &str) -> &'static str {
    match language {
        "Rust" => "#dea584",
        "Python" => "#3572A5",
        "JavaScript" => "#f1e05a",
        "TypeScript" => "#3178c6",
        "Ruby" => "#701516",
        "Go" => "#00ADD8",
        "Nix" => "#7e7eff",
        "C" => "#555555",
        "C++" => "#f34b7d",
        "C#" => "#178600",
        "HTML" => "#e34c26",
        "CSS" => "#663399",
        "Shell" => "#89e051",
        "Java" => "#b07219",
        "PHP" => "#4F5D95",
        "Swift" => "#F05138",
        "Kotlin" => "#A97BFF",
        "Lua" => "#000080",
        "Elixir" => "#6e4a7e",
        "Haskell" => "#5e5086",
        "Zig" => "#ec915c",
        "Other" => "#a0a7aa",
        _ => "#768f88",
    }
}
fn languages(s: &Summary) -> (String, String) {
    let mut legend = String::new();
    let mut bar = String::new();
    if s.commits == 0 || s.languages.is_empty() {
        return (bar, legend);
    }
    let mut other = s.commits;
    let mut items: Vec<_> = s
        .languages
        .iter()
        .take(3)
        .map(|(name, n)| {
            other = other.saturating_sub(*n);
            (name.as_str(), *n)
        })
        .collect();
    if other > 0 {
        items.push(("Other", other))
    }
    for (name, n) in items {
        let c = color(name);
        let pct = 100. * n as f64 / s.commits as f64;
        let value = if pct < 0.5 {
            "&lt;1".into()
        } else {
            format!("{pct:.0}")
        };
        let label = format!("{} {value}%", esc(name));
        write!(
            bar,
            r#"<i style="background:{c};flex:{n}" title="{label}"></i>"#
        )
        .unwrap();
        write!(
            legend,
            r#"<span><i style="background:{c}"></i>{label}</span>"#
        )
        .unwrap();
    }
    (
        format!(r#"<div class="stack" aria-hidden="true">{bar}</div>"#),
        format!(r#"<div class="legend">{legend}</div>"#),
    )
}

fn badge(r: &Report, today: NaiveDate) -> String {
    let label = if r.summary.year == today.year() {
        "In progress"
    } else if r.generated < end(r.summary.year) {
        "Partial"
    } else {
        return String::new();
    };
    format!("<small>{label}</small>")
}

fn chart(years: &Years) -> String {
    let max = years
        .values()
        .map(|r| r.summary.commits)
        .max()
        .unwrap()
        .max(1);
    let mut html = String::from(
        r#"<section aria-labelledby="trend"><div class="line"><h2 id="trend">Activity by year</h2><div class="controls" hidden><select id="metric" aria-label="Activity metric"><option value="commits">Commits</option><option value="days">Active days</option><option value="total">Contributions</option><option value="repos">Repositories</option><option value="prs">Pull requests</option></select><label><input type="checkbox" id="compress"> Log scale</label></div></div><div class="plot">"#,
    );
    for (&year, r) in years {
        let s = &r.summary;
        let value = num(s.commits.into());
        let size = 100. * s.commits as f64 / max as f64;
        write!(html,r#"<a href="{year}/index.html" data-commits="{}" data-days="{}" data-total="{}" data-repos="{}" data-prs="{}" style="--size:{size}%" title="{year} · {value} commits"><b>{value}</b><i></i><span>{year}</span></a>"#,s.commits,s.active_days,s.total,s.repo_count,s.pull_requests).unwrap();
    }
    html + r#"</div><div class="note" id="detail" aria-live="polite">Commits · linear scale</div></section>"#
}

pub(super) fn index(years: &Years, cfg: &Config, today: NaiveDate) -> String {
    let (&start, first) = years.first_key_value().unwrap();
    let (&last, recent) = years.last_key_value().unwrap();
    let a = &first.account;
    let login = esc(&a.login);
    let (identity, profile) = if a.context == "synthetic" {
        (
            "Synthetic example".to_string(),
            r#"<span class="profile">Synthetic example</span>"#.to_string(),
        )
    } else {
        (
            format!("@{login}"),
            format!(r#"<a class="profile" href="https://github.com/{login}">@{login} ↗</a>"#),
        )
    };
    let title = esc(&cfg.archive.title);
    let description = esc(&cfg.archive.description);
    let style = include_str!("style.css");
    let script = include_str!("script.js");
    let dark = include_str!("dark.css");
    let init = include_str!("appearance.js");
    let design = cfg.theme.style.name();
    let mode = cfg.theme.mode.name();
    let media = match cfg.theme.mode {
        config::Mode::System => "(prefers-color-scheme: dark)",
        config::Mode::Dark => "all",
        config::Mode::Light => "not all",
    };
    let mut html = format!(
        r#"{INDEX}
<html lang="en" data-style="{design}" data-mode="{mode}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{title} · {identity}</title><style>{style}</style>
<style id="night" media="{media}">{dark}</style>
<style>{}</style><script>{init}</script></head><body data-view="{}" data-sort="{}"><main><header>
<nav>{profile}"#,
        cfg.css, cfg.archive.default_view, cfg.archive.default_sort
    );
    for link in &cfg.navigation {
        write!(
            html,
            r#"<a href="{}">{}</a>"#,
            esc(&link.url),
            esc(&link.label)
        )
        .unwrap();
    }
    html.push_str(r#"<div class="appearance" hidden>
<label>Theme <select id="style"><option value="editorial">Editorial</option><option value="terminal">Terminal</option><option value="journal">Journal</option><option value="raw">Raw</option></select></label>
<label>Mode <select id="mode"><option value="system">System</option><option value="light">Light</option><option value="dark">Dark</option></select></label></div>"#);
    let visibility = if a.public_only {
        "Public activity only"
    } else if a.show_private {
        "Includes private details"
    } else {
        "Private names redacted"
    };
    let range = if start == last {
        format!("{start} · 1 calendar year")
    } else {
        format!("{start} — {last} · {} calendar years", years.len())
    };
    let date = recent.generated.min(end(last)).format("%B %-d, %Y");
    write!(html,r#"</nav><h1>{title}</h1><p>I joined GitHub in {}. {description}</p>
<div class="meta"><strong>{range}</strong><span>Activity through {date}</span><span>{visibility}</span></div></header>"#,a.joined.format("%B %Y")).unwrap();
    if cfg.raw {
        let mut plain = format!(
            r#"{INDEX}
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{title} · {identity}</title></head>
<body><main><h1>{title}</h1><p>{profile} · {range}</p><p>{description}</p>
<p>Activity through {date} · {visibility}</p>
<table><thead><tr><th>Year</th><th>Commits</th><th>Repos</th><th>Active days</th></tr></thead><tbody>"#
        );
        for (&year, r) in years.iter().rev() {
            let s = &r.summary;
            write!(plain,r#"<tr><th scope="row"><a href="{year}/index.html">{year}</a> {}</th><td>{}</td><td>{}</td><td>{}</td></tr>"#,badge(r,today),num(s.commits.into()),num(s.repo_count as u64),s.active_days).unwrap();
        }
        return plain + "</tbody></table></main></body></html>";
    }
    let days: Vec<_> = years
        .values()
        .flat_map(|r| {
            r.summary
                .days
                .iter()
                .map(|&(date, count)| Day { date, count })
        })
        .collect();
    let streak = stats::longest_streak(&days).map_or(0, |s| s.length);
    let sum = |f: fn(&Summary) -> u32| {
        years
            .values()
            .map(|r| u64::from(f(&r.summary)))
            .sum::<u64>()
    };
    html.push_str(r#"<dl class="stats" aria-label="Across available reports">"#);
    for (label, n) in [
        ("Commits", sum(|s| s.commits)),
        ("Active days", sum(|s| s.active_days as u32)),
        ("Pull requests", sum(|s| s.pull_requests)),
        ("Issues opened", sum(|s| s.issues)),
        ("Reviews", sum(|s| s.reviews)),
        ("Streak (days)", streak.into()),
    ] {
        write!(html, "<div><dt>{label}</dt><dd>{}</dd></div>", num(n)).unwrap();
    }
    html.push_str("</dl>");
    if years.len() != (last - start + 1) as usize
        || years
            .values()
            .any(|r| r.summary.year < today.year() && r.generated < end(r.summary.year))
    {
        html.push_str(
            "<p>Some years are missing or partial. Totals cover available dates only.</p>",
        );
    }
    html.push_str(&chart(years));
    html.push_str(r#"<section><div class="line"><h2>Annual reports</h2>
<div class="controls" hidden><select id="sort" aria-label="Sort years"><option value="newest">Newest first</option><option value="oldest">Oldest first</option><option value="commits">Most commits</option><option value="days">Most active days</option></select>
<div class="toggle"><button id="grid">Grid</button><button id="table">Table</button></div></div></div>
<div class="cards">"#);
    let mut table = String::from(
        r#"<div class="comparison" tabindex="0" role="region" aria-label="Report comparison"><table><thead><tr><th>Year</th><th>Commits</th><th>Repos</th><th>Active days</th><th>Top language</th><th>Top repository</th></tr></thead><tbody>"#,
    );
    let mut history = String::new();
    for (&y, r) in years.iter().rev() {
        let s = &r.summary;
        let attrs = format!(
            r#"data-year="{y}" data-commits="{}" data-days="{}""#,
            s.commits, s.active_days
        );
        let commits = num(s.commits.into());
        let repos = num(s.repo_count as u64);
        let active = s.active_days;
        let tag = badge(r, today);
        let (bar, legend) = languages(s);
        let top = s.contributed.first().map(|(name, _)| esc(name));
        let lang = s
            .languages
            .first()
            .map(|(name, _)| esc(name))
            .unwrap_or_else(|| "—".into());
        let repo = top.as_deref().unwrap_or("—");
        write!(table,r#"<tr {attrs}><th><a href="{y}/index.html">{y}</a> {tag}</th><td>{commits}</td><td>{repos}</td><td>{active}</td><td>{lang}</td><td>{repo}</td></tr>"#).unwrap();
        write!(
            history,
            r#"<div class="language"><a href="{y}/index.html">{y}</a><div>{bar}</div>{}</div>"#,
            if legend.is_empty() { "—" } else { &legend }
        )
        .unwrap();
        write!(html,r#"<article {attrs}><h3>{y} {tag}</h3>{}
<div class="metrics"><div><b>{commits}</b>Commits</div><div><b>{repos}</b>Repos</div><div><b>{active}</b>Active days</div></div>
<div class="mix">{bar}{legend}"#,heat(r,today)).unwrap();
        if s.commits == 0 {
            let scope = if s.public_only { "public " } else { "" };
            write!(
                html,
                "No {scope}commits recorded. {} contribution{}.",
                num(s.total.into()),
                if s.total == 1 { "" } else { "s" }
            )
            .unwrap();
        } else if legend.is_empty() {
            html.push_str("Language unavailable.")
        }
        html.push_str("</div>");
        if top.is_some() {
            write!(
                html,
                r#"<div class="repo">Top repository<span title="{repo}">{repo}</span></div>"#
            )
            .unwrap();
        }
        write!(
            html,
            r#"<a class="explore" href="{y}/index.html">Explore {y} <span>→</span></a></article>"#
        )
        .unwrap();
    }
    format!(
        r#"{html}</div>{table}</tbody></table></div></section>
<details><summary>Language history</summary><p>Share of commits by repository primary language. Other includes remaining and unclassified commits.</p>{history}</details>
<footer>Calendars show daily GitHub contributions, including more than commits. Active days and streaks count days with contributions. Repos count repositories with commits. Top repositories combine commits, pull requests, issues and reviews. Language shares use commits by primary language.
<div class="key">Contributions <i class="h0"></i>0 <i class="h1"></i>1–2 <i class="h2"></i>3–7 <i class="h3"></i>8–19 <i class="h4"></i>20+ <i class="h5"></i>Future <i class="h6"></i>Unavailable</div></footer></main><script>{script}</script></body></html>"#
    )
}
