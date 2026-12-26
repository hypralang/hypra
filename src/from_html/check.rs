//! `hypra check index.html`: the mistakes in an HTML page, where they are in the HTML and in its words.

use super::{Note, convert};
use crate::diag::Diagnostic;
use crate::lexer::Pos;
use serde_json::json;

pub struct Checked {
    /// Each points into the HTML.
    pub diagnostics: Vec<Diagnostic>,
    /// What a browser has to repair.
    pub notes: Vec<Note>,
}

pub fn check(html: &str) -> Checked {
    let converted = convert(html);
    let found = crate::compile_with("page.hypra", &json!({}), &|_| Ok(converted.source.clone())).diagnostics;
    // Hypra writes a language itself, so only HTML can go without
    let unsaid = (converted.whole && !converted.has_lang).then(|| {
        let tag = converted.places.first().map(|(_, tag)| *tag).unwrap_or_default();
        let pos = Pos { file: 0, line: tag.line, col: tag.col };
        Diagnostic::warning("SEM-013", "page doesn't say its language", pos, tag.len.max(1))
            .help("add it to the html tag, like <html lang=\"en\">; screen readers pick their voice from it")
    });
    let mut diagnostics: Vec<Diagnostic> = found
        .into_iter()
        // a piece of a page has no title, description or h1 to look for
        .filter(|d| converted.whole || !d.code.starts_with("SEO-"))
        .map(|d| {
            let at = converted.places.partition_point(|(at, _)| *at <= (d.pos.line, d.pos.col));
            let tag = at.checked_sub(1).map(|i| converted.places[i].1).unwrap_or_default();
            let pos = Pos { file: 0, line: tag.line, col: tag.col };
            in_html_words(Diagnostic { pos, len: tag.len.max(1), ..d })
        })
        .collect();
    diagnostics.extend(unsaid);
    diagnostics.sort_by_key(|d| (d.pos.line, d.pos.col));
    let notes = converted.notes.into_iter().filter(|n| n.line > 0).collect();
    Checked { diagnostics, notes }
}

/// The compiler explains how to write a page in Hypra; here someone writes HTML.
fn in_html_words(mut d: Diagnostic) -> Diagnostic {
    let help = match d.code.as_str() {
        "A11Y-001" => "add alt=\"...\" that says what it shows, or alt=\"\" if it only decorates",
        "A11Y-002" => "put text in the link, or add aria-label=\"...\"",
        "A11Y-003" => "add <track kind=\"captions\" src=\"...\">; a video without sound takes muted instead",
        "A11Y-005" => "put text in the button, or add aria-label=\"...\" if it only has an icon",
        "A11Y-007" => "say what the link opens, e.g. \"Read the setup guide\"",
        "A11Y-009" => "describe it for screen readers, e.g. title=\"Map of our store\"",
        "A11Y-010" => "use tabindex=\"0\" to make it focusable, and order the page instead",
        "A11Y-011" => "add muted, or remove autoplay",
        "A11Y-012" => "add a role, e.g. role=\"group\", or use an element like <nav>, <section> or <button>",
        "A11Y-014" => {
            "use <button type=\"button\"> or a link; if it has to stay, add role=\"button\" and tabindex=\"0\", and handle Enter and Space"
        }
        "A11Y-015" => "add <label for=\"...\"> with the control's id, or aria-label=\"...\"",
        "A11Y-016" => "add tabindex=\"-1\", or remove aria-hidden",
        "A11Y-017" if d.message.contains("inside") => {
            "put it directly in a <ul> or <ol>, so screen readers say how many items there are"
        }
        "A11Y-017" => "put it in an <li>; screen readers count the items of a list",
        "FORM-003" => "add <button>Send</button>",
        "SEC-001" => "listen for the event in a script",
        "SEC-003" => "javascript:, vbscript: and data:text/html URLs run code; use a button and a script",
        "SEM-004" => "add src=\"...\"",
        "SEM-012" => "use each id once on a page",
        "SEO-001" if d.message.contains("description") => {
            d.message = "page has no description".into();
            "add <meta name=\"description\" content=\"...\"> to the head; search results and link previews show it"
        }
        "SEO-001" => {
            d.message = "page has no title".into();
            "add <title>...</title> to the head"
        }
        "SEO-004" => "add an <h1> with the page's main topic",
        "SEO-005" => "search engines need the full URL, e.g. href=\"https://example.com/page\"",
        _ => return d,
    };
    d.help = Some(help.into());
    d
}
