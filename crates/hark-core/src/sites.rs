//! Where links go: the sites that a plan's settings name, and those that are always there. A site turns what's typed,
//! like `github:acme/parser#1234`, into an address, and an address into what would be typed for it.
//!
//! The plan's files hold only whole addresses, so nothing here changes what a file means.

use std::{borrow::Cow, collections::BTreeMap, fmt};

use strum::{EnumString, IntoStaticStr, VariantArray, VariantNames};

use crate::{
    format::characters::{line_problem, one_run},
    format::yaml::{Map, Value},
    text,
};

const SCHEME: &str = "https://";
/// Longer than any that a browser is sure to take.
const LONGEST: usize = 2000;
/// What may be between two values as they're typed. Not `?`: a shell takes it for a pattern.
const SEPARATORS: [char; 3] = ['/', '#', ':'];
/// Between two values, when a site doesn't say.
const USUAL: char = '#';

/// What a site runs, which says what its addresses are like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoStaticStr, EnumString, VariantArray, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum Service {
    Github,
    Gitlab,
    Forgejo,
    Jira,
}
words!(Service);

/// A service's kinds of address: each its word and what follows the address of the site itself.
type Kinds = &'static [(Option<&'static str>, &'static str)];

impl Service {
    fn kinds(self) -> Kinds {
        match self {
            Service::Github => &[
                (Some("issue"), "/{repo}/issues/{number}"),
                (Some("pr"), "/{repo}/pull/{number}"),
            ],
            Service::Gitlab => &[
                (Some("issue"), "/{repo}/-/issues/{number}"),
                (Some("mr"), "/{repo}/-/merge_requests/{number}"),
            ],
            Service::Forgejo => &[
                (Some("issue"), "/{repo}/issues/{number}"),
                (Some("pr"), "/{repo}/pulls/{number}"),
            ],
            Service::Jira => &[(None, "/browse/{key}")],
        }
    }

    /// Whether what's of one kind never has the number of another, so that each kind's address leads to it.
    fn numbers_together(self) -> bool {
        matches!(self, Service::Github | Service::Forgejo)
    }

    /// Where it is, if there's one that everybody means.
    fn usual_place(self) -> Option<&'static str> {
        match self {
            Service::Github => Some("https://github.com"),
            Service::Gitlab => Some("https://gitlab.com"),
            Service::Forgejo | Service::Jira => None,
        }
    }

    /// Whether this can be the value of that name.
    fn takes(self, name: &str, value: &str) -> bool {
        let digits = |v: &str| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit());
        match name {
            "number" => digits(value),
            "key" => value
                .rsplit_once('-')
                .is_some_and(|(project, n)| !project.is_empty() && digits(n)),
            _ => {
                let parts: Vec<&str> = value.split('/').collect();
                let named = parts.iter().all(|p| !p.is_empty());
                named && (parts.len() == 2 || self == Service::Gitlab && parts.len() > 2)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    Text(String),
    Value(String),
}

/// An address with the names of values in it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Address(Vec<Piece>);

impl Address {
    fn read(written: &str) -> Result<Address, String> {
        let mut out = Vec::new();
        let mut left = written;
        while !left.is_empty() {
            let (before, rest) = left.split_once('{').unwrap_or((left, ""));
            if before.contains('}') {
                return Err("has a } with no { before it".to_owned());
            }
            if !before.is_empty() {
                out.push(Piece::Text(before.to_owned()));
            }
            if before.len() == left.len() {
                break;
            }
            let Some((name, after)) = rest.split_once('}') else {
                return Err("has a { with no } after it".to_owned());
            };
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return Err(format!(
                    "'{{{name}}}' isn't a name: use letters and digits, like {{number}}"
                ));
            }
            if matches!(out.last(), Some(Piece::Value(_))) {
                return Err(format!("needs something before {{{name}}}, to tell where it starts"));
            }
            out.push(Piece::Value(name.to_owned()));
            left = after;
        }
        let read = Address(out);
        let tried = read.with(&read.names().into_iter().map(|n| (n, "x")).collect());
        address_problem(&tried).map_or(Ok(read), Err)
    }

    /// Each name once, in the order they first come.
    fn names(&self) -> Vec<&str> {
        let mut out = Vec::new();
        for piece in &self.0 {
            if let Piece::Value(name) = piece
                && !out.contains(&name.as_str())
            {
                out.push(name.as_str());
            }
        }
        out
    }

    fn with(&self, values: &BTreeMap<&str, &str>) -> String {
        let said = |piece: &Piece| match piece {
            Piece::Text(text) => text.clone(),
            Piece::Value(name) => values.get(name.as_str()).copied().unwrap_or_default().to_owned(),
        };
        self.0.iter().map(said).collect()
    }

    /// The values that give this address, if any do. Each is as short as it can be, which may be too short for what's
    /// after it: then none are found.
    fn values<'u>(&self, url: &'u str) -> Option<BTreeMap<&str, &'u str>> {
        let mut out: BTreeMap<&str, &str> = BTreeMap::new();
        let mut left = url;
        for (n, piece) in self.0.iter().enumerate() {
            let name = match piece {
                Piece::Text(text) => {
                    left = left.strip_prefix(text.as_str())?;
                    continue;
                }
                Piece::Value(name) => name.as_str(),
            };
            if let Some(known) = out.get(name) {
                left = left.strip_prefix(known)?;
                continue;
            }
            let ends = match self.0.get(n + 1) {
                Some(Piece::Text(next)) if n + 2 == self.0.len() => {
                    left.len() - left.strip_suffix(next.as_str())?.len()
                }
                Some(Piece::Text(next)) => left.len() - left.find(next.as_str())?,
                _ => 0,
            };
            let (value, rest) = left.split_at_checked(left.len() - ends)?;
            out.insert(name, value);
            left = rest;
        }
        left.is_empty().then_some(out)
    }
}

/// What's wrong with an address that something could be waited for at, if anything is.
pub(crate) fn address_problem(url: &str) -> Option<String> {
    let Some(rest) = url.strip_prefix(SCHEME) else {
        return Some(format!("has to start with {SCHEME}"));
    };
    if let Some(why) = line_problem(url) {
        return Some(why);
    }
    if url.contains(char::is_whitespace) {
        return Some("can't have a space in it".to_owned());
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if host.contains('@') {
        return Some("can't have a name or a password in it: everyone who has the plan would see them".to_owned());
    }
    if host.is_empty() || host.starts_with(':') {
        return Some(format!("needs a place after {SCHEME}"));
    }
    (url.len() > LONGEST).then(|| format!("is longer than {LONGEST} characters"))
}

/// One place that things are waited for at.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Site {
    name: String,
    service: Option<Service>,
    /// Each kind of address, and its word where there are several.
    kinds: Vec<(Option<String>, Address)>,
    /// The names of what's typed, in order, with what comes after each: nothing, after the last.
    typed: Vec<(String, Option<char>)>,
}

/// Why something typed isn't a link.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotALink {
    #[error("'{typed}' {why}")]
    Address { typed: String, why: String },
    #[error("there's no site named '{name}'{}; there's {}, and a whole address like https://… always works",
        .meant.as_ref().map(|m| format!("; did you mean {m}?")).unwrap_or_default(), .known.join(", "))]
    NoSite {
        name: String,
        meant: Option<String>,
        known: Vec<String>,
    },
    #[error(
        "'{typed}' doesn't say which site: give one, like {like}, or a whole address, or have the plan's settings \
             name a default_site"
    )]
    WhichSite { typed: String, like: String },
    #[error("'{typed}' isn't like {like}")]
    Unlike { typed: String, like: String },
    #[error("'{typed}' doesn't say which it is: {}", text::join(.those, " or "))]
    WhichKind { typed: String, those: Vec<String> },
}

impl Site {
    /// Whether a kind's word may be left out: it's the only one, or the first will lead to the others.
    fn may_leave_out(&self, kind: usize) -> bool {
        kind == 0 && (self.kinds.len() == 1 || self.service.is_some_and(Service::numbers_together))
    }

    /// Values as they're typed, after the site's name.
    fn say(&self, kind: usize, value: impl Fn(&str) -> String) -> String {
        let mut out = format!("{}:", self.name);
        for (name, after) in &self.typed {
            if after.is_none()
                && !self.may_leave_out(kind)
                && let Some((Some(word), _)) = self.kinds.get(kind)
            {
                out += &format!("{word}/");
            }
            out += &value(name);
            out.extend(after);
        }
        out
    }

    /// What one looks like, for a message: `permits:city#permit`.
    fn like(&self) -> String {
        let each = (0..self.kinds.len()).map(|k| self.say(k, str::to_owned));
        text::join(each, " or ")
    }

    /// The address that this means, typed after the site's name.
    fn read(&self, said: &str) -> Result<String, NotALink> {
        let typed = || one_run(said).into_owned();
        let unlike = || NotALink::Unlike {
            typed: typed(),
            like: self.like(),
        };
        // `#1234`, where there's nothing for the # to be after.
        let mut left = match self.typed.as_slice() {
            [_] => said.strip_prefix(USUAL).unwrap_or(said),
            _ => said,
        };
        let mut values: BTreeMap<&str, &str> = BTreeMap::new();
        let mut before: Option<char> = None;
        let mut kind = None;
        for (name, after) in &self.typed {
            let value = match after {
                Some(after) => {
                    let (value, rest) = left.split_once(*after).ok_or_else(unlike)?;
                    left = rest;
                    value
                }
                None => {
                    if let Some((word, rest)) = left.split_once('/') {
                        kind = self.kinds.iter().position(|(w, _)| w.as_deref() == Some(word));
                        left = if kind.is_some() { rest } else { left };
                    }
                    left
                }
            };
            let fits = self.service.is_none_or(|s| s.takes(name, value));
            if value.is_empty() || before.is_some_and(|b| value.contains(b)) || !fits {
                return Err(unlike());
            }
            values.insert(name, value);
            before = *after;
        }
        let Some(kind) = kind.or_else(|| self.may_leave_out(0).then_some(0)) else {
            let value = |name: &str| values.get(name).copied().unwrap_or_default().to_owned();
            return Err(NotALink::WhichKind {
                typed: typed(),
                those: (0..self.kinds.len()).map(|k| self.say(k, value)).collect(),
            });
        };
        let (_, address) = self.kinds.get(kind).ok_or_else(unlike)?;
        whole(&address.with(&values))
    }

    /// What would be typed for this address, if it's one of this site's: read back, it's the same one.
    fn short(&self, url: &str) -> Option<String> {
        (0..self.kinds.len()).find_map(|kind| {
            let values = self.kinds.get(kind)?.1.values(url)?;
            let short = self.say(kind, |name| values.get(name).copied().unwrap_or_default().to_owned());
            let said = text::slice_from(&short, self.name.len() + 1);
            (self.read(said).as_deref() == Ok(url)).then_some(short)
        })
    }

    /// The address of the first kind that leads to the same thing, where another does.
    fn first_kind(&self, url: &str) -> Option<String> {
        self.service.filter(|s| s.numbers_together())?;
        let (_, first) = self.kinds.first()?;
        let values = self.kinds.iter().skip(1).find_map(|(_, a)| a.values(url))?;
        let fits = |(name, value): (&&str, &&str)| self.service.is_some_and(|s| s.takes(name, value));
        values.iter().all(fits).then(|| first.with(&values))
    }
}

fn whole(url: &str) -> Result<String, NotALink> {
    match address_problem(url) {
        Some(why) => Err(NotALink::Address {
            typed: one_run(url).into_owned(),
            why,
        }),
        None => Ok(url.to_owned()),
    }
}

/// Every site there is: the plan's own first, then those that are always there and that it hasn't named again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sites {
    all: Vec<Site>,
    usual: Option<String>,
}

impl Default for Sites {
    fn default() -> Self {
        Sites::new(&Value::Null, None)
    }
}

impl Sites {
    /// From the settings `sites` and `default_site`. What's wrong with either is told of by then, and passed over.
    pub(crate) fn new(sites: &Value, usual: Option<&str>) -> Sites {
        let mut all = read_all(sites).unwrap_or_default();
        for (name, service, place) in [
            ("github", Service::Github, None),
            ("gitlab", Service::Gitlab, None),
            ("codeberg", Service::Forgejo, Some("https://codeberg.org")),
        ] {
            if !all.iter().any(|s| s.name == name) {
                all.extend(of_service(name, service, place, None, None));
            }
        }
        Sites {
            all,
            usual: usual.map(str::to_owned),
        }
    }

    pub(crate) fn names(&self) -> Vec<&str> {
        self.all.iter().map(|s| s.name.as_str()).collect()
    }

    fn named(&self, name: &str) -> Option<&Site> {
        self.all.iter().find(|s| s.name == name)
    }

    /// The address that's meant: typed whole, or as a site has it, or as the default site does.
    pub fn read(&self, typed: &str) -> Result<String, NotALink> {
        let typed = typed.trim();
        if typed.contains("://") {
            return whole(typed);
        }
        if let Some((name, rest)) = typed.split_once(':') {
            return match self.named(name) {
                Some(site) => site.read(rest),
                None => Err(NotALink::NoSite {
                    name: one_run(name).into_owned(),
                    meant: text::closest(name, &self.names()).map(str::to_owned),
                    known: self.names().into_iter().map(str::to_owned).collect(),
                }),
            };
        }
        let usual = self.usual.as_deref().and_then(|name| self.named(name));
        match (usual, self.named(typed)) {
            (_, Some(site)) => Err(NotALink::Unlike {
                typed: typed.to_owned(),
                like: site.like(),
            }),
            (Some(site), _) => site.read(typed),
            (None, _) => Err(NotALink::WhichSite {
                typed: one_run(typed).into_owned(),
                like: self.all.first().map(Site::like).unwrap_or_default(),
            }),
        }
    }

    /// What would be typed for an address, if a site has it.
    pub fn short(&self, url: &str) -> Option<String> {
        self.all.iter().find_map(|s| s.short(url))
    }

    /// An address as it's shown: short, if it can be.
    pub fn shown<'u>(&self, url: &'u str) -> Cow<'u, str> {
        self.short(url).map_or(Cow::Borrowed(url), Cow::Owned)
    }

    /// Whether two addresses lead to the same thing.
    pub fn same(&self, one: &str, other: &str) -> bool {
        let to = |url: &str| {
            self.all
                .iter()
                .find_map(|s| s.first_kind(url))
                .unwrap_or(url.to_owned())
        };
        one == other || to(one) == to(other)
    }
}

// -- the setting -----------------------------------------------------------------------------------

/// What's wrong with the setting `sites`, if anything is.
pub(crate) fn sites_problem(value: &Value) -> Option<String> {
    read_all(value).err()
}

fn is_word(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_lowercase())
        && word
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

const WORD: &str = "lower-case letters, digits, and hyphens, starting with a letter";

fn read_all(value: &Value) -> Result<Vec<Site>, String> {
    if *value == Value::Null {
        return Ok(Vec::new());
    }
    let Some(map) = value.as_map() else {
        return Err(
            "must map each site's name to where it is, like {bugs: {url: 'https://bugs.example.com/{number}'}}"
                .to_owned(),
        );
    };
    let read = |(name, site): (&Value, &Value)| {
        let name = name.to_string();
        if !is_word(&name) {
            return Err(format!("'{name}': a site's name is {WORD}"));
        }
        if matches!(name.as_str(), "http" | "https") {
            return Err(format!("'{name}' can't name a site: it's how an address starts"));
        }
        let site = site
            .as_map()
            .ok_or("must say where it is, with 'url' or 'service'".to_owned());
        site.and_then(|map| read_one(&name, map))
            .map_err(|why| format!("{name}: {why}"))
    };
    map.iter().map(read).collect()
}

fn read_one(name: &str, map: &Map) -> Result<Site, String> {
    const KEYS: [&str; 4] = ["url", "service", "repo", "shorthand"];
    if let Some(key) = map.unknown_keys(&KEYS).first() {
        return Err(format!("'{key}' isn't part of a site: it has {}", KEYS.join(", ")));
    }
    let given = |key: &str| map.get(key).filter(|v| **v != Value::Null);
    let said = |key: &str, like: &str| match given(key) {
        None => Ok(None),
        Some(value) => value
            .as_str()
            .map(Some)
            .ok_or(format!("{key}: must be text, like {like}")),
    };
    // Unquoted, it's a mapping: `{number}`.
    let shorthand = said("shorthand", "\"{repo}#{number}\", in quotes")?;
    let repo = said("repo", "acme/parser")?;
    if let Some(service) = said("service", "github")? {
        let known = || format!("service: must be one of {}", Service::WORDS.join(", "));
        let service = Service::parse(service).ok_or_else(known)?;
        let place = said("url", "https://github.example.com, since the service has the rest")?;
        return of_service(name, service, place, repo, shorthand);
    }
    if repo.is_some() {
        return Err("repo: is for a site with a service".to_owned());
    }
    let read = |url: &str| Address::read(url).map_err(|why| format!("url: {why}"));
    let kinds = match given("url") {
        None => return Err("needs a 'url', or a 'service'".to_owned()),
        Some(Value::Str(url)) => vec![(None, read(url)?)],
        Some(Value::Map(kinds)) if !kinds.is_empty() => {
            let one = |(word, url): (&Value, &Value)| {
                let word = word.to_string();
                if !is_word(&word) {
                    return Err(format!("url: '{word}': the word for a kind is {WORD}"));
                }
                let url = url.as_str().ok_or(format!("url: {word}: must be an address"))?;
                Ok((Some(word), read(url)?))
            };
            kinds.iter().map(one).collect::<Result<_, String>>()?
        }
        Some(_) => {
            return Err(
                "url: must be an address, or one for each kind, like {issue: 'https://…', pr: 'https://…'}".to_owned(),
            );
        }
    };
    made(name, None, kinds, shorthand)
}

fn of_service(
    name: &str,
    service: Service,
    place: Option<&str>,
    repo: Option<&str>,
    shorthand: Option<&str>,
) -> Result<Site, String> {
    let Some(place) = place.or(service.usual_place()) else {
        return Err(format!("needs a 'url': where your {service} is"));
    };
    if place.contains(['{', '}', '?', '#']) {
        return Err(format!(
            "url: with a service, it's only where that is, like https://{service}.example.com"
        ));
    }
    if let Some(why) = address_problem(place) {
        return Err(format!("url: {why}"));
    }
    if let Some(repo) = repo {
        if service == Service::Jira {
            return Err("repo: jira has none".to_owned());
        }
        let plain = !repo.contains(|c: char| c.is_whitespace() || "{}?#:".contains(c));
        if !plain || !service.takes("repo", repo) {
            return Err("repo: must be like acme/parser".to_owned());
        }
    }
    let place = place.trim_end_matches('/');
    let kind = |(word, path): &(Option<&str>, &str)| {
        let path = repo.map_or((*path).to_owned(), |r| path.replace("{repo}", r));
        Ok((word.map(str::to_owned), Address::read(&format!("{place}{path}"))?))
    };
    let kinds = service.kinds().iter().map(kind).collect::<Result<_, String>>()?;
    made(name, Some(service), kinds, shorthand)
}

fn made(
    name: &str,
    service: Option<Service>,
    kinds: Vec<(Option<String>, Address)>,
    shorthand: Option<&str>,
) -> Result<Site, String> {
    let names: Vec<&str> = kinds.first().map(|(_, a)| a.names()).unwrap_or_default();
    if names.is_empty() {
        return Err(format!(
            "url: needs a name in braces where what's typed goes, like https://bugs.example.com/{{number}}; or, if it's \
             one of these, a 'service': {}",
            Service::WORDS.join(", ")
        ));
    }
    let same = |a: &Address| {
        let theirs = a.names();
        theirs.len() == names.len() && theirs.iter().all(|n| names.contains(n))
    };
    if let Some((Some(word), _)) = kinds.iter().find(|(_, a)| !same(a)) {
        return Err(format!(
            "url: {word}: must have the names that the others have: {}",
            braced(&names)
        ));
    }
    let typed = match shorthand {
        Some(said) => read_shorthand(said, &names).map_err(|why| format!("shorthand: {why}"))?,
        None if names.len() > 2 => {
            return Err(format!(
                "has {} values, so it needs a 'shorthand' that says how they're typed, like \"{}\"",
                names.len(),
                names.iter().map(|n| format!("{{{n}}}")).collect::<Vec<_>>().join("/")
            ));
        }
        None => {
            let last = names.len() - 1;
            let each = names.iter().enumerate();
            each.map(|(n, name)| ((*name).to_owned(), (n < last).then_some(USUAL)))
                .collect()
        }
    };
    Ok(Site {
        name: name.to_owned(),
        service,
        kinds,
        typed,
    })
}

fn braced(names: &[&str]) -> String {
    text::join(names.iter().map(|n| format!("{{{n}}}")), ", ")
}

/// Every name once, with one separator between each two.
fn read_shorthand(said: &str, names: &[&str]) -> Result<Vec<(String, Option<char>)>, String> {
    let all = || format!("must have each of these once: {}", braced(names));
    let mut out: Vec<(String, Option<char>)> = Vec::new();
    let mut left = said;
    loop {
        let inside = left.strip_prefix('{').and_then(|rest| rest.split_once('}'));
        let Some((name, rest)) = inside else {
            return Err(format!(
                "must be names in braces with one of {} between them, like \"{{repo}}#{{number}}\"",
                Separators
            ));
        };
        if !names.contains(&name) || out.iter().any(|(n, _)| n == name) {
            return Err(all());
        }
        let after = rest.chars().next();
        if after.is_some_and(|c| !SEPARATORS.contains(&c)) {
            return Err(format!(
                "only {Separators} can be between two names, and one of them at a time"
            ));
        }
        out.push((name.to_owned(), after));
        let Some(after) = after else { break };
        left = text::slice_from(rest, after.len_utf8());
    }
    if out.len() == names.len() { Ok(out) } else { Err(all()) }
}

/// The separators, in words.
struct Separators;

impl fmt::Display for Separators {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [one, two, three] = SEPARATORS;
        write!(f, "{one} {two} {three}")
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::format::yaml;

    const SITES: &str = r##"
ups: {url: 'https://www.ups.com/track?tracknum={parcel}'}
permits:
  url: https://permits.example.gov/{state}/{city}/applications/{permit}
  shorthand: "{state}/{city}#{permit}"
tracker:
  url: https://tracker.example.com/issues/{number}/in/{project}?from={project}
  shorthand: "{project}:{number}"
forge:
  url:
    issue: https://forge.example.com/{repo}/issues/{number}
    pr: https://forge.example.com/{repo}/pulls/{number}
docs: {url: 'https://docs.example.com/{page}.html'}
work: {service: github, url: 'https://github.example.com/'}
parser: {service: github, repo: acme/parser}
lab: {service: gitlab, repo: acme/tools/parser}
jira: {service: jira, url: 'https://acme.example.net'}
"##;

    fn sites(usual: Option<&str>) -> Sites {
        let value = yaml::load(SITES).unwrap();
        assert_eq!(sites_problem(&value), None);
        Sites::new(&value, usual)
    }

    #[test]
    fn what_is_typed_and_its_address_give_each_other() {
        let sites = sites(None);
        for (typed, url) in [
            ("ups:1Z99", "https://www.ups.com/track?tracknum=1Z99"),
            (
                "permits:ca/oakland#B-2291",
                "https://permits.example.gov/ca/oakland/applications/B-2291",
            ),
            (
                "tracker:web:12",
                "https://tracker.example.com/issues/12/in/web?from=web",
            ),
            ("forge:a/b#issue/12", "https://forge.example.com/a/b/issues/12"),
            ("forge:a/b/c#pr/12", "https://forge.example.com/a/b/c/pulls/12"),
            (
                "docs:guide/start#set-up",
                "https://docs.example.com/guide/start#set-up.html",
            ),
            ("work:a/b#12", "https://github.example.com/a/b/issues/12"),
            ("parser:12", "https://github.com/acme/parser/issues/12"),
            ("parser:pr/12", "https://github.com/acme/parser/pull/12"),
            ("lab:mr/12", "https://gitlab.com/acme/tools/parser/-/merge_requests/12"),
            ("jira:ABC-12", "https://acme.example.net/browse/ABC-12"),
            ("github:a/b#12", "https://github.com/a/b/issues/12"),
            ("github:a/b#pr/12", "https://github.com/a/b/pull/12"),
            ("gitlab:a/b/c#issue/12", "https://gitlab.com/a/b/c/-/issues/12"),
            ("codeberg:a/b#pr/12", "https://codeberg.org/a/b/pulls/12"),
        ] {
            assert_eq!(sites.read(typed).as_deref(), Ok(url));
            assert_eq!(sites.short(url).as_deref(), Some(typed));
        }
        // More than one way to say it, and the shortest is shown.
        for (typed, short) in [
            ("parser:#12", "parser:12"),
            ("github:acme/parser#issue/12", "parser:12"),
        ] {
            assert_eq!(sites.short(&sites.read(typed).unwrap()).as_deref(), Some(short));
        }
    }

    #[test]
    fn an_address_is_shown_short_only_if_that_would_be_read_as_it() {
        let sites = sites(None);
        for url in [
            "https://github.com/a/b/pull/12/files",
            "https://github.com/a/b/issues/12#note",
            "https://github.com/a/b",
            "https://github.com/a/b/c/issues/12",
            "https://permits.example.gov/ca/oakland/west/applications/1",
            "https://tracker.example.com/issues/12/in/web?from=app",
            "https://forge.example.com//issues/12",
            "https://example.com",
        ] {
            assert_eq!(sites.shown(url), url);
        }
    }

    #[test]
    fn the_default_site_needs_no_name() {
        let with = sites(Some("parser"));
        let issue = "https://github.com/acme/parser/issues/12";
        assert_eq!(with.read("12").as_deref(), Ok(issue));
        assert_eq!(with.read(" #12 ").as_deref(), Ok(issue));
        assert_eq!(with.read(issue).as_deref(), Ok(issue));
        assert_eq!(
            sites(Some("github")).read("a/b#12").as_deref(),
            Ok("https://github.com/a/b/issues/12")
        );
    }

    #[test]
    fn what_isnt_a_link_says_what_would_be() {
        let sites = sites(None);
        for (typed, why) in [
            ("12", "'12' doesn't say which site: give one, like ups:parcel,"),
            ("githb:a/b#1", "there's no site named 'githb'; did you mean github?"),
            (
                "github",
                "'github' isn't like github:repo#number or github:repo#pr/number",
            ),
            ("github:a/b", "'a/b' isn't like github:repo#number"),
            ("github:a#1", "'a#1' isn't like"),
            ("github:a/b/c#1", "'a/b/c#1' isn't like"),
            ("github:a/b#x", "'a/b#x' isn't like"),
            ("github:a/b#mr/1", "'a/b#mr/1' isn't like"),
            ("permits:a/b/c#1", "isn't like permits:state/city#permit"),
            ("permits:a/b#", "isn't like permits:state/city#permit"),
            ("jira:12", "'12' isn't like jira:key"),
            (
                "gitlab:a/b#34",
                "'a/b#34' doesn't say which it is: gitlab:a/b#issue/34 or gitlab:a/b#mr/34",
            ),
            ("lab:34", "lab:issue/34 or lab:mr/34"),
            ("ups:1 2", "can't have a space in it"),
            ("http://example.com", "has to start with https://"),
            ("https://ana:x@example.com/", "can't have a name or a password"),
            ("https:///x", "needs a place"),
            ("https://example.com/\u{202e}x", "a character that can't be seen"),
        ] {
            let said = sites.read(typed).unwrap_err().to_string();
            assert!(said.contains(why), "{typed}: {said}");
        }
    }

    #[test]
    fn addresses_that_lead_to_one_thing_are_the_same() {
        let sites = sites(None);
        let same = |a, b| sites.same(a, b);
        assert!(same("https://github.com/a/b/pull/1", "https://github.com/a/b/issues/1"));
        assert!(same(
            "https://codeberg.org/a/b/issues/1",
            "https://codeberg.org/a/b/pulls/1"
        ));
        assert!(!same(
            "https://github.com/a/b/pull/1",
            "https://github.com/a/b/issues/2"
        ));
        assert!(!same(
            "https://gitlab.com/a/b/-/issues/1",
            "https://gitlab.com/a/b/-/merge_requests/1"
        ));
        // Whether these are is for the project to know.
        assert!(!same(
            "https://forge.example.com/a/b/issues/1",
            "https://forge.example.com/a/b/pulls/1"
        ));
    }

    #[test]
    fn a_wrong_setting_says_what_is_wrong() {
        for (setting, why) in [
            ("[a]", "must map each site's name"),
            ("{Bugs: {url: x}}", "'Bugs': a site's name is"),
            ("{https: {url: x}}", "it's how an address starts"),
            ("{a: https://x.org}", "a: must say where it is"),
            ("{a: {}}", "a: needs a 'url', or a 'service'"),
            ("{a: {url: 'https://x.org/{n}', id: 1}}", "a: 'id' isn't part of a site"),
            ("{a: {url: 'https://x.org'}}", "a: url: needs a name in braces"),
            ("{a: {url: 'http://x.org/{n}'}}", "a: url: has to start with https://"),
            ("{a: {url: 'https://x.org/{n'}}", "has a { with no }"),
            ("{a: {url: 'https://x.org/n}'}}", "has a } with no {"),
            ("{a: {url: 'https://x.org/{a b}'}}", "'{a b}' isn't a name"),
            ("{a: {url: 'https://x.org/{a}{b}'}}", "needs something before {b}"),
            (
                "{a: {url: 'https://x.org/{a}/{b}/{c}'}}",
                "has 3 values, so it needs a 'shorthand'",
            ),
            ("{a: {url: [x]}}", "url: must be an address, or one for each kind"),
            ("{a: {url: {PR: 'https://x.org/{a}'}}}", "'PR': the word for a kind"),
            (
                "{a: {url: {b: 'https://x.org/{a}', c: 'https://x.org/{b}'}}}",
                "url: c: must have the names that the others have: {a}",
            ),
            (
                "{a: {url: 'https://x.org/{n}', shorthand: {n: }}}",
                "shorthand: must be text, like \"{repo}#{number}\", in quotes",
            ),
            (
                "{a: {url: 'https://x.org/{a}/{b}', shorthand: '{a}'}}",
                "shorthand: must have each of these once: {a}, {b}",
            ),
            (
                "{a: {url: 'https://x.org/{a}/{b}', shorthand: '{a}/{a}'}}",
                "each of these once",
            ),
            (
                "{a: {url: 'https://x.org/{a}/{b}', shorthand: '{a}?{b}'}}",
                "only / # : can be",
            ),
            (
                "{a: {url: 'https://x.org/{a}/{b}', shorthand: '{a}/#{b}'}}",
                "with one of / # :",
            ),
            (
                "{a: {url: 'https://x.org/{a}/{b}', shorthand: 'x{a}/{b}'}}",
                "must be names in braces",
            ),
            (
                "{a: {service: bitbucket}}",
                "service: must be one of github, gitlab, forgejo, jira",
            ),
            ("{a: {service: jira}}", "needs a 'url': where your jira is"),
            (
                "{a: {service: github, url: 'https://x.org/{n}'}}",
                "it's only where that is",
            ),
            ("{a: {service: github, repo: parser}}", "repo: must be like acme/parser"),
            ("{a: {service: jira, url: 'https://x.org', repo: a/b}}", "jira has none"),
            (
                "{a: {url: 'https://x.org/{n}', repo: a/b}}",
                "repo: is for a site with a service",
            ),
        ] {
            let said = sites_problem(&yaml::load(setting).unwrap()).unwrap_or_default();
            assert!(said.contains(why), "{setting}: {said}");
        }
    }

    #[test]
    fn a_plan_can_name_a_site_that_is_there_again() {
        let value = yaml::load("{github: {service: github, url: 'https://github.example.com'}}").unwrap();
        let sites = Sites::new(&value, None);
        assert_eq!(
            sites.read("github:a/b#1").as_deref(),
            Ok("https://github.example.com/a/b/issues/1")
        );
        assert_eq!(sites.short("https://github.com/a/b/issues/1"), None);
        assert_eq!(sites.names(), ["github", "gitlab", "codeberg"]);
    }
}
