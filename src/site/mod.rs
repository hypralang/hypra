//! Builds a whole site from a folder, without a server: `pages/` become HTML, Markdown and JSON, `data/` is what
//! the pages read, and `public/` is copied. Everything is built in memory first, so a site with an error writes
//! nothing, and the preview (`hypra dev`) serves exactly what a build writes.

mod content;
pub mod dev;
mod links;
pub mod start;

use crate::check;
use crate::diag::Diagnostic;
use crate::ir::{Op, Program, esc};
use crate::{Frontend, Source, frontend, interp, lexer, parser, read_disk};
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::{fs, io};

/// The list of files a build wrote, so the next one removes those that are gone and nothing else.
const MANIFEST: &str = ".hypra-files";

/// Something a build found, ready to print.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub error: bool,
    pub text: String,
}

impl Message {
    fn new(error: bool, message: &str, file: &str, help: Option<&str>) -> Message {
        let mut text = format!("{}: {message}\n --> {file}\n", if error { "error" } else { "warning" });
        if let Some(help) = help {
            text.push_str(&format!("  = help: {help}\n"));
        }
        Message { error, text }
    }

    fn error(message: impl AsRef<str>, file: impl AsRef<str>, help: impl AsRef<str>) -> Message {
        Message::new(true, message.as_ref(), file.as_ref(), Some(help.as_ref()))
    }

    fn diagnostic(d: &Diagnostic, path: &str, text: &str) -> Message {
        Message { error: d.is_error(), text: d.render(path, text) }
    }
}

/// A file of the built site: written by Hypra, or copied from `public/`.
pub enum File {
    Text(String),
    Copy(PathBuf),
}

pub struct Site {
    /// The site's files by their path in it, with `/` between folders: `posts/hello/index.html`.
    pub files: BTreeMap<String, File>,
    pub messages: Vec<Message>,
    pub pages: usize,
    /// What's been reported, as it reads without the page it was found on.
    reported: HashSet<String>,
}

impl Site {
    pub fn errors(&self) -> usize {
        self.messages.iter().filter(|m| m.error).count()
    }

    fn add(&mut self, name: String, file: File, from: &str) {
        if self.files.contains_key(&name) {
            let message = format!("two files build to `{name}`");
            self.messages.push(Message::error(message, from, "rename one of them"));
            return;
        }
        self.files.insert(name, file);
    }
}

/// A page of the site: where it's served, and what lists of pages say about it.
struct Entry {
    /// The file it's built from, for messages.
    source: String,
    /// The path it's served at, percent-encoded: `/posts/hello/`.
    url: String,
    title: String,
    description: Option<String>,
    date: Option<String>,
    /// Kept out of the sitemap, the feed and llms.txt: the page says `robots: "noindex"`, or it's the 404 page.
    hidden: bool,
    /// The folder of the pages built from one list, like `/posts/`.
    list: Option<String>,
}

/// A `.hypra` file in `pages/`, and where its pages go.
struct Route {
    file: PathBuf,
    /// The folders it's in, then its name unless that's `index`.
    segments: Vec<String>,
    /// For `posts/[post].hypra`: the name each item gets, `post`, and the list they come from, `posts`.
    each: Option<(String, String)>,
}

/// Builds the site in `root`. `url` is its address, else the one in `data/site.json`; `drafts` also builds content
/// marked `draft: true`.
pub fn build(root: &Path, url: Option<&str>, drafts: bool) -> Site {
    let mut site = Site { files: BTreeMap::new(), messages: vec![], pages: 0, reported: HashSet::new() };
    let mut data = content::load(root, drafts, &mut site.messages);
    if let Some(url) = url {
        let about = data.entry("site").or_insert_with(|| json!({}));
        if about.is_object() {
            about["url"] = json!(url);
        }
    }
    let origin = origin(&mut data, &mut site.messages);
    let about = data.get("site").cloned().unwrap_or_default();

    let public = root.join("public");
    for (name, file) in walk(&public, &mut site.messages) {
        let from = shown(&file);
        if let Err(e) = fs::File::open(&file) {
            site.messages.push(Message::error(format!("can't read the file: {e}"), &from, "check that it's there"));
        }
        site.add(name, File::Copy(file), &from);
    }

    let routes = routes(root, &data, &mut site.messages);
    // every item knows the address of its page, so lists can link to it: a(post.url)
    for route in &routes {
        if let Some((_, list)) = &route.each
            && let Some(Json::Array(items)) = data.get_mut(list)
        {
            for item in items.iter_mut().filter_map(Json::as_object_mut) {
                let slug = item.get("slug").and_then(Json::as_str).unwrap_or_default().to_string();
                // empty when only other items name one of their own
                if item.get("url").is_none_or(Json::is_null) {
                    item.insert("url".into(), json!(address(&route.segments, Some(&slug))));
                }
            }
        }
    }

    let mut entries = vec![];
    let mut data = Json::Object(data);
    for route in &routes {
        page(route, &mut data, origin.as_deref(), &mut site, &mut entries);
    }
    site.pages = entries.len();
    if site.pages == 0 && site.errors() == 0 {
        site.messages.push(Message::error(
            "the site has no pages",
            shown(&root.join("pages")),
            "add pages/index.hypra, or start a new site with `hypra new my-site`",
        ));
    }
    lists(&mut site, &entries, origin.as_deref(), &about);
    // a file can't also be the folder of another one
    for name in site.files.keys() {
        let folder = name.match_indices('/').map(|(i, _)| &name[..i]).find(|folder| site.files.contains_key(*folder));
        if let Some(folder) = folder {
            let message = format!("`{folder}` is a file, and the folder of `{name}`");
            site.messages.push(Message::error(message, format!("public/{folder}"), "rename one of them"));
        }
    }
    if site.errors() == 0 {
        let broken = links::check(&site, &entries, origin.as_deref());
        site.messages.extend(broken);
    }
    site
}

/// The site's address without a slash at the end, from `url` in `data/site.json`.
fn origin(data: &mut Map<String, Json>, messages: &mut Vec<Message>) -> Option<String> {
    let url = data.get("site")?.get("url")?.as_str()?.trim_end_matches('/').to_string();
    let host = url.strip_prefix("https://").or(url.strip_prefix("http://")).unwrap_or_default();
    if host.is_empty() || host.contains(|c: char| matches!(c, '/' | '?' | '#' | '"' | '<' | '>') || c.is_whitespace()) {
        messages.push(Message::error(
            format!("the site's url `{url}` isn't the address of a domain"),
            "data/site.json",
            "write it like https://example.com; a site is built for the root of its domain",
        ));
        return None;
    }
    data["site"]["url"] = json!(url);
    Some(url)
}

/// The pages in `pages/`, with lists checked to exist.
fn routes(root: &Path, data: &Map<String, Json>, messages: &mut Vec<Message>) -> Vec<Route> {
    let mut routes: Vec<Route> = vec![];
    for (name, file) in walk(&root.join("pages"), messages) {
        let Some(name) = name.strip_suffix(".hypra") else { continue };
        // components and layouts are built by the pages that use them
        if fs::read_to_string(&file)
            .is_ok_and(|src| lexer::lex(&src, 0).and_then(parser::parse).is_ok_and(|items| check::is_library(&items)))
        {
            continue;
        }
        let mut segments: Vec<String> = name.split('/').map(String::from).collect();
        let last = segments.pop().unwrap_or_default();
        let mut each = None;
        if let Some(item) = last.strip_prefix('[').and_then(|n| n.strip_suffix(']')) {
            match list_for(item, &segments, data) {
                Ok(list) => {
                    // an item has one address, which lists link to
                    let other = routes.iter().find(|r| r.each.as_ref().is_some_and(|(_, l)| *l == list));
                    if let Some(other) = other {
                        messages.push(Message::error(
                            format!("{} already makes the pages of `{list}`", shown(&other.file)),
                            shown(&file),
                            "give this folder a name and a list of its own in data/",
                        ));
                        continue;
                    }
                    each = Some((item.to_string(), list));
                }
                Err((message, help)) => {
                    messages.push(Message::error(message, shown(&file), help));
                    continue;
                }
            }
        } else if last != "index" {
            segments.push(last);
        }
        if let Some(bad) = segments.iter().find(|s| !is_slug(s)) {
            messages.push(Message::error(
                format!("`{bad}` can't be part of a page's address"),
                shown(&file),
                "use letters, digits, dashes, dots and underscores",
            ));
            continue;
        }
        routes.push(Route { file, segments, each });
    }
    routes
}

/// The list `posts/[post].hypra` makes a page for each item of: the data named like its folder.
fn list_for(item: &str, folders: &[String], data: &Map<String, Json>) -> Result<String, (String, String)> {
    let Some(list) = folders.last() else {
        return Err((
            format!("`[{item}]` has no list to make pages from"),
            format!(
                "put it in a folder named like the list: pages/posts/[{item}].hypra makes a page per item of data/posts"
            ),
        ));
    };
    if !content::is_name(item) || item == "path" || data.contains_key(item) {
        return Err((
            format!("`{item}` can't be the name of an item"),
            "use a name no other data has, like [post]; the page gets the item with props(post: Post)".to_string(),
        ));
    }
    match data.get(list) {
        Some(Json::Array(items)) => match items
            .iter()
            .find(|i| !i.get("slug").and_then(Json::as_str).is_some_and(|slug| is_slug(slug) && slug != "index"))
        {
            None => match items
                .iter()
                .filter_map(|i| i.get("date"))
                .find(|d| !d.is_null() && !d.as_str().is_some_and(content::is_date))
            {
                Some(date) => Err((
                    format!("an item of `{list}` has the date {date}, which isn't one"),
                    "write it like 2026-12-26".to_string(),
                )),
                None => Ok(list.clone()),
            },
            Some(item) => {
                let slug = item.get("slug").map_or("no slug".to_string(), |s| format!("the slug {s}"));
                Err((
                    format!("an item of `{list}` has {slug}, so it has no address"),
                    "give every item a `slug` of letters, digits, dashes, dots and underscores, like \"hello-world\""
                        .to_string(),
                ))
            }
        },
        Some(_) => Err((
            format!("the data `{list}` isn't a list"),
            format!("[{item}] makes a page per item of a list, so data/{list}.json holds [ ... ]"),
        )),
        None => Err((
            format!("there's no data `{list}` to make pages from"),
            format!("add data/{list}/ with a Markdown file per page, or data/{list}.json with a list"),
        )),
    }
}

/// Builds the pages of one file: one, or one per item of its list.
fn page(route: &Route, data: &mut Json, origin: Option<&str>, site: &mut Site, entries: &mut Vec<Entry>) {
    let file = shown(&route.file);
    let Frontend { program, diagnostics, sources } = frontend(&file, &read_disk, true);
    site.report(&diagnostics, &sources, None);
    let Some(mut program) = program else { return };

    let Some((name, list)) = &route.each else {
        let not_found = route.segments == ["404"];
        let url = if not_found { "/404.html".to_string() } else { address(&route.segments, None) };
        let output = match not_found {
            true => "404".to_string(),
            false => [&route.segments[..], &["index".to_string()]].concat().join("/"),
        };
        let place = Place { url, output, not_found, date: None, list: None };
        render(&mut program, data, place, &sources, origin, site, entries);
        return;
    };
    let items = data[list].as_array().cloned().unwrap_or_default();
    for item in items {
        let slug = item["slug"].as_str().unwrap_or_default().to_string();
        let place = Place {
            url: address(&route.segments, Some(&slug)),
            output: [&route.segments[..], &[slug, "index".to_string()]].concat().join("/"),
            not_found: false,
            date: item.get("date").and_then(Json::as_str).filter(|d| content::is_date(d)).map(String::from),
            list: Some(address(&route.segments, None)),
        };
        data[name.as_str()] = item;
        render(&mut program, data, place, &sources, origin, site, entries);
    }
    if let Some(data) = data.as_object_mut() {
        data.remove(name);
    }
}

/// Where a page goes.
struct Place {
    url: String,
    /// Its files without their extension: `posts/hello/index`.
    output: String,
    not_found: bool,
    date: Option<String>,
    list: Option<String>,
}

fn render(
    program: &mut Program,
    data: &mut Json,
    place: Place,
    sources: &[Source],
    origin: Option<&str>,
    site: &mut Site,
    entries: &mut Vec<Entry>,
) {
    let Place { url, output, not_found, date, list } = place;
    data["path"] = json!(url);
    if not_found {
        // a missing address has no Markdown of its own: every one shows the same page
        program.ops.retain(|op| !matches!(op, Op::AlternateLink { .. }));
    }
    for op in &mut program.ops {
        // the page's Markdown is next to it; an address from the root works wherever the page is shown
        if let Op::AlternateLink { stem, .. } = op {
            *stem = format!("{url}index");
        }
    }
    let mut result = interp::run(program, data);
    let mut diagnostics = std::mem::take(&mut result.diagnostics);
    for d in &mut diagnostics {
        if d.code == "TYPE-001" {
            let name = d.message.split('`').nth(1).unwrap_or_default();
            d.help = Some(format!("add data/{name}.json, or a folder data/{name}/ of Markdown files"));
        }
    }
    let source = sources.first().map(|s| s.path.clone()).unwrap_or_default();
    site.report(&diagnostics, sources, list.is_some().then_some(url.as_str()));
    if diagnostics.iter().any(Diagnostic::is_error) {
        return;
    }

    let mut html = result.html;
    let head = html.find("</head>").unwrap_or(0);
    if let Some(origin) = origin.filter(|_| !not_found) {
        // the page's address, in all of its versions, unless it names another one
        if !html[..head].contains("rel=\"canonical\"") {
            let address = format!("{origin}{url}");
            let mut tags = format!("  <link rel=\"canonical\" href=\"{}\">\n", esc(&address));
            if !html[..head].contains("property=\"og:url\"") {
                tags.push_str(&format!("  <meta property=\"og:url\" content=\"{}\">\n", esc(&address)));
            }
            html.insert_str(head, &tags);
            if let Some(end) = result.markdown.find("\n---\n") {
                result.markdown.insert_str(end + 1, &format!("canonical: {}\n", json!(address)));
            }
            result.json["canonical"] = json!(address);
        }
    }
    let noindex = links::tags(&html).iter().any(|t| {
        t.name == "meta" && t.attr("name") == Some("robots") && t.attr("content").is_some_and(|c| c.contains("noindex"))
    });
    let text = |key: &str| result.json[key].as_str().map(String::from);
    let (title, description) = (text("title").unwrap_or_default(), text("description"));
    site.add(format!("{output}.html"), File::Text(html), &source);
    if !not_found {
        site.add(format!("{output}.md"), File::Text(result.markdown), &source);
        let json = serde_json::to_string_pretty(&result.json).unwrap_or_default() + "\n";
        site.add(format!("{output}.json"), File::Text(json), &source);
    }
    entries.push(Entry { source, url, title, description, date, hidden: noindex || not_found, list });
}

impl Site {
    /// Adds what the compiler found, each problem once: the pages of one list usually share it. `on` is the page it
    /// was found on, when the file makes several.
    fn report(&mut self, diagnostics: &[Diagnostic], sources: &[Source], on: Option<&str>) {
        for d in diagnostics {
            let (path, text) = sources.get(d.pos.file).map_or(("", ""), |s| (s.path.as_str(), s.text.as_str()));
            if !self.reported.insert(d.render(path, text)) {
                continue;
            }
            let mut d = d.clone();
            if let Some(on) = on {
                d.message = format!("{} (on {on})", d.message);
            }
            self.messages.push(Message::diagnostic(&d, path, text));
        }
    }
}

/// The files that list the site's pages: a sitemap and a feed when the site has an address, and `llms.txt`. A file
/// of the same name in `public/` is used instead.
fn lists(site: &mut Site, entries: &[Entry], origin: Option<&str>, about: &Json) {
    let mut listed: Vec<&Entry> = entries.iter().filter(|e| !e.hidden).collect();
    listed.sort_by_key(|e| e.url != "/");
    let mut found: Vec<(String, String)> = vec![];
    let name = about
        .get("name")
        .and_then(Json::as_str)
        .unwrap_or_else(|| entries.iter().find(|e| e.url == "/").map_or("This site", |home| home.title.as_str()));

    let mut llms = format!("# {}\n", one_line(name));
    if let Some(description) = about.get("description").and_then(Json::as_str) {
        llms.push_str(&format!("\n> {}\n", one_line(description)));
    }
    llms.push_str("\n## Pages\n\n");
    for e in &listed {
        let description = e.description.as_ref().map(|d| format!(": {}", one_line(d))).unwrap_or_default();
        let title = one_line(&e.title).replace('[', "\\[").replace(']', "\\]");
        llms.push_str(&format!("- [{title}]({}{}index.md){description}\n", origin.unwrap_or_default(), e.url));
    }
    found.push(("llms.txt".into(), llms));

    if let Some(origin) = origin {
        let urls: String = listed
            .iter()
            .map(|e| {
                let date = e.date.as_ref().map(|d| format!("<lastmod>{d}</lastmod>")).unwrap_or_default();
                format!("  <url><loc>{}</loc>{date}</url>\n", esc(&format!("{origin}{}", e.url)))
            })
            .collect();
        let sitemap = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n{urls}</urlset>\n"
        );
        found.push(("sitemap.xml".into(), sitemap));
        found.push(("robots.txt".into(), format!("User-agent: *\nAllow: /\n\nSitemap: {origin}/sitemap.xml\n")));

        let mut feeds: BTreeMap<&str, Vec<&Entry>> = BTreeMap::new();
        for e in &listed {
            if let (Some(list), Some(_)) = (&e.list, &e.date) {
                feeds.entry(list).or_default().push(e);
            }
        }
        for (list, mut posts) in feeds {
            posts.sort_by(|a, b| b.date.cmp(&a.date));
            // the page that lists them: the folder's own, or else the home page
            let home = if listed.iter().any(|e| e.url == list) { list } else { "/" };
            found.push((
                format!("{}feed.xml", decoded(&list[1..])),
                feed(name, &format!("{origin}{list}feed.xml"), &format!("{origin}{home}"), origin, &posts),
            ));
        }
    }
    for (name, text) in found {
        site.files.entry(name).or_insert(File::Text(text));
    }
}

/// An Atom feed of a list's pages, newest first. `address` is its own, `home` that of the page that lists them.
fn feed(name: &str, address: &str, home: &str, origin: &str, posts: &[&Entry]) -> String {
    let time = |e: &Entry| format!("{}T00:00:00Z", e.date.as_deref().unwrap_or_default());
    let (address, home) = (esc(address), esc(home));
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<feed xmlns=\"http://www.w3.org/2005/Atom\">\n  <title>{0}</title>\n  \
         <id>{address}</id>\n  <link rel=\"self\" href=\"{address}\"/>\n  <link href=\"{home}\"/>\n  \
         <updated>{1}</updated>\n  <author><name>{0}</name></author>\n",
        xml(name),
        posts.first().map(|e| time(e)).unwrap_or_default()
    );
    for e in posts {
        let url = esc(&format!("{origin}{}", e.url));
        out.push_str(&format!(
            "  <entry>\n    <title>{}</title>\n    <id>{url}</id>\n    <link href=\"{url}\"/>\n    <updated>{}</updated>\n",
            xml(&e.title),
            time(e)
        ));
        if let Some(d) = &e.description {
            out.push_str(&format!("    <summary>{}</summary>\n", xml(d)));
        }
        out.push_str("  </entry>\n");
    }
    out + "</feed>\n"
}

/// Text in XML, which has no way to write most control characters.
fn xml(text: &str) -> String {
    esc(&text.replace(|c: char| c.is_control() && !c.is_whitespace(), ""))
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Letters, digits, dashes, dots and underscores: a part of an address that's also a safe file name.
pub(crate) fn is_slug(text: &str) -> bool {
    text.starts_with(char::is_alphanumeric)
        && !text.ends_with('.')
        && text.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '.' | '_'))
}

/// The address of a page: `/posts/hello/`, percent-encoded.
fn address(segments: &[String], slug: Option<&str>) -> String {
    let mut out = "/".to_string();
    for part in segments.iter().map(String::as_str).chain(slug) {
        for byte in part.bytes() {
            match byte {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' => out.push(byte as char),
                _ => out.push_str(&format!("%{byte:02X}")),
            }
        }
        out.push('/');
    }
    out
}

/// Undoes percent-encoding; what isn't valid stays as it is.
fn decoded(url: &str) -> String {
    let bytes = url.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok());
        match hex.filter(|h| bytes[i] == b'%' && h.bytes().all(|b| b.is_ascii_hexdigit())) {
            Some(hex) => {
                out.push(u8::from_str_radix(hex, 16).unwrap_or(b'%'));
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A path as messages show it: `/` on every system, and no `./` in front.
fn shown(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    text.strip_prefix("./").unwrap_or(&text).to_string()
}

/// Every file in a folder and its subfolders, by its path in the folder, in order. No folder is no files.
fn walk(folder: &Path, messages: &mut Vec<Message>) -> Vec<(String, PathBuf)> {
    fn visit(folder: &Path, prefix: &str, found: &mut Vec<(String, PathBuf)>) -> io::Result<()> {
        for entry in fs::read_dir(folder)? {
            let path = entry?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if matches!(name.as_str(), ".DS_Store" | "Thumbs.db" | ".git") {
                continue;
            }
            if path.is_dir() {
                visit(&path, &format!("{prefix}{name}/"), found)?;
            } else {
                found.push((format!("{prefix}{name}"), path));
            }
        }
        Ok(())
    }
    let mut found = vec![];
    if folder.is_dir()
        && let Err(e) = visit(folder, "", &mut found)
    {
        messages.push(Message::error(format!("can't read the folder: {e}"), shown(folder), "check its permissions"));
    }
    found.sort();
    found
}

/// Why a folder can't take the site, if it can't: the site's own files are in it.
pub fn unusable_output(root: &Path, out: &Path) -> Option<String> {
    let absolute = |path: &Path| {
        let path = std::path::absolute(path).unwrap_or(path.to_path_buf());
        crate::normalize(&path)
    };
    let (root, out) = (absolute(root), absolute(out));
    let sources = ["pages", "data", "public", "layouts", "components"].map(|name| root.join(name));
    (root.starts_with(&out) || sources.iter().any(|s| out.starts_with(s)))
        .then(|| format!("can't build into {}: the site's own files are there; use a folder of its own", out.display()))
}

/// Writes the site into `out` and removes what the last build wrote there that's no longer part of it. Files
/// something else put there stay.
pub fn write(site: &Site, out: &Path) -> io::Result<()> {
    fs::create_dir_all(out)?;
    let manifest = out.join(MANIFEST);
    let before: Vec<String> =
        fs::read_to_string(&manifest).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    for name in before.iter().filter(|name| !site.files.contains_key(*name)) {
        // only ever inside `out`, whatever the list says
        if !Path::new(name).components().all(|c| matches!(c, Component::Normal(_))) {
            continue;
        }
        let path = out.join(name);
        // the old list stays until its files are gone, so the next build tries again
        if let Err(e) = fs::remove_file(&path)
            && fs::symlink_metadata(&path).is_ok()
        {
            return Err(io::Error::new(e.kind(), format!("can't remove {}: {e}", path.display())));
        }
        // and the folders that are empty now
        for folder in path.ancestors().skip(1).take_while(|f| *f != out) {
            if fs::remove_dir(folder).is_err() {
                break;
            }
        }
    }
    // the list comes first, so the next build knows the files of one that stops halfway
    let names: Vec<&String> = site.files.keys().collect();
    fs::write(manifest, serde_json::to_string(&names)? + "\n")?;
    for (name, file) in &site.files {
        let path = out.join(name);
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        match file {
            File::Text(text) => fs::write(&path, text)?,
            File::Copy(from) => fs::write(&path, fs::read(from)?)?,
        }
    }
    Ok(())
}
