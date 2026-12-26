//! `hypra from-html`: writes an HTML page as a Hypra page that compiles to the same HTML, apart from what browsers
//! don't show. The page's mistakes stay in it, for the compiler to report.

mod check;
mod entities;
mod fields;
mod parse;
#[cfg(feature = "site")]
mod site;

use crate::elements::{self, Spec};
use crate::html;
use crate::parser::{Braces, Item, Piece, pieces};
use parse::{Document, Element, Node, Tag, parse};

pub use check::{Checked, check};
pub use entities::text;
#[cfg(feature = "site")]
pub use site::{ConvertedSite, convert_site, is_page};

/// Something in the HTML that Hypra can't write as it was, or that a browser had to repair.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    /// The line of the HTML; 0 for the whole page.
    pub line: usize,
    pub message: String,
}

pub struct Converted {
    pub source: String,
    pub notes: Vec<Note>,
    /// Has a doctype, `<html>`, `<head>`, `<body>` or `<title>`, so it isn't a piece of a page.
    pub whole: bool,
    /// Its `<html>` says the language.
    pub has_lang: bool,
    /// Where things in the source come from: their line and column there, in order, and the tag in the HTML.
    places: Vec<((usize, usize), Tag)>,
}

/// Lines longer than this are broken up where possible.
const WIDTH: usize = 100;

/// How a page is converted.
#[derive(Debug, Default, Clone, Copy)]
pub struct Options {
    /// Writes a label and its input as one `field`, which changes the page's HTML a little.
    pub fields: bool,
}

pub fn convert(source: &str) -> Converted {
    convert_with(source, Options::default())
}

pub fn convert_with(source: &str, options: Options) -> Converted {
    let mut notes = vec![];
    let doc = parse(source.trim_start_matches('\u{feff}'), &mut notes);
    let whole = doc.whole;
    let has_lang = doc.html.attr("lang").is_some_and(|lang| !lang.trim().is_empty());
    let mut writer = Writer::new(&mut notes, options);
    let page = writer.prepare(doc);
    writer.write(&page, "page", None);
    let Writer { out, tags, .. } = writer;
    notes.sort_by_key(|n| n.line);
    let places = places(&out, &page.tags, &tags);
    Converted { source: out, notes, whole, has_lang, places }
}

/// A page read from HTML, ready to be written.
#[derive(Default)]
struct Page {
    /// The title and the other settings, in order.
    settings: Vec<(&'static str, String)>,
    /// The tags behind the settings, like `<title>`.
    tags: Vec<(&'static str, Tag)>,
    /// `<html>` and `<body>`, for their attributes.
    html: Element,
    body: Element,
    head: Vec<Node>,
    children: Vec<Node>,
    /// Its security policy lists hashes of scripts and styles, so not a space in them may change.
    exact_code: bool,
}

/// Finds the elements in the written page. They're in the order of `tags`, which starts with the page's own.
fn places(source: &str, settings: &[(&str, Tag)], tags: &[Tag]) -> Vec<((usize, usize), Tag)> {
    fn walk(items: &[Item], found: &mut Vec<(usize, usize)>) {
        for item in items {
            if let Item::Element(e) = item {
                found.push((e.pos.line, e.pos.col));
                walk(&e.children, found);
            }
        }
    }
    // a page nested deeper than the parser allows has errors in the Hypra page only
    let Ok(items) = crate::lexer::lex(source, 0).and_then(crate::parser::parse) else { return vec![] };
    let mut found = vec![];
    walk(&items, &mut found);
    debug_assert_eq!(found.len(), tags.len(), "{source}");
    let mut places: Vec<_> = found.into_iter().zip(tags.iter().copied()).collect();
    if let Some(Item::Element(page)) = items.first() {
        for arg in &page.args {
            let Some(key) = &arg.key else { continue };
            let tag = settings.iter().find(|(name, _)| *name == key.name).map(|(_, tag)| *tag);
            places.extend(tag.or(tags.first().copied()).map(|tag| ((key.pos.line, key.pos.col), tag)));
        }
    }
    places.sort_by_key(|(at, _)| *at);
    places
}

#[cfg(feature = "site")]
impl Page {
    fn setting(&self, name: &str) -> Option<&str> {
        self.settings.iter().find(|(n, _)| *n == name).map(|(_, value)| value.as_str())
    }
}

struct Writer<'n> {
    out: String,
    options: Options,
    exact_code: bool,
    /// The tags behind the elements written, in order.
    tags: Vec<Tag>,
    notes: &'n mut Vec<Note>,
}

impl<'n> Writer<'n> {
    fn new(notes: &'n mut Vec<Note>, options: Options) -> Self {
        Writer { out: String::new(), options, exact_code: false, tags: vec![], notes }
    }

    fn note(&mut self, message: impl Into<String>) {
        let note = Note { line: 0, message: message.into() };
        if !self.notes.contains(&note) {
            self.notes.push(note);
        }
    }

    fn line(&mut self, depth: usize, text: &str) {
        self.out.push_str(&"  ".repeat(depth));
        self.out.push_str(text);
        self.out.push('\n');
    }

    /// Reads the page's settings, and cleans up what's in it.
    fn prepare(&mut self, mut doc: Document) -> Page {
        let mut head = Head::take(&mut doc, self.notes);
        head.rest = self.cleaned(head.rest, false);
        let mut settings: Vec<(&'static str, String)> = vec![];
        match head.title.take() {
            Some(title) => settings.push(("title", title)),
            None if !doc.whole => {
                settings.push(("title", "Untitled".into()));
                settings.push(("robots", "noindex".into()));
                self.note(
                    "this is a piece of a page, so its title is made up and `robots` keeps it out of search results",
                );
            }
            None => {}
        }
        settings.extend(head.settings);
        if doc.whole && doc.html.attr("lang").is_none_or(str::is_empty) {
            self.note(
                "the page doesn't say its language; Hypra writes lang=\"en\" unless the page has `lang: \"...\"`",
            );
        }
        for name in elements::page_settings().into_iter().filter(|name| *name != "lang") {
            if doc.html.attr(name).is_some() {
                self.note(format!("`{name}` on `<html>` is a setting of the page in Hypra, so it's left out"));
                doc.html.attrs.retain(|(n, _)| n != name);
            }
        }
        doc.html.attrs.retain(|(name, value)| {
            !name.starts_with("xmlns") && !(name == "lang" && value.as_ref().is_none_or(|v| v.is_empty()))
        });
        let mut children = self.cleaned(std::mem::take(&mut doc.body.children), false);
        if self.options.fields {
            fields::convert(&mut children, self.notes);
        }
        let exact_code = head.rest.iter().any(|node| {
            matches!(node, Node::Element(el) if el.name == "meta"
                && el.attr("http-equiv").is_some_and(|h| h.eq_ignore_ascii_case("content-security-policy"))
                && el.attr("content").is_some_and(|policy| policy.contains("'sha")))
        });
        Page { settings, tags: head.tags, html: doc.html, body: doc.body, head: head.rest, children, exact_code }
    }

    /// Writes a page, or a layout when `what` is `layout Site`. `layout` is the one the page uses.
    fn write(&mut self, page: &Page, what: &str, layout: Option<&str>) {
        self.exact_code = page.exact_code;
        self.tags.push(page.html.tag);
        let mut args: Vec<String> = layout.map(|name| format!("layout: {name}")).into_iter().collect();
        args.extend(page.settings.iter().map(|(name, value)| format!("{name}: {}", quoted(value))));
        let spec = elements::spec("page").expect("pages have a spec");
        args.extend(self.attributes(&page.html, &spec, false));
        let list = if args.is_empty() && what != "page" { String::new() } else { format!("({})", args.join(", ")) };
        let one_line = format!("{what}{list} {{");
        if one_line.chars().count() <= WIDTH {
            self.line(0, &one_line);
        } else {
            self.line(0, &format!("{what}("));
            for arg in &args {
                self.line(1, &format!("{arg},"));
            }
            self.line(0, ") {");
        }
        if !page.head.is_empty() {
            self.line(1, "head {");
            self.tags.push(page.html.tag);
            tags(&page.head, &mut self.tags);
            self.items(&page.head, 2, false);
            self.line(1, "}");
        }
        let spec = elements::spec("body").expect("body is an element");
        let body = self.attributes(&page.body, &spec, false);
        if !body.is_empty() {
            self.line(1, &format!("body({})", body.join(", ")));
            self.tags.push(page.body.tag);
        }
        tags(&page.children, &mut self.tags);
        self.items(&page.children, 1, false);
        self.line(0, "}");
    }

    /// The nodes with their whitespace as a browser shows it, and names Hypra knows.
    fn cleaned(&mut self, nodes: Vec<Node>, foreign: bool) -> Vec<Node> {
        let mut nodes = self.renamed(nodes, foreign, false);
        spaces(&mut nodes, &mut true);
        spaces_at_end(&mut nodes, &mut true);
        spaces_outside(&mut nodes);
        tidy(&mut nodes, false);
        nodes
    }

    fn renamed(&mut self, nodes: Vec<Node>, foreign: bool, template: bool) -> Vec<Node> {
        let mut out = vec![];
        for node in nodes {
            let Node::Element(mut el) = node else {
                out.push(node);
                continue;
            };
            let inside = (foreign && el.name != "foreignObject") || html::is_foreign(&el.name);
            let children = std::mem::take(&mut el.children);
            el.children = if is_code(&el.name) {
                children
            } else {
                self.renamed(children, inside, template || el.name == "template")
            };
            // names that mean something else in Hypra: `<raw>` would write its text as HTML
            let taken = match el.name.as_str() {
                "use" => !foreign,
                "slot" => !template,
                name => RESERVED.contains(&name),
            };
            if taken || !is_word(&el.name) {
                // `<o:p>` from Word, `<sodipodi:namedview>` from a drawing program
                self.note(format!("`<{}>` can't be written in Hypra; what's in it stays", el.name));
                out.append(&mut el.children);
                continue;
            }
            if !foreign {
                self.replace_obsolete(&mut el);
            }
            out.push(Node::Element(el));
        }
        out
    }

    /// Elements HTML has dropped, as what it has instead.
    fn replace_obsolete(&mut self, el: &mut Element) {
        let mut style = vec![];
        let name = match el.name.as_str() {
            "center" => {
                style.push("text-align: center".to_string());
                "div"
            }
            "font" => {
                for (attr, property) in [("color", "color"), ("face", "font-family")] {
                    style.extend(el.attr(attr).map(|value| format!("{property}: {value}")));
                }
                el.attrs.retain(|(name, _)| !matches!(name.as_str(), "color" | "face" | "size"));
                "span"
            }
            "big" => {
                style.push("font-size: larger".into());
                "span"
            }
            "nobr" => {
                style.push("white-space: nowrap".into());
                "span"
            }
            "strike" => "s",
            "tt" => "code",
            "acronym" => "abbr",
            "dir" => "ul",
            "listing" | "xmp" => "pre",
            _ => return,
        };
        self.note(format!("`<{}>` is no longer part of HTML, so it's a `{name}`", el.name));
        el.name = name.to_string();
        if !style.is_empty() {
            style.extend(el.attr("style").map(String::from));
            el.attrs.retain(|(name, _)| name != "style");
            el.attrs.push(("style".into(), Some(style.join("; "))));
        }
    }

    /// Writes nodes on lines of their own.
    fn items(&mut self, nodes: &[Node], depth: usize, foreign: bool) {
        for (i, node) in nodes.iter().enumerate() {
            match node {
                Node::Comment(text) => {
                    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
                        self.line(depth, &format!("// {line}"));
                    }
                }
                Node::Text(text) => {
                    // a space between two links goes at the end of the first one's line
                    let before = i.checked_sub(1).map(|i| &nodes[i]);
                    let after_element =
                        matches!(before, Some(Node::Element(e)) if html::is_void(&e.name) || !e.children.is_empty());
                    if text == " " && after_element && self.out.ends_with('\n') {
                        self.out.pop();
                        self.out.push_str(" \" \"\n");
                    } else {
                        let text = string(text, depth, false);
                        self.line(depth, &text);
                    }
                }
                Node::Element(el) => self.element(el, depth, foreign),
            }
        }
    }

    fn element(&mut self, el: &Element, depth: usize, foreign: bool) {
        if let Some(line) = self.one_line(el, foreign)
            && 2 * depth + line.chars().count() <= WIDTH
        {
            return self.line(depth, &line);
        }
        let start = self.start(el, foreign);
        let foreign = foreign || html::is_foreign(&el.name);
        match el.children.as_slice() {
            [] => self.line(depth, &start),
            [Node::Text(text)] => {
                let text = if is_json(el) { without_data(text) } else { text.clone() };
                // a policy's hashes don't cover JSON, except for import maps
                let covered = !is_json(el) || el.attr("type").is_some_and(|t| t.eq_ignore_ascii_case("importmap"));
                let exact = self.exact_code && is_code(&el.name) && covered && undented(&text) != text;
                let text = if exact { escaped(&text) } else { string(&text, depth, is_code(&el.name)) };
                self.line(depth, &format!("{start} {text}"));
            }
            children => {
                self.line(depth, &format!("{start} {{"));
                self.items(children, depth + 1, foreign);
                self.line(depth, "}");
            }
        }
    }

    /// An element with nothing but text and inline elements, on one line; `None` when it needs more.
    fn one_line(&mut self, el: &Element, foreign: bool) -> Option<String> {
        let start = self.start(el, foreign);
        match el.children.as_slice() {
            [] => Some(start),
            [Node::Text(text)] if text.contains('\n') || (is_code(&el.name) && text.contains('"')) => None,
            [Node::Text(text)] => {
                let text = match el.name.as_str() {
                    name if !is_code(name) => quoted(text),
                    _ if is_json(el) => escaped(&without_data(text)),
                    _ => escaped(text),
                };
                Some(format!("{start} {text}"))
            }
            children if children.iter().all(is_inline) => {
                let mut parts = vec![];
                for (i, child) in children.iter().enumerate() {
                    match child {
                        Node::Text(text) if text.contains('\n') => return None,
                        Node::Text(text) => {
                            // text right after an empty element would become its content
                            if let Some(Node::Element(e)) = i.checked_sub(1).map(|i| &children[i])
                                && e.children.is_empty()
                                && !html::is_void(&e.name)
                            {
                                return None;
                            }
                            parts.push(quoted(text));
                        }
                        Node::Element(e) => parts.push(self.one_line(e, foreign)?),
                        Node::Comment(_) => return None,
                    }
                }
                Some(format!("{start} {{ {} }}", parts.join(" ")))
            }
            _ => None,
        }
    }

    /// An element's name and attributes: `a("/about", class: "button")`.
    fn start(&mut self, el: &Element, foreign: bool) -> String {
        let spec = elements::html_spec(&el.name);
        let args = if el.name == "field" {
            let attrs = fields::others(el);
            let rest = self.attributes(&attrs, &elements::html_spec("input"), false);
            fields::arguments(el, rest)
        } else {
            self.attributes(el, &spec, foreign)
        };
        if args.is_empty() { el.name.clone() } else { format!("{}({})", el.name, args.join(", ")) }
    }

    fn attributes(&mut self, el: &Element, spec: &Spec, foreign: bool) -> Vec<String> {
        let tag = el.name.as_str();
        let main = html::main_attribute(tag).filter(|_| !foreign);
        let open = foreign || spec.open.is_some();
        let mut args: Vec<String> = vec![];
        if let Some(main) = main.filter(|main| el.attr(main).is_some()) {
            args.push(quoted(el.attr(main).unwrap_or_default().trim()));
        }
        // what Hypra does unless it's told otherwise isn't what HTML does
        match tag {
            "form" if !foreign && el.attr("method").is_none() => args.push("method: \"get\"".into()),
            "video" if !foreign && el.attr("controls").is_none() => args.push("controls: false".into()),
            _ => {}
        }
        for (name, value) in &el.attrs {
            let text = value.as_deref().unwrap_or_default();
            if Some(name.as_str()) == main {
                continue;
            }
            match (tag, name.as_str()) {
                ("img", "alt") if !foreign && text.trim().is_empty() => {
                    args.push("decorative: true".into());
                    continue;
                }
                ("img", "fetchpriority") if text == "high" && el.attr("loading").is_none() => {
                    args.push("priority: true".into());
                    continue;
                }
                ("video", "controls") if !foreign => continue,
                _ => {}
            }
            if name.chars().any(|c| c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '/' | '=')) {
                self.note(format!("`{name}` on `<{tag}>` isn't a valid attribute name, so it's left out"));
                continue;
            }
            let known = open
                || name.contains('-')
                || name.starts_with("on")
                || spec.attrs.iter().any(|a| a.name == name)
                || html::ATTRIBUTES.contains(&name.as_str());
            let key = if known && is_word(name) { name.clone() } else { escaped(name) };
            args.push(format!("{key}: {}", attribute_value(tag, name, value.as_deref(), foreign)));
        }
        args
    }
}

/// Words of Hypra that aren't elements of HTML.
const RESERVED: &[&str] =
    &["page", "props", "raw", "allow", "action", "field", "component", "layout", "if", "else", "for"];

fn attribute_value(tag: &str, name: &str, value: Option<&str>, foreign: bool) -> String {
    // a web component gives its attributes meanings of its own: `<my-tabs selected="2">`
    let boolean = html::BOOLEAN_ATTRIBUTES.contains(&name) && !foreign && !html::is_custom_element(tag);
    match value {
        // any value turns a boolean attribute on, "false" too; `hidden` also has a value of its own
        Some(text) if boolean && !(name == "hidden" && text.eq_ignore_ascii_case("until-found")) => "true".into(),
        None if boolean || (name != "alt" && !foreign && !html::takes_true_false_text(name)) => "true".into(),
        Some(text @ ("true" | "false")) if html::takes_true_false_text(name) => text.into(),
        Some(text) if NUMBERS.contains(&name) && is_number(text) && !html::is_custom_element(tag) => text.into(),
        value => quoted(value.unwrap_or_default()),
    }
}

/// Attributes that hold a number, which reads better without quotes.
#[rustfmt::skip]
const NUMBERS: &[&str] = &[
    "cols", "colspan", "height", "max", "maxlength", "min", "minlength", "rows", "rowspan", "size", "span", "start",
    "step", "tabindex", "width",
];

fn is_number(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    !digits.is_empty() && digits.len() < 10 && digits.chars().all(|c| c.is_ascii_digit())
}

/// The tags of the elements in `nodes`, in order.
fn tags(nodes: &[Node], found: &mut Vec<Tag>) {
    for node in nodes {
        if let Node::Element(el) = node {
            found.push(el.tag);
            tags(&el.children, found);
        }
    }
}

/// What the head says about the page, as `page` takes it, and the tags that stay.
struct Head {
    title: Option<String>,
    settings: Vec<(&'static str, String)>,
    /// The tag of each setting and of the title.
    tags: Vec<(&'static str, Tag)>,
    rest: Vec<Node>,
}

impl Head {
    fn take(doc: &mut Document, notes: &mut Vec<Note>) -> Head {
        let mut head = Head { title: None, settings: vec![], tags: vec![], rest: vec![] };
        let mut nodes = std::mem::take(&mut doc.head);
        if !doc.whole {
            // a piece of a page has no head for a comment to be in
            let (comments, rest): (Vec<Node>, Vec<Node>) =
                nodes.into_iter().partition(|n| matches!(n, Node::Comment(_)));
            nodes = rest;
            doc.body.children.splice(0..0, comments);
        }
        // a title or description that ended up in the body still counts
        let (found, body) = std::mem::take(&mut doc.body.children)
            .into_iter()
            .partition(|n| matches!(n, Node::Element(e) if e.name == "title" || is_description(e)));
        doc.body.children = body;
        nodes.extend::<Vec<Node>>(found);
        // more than one image doesn't fit the setting, so they stay as they are
        let images = nodes.iter().filter(|n| matches!(n, Node::Element(e) if is_image(e))).count();
        let mut rest = vec![];
        for node in nodes {
            let el = match node {
                Node::Element(el) => el,
                Node::Comment(text) if !is_conditional(&text) => {
                    rest.push(Node::Comment(text));
                    continue;
                }
                _ => continue,
            };
            if el.name == "title" {
                if head.title.is_none() {
                    let text = match el.children.first() {
                        Some(Node::Text(text)) => collapsed(text).trim().to_string(),
                        _ => String::new(),
                    };
                    head.title = Some(text);
                    head.tags.push(("title", el.tag));
                }
                continue;
            }
            let Some((name, value)) = setting(&el).filter(|_| images < 2 || !is_image(&el)) else {
                rest.push(Node::Element(el));
                continue;
            };
            match head.settings.iter_mut().find(|(n, _)| *n == name) {
                // each robots tag adds to the others
                Some((_, all)) if name == "robots" => *all = format!("{all}, {value}"),
                Some(_) => {
                    let message = format!("the page has a second {name}, which is left out");
                    notes.push(Note { line: el.tag.line, message });
                }
                None => {
                    head.settings.push((name, value));
                    head.tags.push((name, el.tag));
                }
            }
        }
        head.settings
            .sort_by_key(|(name, _)| ["description", "canonical", "image", "robots"].iter().position(|n| n == name));
        rest.retain(|node| !matches!(node, Node::Element(el) if head.is_written(el)));
        head.rest = rest;
        head
    }

    /// Whether Hypra writes this tag by itself.
    fn is_written(&self, el: &Element) -> bool {
        if el.name != "meta" {
            return false;
        }
        let content = el.attr("content").unwrap_or_default().trim();
        let setting = |name: &str| self.settings.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str());
        if el.attr("charset").is_some() {
            return true;
        }
        if let Some(header) = el.attr("http-equiv") {
            return matches!(header.to_ascii_lowercase().as_str(), "content-type" | "x-ua-compatible");
        }
        match el.attr("property").or(el.attr("name")).unwrap_or_default() {
            "viewport" => {
                matches!(content.replace(' ', "").trim_end_matches(".0"), "width=device-width,initial-scale=1")
            }
            "og:title" => self.title.as_deref() == Some(content),
            "og:description" => setting("description") == Some(content),
            "og:url" => setting("canonical") == Some(content),
            "twitter:card" => content == if setting("image").is_some() { "summary_large_image" } else { "summary" },
            _ => false,
        }
    }
}

fn is_image(el: &Element) -> bool {
    el.name == "meta" && el.attr("property") == Some("og:image")
}

fn is_description(el: &Element) -> bool {
    el.name == "meta" && el.attr("name").is_some_and(|n| n.eq_ignore_ascii_case("description"))
}

/// The page setting a head tag stands for.
fn setting(el: &Element) -> Option<(&'static str, String)> {
    let content = || el.attr("content").map(|c| collapsed(c).trim().to_string());
    match el.name.as_str() {
        "meta" if is_description(el) => Some(("description", content()?)),
        "meta" if el.attr("name").is_some_and(|n| n.eq_ignore_ascii_case("robots")) => Some(("robots", content()?)),
        "meta" if is_image(el) => Some(("image", content()?)),
        "link" if el.attr("rel").is_some_and(|r| r.eq_ignore_ascii_case("canonical")) => {
            Some(("canonical", el.attr("href")?.trim().to_string()))
        }
        _ => None,
    }
}

/// `<!--[if IE]>`, which only old versions of Internet Explorer read.
fn is_conditional(comment: &str) -> bool {
    let text = comment.trim_start();
    text.starts_with("[if") || text.starts_with("<![endif")
}

/// Scripts and styles, whose text is code.
fn is_code(name: &str) -> bool {
    matches!(name, "script" | "style")
}

/// A script with JSON in it, where Hypra reads `{name}` as data.
fn is_json(el: &Element) -> bool {
    let kind = el.attr("type").unwrap_or_default().to_ascii_lowercase();
    el.name == "script" && (kind == "application/json" || kind.ends_with("+json") || kind == "importmap")
}

/// JSON whose `{name}` isn't data. JSON has braces around a name only inside strings, where `\u007b` is a brace too.
fn without_data(json: &str) -> String {
    let mut out = String::new();
    let mut from = 0;
    for piece in pieces(json, Braces::AsWritten) {
        if let Piece::Data { at, .. } = piece {
            out.push_str(&json[from..at]);
            out.push_str("\\u007b");
            from = at + 1;
        }
    }
    out + &json[from..]
}

/// Text and inline elements all the way down, which Hypra writes on one line without adding spaces.
fn is_inline(node: &Node) -> bool {
    match node {
        Node::Text(_) => true,
        Node::Element(el) => html::is_inline(&el.name) && el.children.iter().all(is_inline),
        Node::Comment(_) => false,
    }
}

fn keeps_spaces(name: &str) -> bool {
    matches!(name, "pre" | "textarea" | "script" | "style" | "listing" | "xmp")
}

/// Inline elements that sit in a line like a character; the text in them is laid out on its own.
fn is_atomic(name: &str) -> bool {
    matches!(
        name,
        "button"
            | "img"
            | "input"
            | "select"
            | "textarea"
            | "svg"
            | "math"
            | "video"
            | "audio"
            | "canvas"
            | "iframe"
            | "object"
            | "embed"
            | "picture"
            | "meter"
            | "progress"
            | "output"
    ) || html::is_custom_element(name)
}

/// Collapses whitespace as browsers do. `space` says whether a space here would follow another one or start a line,
/// so it isn't shown.
fn spaces(nodes: &mut [Node], space: &mut bool) {
    for node in nodes {
        match node {
            Node::Text(text) => {
                let mut shown = collapsed(text);
                if *space && shown.starts_with(' ') {
                    shown.remove(0);
                }
                if !shown.is_empty() {
                    *space = shown.ends_with(' ');
                }
                *text = shown;
            }
            Node::Element(el) if keeps_spaces(&el.name) => *space = el.name == "pre",
            Node::Element(el) if el.name == "br" => *space = true,
            Node::Element(el) if is_atomic(&el.name) => {
                spaces(&mut el.children, &mut true);
                *space = false;
            }
            Node::Element(el) if html::is_inline(&el.name) || el.name == "tspan" => {
                // an empty element is most likely an icon
                if el.children.is_empty() {
                    *space = false;
                }
                spaces(&mut el.children, space);
            }
            Node::Element(el) => {
                spaces(&mut el.children, &mut true);
                *space = true;
            }
            Node::Comment(_) => {}
        }
    }
}

/// The same from the end: spaces at the end of a line aren't shown.
fn spaces_at_end(nodes: &mut [Node], end: &mut bool) {
    for node in nodes.iter_mut().rev() {
        match node {
            Node::Text(text) => {
                if *end && text.ends_with(' ') {
                    text.pop();
                }
                *end &= text.is_empty();
            }
            Node::Element(el) if keeps_spaces(&el.name) => *end = el.name == "pre",
            Node::Element(el) if el.name == "br" => *end = true,
            Node::Element(el) if is_atomic(&el.name) => {
                spaces_at_end(&mut el.children, &mut true);
                *end = false;
            }
            Node::Element(el) if html::is_inline(&el.name) || el.name == "tspan" => {
                if el.children.is_empty() {
                    *end = false;
                }
                spaces_at_end(&mut el.children, end);
            }
            Node::Element(el) => {
                spaces_at_end(&mut el.children, &mut true);
                *end = true;
            }
            Node::Comment(_) => {}
        }
    }
}

/// Moves the spaces at the ends of inline elements out of them: `<a>Home </a>` is a link and a space.
fn spaces_outside(nodes: &mut Vec<Node>) {
    let mut out: Vec<Node> = vec![];
    for mut node in nodes.drain(..) {
        let (mut before, mut after) = (false, false);
        if let Node::Element(el) = &mut node
            && !keeps_spaces(&el.name)
        {
            spaces_outside(&mut el.children);
            if html::is_inline(&el.name) && !is_atomic(&el.name) {
                if let Some(Node::Text(text)) = el.children.first_mut()
                    && text.starts_with(' ')
                    && text != " "
                {
                    text.remove(0);
                    before = true;
                }
                if let Some(Node::Text(text)) = el.children.last_mut()
                    && text.ends_with(' ')
                    && text != " "
                {
                    text.pop();
                    after = true;
                }
            }
        }
        out.extend(before.then(|| Node::Text(" ".into())));
        out.push(node);
        out.extend(after.then(|| Node::Text(" ".into())));
    }
    *nodes = out;
}

/// Drops what's empty now, and joins text a comment had split. Where Hypra writes each child on a line of its own,
/// the line break is the space.
fn tidy(nodes: &mut Vec<Node>, code: bool) {
    let beside_text = |i: usize| {
        let text = |node: Option<&Node>| matches!(node, Some(Node::Text(text)) if !text.trim_matches(' ').is_empty());
        text(nodes.get(i + 1)) || text(i.checked_sub(1).and_then(|i| nodes.get(i)))
    };
    // a comment in a line of text would split it, like the ones React writes: `v<!-- -->4`
    let mut keep: Vec<bool> = vec![];
    for (i, node) in nodes.iter().enumerate() {
        keep.push(match node {
            Node::Text(text) => !text.is_empty(),
            Node::Comment(text) => !code && !is_conditional(text) && !beside_text(i),
            Node::Element(_) => true,
        });
    }
    let mut keep = keep.into_iter();
    nodes.retain(|_| keep.next().unwrap_or(true));
    if code {
        return;
    }
    let inline = nodes.iter().all(|n| matches!(n, Node::Comment(_)) || is_inline(n));
    if inline && nodes.iter().any(|n| matches!(n, Node::Text(text) if !text.trim_matches(' ').is_empty())) {
        nodes.retain(|n| !matches!(n, Node::Comment(_)));
    }
    let mut joined: Vec<Node> = vec![];
    for mut node in nodes.drain(..) {
        if let Node::Element(el) = &mut node {
            tidy(&mut el.children, keeps_spaces(&el.name));
        }
        match (joined.last_mut(), node) {
            (Some(Node::Text(before)), Node::Text(text)) => before.push_str(&text),
            (_, node) => joined.push(node),
        }
    }
    if !inline {
        let mut line: Vec<Node> = vec![];
        for node in std::mem::take(&mut joined) {
            if is_inline(&node) {
                line.push(node);
            } else {
                joined.extend(trimmed(std::mem::take(&mut line)));
                joined.push(node);
            }
        }
        joined.extend(trimmed(line));
    }
    *nodes = joined;
}

/// Text and inline elements between two blocks: Hypra writes them as one line, whose ends need no spaces. Without
/// text in it, each element gets a line of its own, and the line break is the space.
fn trimmed(mut line: Vec<Node>) -> Vec<Node> {
    let shown = |node: &Node| !matches!(node, Node::Text(text) if text.trim_matches(' ').is_empty());
    if !line.iter().any(|n| matches!(n, Node::Text(_)) && shown(n)) {
        line.retain(shown);
        return line;
    }
    if let Some(Node::Text(text)) = line.first_mut() {
        *text = text.trim_start_matches(' ').to_string();
    }
    if let Some(Node::Text(text)) = line.last_mut() {
        *text = text.trim_end_matches(' ').to_string();
    }
    line.retain(|n| !matches!(n, Node::Text(text) if text.is_empty()));
    line
}

/// Every run of whitespace as one space. A no-break space isn't whitespace here.
fn collapsed(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if !c.is_ascii_whitespace() {
            out.push(c);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out
}

/// A name Hypra reads without quotes.
fn is_word(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && !name.ends_with('-')
        && !name.contains("--")
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}

/// Text in quotes; braces that would read data are doubled.
fn quoted(text: &str) -> String {
    escaped(&braces(text))
}

fn braces(text: &str) -> String {
    match pieces(text, Braces::Doubled).as_slice() {
        [Piece::Text(same)] if same == text => text.to_string(),
        _ => text.replace('{', "{{").replace('}', "}}"),
    }
}

fn escaped(text: &str) -> String {
    let text = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{}\"", text.replace('\n', "\\n").replace('\t', "\\t"))
}

/// Text for a line at `depth`: over several lines between `"""` when it has them.
fn string(text: &str, depth: usize, code: bool) -> String {
    let written = if code { text.to_string() } else { braces(text) };
    let written = if code { undented(&written) } else { written };
    let fits = !written.lines().any(|line| line.trim_start().starts_with("\"\"\"")) && !written.contains('\r');
    if !written.trim_matches('\n').contains('\n') && !(code && written.contains(['\n', '"'])) || !fits {
        return escaped(&written);
    }
    let indent = "  ".repeat(depth + 1);
    let lines: Vec<String> =
        written.split('\n').map(|l| if l.is_empty() { String::new() } else { format!("{indent}{l}") }).collect();
    format!("\"\"\"\n{}\n{indent}\"\"\"", lines.join("\n"))
}

/// Code without the indentation it had in the HTML and the empty lines around it. Text in backticks can span lines,
/// so there every line stays as it is.
fn undented(code: &str) -> String {
    let code = code.trim_end().trim_start_matches(['\n', '\r']);
    let lines = || code.lines().filter(|l| !l.trim().is_empty());
    let first = lines().next().unwrap_or_default();
    let indent = &first[..first.len() - first.trim_start().len()];
    if code.contains('`') || !lines().all(|l| l.starts_with(indent)) {
        return code.to_string();
    }
    let undented: Vec<&str> = code.lines().map(|l| l.strip_prefix(indent).unwrap_or_default()).collect();
    undented.join("\n")
}
