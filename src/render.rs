use anyhow::Result;

use crate::stats::Summary;

pub const TEMPLATE: &str = include_str!("template.html");

pub fn html(summary: &Summary) -> Result<String> {
    // `<` only occurs inside JSON strings, so escaping it keeps `</script>` inert.
    let data = serde_json::to_string(summary)?.replace('<', "\\u003c");
    Ok(TEMPLATE.replace("__DATA__", &data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::{summarize, tests::activity};

    #[test]
    fn data_cannot_close_the_script_tag() {
        let mut a = activity();
        a.repos[0].name = "</script><script>alert(1)".into();
        let today = "2026-12-31".parse().unwrap();
        let page = html(&summarize(&a, 2026, today)).unwrap();
        assert!(!page.contains("__DATA__"));
        assert_eq!(
            page.matches("</script>").count(),
            TEMPLATE.matches("</script>").count()
        );
    }
}
