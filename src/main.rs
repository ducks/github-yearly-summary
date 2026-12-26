mod archive;
mod github;
mod reach;
mod render;
mod stats;

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, anyhow, bail};
use chrono::{Datelike, Local};
use clap::Parser;

/// Generate a self-contained GitHub story or a multi-year archive.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// GitHub login (default: the token's owner)
    #[arg(short, long)]
    user: Option<String>,

    /// Year to summarize (default: this year in December, otherwise last year)
    #[arg(short, long, value_parser = clap::value_parser!(i32).range(2008..=9999))]
    year: Option<i32>,

    /// Output file (github-<login>-<year>.html) or archive directory (github/)
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Archive from account creation through this calendar year
    #[arg(long,conflicts_with_all=["year","from","to","index_only"])]
    all: bool,
    /// First archive year, inclusive
    #[arg(long,requires="to",conflicts_with_all=["year","index_only"],value_parser=clap::value_parser!(i32).range(2008..=9999))]
    from: Option<i32>,
    /// Last archive year, inclusive
    #[arg(long,requires="from",conflicts_with_all=["year","index_only"],value_parser=clap::value_parser!(i32).range(2008..=9999))]
    to: Option<i32>,
    /// Reuse completed years and fetch missing and current years (archive default)
    #[arg(long,conflicts_with_all=["refresh","index_only"])]
    update: bool,
    /// Fetch every requested archive year again
    #[arg(long, conflicts_with = "index_only")]
    refresh: bool,
    /// Rebuild from archive reports without credentials or network
    #[arg(long, conflicts_with = "year")]
    index_only: bool,
    /// Optional archive TOML file
    #[arg(long)]
    config: Option<PathBuf>,
    /// Inline a local archive stylesheet, overriding configuration
    #[arg(long)]
    stylesheet: Option<PathBuf>,

    /// Generate a plain HTML archive index without scripts or styles
    #[arg(long,conflicts_with_all=["year","stylesheet","json"])]
    raw: bool,
    /// Print sanitized statistics to stdout instead of writing HTML
    #[arg(long,conflicts_with_all=["config","stylesheet"])]
    json: bool,

    /// Show private repository names and use their commit messages
    #[arg(long)]
    show_private: bool,

    /// Do not open the page in a browser when done
    #[arg(long)]
    no_open: bool,
}

const NO_TOKEN: &str = "\
no GitHub token found. Either:

  1. install the GitHub CLI (https://cli.github.com) and run:
       gh auth login -s read:user

  2. create a token and set it as GH_TOKEN:
       https://github.com/settings/tokens/new?scopes=repo,read:user&description=yearly-summary
     (untick everything if you only want public activity)";

fn token() -> Result<String> {
    for var in ["GH_TOKEN", "GITHUB_TOKEN"] {
        if let Ok(token) = std::env::var(var)
            && !token.is_empty()
        {
            return Ok(token);
        }
    }
    let out = Command::new("gh")
        .args(["auth", "token"])
        .output()
        .map_err(|_| anyhow!(NO_TOKEN))?;
    if !out.status.success() {
        bail!(NO_TOKEN);
    }
    Ok(String::from_utf8(out.stdout)?.trim().to_string())
}

/// Best effort: the path is printed either way.
fn open_in_browser(path: &Path) {
    let mut command = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        Command::new("explorer")
    } else if ["DISPLAY", "WAYLAND_DISPLAY"]
        .iter()
        .any(|v| std::env::var_os(v).is_some())
    {
        Command::new("xdg-open")
    } else {
        return;
    };
    let opened = command
        .arg(path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if opened.is_err() {
        eprintln!("Open it in a browser to see your year.");
    }
}

fn main() -> Result<()> {
    let args = Args::parse();
    let today = Local::now().date_naive();
    let output = if args.all || args.index_only || args.from.is_some() {
        archive::run(&args, today)?
    } else {
        if args.raw
            || args.update
            || args.refresh
            || args.config.is_some()
            || args.stylesheet.is_some()
        {
            bail!("archive options require --all, --from and --to, or --index-only");
        }
        standalone(&args, today)?
    };
    let Some(output) = output else { return Ok(()) };
    println!("{}", output.display());
    if !args.no_open && std::io::stdout().is_terminal() {
        open_in_browser(&output);
    }
    Ok(())
}

fn standalone(args: &Args, today: chrono::NaiveDate) -> Result<Option<PathBuf>> {
    if args.json && args.output.is_some() {
        bail!("standalone --json writes stdout. Redirect it with > year.json instead of -o");
    }
    let year = args.year.unwrap_or(if today.month() == 12 {
        today.year()
    } else {
        today.year() - 1
    });
    if year > today.year() {
        bail!("{year} has not happened yet");
    }

    let client = github::Client::new(token()?);
    let account = client.account(args.user.as_deref(), args.show_private)?;
    let reach = reach::history(&client, &account.login, &[year])?
        .remove(&year)
        .unwrap();
    let mut activity = client.fetch(&account, year, reach, false)?;
    if !args.show_private {
        activity.redact_private();
    }
    let summary = stats::summarize(&activity, year, today);

    if args.json {
        print_json(&summary)?;
        return Ok(None);
    }
    let output = args
        .output
        .clone()
        .unwrap_or_else(|| format!("github-{}-{year}.html", activity.login).into());
    std::fs::write(&output, render::html(&summary)?)
        .with_context(|| format!("writing {}", output.display()))?;
    Ok(Some(output))
}

fn print_json(value: &impl serde::Serialize) -> Result<()> {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    serde_json::to_writer(&mut out, value)?;
    writeln!(out)?;
    Ok(())
}
