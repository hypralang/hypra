//! `hypra from-html old-site/`: a folder of HTML pages as a Hypra site. What the pages have in common, like the header
//! and the footer, becomes a layout, and links between them get their new addresses.

use super::parse::{Element, Node, parse};
use super::{Note, Options, Page, Writer, is_code, is_inline};
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

pub struct ConvertedSite {
    /// The files of the site, by their path in it: `pages/about.hypra`, `layouts/site.hypra`.
    pub files: BTreeMap<String, String>,
    /// What's worth knowing about a page, by its path in the old site; empty for the whole site.
    pub notes: Vec<(String, Note)>,
    /// HTML files that aren't pages, like the one Google checks a site with: they're published as they are.
    pub kept: Vec<String>,
}

/// Classes and attributes that mark the page a visitor is on in a menu.
const MARKS: &[&str] = &["active", "current", "is-active", "is-current", "selected", "current-menu-item"];

/// A page while the site is put together.
struct Part {
    /// Its path in the old site, `about/team.html`.
    source: String,
    /// Its address in the new one, `about/team`, empty for the first page.
    route: String,
    page: Page,
    layout: Option<String>,
}

/// Converts pages, given as their path from the root of the site and their HTML.
pub fn convert_site(pages: &[(String, String)], options: Options) -> ConvertedSite {
    let mut notes: Vec<(String, Note)> = vec![];
    let mut kept = vec![];
    let mut read: BTreeMap<&str, Page> = BTreeMap::new();
    for (source, html) in pages {
        let mut found = vec![];
        let doc = parse(html.trim_start_matches('\u{feff}'), &mut found);
        if doc.whole {
            read.insert(source, Writer::new(&mut found, options).prepare(doc));
            notes.extend(found.into_iter().map(|note| (source.clone(), note)));
        } else {
            let message = "this isn't a whole page, so it's published as it is, in public/".into();
            notes.push((source.clone(), Note { line: 0, message }));
            kept.push(source.clone());
        }
    }

    // `a.html` goes before `a.htm`
    let mut sources: Vec<&str> = read.keys().copied().collect();
    sources.sort_by_key(|source| !source.to_ascii_lowercase().ends_with(".html"));
    let mut routes: BTreeMap<String, String> = BTreeMap::new();
    let mut taken: HashMap<String, &str> = HashMap::new();
    for source in sources {
        let old = route(source);
        let mut new = usable(&old);
        if new != old {
            while taken.contains_key(&new) {
                new.push_str("-2");
            }
            let message = format!("its name can't be an address, so the page is at {}", address(&new));
            notes.push((source.to_string(), Note { line: 0, message }));
        }
        if let Some(other) = taken.get(&new) {
            let message = format!("this page would have the same address as {other}, so it's left out");
            notes.push((source.to_string(), Note { line: 0, message }));
            read.remove(source);
        } else {
            taken.insert(new.clone(), source);
        }
        routes.insert(source.to_string(), new);
    }

    // the site's address, from a page whose canonical link is its own
    let origins = read.iter().filter_map(|(source, page)| {
        let (host, path) = split_origin(page.setting("canonical")?);
        let links = Links::new(source, &routes, None);
        host.filter(|_| links.page(path) == routes.get(*source)).map(String::from)
    });
    let origins: Vec<String> = origins.collect();
    let origin = origins.iter().find(|o| o.starts_with("https:")).or(origins.first()).cloned();

    let mut parts: Vec<Part> = vec![];
    for (source, mut page) in read {
        let mut found = vec![];
        Links::new(source, &routes, origin.as_deref()).rewrite(&mut page, &mut found);
        notes.extend(found.into_iter().map(|note| (source.to_string(), note)));
        parts.push(Part { source: source.to_string(), route: routes[source].clone(), page, layout: None });
    }

    let mut files = BTreeMap::new();
    let mut made = 0;
    for group in groups(&parts) {
        let mut marked = false;
        let name = if made == 0 { "Site".to_string() } else { format!("Site{}", made + 1) };
        let mut pages: Vec<&mut Part> =
            parts.iter_mut().enumerate().filter(|(i, _)| group.contains(i)).map(|(_, p)| p).collect();
        let Some(layout) = layout(&mut pages, &mut marked) else { continue };
        made += 1;
        for part in pages {
            part.layout = Some(name.clone());
        }
        let mut found = vec![];
        let mut writer = Writer::new(&mut found, options);
        writer.write(&layout, &format!("layout {name}"), None);
        files.insert(format!("layouts/{}.hypra", file_name(&name)), writer.out);
        if marked {
            let message = "the menu marked the page a visitor is on, which a shared layout can't copy; \
                           docs/sites.md shows how with `path`";
            notes.push((String::new(), Note { line: 0, message: message.into() }));
        }
    }
    for part in &parts {
        let mut found = vec![];
        let mut writer = Writer::new(&mut found, options);
        if let Some(name) = &part.layout {
            let up = "../".repeat(page_file(&part.route).matches('/').count());
            writer.out = format!("use \"{up}layouts/{}.hypra\"\n\n", file_name(name));
        }
        writer.write(&part.page, "page", part.layout.as_deref());
        files.insert(page_file(&part.route), writer.out);
        notes.extend(found.into_iter().map(|note| (part.source.clone(), note)));
    }
    if let Some(origin) = origin {
        let site = serde_json::json!({ "url": origin });
        files.insert("data/site.json".into(), format!("{}\n", serde_json::to_string_pretty(&site).unwrap_or_default()));
    }
    ConvertedSite { files, notes, kept }
}

/// `Site2` is in `site2.hypra`.
fn file_name(layout: &str) -> String {
    layout.to_ascii_lowercase()
}

/// `about.html` and `about/index.html` are both the page `about`.
fn route(source: &str) -> String {
    let name = source.rsplit_once('.').map_or(source, |(name, _)| name);
    match name.rsplit_once('/') {
        None if name == "index" => String::new(),
        Some((folder, "index")) => folder.to_string(),
        _ => name.to_string(),
    }
}

/// The route with only what an address can have in it.
fn usable(route: &str) -> String {
    let parts = route.split('/').map(|part| {
        if route.is_empty() || crate::site::is_slug(part) {
            return part.to_string();
        }
        let name: String =
            part.chars().map(|c| if c.is_alphanumeric() || "-_.".contains(c) { c } else { '-' }).collect();
        let name = name.trim_start_matches(|c: char| !c.is_alphanumeric()).trim_end_matches(['-', '.']);
        if crate::site::is_slug(name) { name.to_string() } else { "page".to_string() }
    });
    parts.collect::<Vec<_>>().join("/")
}

/// Where a route is served.
fn address(route: &str) -> String {
    if route.is_empty() { "/".to_string() } else { format!("/{route}/") }
}

/// The file a route is built from. A folder that is called `index` needs a file in it.
fn page_file(route: &str) -> String {
    match route.rsplit('/').next() {
        Some("") | None => "pages/index.hypra".to_string(),
        Some("index") => format!("pages/{route}/index.hypra"),
        _ => format!("pages/{route}.hypra"),
    }
}

/// `https://example.com/about` is `https://example.com` and `/about`.
fn split_origin(url: &str) -> (Option<&str>, &str) {
    let Some(start) = url.find("://").map(|i| i + 3) else { return (None, url) };
    let end = url[start..].find('/').map_or(url.len(), |i| start + i);
    (Some(&url[..end]), if end == url.len() { "/" } else { &url[end..] })
}

/// `my%20page` is `my page`.
fn percent_decoded(path: &str) -> String {
    let mut bytes = vec![];
    let mut rest = path.as_bytes();
    while let [first, after @ ..] = rest {
        let code = after.get(..2).and_then(|hex| std::str::from_utf8(hex).ok());
        match code.filter(|_| *first == b'%').and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            Some(byte) => {
                bytes.push(byte);
                rest = &after[2..];
            }
            None => {
                bytes.push(*first);
                rest = after;
            }
        }
    }
    String::from_utf8(bytes).unwrap_or_else(|_| path.to_string())
}

/// Rewrites the links of one page.
struct Links<'a> {
    /// The page's path in the old site, or where its `<base>` points.
    source: String,
    /// The page's own route.
    own: Option<&'a String>,
    routes: &'a BTreeMap<String, String>,
    origin: Option<&'a str>,
    based: bool,
    /// A `<style>` got a new address in it.
    restyled: Cell<bool>,
}

/// Text of a `<meta>` that is an address.
const META_LINKS: &[&str] =
    &["og:image", "og:image:url", "og:image:secure_url", "og:video", "og:audio", "twitter:image"];

impl<'a> Links<'a> {
    fn new(source: &str, routes: &'a BTreeMap<String, String>, origin: Option<&'a str>) -> Self {
        let own = routes.get(source);
        Links { source: source.to_string(), own, routes, origin, based: false, restyled: Cell::new(false) }
    }

    fn rewrite(mut self, page: &mut Page, notes: &mut Vec<Note>) {
        let mut note = |message: &str| notes.push(Note { line: 0, message: message.into() });
        let canonical = page.setting("canonical").map(String::from);
        let same = |el: &Element| {
            el.attr("property") == Some("og:url")
                && el.attr("content").is_some_and(|url| {
                    canonical.as_deref() == Some(url)
                        || (self.is_ours(url) && self.page(split_origin(url).1) == self.own)
                })
        };
        page.head.retain(|node| !matches!(node, Node::Element(el) if el.name == "meta" && same(el)));

        // links follow a `<base>` of this site, which can go then
        for node in &mut page.head {
            let Node::Element(el) = node else { continue };
            let Some(href) = el.attr("href").filter(|_| el.name == "base").map(String::from) else { continue };
            let (host, path) = split_origin(href.trim());
            if (host.is_some() && !self.is_ours(&href)) || path.starts_with("//") {
                note("`<base>` points to another site, so relative links stay as they are");
                return;
            }
            self.source = self.absolute(path).trim_start_matches('/').to_string();
            self.based = true;
            el.attrs.retain(|(name, _)| name != "href");
            break;
        }
        page.head.retain(|node| !matches!(node, Node::Element(el) if el.name == "base" && el.attrs.is_empty()));

        self.nodes(&mut page.head);
        self.nodes(&mut page.children);
        self.attributes(&mut page.body);
        if page.exact_code && self.restyled.get() {
            note("a `<style>` has new addresses in it, so its hash in the security policy needs an update");
        }
        if relative_imports(&page.head) || relative_imports(&page.children) {
            note(
                "a script loads files by a relative path like `./app.js`, and the page's address is new: write `/app.js`",
            );
        }
        for (name, value) in &mut page.settings {
            if matches!(*name, "image" | "canonical") {
                *value = self.full(value);
            }
        }
        // the site writes each page's own canonical link
        let own = canonical.is_some_and(|url| {
            let (host, path) = split_origin(&url);
            (host.is_none() || self.is_ours(&url)) && self.page(path) == self.own
        });
        page.settings.retain(|(name, _)| *name != "canonical" || !own);
    }

    /// Whether a whole address is on this site, with `http` or `https`.
    fn is_ours(&self, url: &str) -> bool {
        fn host(url: &str) -> Option<&str> {
            url.split_once("://").map(|(_, host)| host)
        }
        let theirs = split_origin(url).0.and_then(host);
        theirs.is_some()
            && self.origin.and_then(host).is_some_and(|ours| theirs.is_some_and(|t| t.eq_ignore_ascii_case(ours)))
    }

    fn nodes(&self, nodes: &mut [Node]) {
        for node in nodes {
            let Node::Element(el) = node else { continue };
            self.attributes(el);
            if el.name == "style" {
                for child in &mut el.children {
                    if let Node::Text(css) = child {
                        let new = self.css(css);
                        if new != *css {
                            self.restyled.set(true);
                            *css = new;
                        }
                    }
                }
            } else if !is_code(&el.name) {
                self.nodes(&mut el.children);
            }
        }
    }

    fn attributes(&self, el: &mut Element) {
        let is = |name: &str, values: &[&str]| {
            el.attr(name).is_some_and(|v| values.contains(&v.to_ascii_lowercase().as_str()))
        };
        let meta = el.name == "meta";
        let meta_link = meta && (is("property", META_LINKS) || is("name", META_LINKS) || is("property", &["og:url"]));
        let refresh = meta && is("http-equiv", &["refresh"]);
        let object = el.name == "object";
        for (name, value) in &mut el.attrs {
            let Some(value) = value else { continue };
            match name.as_str() {
                "href" | "xlink:href" | "src" | "data-src" | "action" | "formaction" | "poster" | "background" => {
                    *value = self.link(value);
                }
                "data" if object => *value = self.link(value),
                "srcset" | "imagesrcset" | "data-srcset" => *value = self.images(value),
                "style" => *value = self.css(value),
                "content" if meta_link => *value = self.full(value),
                // `5; url=next.html`
                "content" if refresh => {
                    if let Some(at) = value.to_ascii_lowercase().find("url=").map(|i| i + 4) {
                        let url = value[at..].trim().trim_matches(['"', '\'']);
                        *value = format!("{}{}", &value[..at], self.link(url));
                    }
                }
                _ => {}
            }
        }
    }

    /// A `srcset`: an address ends at a space, as it can have commas in it.
    fn images(&self, srcset: &str) -> String {
        let mut images = vec![];
        let mut rest = srcset;
        loop {
            rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
            if rest.is_empty() {
                return images.join(", ");
            }
            let (url, after) = rest.split_at(rest.find(|c: char| c.is_ascii_whitespace()).unwrap_or(rest.len()));
            let bare = url.trim_end_matches(',');
            let (size, after) = if bare == url { after.split_once(',').unwrap_or((after, "")) } else { ("", after) };
            images.push(format!("{} {}", self.link(bare), size.trim()).trim_end().to_string());
            rest = after;
        }
    }

    /// The new address of a link: pages have one of their own, and files are at the root, in `public/`.
    fn link(&self, link: &str) -> String {
        let trimmed = link.trim();
        let (host, local) = split_origin(trimmed);
        let (path, rest) = local.split_at(local.find(['?', '#']).unwrap_or(local.len()));
        if host.is_some() {
            let moved = |route: &&String| address(route).trim_end_matches('/') != path.trim_end_matches('/');
            let page = self.page(path).filter(|_| self.is_ours(trimmed)).filter(moved);
            return page.map_or(link.to_string(), |route| format!("{}{rest}", address(route)));
        }
        // with a `<base>`, `#top` is a part of the page that names
        if path.is_empty() && self.based && !rest.is_empty() {
            let path = format!("/{}", self.source);
            return match self.page(&path) {
                Some(route) if Some(route) == self.own => link.to_string(),
                Some(route) => format!("{}{rest}", address(route)),
                None => format!("{path}{rest}"),
            };
        }
        // another site, or a part of this page
        if path.is_empty() || path.starts_with("//") || path.split('/').next().is_some_and(|start| start.contains(':'))
        {
            return link.to_string();
        }
        match self.page(path) {
            Some(route) => format!("{}{rest}", address(route)),
            None => format!("{}{rest}", self.absolute(path)),
        }
    }

    /// The same with the site's address in front, for what other sites read.
    fn full(&self, link: &str) -> String {
        let new = self.link(link);
        match self.origin {
            Some(origin) if new.starts_with('/') && !new.starts_with("//") => format!("{origin}{new}"),
            _ => new,
        }
    }

    /// The page a path goes to.
    fn page(&self, path: &str) -> Option<&'a String> {
        let path = path.split(['?', '#']).next().unwrap_or_default();
        let path = percent_decoded(&self.absolute(path));
        let path = path.trim_start_matches('/');
        let folder = path.trim_end_matches('/');
        let index = if folder.is_empty() { "index".to_string() } else { format!("{folder}/index") };
        [
            path.to_string(),
            format!("{index}.html"),
            format!("{index}.htm"),
            format!("{folder}.html"),
            format!("{folder}.htm"),
        ]
        .iter()
        .find_map(|name| self.routes.get(name))
    }

    /// A path from the root of the site: `../a.css` in `/blog/post.html` is `/a.css`.
    fn absolute(&self, path: &str) -> String {
        if path.starts_with('/') {
            return path.to_string();
        }
        let mut folders: Vec<&str> = self.source.split('/').collect();
        folders.pop();
        for step in path.split('/') {
            match step {
                "." => {}
                ".." => {
                    folders.pop();
                }
                name => folders.push(name),
            }
        }
        if matches!(path.rsplit('/').next(), Some("." | "..")) {
            folders.push("");
        }
        format!("/{}", folders.join("/"))
    }

    /// CSS with the addresses in its `url(...)` and `@import "..."`.
    fn css(&self, css: &str) -> String {
        let lower = css.to_ascii_lowercase();
        let mut out = String::new();
        let mut at = 0;
        let find = |what: &str, at: usize| lower[at..].find(what).map(|i| at + i + what.len());
        let (mut url, mut import) = (find("url(", 0), find("@import", 0));
        while let Some(next) = url.into_iter().chain(import).min() {
            let is_url = url == Some(next);
            if is_url {
                url = find("url(", next);
            } else {
                import = find("@import", next);
            }
            // inside the address before
            if next < at {
                continue;
            }
            let start = next + css[next..].len() - css[next..].trim_start().len();
            let quote = css[start..].chars().next().filter(|c| matches!(c, '"' | '\''));
            let start = start + usize::from(quote.is_some());
            let end = match quote {
                None if !is_url => continue,
                quote => css[start..].find(quote.unwrap_or(')')),
            };
            let Some(end) = end.map(|i| start + i) else { break };
            out.push_str(&css[at..start]);
            out.push_str(&self.link(css[start..end].trim_end()));
            at = end;
        }
        out + &css[at..]
    }
}

/// Whether a module in the page imports files by a path from the page.
fn relative_imports(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| {
        let Node::Element(el) = node else { return false };
        let kind = el.attr("type").unwrap_or_default();
        let code = el.name == "script" && matches!(kind, "module" | "importmap");
        let relative = |text: &str| ["\"./", "'./", "\"../", "'../"].iter().any(|start| text.contains(start));
        code && el.children.iter().any(|n| matches!(n, Node::Text(text) if relative(text)))
            || relative_imports(&el.children)
    })
}

/// The pages that share a layout: those that start and end with the same, then those that only do one of the two.
/// Most pages first.
fn groups(parts: &[Part]) -> Vec<Vec<usize>> {
    let edges: Vec<Option<(String, String)>> = parts.iter().map(|part| edges(&part.page.children, "")).collect();
    let mut groups: Vec<Vec<usize>> = vec![];
    let mut grouped = vec![false; parts.len()];
    for (by_first, by_last) in [(true, true), (true, false), (false, true)] {
        let mut same: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
        for (i, edges) in edges.iter().enumerate().filter(|(i, _)| !grouped[*i]) {
            let Some((first, last)) = edges else { continue };
            same.entry((if by_first { first } else { "" }, if by_last { last } else { "" })).or_default().push(i);
        }
        for pages in same.into_values().filter(|pages| pages.len() > 1) {
            pages.iter().for_each(|i| grouped[*i] = true);
            groups.push(pages);
        }
    }
    groups.sort_by_key(|pages| (std::cmp::Reverse(pages.len()), pages[0]));
    groups
}

/// What a page starts and ends with, in the body or in the element around all of it.
fn edges(nodes: &[Node], around: &str) -> Option<(String, String)> {
    // a link to skip the menu or a script says little about the page's frame
    let blocks: Vec<&Element> = nodes
        .iter()
        .filter_map(|n| if let Node::Element(el) = n { Some(el) } else { None })
        .filter(|el| !matches!(el.name.as_str(), "a" | "script" | "style" | "link" | "noscript"))
        .collect();
    match blocks.as_slice() {
        [only] if is_frame(only) => edges(&only.children, &format!("{around}{}", open_tag(only, true))),
        [first, .., last] => {
            Some((format!("{around}{}", print(first, false)), format!("{around}{}", print(last, false))))
        }
        _ => None,
    }
}

/// An element that can go around a page's content.
fn is_frame(el: &Element) -> bool {
    matches!(el.name.as_str(), "div" | "main" | "section" | "article")
}

/// Takes what the pages have in common out of them, as a layout.
fn layout(parts: &mut [&mut Part], marked: &mut bool) -> Option<Page> {
    let mut bodies: Vec<Vec<Node>> = parts.iter().map(|p| p.page.children.clone()).collect();
    let children = shared(&mut bodies, marked)?;
    let exact_code = parts.iter().any(|p| p.page.exact_code);
    let mut layout = Page { children, exact_code, ..Page::default() };
    for (part, body) in parts.iter_mut().zip(bodies) {
        part.page.children = body;
    }

    let mut heads: Vec<&mut Vec<Node>> = parts.iter_mut().map(|p| &mut p.page.head).collect();
    // the layout's head comes first, and the last style wins: only those that every page starts with can move there
    let ordered: Vec<Vec<String>> =
        heads.iter().map(|head| head.iter().filter(|n| is_ordered(n)).map(|n| print_node(n, true)).collect()).collect();
    let same = ordered[0].iter().enumerate().take_while(|(i, text)| ordered.iter().all(|o| o.get(*i) == Some(text)));
    let mut known: Vec<String> = same.map(|(_, text)| text.clone()).collect();
    let (first, others) = heads.split_first_mut()?;
    for node in first.iter().filter(|n| !is_ordered(n)) {
        let text = print_node(node, true);
        if others.iter().all(|head| head.iter().any(|n| print_node(n, true) == text)) {
            known.push(text);
        }
    }
    let mut common: Vec<Node> = vec![];
    for (i, head) in heads.into_iter().enumerate() {
        let mut left = known.clone();
        let mut own = vec![];
        for node in std::mem::take(head) {
            let text = print_node(&node, true);
            match left.iter().position(|k| *k == text) {
                Some(at) => {
                    left.remove(at);
                    if i == 0 {
                        common.push(node);
                    }
                }
                None => own.push(node),
            }
        }
        *head = own;
    }
    layout.head = common;

    // settings and attributes that every page has
    let (first, others) = parts.split_first_mut()?;
    for name in ["lang", "description", "image", "robots"] {
        let value = |page: &Page| match name {
            "lang" => page.html.attr("lang").map(String::from),
            _ => page.settings.iter().find(|(n, _)| *n == name).map(|(_, v)| v.clone()),
        };
        let Some(text) = value(&first.page).filter(|text| others.iter().all(|p| value(&p.page).as_ref() == Some(text)))
        else {
            continue;
        };
        for page in std::iter::once(&mut *first).chain(others.iter_mut()).map(|p| &mut p.page) {
            page.settings.retain(|(n, _)| *n != name);
            page.html.attrs.retain(|(n, _)| n != name);
        }
        match name {
            "lang" => layout.html.attrs.push((name.into(), Some(text))),
            _ => layout.settings.push((name, text)),
        }
    }
    let common =
        |attr: &(String, Option<String>), others: &[&mut Part]| others.iter().all(|p| p.page.body.attrs.contains(attr));
    layout.body.attrs = first.page.body.attrs.iter().filter(|a| common(a, others)).cloned().collect();
    for page in std::iter::once(&mut *first).chain(others.iter_mut()).map(|p| &mut p.page) {
        page.body.attrs.retain(|a| !layout.body.attrs.contains(a));
    }
    if let Some(suffix) = title_suffix(parts) {
        for part in parts {
            for (_, title) in part.page.settings.iter_mut().filter(|(name, _)| *name == "title") {
                title.truncate(title.len() - suffix.len());
            }
        }
        layout.settings.push(("title_suffix", suffix));
    }
    Some(layout)
}

/// Whether it matters what comes before this in the head.
fn is_ordered(node: &Node) -> bool {
    let Node::Element(el) = node else { return false };
    let sheet = el.attr("rel").is_some_and(|rel| rel.to_ascii_lowercase().contains("stylesheet"));
    // a security policy covers what comes after it, and `<base>` the links after it
    let policy = el.name == "meta" && el.attr("http-equiv").is_some();
    matches!(el.name.as_str(), "style" | "script" | "noscript" | "base") || policy || (el.name == "link" && sheet)
}

/// ` | Rye & Co`, when every title ends with it.
fn title_suffix(parts: &[&mut Part]) -> Option<String> {
    let titles: Vec<&str> = parts
        .iter()
        .map(|p| p.page.settings.iter().find(|(name, _)| *name == "title").map(|(_, title)| title.as_str()))
        .collect::<Option<_>>()?;
    let first = *titles.first()?;
    let starts =
        [" | ", " – ", " — ", " - ", " · ", " :: "].iter().flat_map(|s| first.match_indices(s)).map(|(i, _)| i);
    let mut starts: Vec<usize> = starts.filter(|i| *i > 0).collect();
    starts.sort_unstable();
    let suffix = starts.into_iter().map(|i| &first[i..]).find(|suffix| {
        titles.iter().all(|title| title.strip_suffix(suffix).is_some_and(|rest| !rest.trim().is_empty()))
    })?;
    Some(suffix.to_string())
}

/// What all the pages start and end with, around a `slot` for what's left of them. Where one element holds the rest
/// of every page, like `<div class="page">`, it's shared too. `None` when there's nothing.
fn shared(pages: &mut [Vec<Node>], marked: &mut bool) -> Option<Vec<Node>> {
    let shortest = pages.iter().map(Vec::len).min()?;
    let prints: Vec<Vec<String>> =
        pages.iter().map(|nodes| nodes.iter().map(|n| print_node(n, false)).collect()).collect();
    let same = |at: &dyn Fn(&Vec<String>) -> usize| prints.iter().all(|p| p[at(p)] == prints[0][at(&prints[0])]);
    let mut start = (0..shortest).take_while(|i| same(&|_| *i)).count();
    let mut end = (1..=shortest - start).take_while(|i| same(&|p| p.len() - i)).count();
    // a line of text stays whole: `un<b>do</b>` has no space in it
    let in_line =
        |nodes: &Vec<Node>, i: usize| i > 0 && i < nodes.len() && is_inline(&nodes[i - 1]) && is_inline(&nodes[i]);
    while start > 0 && pages.iter().any(|nodes| in_line(nodes, start)) {
        start -= 1;
    }
    while end > 0 && pages.iter().any(|nodes| in_line(nodes, nodes.len() - end)) {
        end -= 1;
    }

    let mut take = |range: &dyn Fn(usize) -> std::ops::Range<usize>, pages: &mut [Vec<Node>]| -> Vec<Node> {
        let mut taken: Vec<Vec<Node>> =
            pages.iter_mut().map(|nodes| nodes.drain(range(nodes.len())).collect()).collect();
        let mut nodes = taken.swap_remove(0);
        let copies: Vec<&[Node]> = taken.iter().map(Vec::as_slice).collect();
        *marked |= unmark(&mut nodes, &copies);
        nodes
    };
    let after = take(&|len| len - end..len, pages);
    let mut out = take(&|_| 0..start, pages);

    let frame = |nodes: &Vec<Node>| match nodes.as_slice() {
        // a line of text stays in its element
        [Node::Element(el)] if is_frame(el) && (el.children.is_empty() || !el.children.iter().all(is_inline)) => {
            Some(open_tag(el, true))
        }
        _ => None,
    };
    let around = frame(&pages[0]).filter(|tag| pages.iter().all(|nodes| frame(nodes).as_ref() == Some(tag)));
    if around.is_some() {
        let mut inner: Vec<Vec<Node>> = vec![];
        let mut wrapper = Element::default();
        for nodes in pages.iter_mut() {
            if let Some(Node::Element(mut el)) = nodes.pop() {
                inner.push(std::mem::take(&mut el.children));
                wrapper = el;
            }
        }
        wrapper.children = shared(&mut inner, marked).unwrap_or_else(|| vec![slot()]);
        for (page, nodes) in pages.iter_mut().zip(inner) {
            *page = nodes;
        }
        out.push(Node::Element(wrapper));
    } else if start + end == 0 {
        return None;
    } else {
        out.push(slot());
    }
    out.extend(after);
    Some(out)
}

fn slot() -> Node {
    Node::Element(Element { name: "slot".into(), ..Element::default() })
}

/// An element as text, to compare it; without `marks`, the page a menu marks as the current one makes no difference.
fn print(el: &Element, marks: bool) -> String {
    let children: String = el.children.iter().map(|n| print_node(n, marks)).collect();
    format!("{}{children}</>", open_tag(el, marks))
}

fn print_node(node: &Node, marks: bool) -> String {
    match node {
        Node::Text(text) => format!("{text:?}"),
        Node::Comment(text) => format!("<!{text:?}>"),
        Node::Element(el) => print(el, marks),
    }
}

fn open_tag(el: &Element, marks: bool) -> String {
    let mut attrs = el.attrs.clone();
    if !marks {
        without_marks(&mut attrs);
    }
    attrs.sort();
    format!("<{} {attrs:?}>", el.name)
}

fn without_marks(attrs: &mut Vec<(String, Option<String>)>) {
    for (name, value) in attrs.iter_mut() {
        if let ("class", Some(classes)) = (name.as_str(), value) {
            let kept: Vec<&str> = classes.split_whitespace().filter(|c| !MARKS.contains(c)).collect();
            *classes = kept.join(" ");
        }
    }
    attrs.retain(|(name, value)| name != "aria-current" && !(name == "class" && value.as_deref() == Some("")));
}

/// Takes the marks off elements that don't have the same ones in every copy, and says whether there were any.
fn unmark(nodes: &mut [Node], copies: &[&[Node]]) -> bool {
    let mut found = false;
    for (i, node) in nodes.iter_mut().enumerate() {
        let Node::Element(el) = node else { continue };
        let others: Vec<&Element> = copies
            .iter()
            .filter_map(|c| if let Some(Node::Element(el)) = c.get(i) { Some(el) } else { None })
            .collect();
        let tag = open_tag(el, true);
        if others.iter().any(|other| open_tag(other, true) != tag) {
            without_marks(&mut el.attrs);
            found = true;
        }
        let children: Vec<&[Node]> = others.iter().map(|el| el.children.as_slice()).collect();
        found |= unmark(&mut el.children, &children);
    }
    found
}

/// Whether a file of the old site is a page.
pub fn is_page(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"))
}
