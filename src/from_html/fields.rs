//! `hypra from-html --fields`: a label and its input as one `field`, where nothing on the page gets lost.

use super::parse::{Element, Node, Tag};
use super::{Note, collapsed, is_number, is_word, quoted};

/// What a `field` is written with: its type, which isn't text. Attributes of HTML can't have a space in their name.
pub const TYPE: &str = "field type";

/// Turns the labels and inputs of every form into fields.
pub fn convert(nodes: &mut Vec<Node>, notes: &mut Vec<Note>) {
    for node in nodes {
        let Node::Element(el) = node else { continue };
        if el.name != "form" || el.attr("method").is_some_and(|m| m.eq_ignore_ascii_case("dialog")) {
            convert(&mut el.children, notes);
            continue;
        }
        let before = notes.len();
        let files = el.attr("enctype").is_some_and(|e| e.eq_ignore_ascii_case("multipart/form-data"));
        let found = in_form(&mut el.children, files, notes);
        // Hypra writes it for a form with a file field
        if files && has_file(&el.children) {
            el.attrs.retain(|(name, _)| name != "enctype");
        }
        if found && el.attr("name").is_none() {
            // agents call a form by its name: `/newsletter` is `newsletter`
            let path = el.attr("action").unwrap_or_default().split(['?', '#']).next().unwrap_or_default();
            let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
            let name = name.split('.').next().unwrap_or_default().to_string();
            if is_word(&name) {
                el.attrs.push(("name".into(), Some(name)));
            }
        }
        notes[before..].sort_by_key(|n| n.line);
    }
}

/// Whether any label and input in here became a field.
fn in_form(nodes: &mut Vec<Node>, files: bool, notes: &mut Vec<Note>) -> bool {
    let mut found = false;
    let mut out: Vec<Node> = vec![];
    let mut rest = std::mem::take(nodes).into_iter().peekable();
    while let Some(node) = rest.next() {
        let Node::Element(mut el) = node else {
            out.push(node);
            continue;
        };
        if el.name != "label" {
            found |= in_form(&mut el.children, files, notes);
            out.push(Node::Element(el));
            continue;
        }
        // `<label>Email <input></label>`
        if let Some((text, control)) = wrapped(&el) {
            let field = field(&el, &text, control, files, notes);
            found |= field.is_some();
            out.push(Node::Element(field.unwrap_or(el)));
            continue;
        }
        // `<label for="email">Email</label> <input id="email">`
        let space = matches!(rest.peek(), Some(Node::Text(text)) if trimmed(text).is_empty());
        let space = if space { rest.next() } else { None };
        let control = match rest.peek() {
            Some(Node::Element(c)) if is_control(c) && c.attr("id").is_some() && c.attr("id") == el.attr("for") => c,
            _ => {
                out.push(Node::Element(el));
                out.extend(space);
                continue;
            }
        };
        let field = only_text(&el.children).and_then(|text| field(&el, &text, control, files, notes));
        match field {
            Some(field) => {
                found = true;
                rest.next();
                out.push(Node::Element(field));
            }
            None => {
                out.push(Node::Element(el));
                out.extend(space);
                out.extend(rest.next());
            }
        }
    }
    *nodes = out;
    found
}

/// Without the spaces around it, except those that don't break, which are part of the text.
fn trimmed(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_ascii_whitespace())
}

fn has_file(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| {
        matches!(node, Node::Element(el) if (el.name == "field" && el.attr(TYPE) == Some("File")) || has_file(&el.children))
    })
}

fn is_control(el: &Element) -> bool {
    matches!(el.name.as_str(), "input" | "select" | "textarea")
}

fn only_text(nodes: &[Node]) -> Option<String> {
    let mut all = String::new();
    for node in nodes {
        let Node::Text(text) = node else { return None };
        all.push_str(text);
    }
    let text = trimmed(&collapsed(&all)).to_string();
    (!text.is_empty()).then_some(text)
}

/// The text and the input of a label with nothing else in it. A field has its text on one side: before the input, or
/// after it when that's a checkbox.
fn wrapped(label: &Element) -> Option<(String, &Element)> {
    let at = label.children.iter().position(|n| matches!(n, Node::Element(el) if is_control(el)))?;
    let Node::Element(control) = &label.children[at] else { return None };
    let (before, after) = (only_text(&label.children[..at]), only_text(&label.children[at + 1..]));
    let plain = |nodes: &[Node]| nodes.iter().all(|n| matches!(n, Node::Text(_)));
    if !plain(&label.children[..at]) || !plain(&label.children[at + 1..]) {
        return None;
    }
    let checkbox = control.attr("type").is_some_and(|t| t.eq_ignore_ascii_case("checkbox"));
    let (text, other) = if checkbox { (after, before) } else { (before, after) };
    text.filter(|_| other.is_none()).map(|text| (text, control))
}

/// The field for a label and its input; `None`, with a note, when a field can't say all they do.
fn field(label: &Element, text: &str, control: &Element, files: bool, notes: &mut Vec<Note>) -> Option<Element> {
    let made = build(label, text, control, files);
    if let Err(reason) = &made {
        let message = format!("this `<{}>` stays as it is: {reason}", control.name);
        notes.push(Note { line: control.tag.line, message });
    }
    made.ok()
}

fn build(label: &Element, text: &str, control: &Element, files: bool) -> Result<Element, String> {
    if let Some((name, _)) = label.attrs.iter().find(|(name, _)| name != "for") {
        return Err(format!("its label has `{name}`, which a field can't give it"));
    }
    let name = control.attr("name").filter(|n| !n.is_empty()).ok_or("it has no name")?;
    let mut kind = control.attr("type").unwrap_or("text").to_ascii_lowercase();
    if control.name != "input" {
        kind = control.name.clone();
    }
    let mut used = vec!["name", "type", "required"];
    let mut default = None;
    let ty = match kind.as_str() {
        "text" => "String",
        "password" => "Password",
        "email" => "Email",
        "url" => "Url",
        "tel" => "Tel",
        "date" => "Date",
        "time" => "Time",
        "file" if files => "File",
        "file" => return Err("its form sends the file's name only, and a field sends the file".into()),
        "textarea" => "Text",
        "select" => "Choice",
        "number" if control.attr("step").is_none() => "Int",
        "number" if control.attr("step") == Some("any") => "Number",
        "checkbox" if control.attr("required").is_some() && control.attr("value") == Some("1") => "Accept",
        "checkbox" => return Err("a field's checkbox is one that has to be ticked, and sends `1`".into()),
        "number" => return Err("a field has no `step`".into()),
        other => return Err(format!("there's no field for the type `{other}`")),
    };
    let (low, high) = match ty {
        "String" | "Text" | "Password" | "Email" | "Url" | "Tel" => ("minlength", "maxlength"),
        "Int" | "Number" | "Date" | "Time" => ("min", "max"),
        _ => ("", ""),
    };
    let quotes = matches!(ty, "Date" | "Time");
    let mut bound = |name: &'static str| -> Result<Option<String>, String> {
        let Some(value) = control.attr(name).filter(|v| !name.is_empty() && !v.is_empty()) else { return Ok(None) };
        used.push(name);
        match quotes {
            true => Ok(Some(quoted(value))),
            false if is_number(value) && !(name.ends_with("length") && value.starts_with('-')) => {
                Ok(Some(value.to_string()))
            }
            false => Err(format!("its `{name}` isn't a whole number")),
        }
    };
    let mut args = match (bound(low)?, bound(high)?) {
        (Some(low), Some(high)) if !quotes => vec![format!("{low}..{high}")],
        (low, high) => {
            let low = low.map(|v| format!("min: {v}"));
            low.into_iter().chain(high.map(|v| format!("max: {v}"))).collect()
        }
    };
    match ty {
        "Number" => used.push("step"),
        "Accept" => used.push("value"),
        "Text" => default = only_text_as_written(&control.children),
        "Choice" => (args, default) = choices(control, text)?,
        "File" => {}
        "Password" if control.attr("value").is_some() => return Err("a password has no value to start with".into()),
        _ => {
            used.push("value");
            default = control.attr("value").filter(|v| !v.is_empty()).map(String::from);
        }
    }
    let ty = if args.is_empty() { ty.to_string() } else { format!("{ty}({})", args.join(", ")) };
    let mut attrs = vec![
        ("name".to_string(), Some(name.to_string())),
        (TYPE.to_string(), Some(ty.clone())),
        ("label".to_string(), Some(text.to_string())),
    ];
    if control.attr("required").is_none() {
        attrs.push(("optional".into(), None));
    }
    attrs.extend(default.map(|value| ("default".to_string(), Some(value))));
    for (name, value) in &control.attrs {
        if used.contains(&name.as_str()) {
            continue;
        }
        if matches!(name.as_str(), "label" | "optional" | "default" | "description") {
            return Err(format!("its `{name}` means something else on a field"));
        }
        attrs.push((name.clone(), value.clone()));
    }
    let tag: Tag = control.tag;
    Ok(Element { name: "field".into(), attrs, tag, ..Element::default() })
}

fn only_text_as_written(nodes: &[Node]) -> Option<String> {
    match nodes {
        [Node::Text(text)] if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

/// The options of a `<select>`, and the one selected.
fn choices(select: &Element, label: &str) -> Result<(Vec<String>, Option<String>), String> {
    if select.attr("multiple").is_some() {
        return Err("a field takes one choice".into());
    }
    let required = select.attr("required").is_some();
    let (mut args, mut default) = (vec![], None);
    let mut values = vec![];
    for (i, node) in select.children.iter().enumerate() {
        let option = match node {
            Node::Element(el) if el.name == "option" => el,
            Node::Text(text) if trimmed(text).is_empty() => continue,
            _ => return Err("its options are in groups".into()),
        };
        let text = only_text(&option.children).unwrap_or_default();
        let value = option.attr("value").unwrap_or(&text).to_string();
        // a required field starts with an empty choice of its own
        if value.is_empty() && i == 0 && required {
            let plain = option.attrs.iter().all(|(n, _)| matches!(n.as_str(), "value" | "selected"));
            if text != label || !plain {
                return Err("a field's empty option has the text of its label".into());
            }
            continue;
        }
        if value.is_empty() || text.is_empty() {
            return Err("it has an empty option".into());
        }
        if let Some((name, _)) = option.attrs.iter().find(|(n, _)| !matches!(n.as_str(), "value" | "selected")) {
            return Err(format!("an option has `{name}`"));
        }
        if values.contains(&value) {
            return Err(format!("two options have the value `{value}`"));
        }
        values.push(value.clone());
        if option.attr("selected").is_some() {
            default = Some(value.clone());
        }
        args.push(match value == text {
            true => quoted(&text),
            false if is_word(&value) => format!("{value}: {}", quoted(&text)),
            false => return Err(format!("the value `{value}` can't be a name")),
        });
    }
    if args.is_empty() {
        return Err("it has no options".into());
    }
    // a browser starts on the first option, a field on an empty one
    if required
        && default.is_none()
        && select.children.iter().all(|n| !matches!(n, Node::Element(e) if e.attr("value") == Some("")))
    {
        return Err("it starts on its first option, and a field on none".into());
    }
    Ok((args, default))
}

/// Attributes of a `field` that Hypra reads itself.
const OWN: &[&str] = &["name", TYPE, "label", "optional", "default"];

/// The attributes of a field that go on its input.
pub fn others(el: &Element) -> Element {
    let attrs = el.attrs.iter().filter(|(name, _)| !OWN.contains(&name.as_str())).cloned().collect();
    Element { name: "input".into(), attrs, ..Element::default() }
}

/// The arguments of a `field`, `rest` being those of its input: `"email", type: Email, label: "Email"`.
pub fn arguments(el: &Element, rest: Vec<String>) -> Vec<String> {
    let mut args = vec![quoted(el.attr("name").unwrap_or_default())];
    for (name, value) in &el.attrs {
        let text = value.as_deref().unwrap_or_default();
        match name.as_str() {
            TYPE => args.push(format!("type: {text}")),
            "optional" => args.push("optional: true".into()),
            "label" | "default" => args.push(format!("{name}: {}", quoted(text))),
            _ => {}
        }
    }
    args.extend(rest);
    args
}
