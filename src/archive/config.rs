use super::*;
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Config {
    pub archive: Header,
    pub theme: Theme,
    pub navigation: Vec<Link>,
    #[serde(skip)]
    pub css: String,
    #[serde(skip)]
    pub raw: bool,
}
#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Header {
    pub title: String,
    pub description: String,
    pub default_view: String,
    pub default_sort: String,
}
impl Default for Header {
    fn default() -> Self {
        Self {
            title: "My Years on GitHub".into(),
            description: String::new(),
            default_view: "grid".into(),
            default_sort: "newest".into(),
        }
    }
}
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Theme {
    pub stylesheet: Option<PathBuf>,
    pub style: Style,
    pub mode: Mode,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Style {
    #[default]
    Editorial,
    Terminal,
    Journal,
    Raw,
}
impl Style {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Editorial => "editorial",
            Self::Terminal => "terminal",
            Self::Journal => "journal",
            Self::Raw => "raw",
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Mode {
    #[default]
    System,
    Light,
    Dark,
}
impl Mode {
    pub fn name(&self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Link {
    pub label: String,
    pub url: String,
}

impl Config {
    pub fn load(args: &Args) -> Result<Self> {
        let mut config: Self = if let Some(file) = &args.config {
            basic_toml::from_str(&fs::read_to_string(file).context("reading archive config")?)?
        } else {
            Self::default()
        };
        ensure!(
            matches!(config.archive.default_view.as_str(), "grid" | "table"),
            "default_view must be grid or table"
        );
        ensure!(
            matches!(
                config.archive.default_sort.as_str(),
                "newest" | "oldest" | "commits" | "days"
            ),
            "invalid default_sort"
        );
        for link in &config.navigation {
            let url = &link.url;
            ensure!(
                !url.contains(['\\', '\n', '\r', '\t'])
                    && (url.starts_with("https://")
                        || url.starts_with("http://")
                        || (url.starts_with('/') && !url.starts_with("//"))
                        || url.starts_with("./")
                        || url.starts_with("../")),
                "use http(s), /, ./ or ../ navigation links"
            );
        }
        if args.raw {
            config.raw = true;
            return Ok(config);
        }
        let file = args.stylesheet.clone().or_else(|| {
            config
                .theme
                .stylesheet
                .as_ref()
                .map(|s| args.config.as_ref().unwrap().parent().unwrap().join(s))
        });
        if let Some(file) = file {
            config.css =
                fs::read_to_string(&file).with_context(|| format!("reading {}", file.display()))?;
            let css = config.css.to_lowercase();
            ensure!(
                !css.contains('<') && !css.contains("@import") && !css.contains("url("),
                "use self-contained CSS without <, @import or url()"
            );
        }
        Ok(config)
    }
}
