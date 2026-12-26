# github-yearly-summary

Your year on GitHub as a story: one self-contained HTML file, no server, no
external requests, with a summary card you can save as a PNG.

## Run it

Linux and macOS:

```bash
curl -fsSL https://raw.githubusercontent.com/ducks/github-yearly-summary/main/install.sh | sh
github-yearly-summary
```

Nix, without installing anything:

```bash
nix run github:ducks/github-yearly-summary
```

Windows: download the `.exe` from the
[latest release](https://github.com/ducks/github-yearly-summary/releases/latest)
and run it in a terminal.

With Rust, on any platform:

```bash
cargo install github-yearly-summary
```

It writes `github-<you>-<year>.html` to the current directory and opens it.

```bash
github-yearly-summary -y 2025        # another year
github-yearly-summary -u torvalds    # someone else
```

Before December the default year is the previous one.

## Auth

If you use the [GitHub CLI](https://cli.github.com) and are logged in, there is
nothing to set up. Otherwise set `GH_TOKEN` to a
[personal access token](https://github.com/settings/tokens/new?scopes=repo,read:user&description=yearly-summary).
The token is only ever sent to api.github.com.

Private work needs both the `repo` and `read:user` scopes. Without `read:user`,
GitHub leaves private contributions out, so the tool warns and labels the page
as public only. To add it:

```bash
gh auth refresh -s read:user
```

## Private repositories

Private work counts toward totals, hours and languages, but names show as
"a private repo" and commit messages are left out of the file entirely. Pass
`--show-private` to include them.

## What the numbers mean

- Contributions, commits per repository and streaks are GitHub's own counts.
- The top 10 adds commits, pull requests, issues and reviews per repository,
  whoever owns it.
- Hours and weekdays come from commits on default branches, in the timezone
  recorded on each commit.
- Stars, forks and downloads cover public, non-fork repositories you own. Your
  own stars are left out, and stars later removed are not visible. GitHub
  hides star dates on other people's repositories, so `-u` leaves new stars out.
  Forks stop counting at 1,000 per repository and show a `+`.
- Downloads are release files from releases published that year, minus checksums
  and signatures. GitHub only keeps a running total per file, so for a past year
  this includes downloads made since. crates.io, npm and so on are not counted.
- "Other people's projects" are public repositories not under your account.
- Languages are commits grouped by each repository's main language, not lines.

## Development

All you need is a stable Rust toolchain and a C compiler. On Nix, `nix-shell`
provides Rust.

```bash
cargo run -- --no-open
make lint
```

`make install-hooks` runs `make lint` (fmt, clippy, tests) before each commit.

## License

MIT
