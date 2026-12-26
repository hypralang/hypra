//! Checks the links between a site's pages: each goes to a page or file the site has, and to a part of the page
//! that's there. Only a build of the whole site can tell.

use super::{Entry, File, Message, Site, decoded};
use std::collections::{BTreeMap, HashMap, HashSet};

/// An opening tag in a page's HTML.
pub struct Tag {
    pub name: String,
    pub attrs: Vec<(String, String)>,
}

impl Tag {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
}

/// The opening tags in HTML, leaving out what's only text: comments, scripts and styles.
pub fn tags(html: &str) -> Vec<Tag> {
    let mut tags = vec![];
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        rest = &rest[start + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        if !rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
            continue;
        }
        let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '>' | '/')).unwrap_or(rest.len());
        let name = rest[..end].to_ascii_lowercase();
        rest = &rest[end..];
        let mut attrs = vec![];
        loop {
            rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
            if rest.is_empty() {
                break;
            }
            if let Some(after) = rest.strip_prefix('>') {
                rest = after;
                break;
            }
            // the first character always belongs to the name, so every round moves on
            let first = rest.chars().next().map_or(0, char::len_utf8);
            let end = rest[first..]
                .find(|c: char| c.is_whitespace() || matches!(c, '=' | '>' | '/'))
                .map_or(rest.len(), |i| i + first);
            let key = rest[..end].to_ascii_lowercase();
            rest = &rest[end..];
            let mut value = "";
            if let Some(after) = rest.trim_start().strip_prefix('=') {
                let after = after.trim_start();
                let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''));
                (value, rest) = match quote {
                    Some(quote) => after[1..].split_once(quote).unwrap_or((&after[1..], "")),
                    None => after.split_at(after.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(after.len())),
                };
            }
            attrs.push((key, unescaped(value)));
        }
        if matches!(name.as_str(), "script" | "style") {
            let close = format!("</{name}");
            rest = rest.to_ascii_lowercase().find(&close).map_or("", |end| &rest[end..]);
        }
        tags.push(Tag { name, attrs });
    }
    tags
}

/// The characters Hypra and the Markdown renderer escape in attributes.
fn unescaped(value: &str) -> String {
    let quotes = value.replace("&quot;", "\"").replace("&#39;", "'").replace("&#x27;", "'");
    quotes.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// Where a tag points: links, and the files the page loads.
fn targets(tag: &Tag) -> Vec<&str> {
    let mut found: Vec<&str> = vec![];
    match tag.name.as_str() {
        "a" | "area" | "link" => found.extend(tag.attr("href")),
        "img" | "script" | "source" | "video" | "audio" | "track" | "iframe" | "embed" => {
            found.extend(tag.attr("src"));
            found.extend(tag.attr("poster"));
            // "/small.jpg 400w, /large.jpg 800w"
            let sizes = tag.attr("srcset").filter(|s| !s.contains("data:")).unwrap_or_default();
            found.extend(sizes.split(", ").filter_map(|s| s.split_whitespace().next()));
        }
        _ => {}
    }
    found
}

/// Whether a URL leaves the site: it names a scheme, like `mailto:`, or another host.
fn is_external(url: &str) -> bool {
    let scheme = url.split(['/', '?', '#']).next().unwrap_or_default();
    url.starts_with("//") || scheme.contains(':')
}

/// The file an address shows: itself, or the `index.html` of a folder.
pub fn resolve(files: &BTreeMap<String, File>, path: &str) -> Option<String> {
    let path = path.trim_start_matches('/');
    if files.contains_key(path) {
        return Some(path.to_string());
    }
    let index = format!("{}/index.html", path.trim_end_matches('/'));
    let index = index.trim_start_matches('/');
    files.contains_key(index).then(|| index.to_string())
}

/// A link's address from the root, for a page at `page`: `../a` on `/b/c/` is `/b/a`.
fn absolute(page: &str, link: &str) -> String {
    if link.starts_with('/') {
        return link.to_string();
    }
    let mut parts: Vec<&str> = page.split('/').collect();
    parts.pop();
    let mut steps = link.split('/').peekable();
    while let Some(step) = steps.next() {
        match step {
            "." | ".." => {
                if step == ".." && parts.len() > 1 {
                    parts.pop();
                }
                if steps.peek().is_none() {
                    parts.push("");
                }
            }
            step => parts.push(step),
        }
    }
    parts.join("/")
}

/// Warns about links and files the site doesn't have, each once however many pages have it.
pub fn check(site: &Site, entries: &[Entry], origin: Option<&str>) -> Vec<Message> {
    let mut pages: HashMap<&str, Vec<Tag>> = HashMap::new();
    for (name, file) in &site.files {
        if let File::Text(html) = file
            && name.ends_with(".html")
        {
            pages.insert(name, tags(html));
        }
    }
    let ids: HashMap<&str, HashSet<&str>> = pages
        .iter()
        .map(|(name, tags)| {
            (
                *name,
                tags.iter().flat_map(|t| [t.attr("id"), t.attr("name").filter(|_| t.name == "a")]).flatten().collect(),
            )
        })
        .collect();

    // what's missing, and the pages that link to it
    let mut missing: Vec<(String, Vec<&Entry>)> = vec![];
    for entry in entries {
        let Some(tags) = resolve(&site.files, &decoded(&entry.url)).and_then(|name| pages.get(name.as_str())) else {
            continue;
        };
        for tag in tags {
            for target in targets(tag) {
                let own = origin
                    .and_then(|o| target.strip_prefix(o))
                    .filter(|r| r.is_empty() || r.starts_with(['/', '#', '?']));
                let link = own.map_or(target, |rest| if rest.is_empty() { "/" } else { rest }).trim();
                if link.is_empty() || is_external(link) {
                    continue;
                }
                let (address, fragment) = link.split_once('#').unwrap_or((link, ""));
                let address = address.split('?').next().unwrap_or_default();
                let path = if address.is_empty() { entry.url.clone() } else { absolute(&entry.url, address) };
                let problem = match resolve(&site.files, &decoded(&path)) {
                    None => format!("`{target}` isn't in the site"),
                    Some(file) => {
                        let part = decoded(fragment);
                        // `#top` is the top of any page, `#:~:text=` finds text, and `#code=...` is read by a script
                        let known = part.is_empty()
                            || part == "top"
                            || part.contains('=')
                            || part.starts_with(":~:")
                            || ids.get(file.as_str()).is_none_or(|ids| ids.contains(part.as_str()));
                        if known {
                            continue;
                        }
                        format!("`{target}` goes to a part of the page that isn't there: nothing has the id `{part}`")
                    }
                };
                match missing.iter_mut().find(|(known, _)| *known == problem) {
                    Some((_, on)) if on.last().is_some_and(|last| last.url == entry.url) => {}
                    Some((_, on)) => on.push(entry),
                    None => missing.push((problem, vec![entry])),
                }
            }
        }
    }
    missing
        .into_iter()
        .map(|(problem, on)| {
            let more = match on.len() - 1 {
                0 => String::new(),
                1 => " and 1 more page".to_string(),
                n => format!(" and {n} more pages"),
            };
            let place = format!("{} (on {}{more})", on[0].source, on[0].url);
            Message::new(false, &problem, &place, Some("fix the link, or add the page or file"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_read_like_a_browser_reads_them() {
        let html = "<!-- <a href=\"/no\"> --><p title='a > b'>1 < 2 <a href=\"/x?a=1&amp;b=2\" hidden>x</a>\
                    <script>\"<a href='/no'>\"</script><img src=/y.jpg alt=\"\"/><br/>";
        let found: Vec<(String, Vec<(String, String)>)> = tags(html).into_iter().map(|t| (t.name, t.attrs)).collect();
        let attrs =
            |list: &[(&str, &str)]| list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
        assert_eq!(
            found,
            [
                ("p".to_string(), attrs(&[("title", "a > b")])),
                ("a".to_string(), attrs(&[("href", "/x?a=1&b=2"), ("hidden", "")])),
                ("script".to_string(), vec![]),
                ("img".to_string(), attrs(&[("src", "/y.jpg"), ("alt", "")])),
                ("br".to_string(), vec![]),
            ]
        );
    }

    #[test]
    fn broken_html_ends() {
        for html in
            ["<", "<a", "<a href", "<a href=", "<a href=\"", "<a =", "<a \"", "<script>", "<!--", "<é", "<a é=1"]
        {
            tags(html);
        }
    }

    #[test]
    fn relative_links_start_at_their_page() {
        for (page, link, expected) in [
            ("/a/b/", "c", "/a/b/c"),
            ("/a/b/", "../c/", "/a/c/"),
            ("/a/b/", "./", "/a/b/"),
            ("/a/b/", "..", "/a/"),
            ("/", "../../x", "/x"),
            ("/a/", "/x", "/x"),
        ] {
            assert_eq!(absolute(page, link), expected, "{page} {link}");
        }
    }
}
