//! How the link of an upload is written for the place it is pasted into.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkFormat {
    #[default]
    Plain,
    Markdown,
    Html,
    Forum,
    Own,
}

impl LinkFormat {
    pub const ALL: [Self; 5] = [Self::Plain, Self::Markdown, Self::Html, Self::Forum, Self::Own];
    pub const MAX_OWN: usize = 512;

    pub fn label(self) -> &'static str {
        match self {
            Self::Plain => "Only the link",
            Self::Markdown => "Markdown",
            Self::Html => "HTML",
            Self::Forum => "Forum (BBCode)",
            Self::Own => "Own format",
        }
    }

    /// A picture is shown in place; every other file becomes a link with its name.
    pub fn text(self, own: &str, url: &str, name: &str) -> String {
        let name = name.replace(char::is_control, " ");
        let picture = name.rsplit_once('.').is_some_and(|(_, extension)| {
            ["png", "jpg", "jpeg", "gif", "webp", "avif", "bmp", "heic"]
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        });
        match self {
            Self::Plain => url.to_owned(),
            Self::Markdown => {
                let mut label = String::with_capacity(name.len());
                for ch in name.chars() {
                    if matches!(ch, '\\' | '[' | ']' | '*' | '_' | '`' | '<') {
                        label.push('\\');
                    }
                    label.push(ch);
                }
                // A bracket in the link would end it early.
                let url = url.replace('(', "%28").replace(')', "%29");
                format!("{}[{label}]({url})", if picture { "!" } else { "" })
            }
            Self::Html => {
                let (url, name) = (html(url), html(&name));
                if picture {
                    format!("<img src=\"{url}\" alt=\"{name}\">")
                } else {
                    format!("<a href=\"{url}\">{name}</a>")
                }
            }
            Self::Forum if picture => format!("[img]{url}[/img]"),
            Self::Forum => format!("[url={url}]{}[/url]", name.replace(['[', ']'], "")),
            // The name comes last, so that a name cannot bring in another placeholder.
            Self::Own => own.replace("{url}", url).replace("{name}", &name),
        }
    }

    pub fn own_is_valid(own: &str) -> bool {
        own.len() <= Self::MAX_OWN && own.contains("{url}") && !own.chars().any(char::is_control)
    }
}

fn html(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_break_out_of_any_format() {
        let url = "https://a.example/i?a=1&b=(2)";
        let text = |format: LinkFormat, name| format.text("{name}: {url}", url, name);
        assert_eq!(text(LinkFormat::Plain, "a.png"), url);
        assert_eq!(
            text(LinkFormat::Markdown, "a]b.PNG"),
            r"![a\]b.PNG](https://a.example/i?a=1&b=%282%29)"
        );
        assert!(text(LinkFormat::Markdown, "a.mp4").starts_with("[a.mp4]("));
        assert_eq!(
            text(LinkFormat::Html, "\"><b>.png"),
            "<img src=\"https://a.example/i?a=1&amp;b=(2)\" alt=\"&quot;&gt;&lt;b&gt;.png\">"
        );
        assert_eq!(text(LinkFormat::Forum, "a.png"), format!("[img]{url}[/img]"));
        assert_eq!(text(LinkFormat::Forum, "[a].zip"), format!("[url={url}]a.zip[/url]"));
        assert_eq!(text(LinkFormat::Own, "{url}.zip"), format!("{{url}}.zip: {url}"));
        assert!(LinkFormat::own_is_valid("see {url}") && !LinkFormat::own_is_valid("see {name}"));
    }
}
