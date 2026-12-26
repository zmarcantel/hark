//! The plan as a dependency graph: Mermaid, which GitHub renders wherever Markdown goes, or Graphviz
//! DOT, which Graphviz's `dot` turns into SVG or PDF.
//!
//! Items with children are drawn as boxes around them; an arrow runs from what is required to what
//! waits for it. Open work only, unless asked for everything: a graph of a whole plan's history is
//! unreadable. A requirement outside what is drawn, but still open, is drawn dashed, so the arrow into
//! the picture isn't lost.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs, io,
    path::PathBuf,
    process::Stdio,
};

use strum::{EnumString, IntoStaticStr, VariantArray, VariantNames};
use thiserror::Error;

use crate::{
    config::{Config, Setting},
    format::item::Status,
    format::yaml::Map,
    history::questions,
    plan::{Item, Plan, Row},
    storage::files::{FileError, Scratch},
    storage::programs::on_path,
    text,
};

/// Characters per line in a node's label.
const WRAP: usize = 28;
/// Items past which a picture can't be read, and takes minutes to lay out.
pub const CROWDED: usize = 300;
/// Arrows above which `auto` hands a graph to Graphviz, which routes dense graphs better.
const DENSE: usize = 40;

#[derive(Debug, Error)]
pub enum GraphError {
    #[error("the {} renderer needs `{}`, which isn't installed: {}", .0.word(), .0.program(), .0.install())]
    NotInstalled(Renderer),
    #[error(
        "an image needs Mermaid's `mmdc` or Graphviz's `dot`, and neither is installed: {}, or {}. `--format mermaid` and `--format dot` need nothing.",
        Renderer::Mermaid.install(),
        Renderer::Graphviz.install()
    )]
    NoRenderer,
    #[error("{program} failed: {why}")]
    Failed { program: &'static str, why: String },
    #[error("can't run {program}: {source}")]
    Run { program: &'static str, source: io::Error },
    #[error(transparent)]
    File(#[from] FileError),
}

/// What draws an image. Both are programs on the PATH, run as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoStaticStr, EnumString, VariantArray, VariantNames)]
#[strum(serialize_all = "kebab-case")]
pub enum Renderer {
    /// Draws the nicer picture, and the same one GitHub draws from the Mermaid text.
    Mermaid,
    /// Routes dense graphs' arrows better.
    Graphviz,
}

words!(Renderer);

impl Renderer {
    fn program(self) -> &'static str {
        match self {
            Renderer::Mermaid => "mmdc",
            Renderer::Graphviz => "dot",
        }
    }

    fn install(self) -> &'static str {
        match self {
            Renderer::Mermaid => "npm install -g @mermaid-js/mermaid-cli",
            Renderer::Graphviz => "brew install graphviz (or apt install graphviz)",
        }
    }
}

/// Which renderer to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Whichever is installed, Mermaid first.
    Installed,
    /// Mermaid, unless the drawing is dense and Graphviz is installed.
    Auto,
    Only(Renderer),
}

impl Choice {
    pub fn configured(config: &Config) -> Choice {
        match config.text(Setting::GraphRenderer) {
            Some("auto") => Choice::Auto,
            Some("mermaid") => Choice::Only(Renderer::Mermaid),
            Some("graphviz") => Choice::Only(Renderer::Graphviz),
            _ => Choice::Installed,
        }
    }

    fn settle(self, arrows: usize) -> Result<(Renderer, PathBuf), GraphError> {
        let found = |r: Renderer| on_path(r.program()).map(|path| (r, path));
        match self {
            Choice::Only(renderer) => found(renderer).ok_or(GraphError::NotInstalled(renderer)),
            Choice::Auto if arrows > DENSE && found(Renderer::Graphviz).is_some() => {
                Choice::Only(Renderer::Graphviz).settle(arrows)
            }
            _ => found(Renderer::Mermaid)
                .or_else(|| found(Renderer::Graphviz))
                .ok_or(GraphError::NoRenderer),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Image {
    Svg,
    Png,
    Pdf,
}

impl Image {
    pub fn extension(self) -> &'static str {
        match self {
            Image::Svg => "svg",
            Image::Png => "png",
            Image::Pdf => "pdf",
        }
    }
}

// -- colours --------------------------------------------------------------------------------------

/// What an item is drawn as. Its words are what a graph's colours can be set for.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, IntoStaticStr, EnumString, VariantArray, VariantNames,
)]
#[strum(serialize_all = "kebab-case")]
pub(crate) enum Look {
    Done,
    InProgress,
    Stale,
    Ready,
    Blocked,
    Dropped,
    Outside,
}

words!(Look: ALL, WORDS);

impl Look {
    /// Mermaid class names can't hold a hyphen.
    fn class(self) -> String {
        self.word().replace('-', "")
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Paint {
    fill: String,
    border: String,
    text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    paints: BTreeMap<Look, Paint>,
    background: String,
    /// Arrows.
    lines: String,
    /// Fill for items drawn as boxes, if not their status's: a big tinted box drowns a dark picture.
    boxes: Option<String>,
    font: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoStaticStr, EnumString, VariantArray, VariantNames)]
#[strum(serialize_all = "kebab-case")]
pub enum Shade {
    Light,
    Dark,
}

words!(Shade);

impl Shade {
    fn theme(self) -> Theme {
        // (fill, border, text) for each Look.
        let (paints, background, lines, boxes) = match self {
            Shade::Light => (
                [
                    ("#dff0d8", "#3c763d", "#2b542c"),
                    ("#fcf8e3", "#b8860b", "#5c4300"),
                    ("#fdecea", "#c0392b", "#7b241c"),
                    ("#ffffff", "#555555", "#222222"),
                    ("#fafafa", "#aaaaaa", "#666666"),
                    ("#f5f5f5", "#999999", "#888888"),
                    ("#f5f5f5", "#888888", "#555555"),
                ],
                "white",
                "#333333",
                None,
            ),
            // The terminal UI's colours: for dark READMEs, slides and docs.
            Shade::Dark => (
                [
                    ("#1f3326", "#a6e3a1", "#a6e3a1"),
                    ("#3a3220", "#f9e2af", "#f9e2af"),
                    ("#3b2029", "#f38ba8", "#f38ba8"),
                    ("#313244", "#cdd6f4", "#cdd6f4"),
                    ("#262637", "#6c7086", "#a6adc8"),
                    ("#262637", "#585b70", "#7f849c"),
                    ("#262637", "#6c7086", "#a6adc8"),
                ],
                "#1e1e2e",
                "#a6adc8",
                Some("#181825"),
            ),
        };
        let paint = |(fill, border, text): (&str, &str, &str)| Paint {
            fill: fill.into(),
            border: border.into(),
            text: text.into(),
        };
        Theme {
            paints: Look::ALL.iter().copied().zip(paints.map(paint)).collect(),
            background: background.into(),
            lines: lines.into(),
            boxes: boxes.map(str::to_owned),
            font: None,
        }
    }
}

impl Theme {
    /// A theme with your colours (graph.colors) and font over it: only what you set changes.
    pub fn configured(shade: Shade, config: &Config) -> Theme {
        let mut theme = shade.theme();
        theme.font = config.text(Setting::GraphFont).map(str::to_owned);
        let Some(yours) = config
            .value(Setting::GraphColors)
            .as_map()
            .and_then(|m| m.get(shade.word())?.as_map())
        else {
            return theme;
        };
        let said = |map: &Map, key: &str| map.get(key).and_then(|v| v.as_str()).map(str::to_owned);
        for (look, paint) in &mut theme.paints {
            let Some(given) = yours.get(look.word()).and_then(|v| v.as_map()) else {
                continue;
            };
            for (part, to) in [
                ("fill", &mut paint.fill),
                ("border", &mut paint.border),
                ("text", &mut paint.text),
            ] {
                if let Some(colour) = said(given, part) {
                    *to = colour;
                }
            }
        }
        theme.background = said(yours, "background").unwrap_or(theme.background);
        theme.lines = said(yours, "lines").unwrap_or(theme.lines);
        theme.boxes = said(yours, "boxes").or(theme.boxes);
        theme
    }

    fn paint(&self, look: Look) -> (&str, &str, &str) {
        self.paints
            .get(&look)
            .map_or(("", "", ""), |p| (&p.fill, &p.border, &p.text))
    }
}

// -- what to draw ---------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoStaticStr, EnumString, VariantArray, VariantNames)]
pub enum Direction {
    /// TB: top to bottom, each box a band.
    #[strum(serialize = "TB")]
    Down,
    /// LR: left to right.
    #[strum(serialize = "LR")]
    Right,
}
words!(Direction);

#[derive(Debug, Clone, Copy)]
pub struct Options<'p> {
    pub root: Option<&'p Item>,
    /// Finished items too.
    pub finished: bool,
    /// Every arrow between items, not boxes.
    pub detail: bool,
    pub direction: Direction,
}

#[derive(Debug)]
pub struct Graph<'p> {
    plan: &'p Plan,
    /// What is drawn inside the picture.
    items: HashSet<Row>,
    /// Open requirements from outside it, drawn dashed.
    outside: BTreeSet<Row>,
    /// (required, waiting)
    edges: Vec<(Row, Row)>,
    direction: Direction,
    theme: Theme,
    /// In progress, but untouched for a while.
    stale: HashSet<Row>,
}

/// One step through the picture, top to bottom, with how deep it is.
enum Step<'p> {
    Enter(&'p Item, usize),
    End(usize),
    Node(&'p Item, usize),
}

impl<'p> Graph<'p> {
    /// What to draw. Unless `detail`, an arrow between items in different boxes is drawn between the
    /// outermost boxes that tell them apart, and duplicates merge: the overview says a milestone waits
    /// on another, and graphing one milestone shows which items. Arrows inside a box stay.
    pub fn new(plan: &'p Plan, options: Options<'p>, theme: Theme, matches: impl Fn(&Item) -> bool) -> Graph<'p> {
        let scope: HashSet<Row> = match options.root {
            None => plan.items().map(|i| i.row).collect(),
            Some(root) => plan.descendants(root).into_iter().chain([root.row]).collect(),
        };
        let wanted = plan
            .items()
            .filter(|i| scope.contains(&i.row) && i.is_live() && (options.finished || i.is_open()) && matches(i));
        // Parents are kept for context, as the views do, but never above the root.
        let items = plan.with_ancestors(wanted.map(|i| i.row), |i| scope.contains(&i.row));
        let (mut edges, mut outside) = (Vec::new(), BTreeSet::new());
        for item in plan.items().filter(|i| items.contains(&i.row)) {
            for required in item.requires.iter().filter_map(|r| plan.get(r)) {
                let inside = items.contains(&required.row);
                // A finished requirement outside the picture is met, and only clutters it.
                if inside || required.is_open() || options.finished {
                    edges.push((required.row, item.row));
                }
                if !inside && (required.is_open() || options.finished) {
                    outside.insert(required.row);
                }
            }
        }
        if !options.detail {
            let drawn = items.iter().chain(&outside).copied().collect();
            edges = lift(plan, &drawn, options.root, &edges);
        }
        let stale = questions::stale(plan)
            .iter()
            .filter_map(|i| plan.get(i))
            .map(|i| i.row)
            .collect();
        Graph {
            plan,
            items,
            outside,
            edges,
            direction: options.direction,
            theme,
            stale,
        }
    }

    /// How many items are drawn.
    pub fn size(&self) -> usize {
        self.items.len()
    }

    fn children(&self, item: &Item) -> Vec<&'p Item> {
        self.plan
            .children_in_order(item)
            .filter(|c| self.items.contains(&c.row))
            .collect()
    }

    fn is_box(&self, item: &Item) -> bool {
        self.plan.children(item).any(|c| self.items.contains(&c.row))
    }

    /// Everything drawn inside, in the outline's order. Without recursion, so no nesting is too deep.
    fn steps(&self) -> Vec<Step<'p>> {
        let plan = self.plan;
        let is_top =
            |i: &&Item| self.items.contains(&i.row) && plan.parent(i).is_none_or(|p| !self.items.contains(&p.row));
        let tops: Vec<&'p Item> = plan.tree().into_iter().map(|(i, _)| i).filter(is_top).collect();
        let mut out = Vec::new();
        let mut stack: Vec<Step<'p>> = tops.into_iter().rev().map(|t| Step::Node(t, 1)).collect();
        while let Some(step) = stack.pop() {
            match step {
                Step::Node(item, depth) if self.is_box(item) => {
                    out.push(Step::Enter(item, depth));
                    stack.push(Step::End(depth));
                    stack.extend(self.children(item).into_iter().rev().map(|c| Step::Node(c, depth + 1)));
                }
                other => out.push(other),
            }
        }
        out
    }

    fn look(&self, item: &Item) -> Look {
        if self.outside.contains(&item.row) {
            return Look::Outside;
        }
        match item.status {
            Status::InProgress | Status::HandedOff if self.stale.contains(&item.row) => Look::Stale,
            Status::InProgress | Status::HandedOff => Look::InProgress,
            Status::Todo if self.plan.is_blocked(item) => Look::Blocked,
            Status::Todo if !self.plan.started_on(item).is_empty() => Look::InProgress,
            Status::Todo => Look::Ready,
            Status::Done => Look::Done,
            Status::Dropped => Look::Dropped,
        }
    }

    fn outside(&self) -> impl Iterator<Item = &'p Item> {
        self.outside.iter().filter_map(|r| self.plan.at(*r))
    }

    fn arrows(&self) -> impl Iterator<Item = (&'p Item, &'p Item)> {
        self.edges
            .iter()
            .filter_map(|(a, b)| Some((self.plan.at(*a)?, self.plan.at(*b)?)))
    }

    // -- Mermaid ----------------------------------------------------------------------------------

    pub fn mermaid(&self) -> String {
        let label = |item: &Item| {
            let text = label(item)
                .replace('#', "#35;")
                .replace('%', "#37;")
                .replace('"', "#quot;")
                .replace('<', "#lt;")
                .replace('>', "#gt;");
            format!("{}[\"{}\"]", item.id, text.replace('\n', "<br>"))
        };
        let mut lines = Vec::new();
        // Arrows and font as configured, wherever the Mermaid is drawn: GitHub honours this too.
        let mut variables = serde_json::Map::new();
        if self.theme.lines != Shade::Light.theme().lines {
            variables.insert("lineColor".to_owned(), self.theme.lines.clone().into());
        }
        if let Some(font) = &self.theme.font {
            variables.insert("fontFamily".to_owned(), font.clone().into());
        }
        if !variables.is_empty() {
            lines.push(format!(
                "%%{{init: {}}}%%",
                serde_json::json!({ "themeVariables": variables })
            ));
        }
        lines.push(format!("flowchart {}", self.direction.word()));
        let pad = indent;
        lines.extend(self.steps().into_iter().map(|step| match step {
            Step::Enter(item, depth) => format!("{}subgraph {}", pad(depth), label(item)),
            Step::End(depth) => format!("{}end", pad(depth)),
            Step::Node(item, depth) => pad(depth) + &label(item),
        }));
        lines.extend(self.outside().map(|i| format!("  {}", label(i))));
        lines.extend(self.arrows().map(|(a, b)| format!("  {} --> {}", a.id, b.id)));
        for &look in Look::ALL {
            let (fill, border, text) = self.theme.paint(look);
            let extra = match look {
                Look::Outside => ",stroke-dasharray: 5 5",
                Look::Ready => ",stroke-width:3px",
                _ => "",
            };
            lines.push(format!(
                "  classDef {} fill:{fill},stroke:{border},color:{text}{extra}",
                look.class()
            ));
        }
        let drawn = || {
            self.plan
                .items()
                .filter(|i| self.items.contains(&i.row) || self.outside.contains(&i.row))
        };
        let mut classes: BTreeMap<String, Vec<&Item>> = BTreeMap::new();
        for item in drawn().filter(|i| !self.is_box(i)) {
            classes.entry(self.look(item).class()).or_default().push(item);
        }
        lines.extend(
            classes
                .iter()
                .map(|(class, items)| format!("  class {} {class}", text::join(items.iter().map(|i| &i.id), ","))),
        );
        // Boxes too, by status, as Graphviz draws them; otherwise Mermaid's theme picks a colour each.
        for item in drawn().filter(|i| self.is_box(i)) {
            let (fill, border, text) = self.theme.paint(self.look(item));
            let fill = self.theme.boxes.as_deref().unwrap_or(fill);
            lines.push(format!("  style {} fill:{fill},stroke:{border},color:{text}", item.id));
        }
        lines.join("\n") + "\n"
    }

    // -- Graphviz ---------------------------------------------------------------------------------

    pub fn dot(&self) -> String {
        let quoted = |s: &str| {
            format!(
                "\"{}\"",
                s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
            )
        };
        // An id with a hyphen, as ACE-00001, is only a name in quotes.
        let bare = |name: String| {
            if name.contains('-') { quoted(&name) } else { name }
        };
        let name = |item: &Item| bare(item.id.to_string());
        let cluster = |item: &Item| bare(format!("cluster_{}", item.id));
        let font = self.theme.font.as_deref().unwrap_or("Helvetica");
        let mut lines = vec![
            "digraph plan {".to_owned(),
            format!("  rankdir={}; compound=true; newrank=true;", self.direction.word()),
            format!("  node [shape=box, style=\"rounded,filled\", fontname=\"{font}\", fontsize=11];"),
            format!("  graph [fontname=\"{font}\", fontsize=12, style=rounded];"),
        ];
        let light = Shade::Light.theme();
        if (&self.theme.background, &self.theme.lines) != (&light.background, &light.lines) {
            lines.push(format!(
                "  bgcolor=\"{}\"; edge [color=\"{}\"];",
                self.theme.background, self.theme.lines
            ));
        }
        let node = |item: &Item, depth: usize| {
            let look = self.look(item);
            let (fill, border, text) = self.theme.paint(look);
            let extra = match look {
                Look::Outside => ", style=\"rounded,filled,dashed\"",
                Look::Ready => ", penwidth=2.5",
                _ => "",
            };
            let label = quoted(&label(item));
            let pad = indent(depth);
            format!(
                "{pad}{} [label={label}, fillcolor=\"{fill}\", color=\"{border}\", fontcolor=\"{text}\"{extra}];",
                name(item)
            )
        };
        for step in self.steps() {
            match step {
                Step::Enter(item, depth) => {
                    let pad = indent(depth);
                    let (fill, border, text) = self.theme.paint(self.look(item));
                    let fill = self.theme.boxes.as_deref().unwrap_or(fill);
                    lines.push(format!("{pad}subgraph {} {{", cluster(item)));
                    let label = quoted(&label(item));
                    lines.push(format!(
                        "{pad}  label={label}; color=\"{border}\"; bgcolor=\"{fill}\"; fontcolor=\"{text}\";"
                    ));
                }
                Step::End(depth) => lines.push(format!("{}}}", indent(depth))),
                Step::Node(item, depth) => lines.push(node(item, depth)),
            }
        }
        lines.extend(self.outside().map(|i| node(i, 1)));
        for (a, b) in self.arrows() {
            // An edge to or from a box goes to a node inside it, clipped at the box's edge.
            let (tail, head) = (self.inside(a, End::Last), self.inside(b, End::First));
            let mut at = Vec::new();
            at.extend((tail.row != a.row).then(|| format!("ltail={}", cluster(a))));
            at.extend((head.row != b.row).then(|| format!("lhead={}", cluster(b))));
            let at = if at.is_empty() {
                String::new()
            } else {
                format!(" [{}]", at.join(", "))
            };
            lines.push(format!("  {} -> {}{at};", name(tail), name(head)));
        }
        lines.push("}".to_owned());
        lines.join("\n") + "\n"
    }

    /// A node inside a box, for an arrow to or from the box to start or end at. Leaving a box, its last
    /// item; entering one, its first. Children are in order, required before requiring, so the arrow
    /// runs from the bottom of one box to the top of the next, and Graphviz stacks the boxes in that
    /// order rather than side by side.
    fn inside(&self, item: &'p Item, end: End) -> &'p Item {
        let mut at = item;
        loop {
            let children = self.children(at);
            let next = match end {
                End::First => children.first(),
                End::Last => children.last(),
            };
            match next {
                Some(child) => at = child,
                None => return at,
            }
        }
    }

    // -- images -----------------------------------------------------------------------------------

    /// The picture, and what drew it. Drawn by Graphviz from the DOT, or by Mermaid from the Mermaid.
    pub fn image(&self, image: Image, choice: Choice) -> Result<(Vec<u8>, Renderer), GraphError> {
        let (renderer, path) = choice.settle(self.edges.len())?;
        let program = renderer.program();
        let scratch = Scratch::new()?;
        let source = scratch.write(
            "graph.mmd",
            if renderer == Renderer::Mermaid {
                self.mermaid()
            } else {
                self.dot()
            }
            .as_bytes(),
        )?;
        let target = scratch.path().join(format!("graph.{}", image.extension()));
        let mut command = crate::storage::programs::command(&path);
        // Never in the repository: mmdc draws with Puppeteer, which looks for settings where it's started
        // and in every directory above, and runs those that are programs. Finding some ends its search.
        scratch.write(".puppeteerrc.json", b"{}")?;
        command.current_dir(scratch.path());
        match renderer {
            Renderer::Graphviz => {
                command.arg(format!("-T{}", image.extension())).arg(&source);
            }
            // By default mmdc shrinks a chart to 800 pixels wide, which leaves a plan of any size
            // unreadable, so the chart keeps its natural size, and a PNG is drawn at twice that for sharp
            // text. A PDF's page fits the chart by default.
            Renderer::Mermaid => {
                let config = scratch.write("config.json", br#"{"flowchart": {"useMaxWidth": false}}"#)?;
                command
                    .arg("-q")
                    .arg("-i")
                    .arg(&source)
                    .arg("-o")
                    .arg(&target)
                    .arg("-c")
                    .arg(&config);
                command
                    .args(["-b", &self.theme.background])
                    .args(if image == Image::Png { &["-s", "2"][..] } else { &[] });
            }
        }
        let done = command
            .stdin(Stdio::null())
            .output()
            .map_err(|source| GraphError::Run { program, source })?;
        let why = String::from_utf8_lossy(&done.stderr).trim().to_owned();
        // Graphviz writes the picture to its output, and Mermaid only to a file.
        let drawn = if renderer == Renderer::Graphviz {
            !done.stdout.is_empty()
        } else {
            target.exists()
        };
        if !done.status.success() || !drawn {
            return Err(GraphError::Failed {
                program,
                why: if why.is_empty() { "no output".to_owned() } else { why },
            });
        }
        if renderer == Renderer::Graphviz {
            return Ok((done.stdout, renderer));
        }
        match fs::read(&target) {
            Ok(data) => Ok((data, renderer)),
            Err(source) => Err(FileError::Io { path: target, source }.into()),
        }
    }
}

#[derive(Clone, Copy)]
enum End {
    First,
    Last,
}

fn label(item: &Item) -> String {
    text::wrap(&format!("{}: {}", item.id, item.title), WRAP).join("\n")
}

/// Each arrow moved up to the outermost boxes that still tell its ends apart: the children of the
/// innermost box holding both. The root's is the whole picture, so an arrow from outside goes to what's in it.
/// Duplicates merge; order is kept.
fn lift(plan: &Plan, drawn: &HashSet<Row>, root: Option<&Item>, edges: &[(Row, Row)]) -> Vec<(Row, Row)> {
    let mut chains: HashMap<Row, Vec<Row>> = HashMap::new();
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (a, b) in edges {
        for row in [a, b] {
            // Outermost first, within what is drawn.
            chains.entry(*row).or_insert_with(|| {
                let above = plan.at(*row).map(|i| plan.ancestors(i)).unwrap_or_default();
                let mut chain = vec![*row];
                chain.extend(
                    above
                        .iter()
                        .map(|i| i.row)
                        .take_while(|r| drawn.contains(r) && root.is_none_or(|root| root.row != *r)),
                );
                chain.reverse();
                chain
            });
        }
        let (Some(from), Some(to)) = (chains.get(a), chains.get(b)) else {
            continue;
        };
        // If one holds the other, there's no arrow to draw between them.
        let apart = from.iter().zip(to).find(|(a, b)| a != b).map(|(a, b)| (*a, *b));
        out.extend(apart.filter(|edge| seen.insert(*edge)));
    }
    out
}

/// Only for whoever reads it, so it goes no deeper than they'd follow: in a plan thousands of levels deep it would
/// be most of the text.
fn indent(depth: usize) -> String {
    "  ".repeat(depth.min(20))
}
