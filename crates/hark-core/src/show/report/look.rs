//! What a project's own reports look like: its name, its logo, and its colours. None of it is about the plan, so it's
//! for the page and not in the JSON.

use std::path::{Component, Path};

use serde::Serialize;
use thiserror::Error;

use crate::{
    config::{Config, Setting, is_hex},
    format::yaml::{Map, Value},
    plan::Plan,
    storage::files::FileError,
};

/// The most that a logo may be, as it's in every page that's written.
const LOGO_BYTES: usize = 1024 * 1024;
/// What text has to have against what's behind it to be read with ease, by WCAG 2.2, 1.4.3.
const LEAST_CONTRAST: f64 = 4.5;

/// What's used where a project has nothing of its own: hark's amber on charcoal, darkened to be read on white.
const LIGHT: Palette<&str> = Palette {
    text: "#1f1f1e",
    quiet: "#61605c",
    lines: "#dcdbd7",
    background: "#ffffff",
    panel: "#f5f4f1",
    accent: "#a65a00",
    late: "#ad0f3b",
    good: "#22691f",
};
const DARK: Palette<&str> = Palette {
    text: "#e6e6e6",
    quiet: "#a3a19c",
    lines: "#383735",
    background: "#141414",
    panel: "#1f1f1e",
    accent: "#f9b45b",
    late: "#ff8096",
    good: "#7ecb5f",
};

/// A colour for each thing on the page that has one.
#[derive(Debug, Clone, Serialize)]
pub struct Palette<T> {
    pub text: T,
    /// For what's said in passing.
    pub quiet: T,
    pub lines: T,
    pub background: T,
    /// Behind what the page begins with.
    pub panel: T,
    /// For links, and how much is done.
    pub accent: T,
    pub late: T,
    pub good: T,
}

/// What there is to colour, as the settings name it.
pub(crate) const PARTS: [&str; 8] = [
    "text",
    "quiet",
    "lines",
    "background",
    "panel",
    "accent",
    "late",
    "good",
];

impl Palette<&str> {
    fn with(&self, own: Option<&Map>) -> Palette<String> {
        let one = |name: &str, usual: &str| {
            let own = own.and_then(|m| m.get(name)).filter(|v| is_hex(v));
            own.and_then(Value::as_str).unwrap_or(usual).to_owned()
        };
        Palette {
            text: one("text", self.text),
            quiet: one("quiet", self.quiet),
            lines: one("lines", self.lines),
            background: one("background", self.background),
            panel: one("panel", self.panel),
            accent: one("accent", self.accent),
            late: one("late", self.late),
            good: one("good", self.good),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Scheme {
    pub light: Palette<String>,
    pub dark: Palette<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Look {
    /// The logo, whole, as a page may load nothing from elsewhere.
    pub logo: Option<String>,
    pub colors: Scheme,
}

#[derive(Debug, Error)]
pub enum LogoError {
    #[error("report.logo: there's no .plan/{0}")]
    Missing(String),
    #[error("report.logo: .plan/{0} is over a megabyte, and it would be in every page")]
    TooBig(String),
    #[error("report.logo: {0}")]
    File(#[from] FileError),
}

impl Look {
    pub fn of(plan: &Plan) -> Result<Look, LogoError> {
        Ok(Look {
            logo: plan
                .config
                .text(Setting::ReportLogo)
                .map(|place| logo(plan, place))
                .transpose()?,
            colors: Scheme::of(&plan.config),
        })
    }
}

impl Scheme {
    pub fn of(config: &Config) -> Scheme {
        let own = config.value(Setting::ReportColors).as_map();
        let of = |theme: &str| own.and_then(|m| m.get(theme)).and_then(Value::as_map);
        Scheme {
            light: LIGHT.with(of("light")),
            dark: DARK.with(of("dark")),
        }
    }

    /// What's hard to read in these, one line for each.
    pub fn hard_to_read(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (theme, of) in [("light", &self.light), ("dark", &self.dark)] {
            let texts = [
                ("text", &of.text),
                ("quiet", &of.quiet),
                ("late", &of.late),
                ("good", &of.good),
                ("accent", &of.accent),
            ];
            for (behind, back) in [("background", &of.background), ("panel", &of.panel)] {
                for (name, colour) in texts {
                    let on_it = behind == "background" || matches!(name, "text" | "late");
                    let has = contrast(colour, back);
                    if on_it && has < LEAST_CONTRAST {
                        // Down, so that 4.46 isn't said to be 4.5 and too little.
                        let has = (has * 10.0).floor() / 10.0;
                        out.push(format!(
                            "report.colors: {theme}.{name} ({colour}) is hard to read on the {theme}.{behind} ({back}): a contrast of {has}, where text needs {LEAST_CONTRAST}"
                        ));
                    }
                }
            }
        }
        out
    }
}

/// How far apart two colours are, from 1 to 21, by WCAG 2.2.
fn contrast(a: &str, b: &str) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn luminance(colour: &str) -> f64 {
    let digits: Vec<u32> = colour.chars().filter_map(|c| c.to_digit(16)).collect();
    // `#abc` is `#aabbcc`.
    let parts: Vec<u32> = match digits.as_slice() {
        short @ [_, _, _] => short.iter().map(|d| d * 17).collect(),
        long => long
            .chunks(2)
            .map(|pair| pair.iter().fold(0, |n, d| n * 16 + d))
            .collect(),
    };
    let light = parts.into_iter().map(|part| {
        let part = f64::from(part) / 255.0;
        if part <= 0.04045 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    });
    light
        .zip([0.2126, 0.7152, 0.0722])
        .map(|(part, weight)| part * weight)
        .sum()
}

/// What kind of picture a file is, by its ending.
fn kind_of(place: &str) -> Option<&'static str> {
    let ending = Path::new(place).extension()?.to_str()?.to_lowercase();
    match ending.as_str() {
        "svg" => Some("image/svg+xml"),
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        _ => None,
    }
}

/// Whether a logo can be there: inside the plan, and a picture that a page can show.
pub(crate) fn is_logo(place: &str) -> bool {
    let mut parts = Path::new(place).components();
    !place.contains('\\') && parts.all(|p| matches!(p, Component::Normal(_))) && kind_of(place).is_some()
}

fn logo(plan: &Plan, place: &str) -> Result<String, LogoError> {
    let data = plan.storage.read_own(place)?;
    let data = data.ok_or_else(|| LogoError::Missing(place.to_owned()))?;
    if data.len() > LOGO_BYTES {
        return Err(LogoError::TooBig(place.to_owned()));
    }
    let kind = kind_of(place).unwrap_or("image/png");
    Ok(format!("data:{kind};base64,{}", base64(&data)))
}

fn base64(data: &[u8]) -> String {
    let letter = |n: u32| {
        let letters = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let at = usize::try_from(n & 63).unwrap_or_default();
        letters.get(at).copied().map_or('=', char::from)
    };
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for three in data.chunks(3) {
        let bits = (0..3).fold(0, |bits, at| {
            bits << 8 | u32::from(three.get(at).copied().unwrap_or_default())
        });
        for (at, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            out.push(if at <= three.len() { letter(bits >> shift) } else { '=' });
        }
    }
    out
}

/// What to call the project: as its settings have it, or by the name of its repository.
pub(super) fn project(plan: &Plan) -> String {
    if let Some(title) = plan.config.text(Setting::ReportTitle) {
        return title.to_owned();
    }
    let remote = plan.history.setting("remote.origin.url");
    let remote = remote.as_deref().and_then(|url| {
        let url = url.trim_end_matches('/');
        let name = url.rsplit(['/', ':', '\\']).next()?;
        Some(name.strip_suffix(".git").unwrap_or(name).to_owned())
    });
    let directory = || {
        let here = plan.storage.directory()?.canonicalize().ok()?;
        Some(here.parent()?.file_name()?.to_str()?.to_owned())
    };
    let name = remote.filter(|n| !n.is_empty()).or_else(directory);
    let name = name.map(|n| as_title(&n)).filter(|n| !n.is_empty());
    name.unwrap_or_else(|| "The plan".to_owned())
}

/// `radio-app` as `Radio App`. Capitals that are there are kept.
fn as_title(name: &str) -> String {
    let words = name
        .split(|c: char| c.is_whitespace() || "-_.".contains(c))
        .filter(|w| !w.is_empty());
    let words = words.map(|word| {
        if word.chars().any(char::is_uppercase) {
            return word.to_owned(); // iOS, say
        }
        let mut letters = word.chars();
        let first = letters.next().into_iter().flat_map(char::to_uppercase);
        first.chain(letters).collect::<String>()
    });
    crate::text::join(words, " ")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_is_called_as_a_title_is() {
        assert_eq!(as_title("radio-app"), "Radio App");
        assert_eq!(as_title("my_iOS.client"), "My iOS Client");
        assert_eq!(as_title("hark"), "Hark");
        assert_eq!(as_title("--"), "");
    }

    #[test]
    fn what_hark_has_is_easy_to_read() {
        let usual = Scheme {
            light: LIGHT.with(None),
            dark: DARK.with(None),
        };
        assert_eq!(usual.hard_to_read(), Vec::<String>::new());
        assert!((contrast("#000", "#ffffff") - 21.0).abs() < 0.001);
        let mut pale = usual;
        pale.light.late = "#ff9999".to_owned();
        let said = pale.hard_to_read();
        assert_eq!(said.len(), 2);
        assert!(
            said.first()
                .unwrap()
                .contains("light.late (#ff9999) is hard to read on the light.background")
        );
    }

    #[test]
    fn a_picture_is_written_as_text() {
        for (data, said) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(data.as_bytes()), said);
        }
        assert_eq!(base64(&[0xff, 0xfe, 0xfb]), "//77");
    }

    #[test]
    fn a_logo_is_a_picture_in_the_plan() {
        assert!(is_logo("logo.svg") && is_logo("images/Logo.PNG"));
        for other in [
            "../logo.svg",
            "/etc/logo.png",
            "logo.gif",
            "logo",
            "a\\..\\logo.png",
            "",
        ] {
            assert!(!is_logo(other), "{other}");
        }
    }
}
