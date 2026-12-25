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

/// Turn a year of GitHub activity into a self-contained HTML story.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// GitHub login (default: the token's owner)
    #[arg(short, long)]
    user: Option<String>,

    /// Year to summarize (default: this year in December, otherwise last year)
    #[arg(short, long, value_parser = clap::value_parser!(i32).range(2008..=9999))]
    year: Option<i32>,

    /// Output file (default: github-<login>-<year>.html)
    #[arg(short, long)]
    output: Option<PathBuf>,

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
    let year = args.year.unwrap_or(if today.month() == 12 {
        today.year()
    } else {
        today.year() - 1
    });
    if year > today.year() {
        bail!("{year} has not happened yet");
    }

    let client = github::Client::new(token()?);
    let mut activity = client.fetch(args.user.as_deref(), year)?;
    if !args.show_private {
        activity.redact_private();
    }
    let summary = stats::summarize(&activity, year, today);

    let output = args
        .output
        .unwrap_or_else(|| format!("github-{}-{year}.html", activity.login).into());
    std::fs::write(&output, render::html(&summary)?)
        .with_context(|| format!("writing {}", output.display()))?;
    println!("{}", output.display());
    if !args.no_open && std::io::stdout().is_terminal() {
        open_in_browser(&output);
    }
    Ok(())
}
