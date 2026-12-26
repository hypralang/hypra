//! What a site's pages read: the files in `data/`. `data/team.json` is the data `team`; a folder is a list, so
//! `data/posts/` with a Markdown file per post is `posts`. Markdown is checked like a page: an image needs alt text.

use super::links::tags;
use super::{Message, shown};
use crate::diag::Diagnostic;
use crate::ir::display;
use crate::lexer::Pos;
use crate::parser::is_data_name;
use pulldown_cmark::{CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd, html::push_html};
use serde_json::{Map, Value as Json, json};
use std::fs;
use std::path::{Path, PathBuf};

/// A name pages can read data by: `team`, `open_jobs`.
pub fn is_name(name: &str) -> bool {
    is_data_name(name) && !name.contains('.') && name.starts_with(|c: char| c.is_ascii_lowercase())
}

/// A date as `2026-12-26`, which sorts and is what sitemaps and feeds take.
pub fn is_date(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    let number = |i: usize, digits: usize| {
        parts.get(i).filter(|p| p.len() == digits && p.bytes().all(|b| b.is_ascii_digit())).and_then(|p| p.parse().ok())
    };
    let (Some(year), Some(month), Some(day)): (Option<u32>, Option<u32>, Option<u32>) =
        (number(0, 4), number(1, 2), number(2, 2))
    else {
        return false;
    };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return false,
    };
    parts.len() == 3 && (1..=days).contains(&day)
}

/// All data of the site in `root`, by name. Problems are added to `messages`.
pub fn load(root: &Path, drafts: bool, messages: &mut Vec<Message>) -> Map<String, Json> {
    let mut data = Map::new();
    for path in entries(&root.join("data"), messages) {
        let (name, kind) = parts(&path);
        let value = if path.is_dir() {
            list(&path, drafts, messages)
        } else if matches!(kind.as_str(), "json" | "md") {
            match item(&path, &kind, messages) {
                // a list in one file has drafts and slugs like one in a folder
                Some(Json::Array(mut items)) => {
                    for fields in items.iter_mut().filter_map(Json::as_object_mut) {
                        slug_as_text(fields);
                    }
                    items.retain(|item| {
                        !item.as_object().is_some_and(|fields| is_draft(fields, &path, messages)) || drafts
                    });
                    Json::Array(items)
                }
                Some(value) => value,
                None => continue,
            }
        } else {
            messages.push(Message::error(
                format!("data can't be a .{kind} file"),
                shown(&path),
                "use .json or .md; files to publish as they are go in public/",
            ));
            continue;
        };
        if !is_name(&name) || name == "path" {
            messages.push(Message::error(
                format!("`{name}` can't be the name of data"),
                shown(&path),
                "start with a lowercase letter, then letters, digits and underscores; `path` is the page's own address",
            ));
        } else if data.insert(name.clone(), value).is_some() {
            messages.push(Message::error(
                format!("the data `{name}` is there twice"),
                shown(&path),
                "keep one of them",
            ));
        }
    }
    data
}

/// `slug: 2024` is the address `2024`, though it reads as a number.
fn slug_as_text(fields: &mut Map<String, Json>) {
    if let Some(slug) = fields.get_mut("slug").filter(|slug| slug.is_number()) {
        *slug = json!(display(slug));
    }
}

/// Whether an item is a draft. Anything but true or false is an error: guessing could publish it.
fn is_draft(fields: &Map<String, Json>, path: &Path, messages: &mut Vec<Message>) -> bool {
    match fields.get("draft") {
        None | Some(Json::Null) => false,
        Some(Json::Bool(draft)) => *draft,
        Some(other) => {
            let message = format!("`draft` is {other}, which is neither true nor false");
            messages.push(Message::error(message, shown(path), "write draft: true, or leave it out"));
            true
        }
    }
}

/// A folder's files and subfolders in order, without hidden ones; no folder is no files.
fn entries(folder: &Path, messages: &mut Vec<Message>) -> Vec<PathBuf> {
    if !folder.exists() {
        return vec![];
    }
    let read = fs::read_dir(folder).and_then(|dir| dir.map(|e| e.map(|e| e.path())).collect::<Result<Vec<_>, _>>());
    let mut found = read.unwrap_or_else(|e| {
        messages.push(Message::error(format!("can't read the folder: {e}"), shown(folder), "check its permissions"));
        vec![]
    });
    found.retain(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')));
    found.sort();
    found
}

/// A file's name without its extension, and the extension.
fn parts(path: &Path) -> (String, String) {
    let text = |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    if path.is_dir() {
        (text(path.file_name()), String::new())
    } else {
        (text(path.file_stem()), text(path.extension()))
    }
}

/// A folder of files as a list: by their `order` when all have one, or the newest first when all have a date, else in
/// the order of their names. An item without a field that another one has gets it empty, so pages can ask `if post.image`.
fn list(folder: &Path, drafts: bool, messages: &mut Vec<Message>) -> Json {
    let mut items: Vec<Map<String, Json>> = vec![];
    let mut names: Vec<String> = vec![];
    for path in entries(folder, messages) {
        let (name, kind) = parts(&path);
        if path.is_dir() || !matches!(kind.as_str(), "json" | "md") {
            messages.push(Message::error(
                "a list is a folder of .md and .json files",
                shown(&path),
                "files to publish as they are, like images, go in public/",
            ));
            continue;
        }
        let Some(value) = item(&path, &kind, messages) else { continue };
        let Json::Object(mut fields) = value else {
            messages.push(Message::error(
                "an item of a list is an object",
                shown(&path),
                "write { \"title\": \"...\" }",
            ));
            continue;
        };
        slug_as_text(&mut fields);
        if let Some(date) = fields.get("date").filter(|d| !d.is_null() && !d.as_str().is_some_and(is_date)) {
            messages.push(Message::error(format!("{date} isn't a date"), shown(&path), "write it like 2026-12-26"));
        }
        // a draft's fields count too, so a page that works in the preview works when the draft is left out
        for name in fields.keys() {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        if is_draft(&fields, &path, messages) && !drafts {
            continue;
        }
        fields.entry("slug").or_insert_with(|| json!(name));
        if items.iter().any(|other| other["slug"] == fields["slug"]) {
            messages.push(Message::error(
                format!("another item has the slug {}", fields["slug"]),
                shown(&path),
                "rename the file, or give it a `slug` of its own",
            ));
            continue;
        }
        items.push(fields);
    }
    for item in &mut items {
        for name in &names {
            item.entry(name).or_insert(Json::Null);
        }
    }
    let date = |item: &Map<String, Json>| item.get("date").and_then(Json::as_str).unwrap_or_default().to_string();
    let order = |item: &Map<String, Json>| item.get("order").and_then(Json::as_f64);
    if items.iter().all(|item| order(item).is_some()) {
        items.sort_by(|a, b| order(a).partial_cmp(&order(b)).unwrap_or(std::cmp::Ordering::Equal));
    } else if items.iter().all(|item| is_date(&date(item))) {
        items.sort_by_key(|item| std::cmp::Reverse(date(item)));
    }
    Json::Array(items.into_iter().map(Json::Object).collect())
}

/// One file of data; `None` when it can't be read, which is reported.
fn item(path: &Path, kind: &str, messages: &mut Vec<Message>) -> Option<Json> {
    let file = shown(path);
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            messages.push(Message::error(format!("can't read the file: {e}"), file, "it has to be UTF-8 text"));
            return None;
        }
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if kind == "md" {
        return document(text, &file, messages);
    }
    match serde_json::from_str(text) {
        Ok(value) => Some(value),
        Err(e) => {
            let at = format!("{file}:{}:{}", e.line(), e.column());
            messages.push(Message::error(format!("this isn't valid JSON: {e}"), at, "fix the JSON at this place"));
            None
        }
    }
}

/// A Markdown file: the fields between its `---` lines, and its text as `html` and `markdown`.
fn document(text: &str, file: &str, messages: &mut Vec<Message>) -> Option<Json> {
    let text = text.replace("\r\n", "\n");
    let mut fields = Map::new();
    let mut body = 0;
    if text.starts_with("---\n") {
        let Some(end) = text[3..]
            .find("\n---")
            .map(|i| i + 3)
            .filter(|end| text[end + 4..].is_empty() || text[end + 4..].starts_with('\n'))
        else {
            let help = "end the fields at the top with a line of ---";
            messages.push(Message::error("the `---` on the first line is never closed", format!("{file}:1"), help));
            return None;
        };
        body = (end + 5).min(text.len());
        fields = match front_matter(&text[4..=end]) {
            Ok(fields) => fields,
            Err((line, message, help)) => {
                messages.push(Message::error(message, format!("{file}:{}", line + 1), help));
                return None;
            }
        };
    }
    let (html, found) = render(&text, body);
    messages.extend(found.iter().map(|d| Message::diagnostic(d, file, &text)));
    fields.insert("html".into(), json!(html));
    fields.insert("markdown".into(), json!(text[body..].trim()));
    Some(Json::Object(fields))
}

/// `name: value` lines, as every tool that reads front matter understands them: text, numbers, true and false,
/// and lists as `[a, b]` or `- a` lines. An error is the line, counted from 1, what's wrong and how to fix it.
fn front_matter(text: &str) -> Result<Map<String, Json>, (usize, String, String)> {
    let mut fields = Map::new();
    let mut open: Option<String> = None;
    for (i, line) in text.lines().enumerate() {
        let wrong = |message: String, help: &str| (i + 1, message, help.to_string());
        let written = line.trim();
        if written.is_empty() || written.starts_with('#') {
            continue;
        }
        if let Some(item) = written.strip_prefix("- ") {
            let Some(name) = &open else {
                return Err(wrong("this list has no name".into(), "write the name on the line above: tags:"));
            };
            let value = scalar(item.trim()).map_err(|m| wrong(m, "put the text in \"quotes\""))?;
            match fields.get_mut(name) {
                Some(Json::Array(items)) => items.push(value),
                _ => {
                    fields.insert(name.clone(), json!([value]));
                }
            }
            continue;
        }
        if line.starts_with([' ', '\t']) {
            return Err(wrong(
                "fields inside fields aren't supported here".into(),
                "keep front matter flat, or use a .json file for nested data",
            ));
        }
        let Some((name, value)) = written.split_once(':') else {
            return Err(wrong(format!("`{written}` has no name"), "write name: value"));
        };
        let (name, value) = (name.trim_end(), value.trim());
        if !is_name(name) || matches!(name, "html" | "markdown" | "url") {
            return Err(wrong(
                format!("`{name}` can't be the name of a field"),
                "use a lowercase letter, then letters, digits and underscores; html, markdown and url are filled in",
            ));
        }
        if fields.contains_key(name) {
            return Err(wrong(format!("`{name}` is there twice"), "keep one of them"));
        }
        open = value.is_empty().then(|| name.to_string());
        let value = match value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            Some(inside) => {
                split_list(inside).iter().map(|v| scalar(v)).collect::<Result<Vec<_>, _>>().map(Json::Array)
            }
            None => scalar(value),
        };
        let value = value.map_err(|m| wrong(m, "put the text in \"quotes\", on one line"))?;
        if name == "date" && !value.as_str().is_some_and(is_date) {
            return Err(wrong("this isn't a date".into(), "write it like 2026-12-26"));
        }
        fields.insert(name.to_string(), value);
    }
    Ok(fields)
}

/// Splits `a, "b, c"` at the commas outside quotes.
fn split_list(text: &str) -> Vec<String> {
    let mut items = vec![String::new()];
    let mut quote = None;
    let mut escaped = false;
    for c in text.chars() {
        let last = items.last_mut().expect("starts with one");
        match (c, quote) {
            (',', None) => {
                items.push(String::new());
                continue;
            }
            // a quote opens only at the start of an item, so `it's` is text
            ('"' | '\'', None) if last.trim().is_empty() => quote = Some(c),
            (c, Some(q)) if c == q && !escaped => quote = None,
            _ => {}
        }
        escaped = c == '\\' && !escaped && quote == Some('"');
        last.push(c);
    }
    items.iter().map(|i| i.trim().to_string()).filter(|i| !i.is_empty()).collect()
}

fn scalar(text: &str) -> Result<Json, String> {
    match text.chars().next() {
        None => return Ok(Json::Null),
        Some('"') => return serde_json::from_str(text).map_err(|_| format!("`{text}` isn't closed text")),
        Some('\'') if text.len() > 1 && text.ends_with('\'') => {
            return Ok(json!(text[1..text.len() - 1].replace("''", "'")));
        }
        Some('\'' | '|' | '>' | '&' | '*' | '{' | '[' | '!' | '%' | '@' | '`') => {
            return Err(format!("`{text}` starts with a character that has a meaning in YAML"));
        }
        _ => {}
    }
    // a comment after a value
    let text = text.split_once(" #").map_or(text, |(value, _)| value.trim_end());
    Ok(match text {
        "true" | "True" | "TRUE" => json!(true),
        "false" | "False" | "FALSE" => json!(false),
        "null" | "~" => Json::Null,
        // a number stays one only if it prints the way it's written, so 007 and 1.50 are text
        _ => match serde_json::from_str::<Json>(text) {
            Ok(n) if n.is_number() && display(&n) == text => n,
            _ => json!(text),
        },
    })
}

/// Markdown as HTML, with ids on headings to link to, and what's wrong with it. The Markdown starts at `body`.
fn render(text: &str, body: usize) -> (String, Vec<Diagnostic>) {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_SMART_PUNCTUATION;
    let mut events: Vec<(Event, std::ops::Range<usize>)> =
        Parser::new_ext(&text[body..], options).into_offset_iter().collect();
    let mut found = vec![];
    let mut ids: Vec<String> = vec![];
    // the page's own h1 comes before its text
    let mut level = 1;
    for i in 0..events.len() {
        let place = |range: &std::ops::Range<usize>| {
            let start = body + range.start;
            let line_start = text[..start].rfind('\n').map_or(0, |n| n + 1);
            let line = text[..start].matches('\n').count() + 1;
            let end = text[start..body + range.end].lines().next().unwrap_or_default();
            (Pos { file: 0, line, col: text[line_start..start].chars().count() + 1 }, end.chars().count())
        };
        let (event, range) = &events[i];
        match event {
            Event::Start(Tag::Image { .. }) => {
                let alt = inside(&events[i + 1..], |e| matches!(e, TagEnd::Image));
                if alt.trim().is_empty() {
                    let (pos, len) = place(range);
                    let help = "describe it between the brackets: ![What the image shows](/photo.jpg)";
                    found.push(Diagnostic::error("A11Y-001", "image has no alt text", pos, len).help(help));
                }
            }
            Event::Start(Tag::Link { .. }) => {
                let name = inside(&events[i + 1..], |e| matches!(e, TagEnd::Link));
                if name.trim().is_empty() {
                    let (pos, len) = place(range);
                    let help = "say where it goes between the brackets: [Our prices](/prices/)";
                    found.push(Diagnostic::error("A11Y-002", "link has no text", pos, len).help(help));
                }
            }
            Event::Start(Tag::Heading { level: written, .. }) => {
                let (pos, len) = place(range);
                let written = *written as usize;
                if written == HeadingLevel::H1 as usize {
                    let help = "the page's title is its h1, so headings in the text start at ##";
                    found.push(Diagnostic::error("SEO-003", "more than one h1", pos, len).help(help));
                } else if written > level + 1 {
                    let message = format!("heading level skipped: h{written} after h{level}");
                    let help = format!("use {} here", "#".repeat(level + 1));
                    found.push(Diagnostic::warning("A11Y-006", message, pos, len).help(help));
                }
                level = written;
                let title = inside(&events[i + 1..], |e| matches!(e, TagEnd::Heading(_)));
                let base = anchor(&title);
                let mut id = base.clone();
                let mut n = 1;
                while ids.contains(&id) {
                    n += 1;
                    id = format!("{base}-{n}");
                }
                ids.push(id.clone());
                if let Event::Start(Tag::Heading { id: slot, .. }) = &mut events[i].0 {
                    *slot = Some(CowStr::from(id));
                }
            }
            _ => {}
        }
    }
    let mut html = String::new();
    push_html(&mut html, events.into_iter().map(|(event, _)| event));
    (html, found)
}

/// The text of the events up to the end of the element they're in.
fn inside(events: &[(Event, std::ops::Range<usize>)], ends: impl Fn(&TagEnd) -> bool) -> String {
    let mut text = String::new();
    for (event, _) in events {
        match event {
            Event::End(end) if ends(end) => break,
            Event::Text(t) | Event::Code(t) => text.push_str(t),
            Event::SoftBreak | Event::HardBreak => text.push(' '),
            // an image or icon written in HTML names itself
            Event::InlineHtml(html) => {
                for tag in tags(html) {
                    text.push_str(tag.attr("aria-label").or(tag.attr("alt")).unwrap_or_default());
                }
            }
            _ => {}
        }
    }
    text
}

/// An id for a heading: "What's new?" is `whats-new`.
fn anchor(title: &str) -> String {
    let mut out = String::new();
    for c in title.to_lowercase().chars() {
        if c.is_alphanumeric() || c == '_' {
            out.push(c);
        } else if (c.is_whitespace() || c == '-') && !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() { "section".to_string() } else { out.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_matter_reads_what_people_write() {
        let text = "title: Bread: a start # really\ncount: 3\nprice: 1.50\nzip: 007\ndate: 2026-12-26\ndone: true\n\
                    tags: [flour, \"salt, fine\", it's]\nsteps:\n  - Mix\n  - Bake\nquote: 'it''s'\nempty:\n";
        let fields = front_matter(text).unwrap();
        assert_eq!(
            Json::Object(fields),
            json!({
                "title": "Bread: a start", "count": 3, "price": "1.50", "zip": "007", "date": "2026-12-26",
                "done": true, "tags": ["flour", "salt, fine", "it's"], "steps": ["Mix", "Bake"], "quote": "it's",
                "empty": null
            })
        );
    }

    #[test]
    fn front_matter_mistakes_say_their_line() {
        for (text, line, message) in [
            ("title: A\nnested:\n  a: 1\n", 3, "fields inside fields"),
            ("title: A\ntitle: B\n", 2, "there twice"),
            ("just text\n", 1, "has no name"),
            ("- a\n", 1, "has no name"),
            ("text: |\n", 1, "a meaning in YAML"),
            ("date: 26.12.2026\n", 1, "isn't a date"),
            ("html: x\n", 1, "can't be the name"),
            ("title: \"open\n", 1, "isn't closed"),
        ] {
            let (found, said, _) = front_matter(text).unwrap_err();
            assert!(found == line && said.contains(message), "{text}: {found} {said}");
        }
    }

    #[test]
    fn dates_are_real_days() {
        for date in ["2026-12-26", "2024-02-29", "2000-02-29"] {
            assert!(is_date(date), "{date}");
        }
        for date in ["2026-02-29", "1900-02-29", "2026-13-01", "2026-1-1", "2026-04-31", "2026-01-00", "+026-01-01", ""]
        {
            assert!(!is_date(date), "{date}");
        }
    }

    #[test]
    fn markdown_is_checked_at_its_place_in_the_file() {
        let text = "---\ntitle: A\n---\n\nText ![](/a.jpg)\n\n#### Deep\n\n# Top\n\n[](/x)\n";
        let (_, found) = render(text, 17);
        let at: Vec<(&str, usize, usize)> = found.iter().map(|d| (d.code.as_str(), d.pos.line, d.pos.col)).collect();
        assert_eq!(at, [("A11Y-001", 5, 6), ("A11Y-006", 7, 1), ("SEO-003", 9, 1), ("A11Y-002", 11, 1)]);
    }

    #[test]
    fn headings_get_their_own_ids() {
        let (html, _) = render("## What's new?\n\n## What's new?\n\n## ???\n", 0);
        for id in ["whats-new", "whats-new-2", "section"] {
            assert!(html.contains(&format!("id=\"{id}\"")), "{html}");
        }
    }
}
