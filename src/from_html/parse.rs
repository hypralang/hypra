//! Reads HTML into a tree the way browsers do: tags may be left open, and mistakes are repaired. What had to be
//! repaired is noted, with its line.

use super::Note;
use super::entities::decoded;
use crate::html;

#[derive(Debug, Clone)]
pub enum Node {
    Element(Element),
    Text(String),
    Comment(String),
}

#[derive(Debug, Default, Clone)]
pub struct Element {
    pub name: String,
    /// Each attribute once, in order; `None` when it's written without a value.
    pub attrs: Vec<(String, Option<String>)>,
    pub children: Vec<Node>,
    /// Where its opening tag is in the HTML.
    pub tag: Tag,
    /// Its closing tag came while a block in it was open, so it ends with that block.
    pub ends: bool,
}

/// An opening tag's place in the HTML: its line and column, and its length on that line.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Tag {
    pub line: usize,
    pub col: usize,
    pub len: usize,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_deref().unwrap_or_default())
    }
}

/// Elements nested deeper than this stay on the last level, as in browsers.
const MAX_DEPTH: usize = 200;

/// Elements whose content is text up to their closing tag; in the last two, `&amp;` is a character.
const TEXT_ONLY: &[&str] = &["script", "style", "iframe", "noembed", "noframes", "xmp", "textarea", "title"];

/// Elements of older HTML without content or closing tag.
const OLD_VOID: &[&str] = &["basefont", "bgsound", "frame", "keygen", "param"];

/// Tags that end an open `<p>`.
#[rustfmt::skip]
const ENDS_P: &[&str] = &[
    "address", "article", "aside", "blockquote", "center", "details", "dialog", "dir", "div", "dl", "fieldset",
    "figcaption", "figure", "footer", "form", "h1", "h2", "h3", "h4", "h5", "h6", "header", "hgroup", "hr", "li",
    "dd", "dt", "main", "menu", "nav", "ol", "p", "pre", "search", "section", "summary", "table", "ul",
];

/// Tags inside `<head>`; any other starts the body.
const HEAD: &[&str] = &["base", "link", "meta", "noscript", "script", "style", "template", "title"];

/// Elements whose closing tag may be left out.
#[rustfmt::skip]
const OPTIONAL_END: &[&str] = &[
    "p", "li", "dt", "dd", "option", "optgroup", "tr", "td", "th", "thead", "tbody", "tfoot", "colgroup", "caption",
    "rt", "rp",
];

/// A closing tag in one of these can't close what's outside it.
const WALLS: &[&str] = &["td", "th", "caption", "table", "template", "object", "svg", "math"];

/// The page: what's on `<html>` and `<body>`, and what's in the head and the body.
#[derive(Default)]
pub struct Document {
    pub html: Element,
    pub head: Vec<Node>,
    pub body: Element,
    /// Has a doctype, `<html>`, `<head>`, `<body>` or `<title>`, so it isn't a piece of a page.
    pub whole: bool,
}

pub fn parse(source: &str, notes: &mut Vec<Note>) -> Document {
    let mut builder =
        Builder { doc: Document::default(), open: vec![], in_body: false, in_head: false, too_deep: false, notes };
    let mut rest = source;
    let (mut line, mut col) = (1, 1);
    while !rest.is_empty() {
        let before = rest;
        rest = builder.next(rest, line, col);
        let read = &before[..before.len() - rest.len()];
        line += read.matches('\n').count();
        col = match read.rsplit_once('\n') {
            Some((_, last)) => last.chars().count() + 1,
            None => col + read.chars().count(),
        };
    }
    while !builder.open.is_empty() {
        builder.close_last(true);
    }
    builder.doc
}

struct Builder<'n> {
    doc: Document,
    /// The elements still open, innermost last.
    open: Vec<Element>,
    in_head: bool,
    in_body: bool,
    too_deep: bool,
    notes: &'n mut Vec<Note>,
}

impl Builder<'_> {
    fn note(&mut self, line: usize, message: String) {
        self.notes.push(Note { line, message });
    }

    /// Reads one tag, comment or run of text at the start of `rest` and returns what follows it.
    fn next<'t>(&mut self, rest: &'t str, line: usize, col: usize) -> &'t str {
        let Some(tag) = rest.strip_prefix('<') else {
            let end = rest.find('<').unwrap_or(rest.len());
            self.text(&decoded(&rest[..end], false));
            return &rest[end..];
        };
        if let Some(comment) = tag.strip_prefix("!--") {
            // `<!-->` is a whole comment
            if let Some(after) = comment.strip_prefix('>').or(comment.strip_prefix("->")) {
                return after;
            }
            let (text, after) = comment.split_once("-->").unwrap_or((comment, ""));
            self.add(Node::Comment(text.to_string()));
            return after;
        }
        if let Some(text) = tag.strip_prefix("![CDATA[").filter(|_| self.is_foreign()) {
            let (text, after) = text.split_once("]]>").unwrap_or((text, ""));
            self.text(text);
            return after;
        }
        if tag.starts_with(['!', '?', '%']) {
            // PHP and templates have `>` in their code: `<?php foreach ($a as $k => $v): ?>`
            let end = match tag.as_bytes() {
                [b'%', ..] => "%>",
                [b'?', b'=' | b' ' | b'\n' | b'\r' | b'\t', ..] => "?>",
                _ if tag.get(..4).is_some_and(|t| t.eq_ignore_ascii_case("?php")) => "?>",
                _ => ">",
            };
            let (text, after) = tag.split_once(end).unwrap_or((tag, ""));
            if text.to_ascii_lowercase().starts_with("!doctype") {
                self.doc.whole = true;
            } else if !text.starts_with("?xml") {
                self.note(line, format!("`<{}>` isn't HTML, so it's left out", shortened(text)));
            }
            return after;
        }
        let (name, closing) = match tag.strip_prefix('/') {
            Some(name) => (name, true),
            None => (tag, false),
        };
        if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
            self.text("<");
            return tag;
        }
        let end = name.find(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | '>')).unwrap_or(name.len());
        let written = &name[..end];
        let (attrs, closed, after) = attributes(&name[end..]);
        let lower = written.to_ascii_lowercase();
        if closing {
            self.close(&lower, line);
            return after;
        }
        // names in an SVG keep their capitals: linearGradient
        let foreign = self.is_foreign();
        let name = if foreign && !html::is_foreign(&lower) { uncapitalized(written) } else { lower };
        let text_only = TEXT_ONLY.contains(&name.as_str()) && !(foreign && name == "title");
        let written_tag = &rest[..rest.len() - after.len()];
        let len = written_tag.lines().next().unwrap_or_default().chars().count();
        let mut el = Element { name, attrs: vec![], children: vec![], tag: Tag { line, col, len }, ends: false };
        for (key, value) in attrs {
            let key = if foreign || html::is_foreign(&el.name) { key } else { key.to_ascii_lowercase() };
            match el.attrs.iter().any(|(k, _)| *k == key) {
                true => self.note(line, format!("`<{written}>` has `{key}` twice; browsers use the first")),
                false => el.attrs.push((key, value)),
            }
        }
        if !text_only || (foreign && closed) {
            let void = html::is_void(&el.name) || OLD_VOID.contains(&el.name.as_str()) || (foreign && closed);
            if closed && !void && !html::is_foreign(&el.name) {
                self.note(
                    line,
                    format!("`<{written}/>` doesn't close itself in HTML; browsers read it as `<{written}>`"),
                );
            }
            self.start(el, void || (closed && !foreign && matches!(written, "svg" | "math")));
            return after;
        }
        let end = closing_tag(after, &el.name).unwrap_or(after.len());
        let content = after[..end].replace("\r\n", "\n");
        let content = match el.name.as_str() {
            "title" => decoded(&content, false),
            // the line break after the tag isn't part of the text
            "textarea" => decoded(content.strip_prefix('\n').unwrap_or(&content), false),
            _ => content,
        };
        if !content.is_empty() {
            el.children.push(Node::Text(content));
        }
        self.start(el, true);
        after[end..].split_once('>').map_or("", |(_, after)| after)
    }

    fn is_foreign(&self) -> bool {
        let inner = self.open.iter().rev().find(|e| html::is_foreign(&e.name) || e.name == "foreignObject");
        inner.is_some_and(|e| e.name != "foreignObject")
    }

    fn text(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n");
        // the line break after `<pre>` isn't part of the text
        let first_in_pre = self.open.last().is_some_and(|e| e.name == "pre" && e.children.is_empty());
        let text = if first_in_pre { text.strip_prefix('\n').unwrap_or(&text) } else { &text };
        if text.is_empty() {
            return;
        }
        if self.open.is_empty() && !text.trim().is_empty() {
            self.in_body = true;
        }
        self.add(Node::Text(text.to_string()));
    }

    fn add(&mut self, node: Node) {
        let children = match self.open.last_mut() {
            Some(parent) => &mut parent.children,
            None if self.in_body => &mut self.doc.body.children,
            None => &mut self.doc.head,
        };
        match (children.last_mut(), node) {
            (Some(Node::Text(before)), Node::Text(text)) => before.push_str(&text),
            (_, node) => children.push(node),
        }
    }

    fn start(&mut self, el: Element, complete: bool) {
        let name = el.name.as_str();
        if matches!(name, "html" | "head" | "body") {
            self.doc.whole = true;
            self.in_head = name == "head";
            self.in_body |= name == "body";
            let target = match name {
                "html" => &mut self.doc.html,
                "body" => &mut self.doc.body,
                _ => return,
            };
            if target.tag.line == 0 {
                target.tag = el.tag;
            }
            for (key, value) in el.attrs {
                if !target.attrs.iter().any(|(k, _)| *k == key) {
                    target.attrs.push((key, value));
                }
            }
            return;
        }
        if self.open.is_empty() && !self.in_body {
            self.doc.whole |= name == "title";
            self.in_body = !HEAD.contains(&name);
        }
        self.end_implied(name);
        if name == "form" && self.open.iter().any(|e| e.name == "form") {
            self.note(el.tag.line, "a form inside a form isn't possible; browsers leave its tag out".into());
            return;
        }
        if name == "a" && self.within("a") {
            self.note(el.tag.line, "a link inside a link isn't possible; browsers end the first one here".into());
            self.close_to("a");
        }
        if complete {
            return self.add(Node::Element(el));
        }
        if self.open.len() >= MAX_DEPTH {
            if !std::mem::replace(&mut self.too_deep, true) {
                self.note(
                    el.tag.line,
                    format!("elements are nested more than {MAX_DEPTH} levels deep, so the rest is flat"),
                );
            }
            return self.add(Node::Element(el));
        }
        self.open.push(el);
    }

    /// Whether `name` is open, with no wall in between; nor a button, which has paragraphs and links of its own.
    fn within(&self, name: &str) -> bool {
        let inner =
            self.open.iter().rev().find(|e| e.name == name || e.name == "button" || WALLS.contains(&e.name.as_str()));
        inner.is_some_and(|e| e.name == name)
    }

    /// Ends the elements that a new `name` ends by itself: `<li>` ends the item before it.
    fn end_implied(&mut self, name: &str) {
        let ends: &[&str] = match name {
            "li" => &["li"],
            "dt" | "dd" => &["dt", "dd"],
            "option" => &["option"],
            "optgroup" => &["option", "optgroup"],
            "td" | "th" => &["td", "th", "caption", "colgroup"],
            "tr" => &["tr", "td", "th", "caption", "colgroup"],
            "thead" | "tbody" | "tfoot" => &["thead", "tbody", "tfoot", "tr", "td", "th", "caption", "colgroup"],
            "rt" | "rp" => &["rt", "rp"],
            _ => &[],
        };
        let list = matches!(name, "li" | "dt" | "dd");
        for end in ends {
            let at = self.open.iter().rposition(|e| e.name == *end);
            let Some(at) = at else { continue };
            // an inner list or table has items of its own
            let own = self.open[at + 1..].iter().any(|e| {
                matches!(e.name.as_str(), "table" | "template" | "select")
                    || (list && matches!(e.name.as_str(), "ul" | "ol" | "menu" | "dl"))
            });
            if !own {
                self.close_to(end);
            }
        }
        if ENDS_P.contains(&name) && self.within("p") {
            self.close_to("p");
        }
    }

    fn close(&mut self, name: &str, line: usize) {
        match name {
            "head" => self.in_head = false,
            "body" | "html" => {}
            _ if html::is_void(name) => {}
            _ => {
                // the closing tag of any heading ends the one that's open; names in an SVG have capitals
                let same = |e: &Element| e.name.eq_ignore_ascii_case(name) || (is_heading(name) && is_heading(&e.name));
                let Some(at) = self.open.iter().rposition(same) else {
                    self.note(line, format!("`</{name}>` closes nothing"));
                    return;
                };
                if is_heading(name) && self.open[at].name != name {
                    self.note(line, format!("`</{name}>` closes an `<{}>`", self.open[at].name));
                }
                let outside =
                    !WALLS.contains(&name) && self.open[at + 1..].iter().any(|e| WALLS.contains(&e.name.as_str()));
                // `<b><div>x</b>` leaves the div open
                let inline =
                    html::is_inline(name) && self.open[at + 1..].iter().any(|e| ENDS_P.contains(&e.name.as_str()));
                self.open[at].ends |= inline && !outside;
                if outside || inline {
                    let inner = self.open.last().map(|e| e.name.clone()).unwrap_or_default();
                    self.note(line, format!("`</{name}>` comes before `</{inner}>`, which was opened inside it"));
                    return;
                }
                while self.open.len() > at + 1 {
                    self.close_last(true);
                }
                self.close_last(false);
            }
        }
    }

    /// Closes the innermost `name` and all that's open inside it.
    fn close_to(&mut self, name: &str) {
        while self.close_last(true).is_some_and(|closed| closed != name) {}
    }

    /// Closes the innermost open element; `forgotten` when its own closing tag is missing.
    fn close_last(&mut self, forgotten: bool) -> Option<String> {
        let el = self.open.pop()?;
        let name = el.name.clone();
        if forgotten && !OPTIONAL_END.contains(&name.as_str()) {
            self.note(el.tag.line, format!("`<{name}>` is never closed"));
        }
        self.add(Node::Element(el));
        while let Some(el) = self.open.pop_if(|e| e.ends) {
            self.add(Node::Element(el));
        }
        Some(name)
    }
}

fn is_heading(name: &str) -> bool {
    matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
}

/// Where `</name>` starts, in any case.
fn closing_tag(text: &str, name: &str) -> Option<usize> {
    let ends = |rest: &str| rest.starts_with(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/'));
    text.match_indices("</").map(|(i, _)| i).find(|i| {
        let after = &text[i + 2..];
        after.get(..name.len()).is_some_and(|n| n.eq_ignore_ascii_case(name)) && ends(&after[name.len()..])
    })
}

type Attributes = Vec<(String, Option<String>)>;

/// The attributes of a tag, whether it ends in `/>`, and what follows it.
fn attributes(text: &str) -> (Attributes, bool, &str) {
    let mut attrs = vec![];
    let mut rest = text;
    loop {
        let trimmed = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        let closed = rest[..rest.len() - trimmed.len()].ends_with('/');
        rest = trimmed;
        if rest.is_empty() {
            return (attrs, closed, rest);
        }
        if let Some(after) = rest.strip_prefix('>') {
            return (attrs, closed, after);
        }
        // the first character always belongs to the name, so every round moves on
        let first = rest.chars().next().map_or(0, char::len_utf8);
        let end = rest[first..].find(|c: char| c.is_ascii_whitespace() || matches!(c, '=' | '>' | '/'));
        let (name, after) = rest.split_at(end.map_or(rest.len(), |i| i + first));
        rest = after;
        let mut value = None;
        if let Some(after) = rest.trim_ascii_start().strip_prefix('=') {
            let after = after.trim_ascii_start();
            let (text, following) = match after.chars().next().filter(|c| matches!(c, '"' | '\'')) {
                Some(quote) => after[1..].split_once(quote).unwrap_or((&after[1..], "")),
                None => {
                    after.split_at(after.find(|c: char| c.is_ascii_whitespace() || c == '>').unwrap_or(after.len()))
                }
            };
            value = Some(decoded(&text.replace("\r\n", "\n"), true));
            rest = following;
        }
        attrs.push((name.to_string(), value));
    }
}

/// An SVG name as written; one that starts with a capital would be a component in Hypra.
fn uncapitalized(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map(|c| c.to_ascii_lowercase()).into_iter().chain(chars).collect()
}

fn shortened(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default();
    if line.chars().count() <= 30 { line.to_string() } else { line.chars().take(30).chain(['…']).collect() }
}
