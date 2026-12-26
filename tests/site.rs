//! Whole sites: what `hypra new`, `hypra site` and `hypra dev` do with a folder.
#![cfg(feature = "site")]

use hypra::site::{self, File, Site};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{fs, io::Read, io::Write};

/// A folder for one test, with these files in it.
fn folder(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("site-{name}"));
    let _ = fs::remove_dir_all(&root);
    put(&root, files);
    root
}

fn put(root: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

fn text<'a>(site: &'a Site, name: &str) -> &'a str {
    match site.files.get(name) {
        Some(File::Text(text)) => text,
        _ => panic!("no {name} in {:?}\n{}", site.files.keys(), said(site)),
    }
}

fn said(site: &Site) -> String {
    site.messages.iter().map(|m| m.text.as_str()).collect()
}

/// A page with this body, which can use any data declared in `props`.
fn page(props: &str, body: &str) -> String {
    let props = if props.is_empty() { String::new() } else { format!("  props({props})\n") };
    format!(
        "page(title: \"T\", description: \"A test page with a description long enough for search results.\") {{\n{props}  h1 \"H\"\n{body}\n}}\n"
    )
}

const POST: &str = "page(title: \"{post.title}\", description: \"A post with a description long enough for search results.\") {\n  \
     props(post: Post, path: Text)\n  h1 \"{post.title}\"\n  p(id: \"path\") \"{path}\"\n  \
     allow(\"SEC-002\") \"own files\"\n  raw(markdown: post.markdown) \"{post.html}\"\n}\n";

#[test]
fn a_new_site_builds_without_a_message() {
    let root = folder("new", &[]);
    site::start::create(&root).unwrap();
    let built = site::build(&root, Some("https://example.com"), false);
    assert_eq!(said(&built), "");
    assert_eq!(built.pages, 4);
    // and never writes over files that are there
    assert!(site::start::create(&root).is_err());
    for (name, text) in site::start::FILES.iter().filter(|(name, _)| name.ends_with(".hypra")) {
        assert_eq!(hypra::fmt::format(text).unwrap(), *text, "{name} isn't formatted");
    }
}

#[test]
fn a_list_makes_a_page_per_item() {
    let root = folder(
        "list",
        &[
            (
                "pages/index.hypra",
                &page("posts: List", "  ul { for post in posts { li { a(post.url) \"{post.title}\" } } }"),
            ),
            ("pages/posts/[post].hypra", POST),
            ("data/posts/old.md", "---\ntitle: Old\ndate: 2025-01-01\n---\n## Part\n\nText with *stress*.\n"),
            ("data/posts/new.md", "---\ntitle: New\ndate: 2026-01-01\nimage: /x.jpg\n---\nHi\n"),
            ("data/posts/über.md", "---\ntitle: Middle\ndate: 2025-06-01\n---\nHi\n"),
            ("data/posts/later.md", "---\ntitle: Later\ndate: 2026-02-01\ndraft: true\n---\nHi\n"),
            ("data/site.json", "{\"name\": \"A & B\", \"url\": \"https://example.com/\"}"),
        ],
    );
    let built = site::build(&root, None, false);
    assert_eq!(said(&built), "");
    let index = text(&built, "index.html");
    let at = |title: &str| index.find(title).unwrap_or_else(|| panic!("{title} isn't listed"));
    assert!(at(">New<") < at(">Middle<") && at(">Middle<") < at(">Old<"), "newest first: {index}");
    assert!(!index.contains("Later"), "a draft is left out");

    let old = text(&built, "posts/old/index.html");
    assert!(old.contains("<p id=\"path\">/posts/old/</p>") && old.contains("<h2 id=\"part\">Part</h2>"), "{old}");
    assert!(old.contains("<link rel=\"canonical\" href=\"https://example.com/posts/old/\">"), "{old}");
    assert!(old.contains("href=\"/posts/old/index.md\""), "{old}");
    let markdown = text(&built, "posts/old/index.md");
    assert!(markdown.contains("## Part\n\nText with *stress*.\n"), "the Markdown is the author's: {markdown}");
    assert!(markdown.contains("\ncanonical: \"https://example.com/posts/old/\"\n---\n"), "{markdown}");
    assert!(text(&built, "posts/old/index.json").contains("\"canonical\": \"https://example.com/posts/old/\""));

    assert!(text(&built, "sitemap.xml").contains("<loc>https://example.com/posts/%C3%BCber/</loc><lastmod>2025-06-01"));
    assert!(built.files.contains_key("posts/über/index.html"));
    let feed = text(&built, "posts/feed.xml");
    assert!(
        feed.contains("<title>A &amp; B</title>") && feed.find("New").unwrap() < feed.find("Old").unwrap(),
        "{feed}"
    );
    assert!(text(&built, "llms.txt").starts_with("# A & B\n"));

    let preview = site::build(&root, None, true);
    assert!(preview.files.contains_key("posts/later/index.html"), "the preview shows drafts");
}

#[test]
fn a_list_with_an_order_keeps_it() {
    let root = folder(
        "order",
        &[
            ("pages/index.hypra", &page("steps: List", "  for step in steps { p \"{step.slug}\" }")),
            ("data/steps/a.json", "{\"order\": 10}"),
            ("data/steps/b.json", "{\"order\": 2}"),
        ],
    );
    let built = site::build(&root, None, false);
    let index = text(&built, "index.html");
    assert!(index.find("<p>b</p>").unwrap() < index.find("<p>a</p>").unwrap(), "{index}");
    assert!(!built.files.contains_key("sitemap.xml"), "a sitemap needs the site's address");
}

#[test]
fn mistakes_are_errors_and_say_where() {
    let index = page("", "");
    let ok = [("pages/index.hypra", index.as_str())];
    for (name, files, expected) in [
        ("no-list", &[("pages/posts/[post].hypra", POST)][..], &["no data `posts`", "add data/posts/"][..]),
        ("no-folder", &[("pages/[post].hypra", POST)], &["`[post]` has no list"]),
        ("no-slug", &[("pages/posts/[post].hypra", POST), ("data/posts.json", "[{\"title\": \"A\"}]")], &["no slug"]),
        (
            "bad-slug",
            &[("pages/posts/[post].hypra", POST), ("data/posts.json", "[{\"title\": \"A\", \"slug\": \"../../a\"}]")],
            &["the slug \"../../a\""],
        ),
        ("not-a-list", &[("pages/posts/[post].hypra", POST), ("data/posts.json", "{}")], &["`posts` isn't a list"]),
        ("alt", &[("data/a.md", "---\nt: x\n---\n\nHi ![](/a.jpg)\n")], &["A11Y-001", "data/a.md:5:4"]),
        ("h1", &[("data/a.md", "# Hi\n")], &["SEO-003", "start at ##"]),
        ("json", &[("data/a.json", "{\n  \"a\": 1,\n}")], &["valid JSON", "data/a.json:3:1"]),
        ("front", &[("data/a.md", "---\ndate: May\n---\n")], &["isn't a date", "data/a.md:2"]),
        ("open", &[("data/a.md", "---\ntitle: A\n")], &["never closed"]),
        ("name", &[("data/my-team.json", "[]")], &["`my-team` can't be the name"]),
        ("twice", &[("data/a.json", "[]"), ("data/a/x.md", "")], &["the data `a` is there twice"]),
        ("both", &[("public/index.html", "x")], &["two files build to `index.html`"]),
        (
            "clash",
            &[("public/a", "x"), ("pages/a.hypra", &index)],
            &["`a` is a file, and the folder of `a/index.html`"],
        ),
        ("draft", &[("data/posts/a.md", "---\ndraft: yes\n---\n")], &["neither true nor false", "data/posts/a.md"]),
        ("draft-list", &[("data/posts.json", "[{\"draft\": \"true\"}]")], &["neither true nor false"]),
        ("json-date", &[("data/posts/a.json", "{\"date\": \"2026-1-5\"}")], &["isn't a date", "data/posts/a.json"]),
        (
            "list-date",
            &[("pages/posts/[post].hypra", POST), ("data/posts.json", "[{\"slug\": \"a\", \"date\": \"May\"}]")],
            &["the date \"May\""],
        ),
        (
            "two-routes",
            &[("pages/de/posts/[post].hypra", POST), ("pages/en/posts/[post].hypra", POST), ("data/posts/a.md", "x")],
            &["pages/de/posts/[post].hypra already makes the pages of `posts`"],
        ),
        ("url", &[("data/site.json", "{\"url\": \"https://example.com/blog\"}")], &["the root of its domain"]),
        ("prop", &[("pages/x.hypra", &page("team: List", ""))], &["TYPE-001", "add data/team.json"]),
    ] {
        let root = folder(name, &ok);
        put(&root, files);
        let built = site::build(&root, None, false);
        assert!(built.errors() > 0, "{name}: no error");
        for part in expected {
            assert!(said(&built).contains(part), "{name}: no `{part}` in\n{}", said(&built));
        }
    }
}

#[test]
fn drafts_stay_out_however_they_are_written() {
    let list =
        page("posts: List", "  for post in posts { if post.image { p \"image\" } a(post.url) \"{post.title}\" }");
    let own = "{\"title\": \"Own\", \"url\": \"https://other.example/\", \"html\": \"\", \"markdown\": \"\"}";
    let root = folder(
        "drafts",
        &[
            ("pages/index.hypra", &list),
            ("pages/posts/[post].hypra", POST),
            ("data/posts/secret.md", "---\ntitle: Secret\ndraft: True\nimage: /x.jpg\n---\n"),
            ("data/posts/year.md", "---\ntitle: Year\nslug: 2024\n---\n[<img src=\"/\" alt=\"Home\">](/)\n"),
            ("data/posts/own.json", own),
        ],
    );
    let built = site::build(&root, None, false);
    assert_eq!(said(&built), "");
    assert!(!text(&built, "llms.txt").contains("Secret") && !built.files.contains_key("posts/secret/index.html"));
    // a url one item has doesn't empty the others'
    let index = text(&built, "index.html");
    assert!(index.contains("href=\"/posts/2024/\"") && index.contains("href=\"https://other.example/\""), "{index}");

    let one = "[{\"slug\": \"a\", \"title\": \"A\", \"draft\": true}, \
               {\"slug\": 7, \"title\": \"B\", \"html\": \"\", \"markdown\": \"\"}]";
    let root = folder("drafts-json", &[("pages/posts/[post].hypra", POST), ("data/posts.json", one)]);
    let built = site::build(&root, None, false);
    assert_eq!((said(&built).as_str(), built.pages), ("", 1));
    assert!(built.files.contains_key("posts/7/index.html"));
}

#[test]
fn a_feed_is_where_its_address_says() {
    let post = "---\ntitle: A\ndate: 2026-01-01\n---\n";
    let root = folder("feed", &[("pages/über/posts/[post].hypra", POST), ("data/posts/a.md", post)]);
    let built = site::build(&root, Some("https://example.com"), false);
    assert!(text(&built, "über/posts/feed.xml").contains("https://example.com/%C3%BCber/posts/feed.xml"));
}

#[cfg(unix)]
#[test]
fn an_unreadable_public_file_stops_the_build() {
    let root = folder("unreadable", &[("pages/index.hypra", &page("", "")), ("public/a.txt", "x")]);
    std::os::unix::fs::symlink("nowhere", root.join("public/z.pdf")).unwrap();
    let built = site::build(&root, None, false);
    assert!(built.errors() == 1 && said(&built).contains("public/z.pdf"), "{}", said(&built));
}

#[cfg(unix)]
#[test]
fn a_file_that_cant_be_removed_is_tried_again() {
    use std::os::unix::fs::PermissionsExt;
    let root = folder("stuck", &[("pages/index.hypra", &page("", "")), ("pages/old.hypra", &page("", ""))]);
    let (out, old) = (root.join("dist"), root.join("dist/old"));
    site::write(&site::build(&root, None, false), &out).unwrap();
    fs::remove_file(root.join("pages/old.hypra")).unwrap();
    let built = site::build(&root, None, false);
    fs::set_permissions(&old, fs::Permissions::from_mode(0o555)).unwrap();
    // root ignores permissions, so there it's removed the first time
    let first = site::write(&built, &out);
    assert!(first.is_err() || !old.exists());
    if old.exists() {
        fs::set_permissions(&old, fs::Permissions::from_mode(0o755)).unwrap();
        site::write(&built, &out).unwrap();
    }
    assert!(!old.exists());
}

#[test]
fn a_problem_on_every_page_of_a_list_is_said_once() {
    let root = folder(
        "once",
        &[
            ("pages/index.hypra", &page("", "")),
            ("pages/posts/[post].hypra", &POST.replace("{path}", "{post.nope}")),
            ("data/posts.json", "[{\"slug\": \"a\", \"title\": \"A\"}, {\"slug\": \"b\", \"title\": \"B\"}]"),
        ],
    );
    let built = site::build(&root, None, false);
    assert_eq!(said(&built).matches("has no field `nope`").count(), 1, "{}", said(&built));
    assert!(said(&built).contains("(on /posts/a/)"), "{}", said(&built));
}

#[test]
fn links_to_nothing_are_warnings() {
    let links = [
        ("/about/", true),
        ("/about", true),
        ("about/", true),
        ("/about/?x=1#part", true),
        ("#here", true),
        ("https://example.com/about/", true),
        ("https://other.example/x", true),
        ("mailto:a@example.com", true),
        ("//cdn.example/x.js", true),
        ("/style%20s.css", true),
        ("/nope", false),
        ("/about/#nope", false),
        ("https://example.com/nope2", false),
        ("../../nope3", false),
    ];
    let body: String =
        links.iter().enumerate().map(|(i, (to, _))| format!("  a(\"{to}\") \"Link number {i}\"\n")).collect();
    let root = folder(
        "links",
        &[
            (
                "pages/index.hypra",
                &page("", &format!("{body}  p(id: \"here\") \"x\"\n  img(\"/gone.jpg\", alt: \"A gone thing\")")),
            ),
            ("pages/about.hypra", &page("", "  p(id: \"part\") \"x\"")),
            ("public/style s.css", ""),
        ],
    );
    let built = site::build(&root, Some("https://example.com"), false);
    assert_eq!(built.errors(), 0, "{}", said(&built));
    let said = said(&built);
    for (link, works) in links {
        assert_eq!(!said.contains(&format!("`{link}`")), works, "{link}:\n{said}");
    }
    assert!(said.contains("`/gone.jpg` isn't in the site"), "{said}");
}

#[test]
fn a_build_removes_only_what_the_last_one_wrote() {
    let root = folder("write", &[("pages/index.hypra", &page("", "")), ("pages/old/deep.hypra", &page("", ""))]);
    let out = root.join("dist");
    site::write(&site::build(&root, None, false), &out).unwrap();
    assert!(out.join("old/deep/index.html").exists());
    fs::write(out.join("CNAME"), "example.com").unwrap();
    fs::write(root.join("keep.txt"), "x").unwrap();
    // even a list of files that points outside the folder
    fs::write(
        out.join(".hypra-files"),
        "[\"old/deep/index.html\", \"old/deep/index.md\", \"old/deep/index.json\", \"../keep.txt\"]",
    )
    .unwrap();
    fs::remove_file(root.join("pages/old/deep.hypra")).unwrap();
    site::write(&site::build(&root, None, false), &out).unwrap();
    assert!(!out.join("old").exists(), "the page and its empty folders are gone");
    assert!(out.join("CNAME").exists() && root.join("keep.txt").exists() && out.join("index.html").exists());

    for (folder, usable) in [("", false), ("pages", false), ("public/x", false), ("x/../data", false), ("dist", true)] {
        assert_eq!(site::unusable_output(&root, &root.join(folder)).is_none(), usable, "{folder}");
    }
}

#[test]
fn a_site_with_an_error_writes_nothing() {
    let root = folder("error", &[("pages/index.hypra", &page("", "  img(\"/a.jpg\")"))]);
    let run = Command::new(env!("CARGO_BIN_EXE_hypra")).arg("site").arg(&root).output().unwrap();
    assert_eq!(run.status.code(), Some(1));
    assert!(!root.join("dist").exists());
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(stderr.contains("A11Y-001") && stderr.contains("1 error"), "{stderr}");
}

/// One request to the preview, as a browser sends it: the whole answer.
fn get(port: u16, path: &str, headers: &str) -> String {
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(stream, "GET {path} HTTP/1.1\r\n{headers}\r\n").unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

#[test]
fn the_preview_follows_the_files() {
    let root = folder("dev", &[("pages/index.hypra", &page("", "")), ("pages/about.hypra", &page("", "  p \"One\""))]);
    let listener = site::dev::listen(0, true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let served = root.clone();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || site::dev::serve(&served, &served.join("dist"), None, listener, |_| {}))
        .unwrap();
    let host = format!("Host: localhost:{port}\r\n");

    let about = get(port, "/about/", &host);
    assert!(about.starts_with("HTTP/1.1 200") && about.contains("<p>One</p>") && about.contains("/_hypra/changes?1"));
    assert!(get(port, "/about", &host).contains("Location: /about/\r\n"));
    assert!(get(port, "//about", &host).contains("Location: /about/\r\n"));
    assert!(get(port, "/about/", &format!("{host}Accept: text/markdown\r\n")).contains("\r\n\r\n---\ntitle: \"T\""));
    assert!(get(port, "/../pages/index.hypra", &host).starts_with("HTTP/1.1 404"));
    assert!(get(port, "/", "Host: attacker.example\r\n").starts_with("HTTP/1.1 403"));

    // a request for changes is answered when there is one
    put(&root, &[("pages/about.hypra", &page("", "  img(\"/a.jpg\")"))]);
    assert!(get(port, "/_hypra/changes?1", &host).ends_with("\r\n\r\n2"));
    let broken = get(port, "/", &host);
    assert!(broken.starts_with("HTTP/1.1 500") && broken.contains("A11Y-001"), "{broken}");
    put(&root, &[("pages/about.hypra", &page("", "  p \"Two\""))]);
    assert!(get(port, "/_hypra/changes?2", &host).ends_with("\r\n\r\n3"));
    assert!(get(port, "/about/", &host).contains("<p>Two</p>"));
}
