# github-yearly-summary

Your year on GitHub as a story: one self-contained HTML file, no server, no
external requests, with a summary card you can save as a PNG.

Use `github-yearly-summary --all` for a [lifetime archive](#lifetime-archive)
with an offline index, contribution calendars and linked annual stories.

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

## Lifetime archive

Generate a static index and a self-contained story for each calendar year,
including quiet years. Compare daily calendars, change the chart metric, or
switch to a sortable table. The [live example](https://jakegoldsborough.com/github/)
shows the original list and annual stories. To see the new layout locally, run
`make archive-demo` and open `target/archive-demo/synthetic/index.html`.

From a checkout, run `make build` and use `./target/release/github-yearly-summary`
in place of the command below. Online generation uses the same token as a
standalone story.

```bash
github-yearly-summary --all --output ./github
github-yearly-summary --all --update --output ./github --no-open
github-yearly-summary --from 2015 --to 2020 --refresh -o ./github
github-yearly-summary --all -u ducks -o ./another-archive
github-yearly-summary --index-only -o ./github
```

| Mode or flag | Behavior |
| --- | --- |
| No mode, or `-y YEAR` | Standalone story. `-o` names a file. |
| `--all` | Account creation year through the current local calendar year, even before December. |
| `--from YEAR --to YEAR` | Both ends required and inclusive. Equal years work. Dates before signup, reversed ranges and future years are rejected. |
| `--update` | Default for both online archive modes. Fetch missing years, the current year and years last captured while still in progress. |
| `--refresh` | Refetch the requested range. Mutually exclusive with `--update`. |
| `--index-only` | Read existing compatible yearly summaries and rebuild the index and relative navigation offline. No token needed. Cannot be combined with dates, `--all`, `--update` or `--refresh`. |
| `-o`, `--output` | Archive directory (default `./github`). Use a separate directory per account and authorization context. |
| `-u`, `--user` | Target login. Optional offline check against the saved account. |
| `--show-private` | Explicitly include private names and message-derived statistics. Must also be supplied for offline rebuilds of such archives. |
| `--no-open` | Suppress browser opening. Interactive runs open only the final file. |
| `--config`, `--stylesheet` | Optional index customization for any archive mode. |

Choose one mode. A range limits **fetching**. All compatible reports in the
directory remain in the index. To publish only a subset, start in an empty
directory. The generator preserves unrelated files and refuses collisions with
existing non-archive index pages.

```text
github/
  index.html
  2026/index.html
  2025/index.html
  ...
```

Open `index.html` directly or serve the entire tree at any URL prefix.
All internal links name relative HTML files. The index, calendars, report
links and basic annual summaries work without JavaScript. Slides, PNG export,
chart controls, sorting and table switching use inline JavaScript. Grid and
sort preferences are saved locally when browser storage is available.
Use **Theme** to switch between Editorial (the original serif headings),
Terminal (monospace and blue accents) Journal (warm paper and serif
numerals) and Raw (a compact four-column table). **Mode** independently selects System, Light or Dark. Both
settings persist locally for the archive. Annual stories keep their green
presentation. Set defaults in the TOML file for new visitors and browsers
without JavaScript.

```toml
[theme]
style = "editorial" # editorial, terminal or journal, raw
mode = "system"     # system, light or dark
```

### Plain HTML and JSON

Pick **Raw** in the Theme menu for a compact sortable table. For a plain
HTML index without any CSS or JavaScript, pass `--raw` to an archive command.
The yearly links still open the full stories. This replaces the index, so
use a separate output directory to keep both versions. Omit `--raw` on the
next offline rebuild to restore the styled index. Raw HTML ignores theme
settings and cannot be combined with `--stylesheet` or `--json`.

```bash
github-yearly-summary --all --raw -o ./plain
github-yearly-summary --index-only --raw -o ./plain
github-yearly-summary --index-only -o ./github --json > archive.json
github-yearly-summary --from 2023 --to 2025 --json > recent.json
github-yearly-summary -y 2025 --json > year.json
```

`--json` writes statistics to stdout without opening a browser or writing HTML.
Diagnostics go to stderr. A standalone export is one annual summary. An archive
export includes a schema version, login, join date, visibility flags and a
`years` array in ascending order. An explicit range limits the JSON results.
Archive `-o` selects the directory to read for reuse. Standalone JSON rejects
`-o`. Use shell redirection for the JSON file. The same privacy rules apply
to every export, including `--show-private`. JSON excludes credential
fingerprints and raw API responses. Omit `--config` and `--stylesheet`.

### Customize the index

```bash
github-yearly-summary --index-only -o ./github --config examples/archive.toml
github-yearly-summary --all -o ./github --stylesheet ./personal.css
```

See [archive.toml](examples/archive.toml) and [personal.css](examples/personal.css).
Use `archive.title`, `archive.description`, `default_view` (`grid`, `table`) and
`default_sort` (`newest`, `oldest`, `commits`, `days`). Saved browser choices
override view and sort defaults. Navigation accepts HTTP(S) or paths starting
with `/`, `./` or `../`. The TOML stylesheet path is relative to the config.
`--stylesheet` overrides it with a path relative to your shell. Supply the
options again on each rebuild. Use trusted, self-contained CSS without
`@import`, `url()` or `<`. Styles are inlined after the built-in rules.
Override variables such as `--background`, `--surface`, `--text`, `--accent`,
`--border`, `--radius` and `--content-width`. Annual stories keep their own theme.

### Publish a copy

- **Personal site** — generate into a dedicated static directory, for example
  `github-yearly-summary --all --update -o ./static/github --no-open`.
  Ensure the site builder copies that directory verbatim. If your site already
  builds a GitHub page, preview in a separate directory first and resolve the
  route collision before switching. Avoid HTML minification that changes the
  embedded summary or archive markers.
- **GitHub Pages** — generate into `./docs/github` in a Pages repository
  serving `docs/`, or copy the tree into a Pages build artifact. Review the
  files before publishing. Project subpaths need no URL changes.
- **Ordinary web server** — copy the whole reviewed tree under the document
  root, retaining year directories. A static server with directory indexes
  suffices. No credentials or generation tools belong on the server.

### Snapshots, privacy and limits

Each annual HTML file embeds a versioned JSON summary with dates, daily
counts, ranked lists and scope metadata. No raw API payloads or tokens are
saved. A one-way SHA-256 fingerprint binds reuse to the target, viewer,
credential and reported scopes. Use a new output directory after rotating
tokens, changing scopes or toggling private details. Store private builds
outside the public tree. An old standalone story has no archive metadata.
For damaged or incompatible summaries, move affected directories aside and
rerun `--update`. Keep backups outside the published tree.

**A snapshot can still name a repository that has since become private.**
Changes to access can occur without a token change. Refresh affected years
before publishing, inspect all files and remove stale copies from your host.
Public-only labels follow the existing token scope check. For a public site,
use a credential limited to public data. Redaction still retains aggregate
counts, dates, hours and primary language information.

The initial run can be expensive. Account and scope checks are shared, and
stars, forks and releases are paged once across requested uncached years.
Commit history still needs per-repository pagination. On a limit or access
error, check permissions, wait for the limit to reset and rerun with
`--update`. Completed stories survive interruption. Writes are atomic per
file, so run one generator at a time. An interrupted refresh may need another
`--refresh` for remaining historical years. Rebuild offline to link completed
reports after a failure.

The overview counts available reports. Commits come from repository commit
contributions. Repos are distinct GitHub repository IDs with commits **within
a year**. No lifetime repo total is inferred. Active days have at least one
calendar contribution, including non-commit work. Streaks cross December 31
when the next date is present. Missing dates break a streak. Calendar colors
use fixed daily bins (0, 1–2, 3–7, 8–19, 20+). Outlines mark future dates
and dotted outlines mark unavailable dates. Stories use their original
within-year quartiles. The optional logarithmic chart uses log(1 + count)
with untransformed labels. Language shares use all recorded commits as the
denominator. Other includes remaining and unclassified commits. Percentages
are rounded individually.

Historical counts reflect what GitHub exposes at fetch time, including
current repository languages and surviving public history. The API caps
repository breakdowns at 100 per query. Commits are queried monthly and
detected truncation stops archive generation. Annual issue, review and PR
breakdowns can miss repositories beyond that cap. Quiet years describe
visible GitHub contributions only.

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

- Contributions and streaks are GitHub's own counts.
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
make archive-test
make archive-demo     # nine synthetic scenarios under target/archive-demo/
make archive-preview  # Python 3, http://127.0.0.1:8000/synthetic/
```

`make install-hooks` runs `make lint` (fmt, clippy, tests) before each commit.

## License

MIT
