//! `hypra dev`: a server for one person's browser. It builds the site again when a file changes and reloads the
//! page; while the site has an error, every page shows the error instead.

use super::{File, Message, Site, build, decoded, links::resolve};
use crate::ir::esc;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;
use std::{fs, thread};

/// Where the page asks whether the site changed since the version it shows.
const CHANGES: &str = "/_hypra/changes";
/// How long a request may take to arrive, and how long one for changes is kept open.
const PATIENCE: Duration = Duration::from_secs(20);

/// The site as it is now, and a number that goes up with every build.
struct Preview {
    now: Mutex<(u64, Arc<Site>)>,
    changed: Condvar,
}

impl Preview {
    fn lock(&self) -> MutexGuard<'_, (u64, Arc<Site>)> {
        self.now.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Opens the port, or the next free one when nobody asked for this one in particular.
pub fn listen(port: u16, exactly: bool) -> io::Result<TcpListener> {
    let last = if exactly { port } else { port.saturating_add(20) };
    let mut port = port;
    loop {
        match TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
            Err(e) if e.kind() == io::ErrorKind::AddrInUse && port < last => port += 1,
            result => return result,
        }
    }
}

/// Serves the site in `root` until the program is stopped, and calls `built` with every build. Files in `out`
/// aren't watched: a build writes there.
pub fn serve(
    root: &Path,
    out: &Path,
    url: Option<&str>,
    listener: TcpListener,
    built: impl Fn(&Site),
) -> io::Result<()> {
    let mut seen = snapshot(root, out);
    let site = build(root, url, true);
    built(&site);
    let preview = Arc::new(Preview { now: Mutex::new((1, Arc::new(site))), changed: Condvar::new() });
    let shared = Arc::clone(&preview);
    thread::Builder::new().name("server".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            let preview = Arc::clone(&shared);
            // a browser that goes away in the middle of an answer is no problem of the server's
            let _ = thread::Builder::new().spawn(move || answer(stream, &preview));
        }
    })?;
    loop {
        thread::sleep(Duration::from_millis(250));
        let now = snapshot(root, out);
        if now == seen {
            continue;
        }
        seen = now;
        let site = build(root, url, true);
        built(&site);
        let mut current = preview.lock();
        *current = (current.0 + 1, Arc::new(site));
        preview.changed.notify_all();
    }
}

/// Changes when a file in the folder is added, removed or saved.
fn snapshot(root: &Path, out: &Path) -> u64 {
    fn visit(folder: &Path, out: &Path, hasher: &mut DefaultHasher) {
        let Ok(entries) = fs::read_dir(folder) else { return };
        let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with('.') || name == "node_modules" || path == out {
                continue;
            }
            path.hash(hasher);
            match fs::metadata(&path) {
                Ok(m) if m.is_dir() => visit(&path, out, hasher),
                Ok(m) => (m.len(), m.modified().ok()).hash(hasher),
                Err(_) => {}
            }
        }
    }
    let mut hasher = DefaultHasher::new();
    visit(root, out, &mut hasher);
    hasher.finish()
}

struct Request {
    method: String,
    path: String,
    query: String,
    host: String,
    accept: String,
}

/// Reads a request's first line and headers, which is all a static site needs of it.
fn request(stream: &TcpStream) -> Option<Request> {
    // more than any browser sends
    let mut reader = BufReader::new(stream.take(64 * 1024));
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut words = line.split_whitespace();
    let (method, target) = (words.next()?.to_string(), words.next()?);
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut request =
        Request { method, path: path.into(), query: query.into(), host: String::new(), accept: String::new() };
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 || line.trim().is_empty() {
            return Some(request);
        }
        if let Some((name, value)) = line.split_once(':') {
            match name.to_ascii_lowercase().as_str() {
                "host" => request.host = value.trim().to_string(),
                "accept" => request.accept = value.trim().to_string(),
                _ => {}
            }
        }
    }
}

fn answer(mut stream: TcpStream, preview: &Preview) -> io::Result<()> {
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let Some(request) = request(&stream) else { return Ok(()) };
    let head = request.method == "HEAD";
    let mut send = |status: &str, headers: &str, body: &[u8]| {
        write!(
            stream,
            "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
            body.len()
        )?;
        stream.write_all(if head { b"" } else { body })
    };
    let text = "Content-Type: text/plain; charset=utf-8\r\n";
    // another site's page could point its own name at this computer and read the drafts
    let host = request.host.rsplit_once(':').filter(|(_, p)| p.bytes().all(|b| b.is_ascii_digit()));
    if !matches!(host.map_or(request.host.as_str(), |(name, _)| name), "localhost" | "127.0.0.1" | "[::1]") {
        return send("403 Forbidden", text, b"hypra dev only answers on localhost\n");
    }
    if request.path == CHANGES {
        let shown: u64 = request.query.parse().unwrap_or(0);
        let current = preview.lock();
        let (current, _) = preview
            .changed
            .wait_timeout_while(current, PATIENCE / 2, |now| now.0 == shown)
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let version = current.0.to_string();
        drop(current);
        return send("200 OK", text, version.as_bytes());
    }
    if !matches!(request.method.as_str(), "GET" | "HEAD") {
        let message = b"This is a static site: a form needs a server at the address it sends to.\n";
        return send("405 Method Not Allowed", text, message);
    }

    let (version, site) = {
        let now = preview.lock();
        (now.0, Arc::clone(&now.1))
    };
    let html = "Content-Type: text/html; charset=utf-8\r\nVary: Accept\r\n";
    let found = resolve(&site.files, &decoded(&request.path));
    let page = found.as_ref().is_none_or(|name| name.ends_with(".html"));
    if page && site.errors() > 0 {
        return send("500 Internal Server Error", html, live(&problems(&site.messages), version).as_bytes());
    }
    let Some(name) = found else {
        let body = match site.files.get("404.html") {
            Some(File::Text(html)) => live(html, version),
            _ => live("<!doctype html><title>Not found</title><h1>Not found</h1>", version),
        };
        return send("404 Not Found", html, body.as_bytes());
    };
    // hosts send /about to /about/, so relative links on the page work
    if name.ends_with("/index.html") && !request.path.ends_with('/') && !request.path.ends_with(".html") {
        // one slash, or the browser would read `//name` as another host
        let to = format!("Location: /{}/\r\n", request.path.trim_start_matches('/').replace(['\r', '\n'], ""));
        return send("302 Found", &to, b"");
    }
    // an agent that asks for Markdown gets it, as from a server that negotiates
    if page
        && request.accept.starts_with("text/markdown")
        && let Some(File::Text(markdown)) = site.files.get(&format!("{}md", name.trim_end_matches("html")))
    {
        return send("200 OK", "Content-Type: text/markdown; charset=utf-8\r\nVary: Accept\r\n", markdown.as_bytes());
    }
    match &site.files[&name] {
        File::Text(text) if page => send("200 OK", html, live(text, version).as_bytes()),
        File::Text(text) => send("200 OK", &content_type(&name), text.as_bytes()),
        File::Copy(from) => match fs::read(from) {
            Ok(bytes) => send("200 OK", &content_type(&name), &bytes),
            Err(_) => send("404 Not Found", text, b"The file is gone\n"),
        },
    }
}

/// The page with a script that reloads it when the site changes.
fn live(html: &str, version: u64) -> String {
    let script = format!(
        "<script>(async () => {{ for (;;) {{ try {{ const now = await (await fetch(\"{CHANGES}?{version}\")).text(); \
         if (now !== \"{version}\") return location.reload(); }} catch {{ await new Promise((r) => setTimeout(r, 1000)); }} }} }})();</script>\n"
    );
    match html.rfind("</body>") {
        Some(end) => format!("{}{script}{}", &html[..end], &html[end..]),
        None => format!("{html}{script}"),
    }
}

/// The page shown while the site doesn't build.
fn problems(messages: &[Message]) -> String {
    let errors: String = messages
        .iter()
        .filter(|m| m.error)
        .map(|m| {
            let (headline, rest) = m.text.split_once('\n').unwrap_or((&m.text, ""));
            format!("<pre><strong>{}</strong>\n{}</pre>\n", esc(headline), esc(rest))
        })
        .collect();
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width\">\n\
         <title>The site has errors</title>\n<style>\n:root {{ color-scheme: light dark; }}\n\
         body {{ font: 1rem/1.5 system-ui, sans-serif; max-width: 60rem; margin: 3rem auto; padding: 0 1rem; }}\n\
         h1 {{ font-size: 1.25rem; }}\npre {{ font: .875rem/1.5 ui-monospace, monospace; overflow-x: auto; padding: 1rem;\n\
         background: light-dark(#f4f4f2, #1e1e1c); border-left: 4px solid light-dark(#b3261e, #ff8a80); }}\n\
         strong {{ color: light-dark(#b3261e, #ff8a80); }}\n</style>\n</head>\n<body>\n\
         <h1>The site has errors</h1>\n<p>Fix them and save: this page reloads by itself.</p>\n{errors}</body>\n</html>\n"
    )
}

fn content_type(name: &str) -> String {
    let extension = name.rsplit_once('.').map_or("", |(_, e)| e).to_ascii_lowercase();
    let kind = match extension.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "md" => "text/markdown; charset=utf-8",
        "txt" => "text/plain; charset=utf-8",
        "vtt" => "text/vtt; charset=utf-8",
        "xml" => "application/xml",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "pdf" => "application/pdf",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    };
    format!("Content-Type: {kind}\r\n")
}
