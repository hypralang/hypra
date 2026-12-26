//! What a screen reader gets from an element: its name, whether it's hidden, and which ARIA there is.

use crate::parser::{Arg, Element, Item, Value, ValueKind, is_name};

/// Attributes that let a script write an element's name: Alpine.js and Vue.
const SCRIPTED_NAMES: &[&str] = &[
    "x-text",
    "x-html",
    "v-text",
    "v-html",
    ":aria-label",
    "x-bind:aria-label",
    "v-bind:aria-label",
    ":title",
    "x-bind:title",
    "v-bind:title",
];

fn fixed(v: &Value) -> Option<&str> {
    v.as_str().filter(|_| crate::check::static_text(v).is_some())
}

/// Text that isn't only spaces, or isn't known yet.
pub fn says_something(v: &Value) -> bool {
    match &v.kind {
        ValueKind::Bool(_) => false,
        _ => fixed(v).is_none_or(|text| !text.trim().is_empty()),
    }
}

/// Whether an attribute names the element. An empty one doesn't.
pub fn is_labelled(e: &Element) -> bool {
    ["aria-label", "aria-labelledby", "title"].iter().any(|a| e.arg(a).is_some_and(says_something))
        || e.args.iter().filter_map(Arg::name).any(|name| SCRIPTED_NAMES.contains(&name))
}

/// Whether an element has a name for screen readers: its text, a label, or content with text or a described image in
/// it. An icon alone, like a decorative image, names nothing, and neither does what's hidden from them.
pub fn has_name(e: &Element) -> bool {
    is_labelled(e) || e.value.as_ref().is_some_and(says_something) || any_names(&e.children)
}

fn any_names(items: &[Item]) -> bool {
    items.iter().any(|item| match item {
        Item::Text(v) => says_something(v),
        Item::Element(c) if c.name == "allow" => false,
        Item::Element(c) if is_hidden(c) => false,
        Item::Element(c) if c.name == "img" => {
            !c.flag("decorative") && (c.arg("alt").is_some_and(says_something) || is_labelled(c))
        }
        // a component or slot can bring text that isn't known here
        Item::Element(c) if is_name(&c.name) || c.name == "slot" => true,
        // their text is what they hold, not what they're called
        Item::Element(c) if matches!(c.name.as_str(), "select" | "textarea" | "input" | "script" | "style") => {
            is_labelled(c)
        }
        Item::Element(c) => has_name(c),
        Item::For(f) => any_names(&f.body),
        Item::If(c) => any_names(&c.then) || any_names(&c.otherwise),
        _ => true,
    })
}

/// Hidden from screen readers, with everything in it, also while it's shown.
pub fn is_silent(e: &Element) -> bool {
    e.flag("aria-hidden") || e.flag("inert") || e.arg("aria-hidden").and_then(fixed) == Some("true")
}

/// Hidden from everyone, until a script shows it.
pub fn is_unseen(e: &Element) -> bool {
    let style = e.arg("style").and_then(fixed).unwrap_or_default().to_ascii_lowercase().replace(' ', "");
    e.flag("hidden") || style.contains("display:none") || style.contains("visibility:hidden")
}

pub fn is_hidden(e: &Element) -> bool {
    is_silent(e) || is_unseen(e)
}

/// Rules about what a screen reader says, which don't matter for what it never gets to.
pub const SPOKEN: &[&str] = &[
    "A11Y-001", "A11Y-002", "A11Y-003", "A11Y-005", "A11Y-007", "A11Y-008", "A11Y-009", "A11Y-012", "A11Y-013",
    "A11Y-015", "A11Y-018", "A11Y-020",
];

/// Something the Tab key stops at.
pub fn takes_focus(e: &Element) -> bool {
    let tabindex = e.arg("tabindex").and_then(|v| match &v.kind {
        ValueKind::Num(n) | ValueKind::Str(n) => n.trim().parse::<i64>().ok(),
        _ => None,
    });
    match tabindex {
        Some(n) => n >= 0,
        None => is_control(e) && !e.flag("disabled"),
    }
}

/// A link, button or form control.
pub fn is_control(e: &Element) -> bool {
    match e.name.as_str() {
        "a" => e.main_or("href").is_some(),
        "button" | "select" | "textarea" => true,
        "input" => !e.arg("type").and_then(fixed).is_some_and(|t| t.eq_ignore_ascii_case("hidden")),
        _ => false,
    }
}

/// The first thing in a list that isn't an item: `ul { div { ... } }`.
pub fn not_an_item(items: &[Item]) -> Option<&Item> {
    items.iter().find_map(|item| match item {
        Item::Text(v) => says_something(v).then_some(item),
        Item::Element(e) => {
            let fits = matches!(e.name.as_str(), "li" | "script" | "template" | "allow" | "slot" | "raw")
                || is_name(&e.name)
                || e.name.contains('-')
                || is_hidden(e);
            (!fits).then_some(item)
        }
        Item::For(f) => not_an_item(&f.body),
        Item::If(c) => not_an_item(&c.then).or(not_an_item(&c.otherwise)),
        _ => None,
    })
}

/// The states and properties of WAI-ARIA 1.3.
#[rustfmt::skip]
pub const ATTRIBUTES: &[&str] = &[
    "aria-activedescendant", "aria-atomic", "aria-autocomplete", "aria-braillelabel", "aria-brailleroledescription",
    "aria-busy", "aria-checked", "aria-colcount", "aria-colindex", "aria-colindextext", "aria-colspan", "aria-controls",
    "aria-current", "aria-describedby", "aria-description", "aria-details", "aria-disabled", "aria-dropeffect",
    "aria-errormessage", "aria-expanded", "aria-flowto", "aria-grabbed", "aria-haspopup", "aria-hidden", "aria-invalid",
    "aria-keyshortcuts", "aria-label", "aria-labelledby", "aria-level", "aria-live", "aria-modal", "aria-multiline",
    "aria-multiselectable", "aria-orientation", "aria-owns", "aria-placeholder", "aria-posinset", "aria-pressed",
    "aria-readonly", "aria-relevant", "aria-required", "aria-roledescription", "aria-rowcount", "aria-rowindex",
    "aria-rowindextext", "aria-rowspan", "aria-selected", "aria-setsize", "aria-sort", "aria-valuemax", "aria-valuemin",
    "aria-valuenow", "aria-valuetext",
];

/// The roles of WAI-ARIA 1.3. Those for books and graphics start with `doc-` and `graphics-`.
#[rustfmt::skip]
pub const ROLES: &[&str] = &[
    "alert", "alertdialog", "application", "article", "banner", "blockquote", "button", "caption", "cell", "checkbox",
    "code", "columnheader", "combobox", "comment", "complementary", "contentinfo", "definition", "deletion", "dialog",
    "directory", "document", "emphasis", "feed", "figure", "form", "generic", "grid", "gridcell", "group", "heading",
    "image", "img", "insertion", "link", "list", "listbox", "listitem", "log", "main", "mark", "marquee", "math", "menu",
    "menubar", "menuitem", "menuitemcheckbox", "menuitemradio", "meter", "navigation", "none", "note", "option",
    "paragraph", "presentation", "progressbar", "radio", "radiogroup", "region", "row", "rowgroup", "rowheader",
    "scrollbar", "search", "searchbox", "sectionfooter", "sectionheader", "separator", "slider", "spinbutton", "status",
    "strong", "subscript", "suggestion", "superscript", "switch", "tab", "table", "tablist", "tabpanel", "term",
    "textbox", "time", "timer", "toolbar", "tooltip", "tree", "treegrid", "treeitem",
];

/// Whether a `role` has one that exists; a list of them falls back to the next.
pub fn is_role(role: &str) -> bool {
    role.split_whitespace().any(|r| {
        let r = r.to_ascii_lowercase();
        ROLES.contains(&r.as_str()) || r.starts_with("doc-") || r.starts_with("graphics-")
    })
}
