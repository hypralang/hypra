use hypra::diag::Diagnostic;
use hypra::site::{self, Site};
use hypra::{Generated, Source, check, check_file, compile_file, js_file, lexer, parser, php_file};
use serde_json::{Value as Json, json};
use std::{env, fs, path::Path, path::PathBuf, process::ExitCode};

const USAGE: &str = "usage:
  hypra new <folder>                                        a small site to start from
  hypra dev [folder] [--port 3000] [--url https://...]      previews a site and reloads it when a file changes
  hypra site [folder] [--out dir] [--url https://...]       builds a site: pages/, data/ and public/ to static files
  hypra build <file.hypra> [--data data.json] [--out dir]   html, md, json and webmcp.json from data
  hypra build <path>... --target php [--out dir]            PHP pages for the hypra/runtime package
  hypra build <path>... --target js [--out dir]             JavaScript modules for the hypra npm package
  hypra check <path>... [--strict] [--format json]          checks files and folders; --strict fails on warnings too
  hypra check <file.hypra> --data data.json                 also checks the data
  hypra check <page.html or folder>...                      checks HTML pages, or a folder of them, like dist
  hypra from-html <page.html>... [--out dir] [--fields]     writes HTML pages as Hypra and checks them
  hypra from-html <folder> --out <new-site> [--fields]      turns a site of HTML pages into a Hypra site
  hypra from-html -                                         the same from stdin to stdout
  hypra fmt [--check] <path>...                             formats files; --check lists those that need it
  hypra fmt -                                               formats stdin to stdout, for editors
  hypra lsp                                                 a language server for editors, over stdin and stdout
  hypra --version";

#[derive(PartialEq)]
enum Target {
    Static,
    Php,
    Js,
}

fn main() -> ExitCode {
    // Pages nest components inside components; give the compiler more room than the default stack.
    std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(run)
        .expect("start the compiler thread")
        .join()
        .unwrap_or(ExitCode::FAILURE)
}

fn run() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some((cmd, rest)) = args.split_first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match cmd.as_str() {
        "--version" | "-V" => {
            println!("hypra {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        "fmt" => return format_files(rest),
        "from-html" => return from_html(rest),
        "new" => return new_site(rest),
        "dev" | "site" => return whole_site(cmd == "dev", rest),
        "lsp" if rest.is_empty() => return ExitCode::from(hypra::lsp::run() as u8),
        _ => {}
    }

    let Options { paths, data_path, out_dir, json_format, strict, target } = match parse_options(cmd.as_str(), rest) {
        Ok(options) => options,
        Err(code) => return code,
    };
    let inputs = match inputs(&paths, cmd == "build") {
        Ok(inputs) => inputs,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    // two pages with the same name from different folders would overwrite each other
    let mut names = std::collections::HashSet::new();
    if cmd == "build"
        && let Some(twice) = inputs
            .iter()
            .map(|i| i.out.join(Path::new(&i.file).file_stem().unwrap_or_default()))
            .find(|n| !names.insert(n.clone()))
    {
        eprintln!("two pages build to {}; build them into different --out folders", out_dir.join(twice).display());
        return ExitCode::from(2);
    }
    if (cmd == "build" || data_path.is_some())
        && let Some(html) = inputs.iter().find(|i| is_html(&i.file))
    {
        eprintln!("{} is HTML; `hypra from-html` turns it into Hypra, and `hypra check` checks it", html.file);
        return ExitCode::from(2);
    }
    if data_path.is_some() && (inputs.len() != 1 || Path::new(&paths[0]).is_dir()) {
        eprintln!("--data is the data of one page, so give one file");
        return ExitCode::from(2);
    }

    let data: Json = match &data_path {
        Some(p) => match fs::read_to_string(p)
            .map_err(|e| e.to_string())
            .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
        {
            Ok(d) => d,
            Err(e) => {
                eprintln!("can't load data from {p}: {e}");
                return ExitCode::from(2);
            }
        },
        None => json!({}),
    };

    let mut all: Vec<Json> = vec![];
    let (mut errors, mut warnings) = (0, 0);
    for Input { file, out } in &inputs {
        if cmd == "check" && is_html(file) {
            let Some(html) = html_text(file, fs::read(file)) else { return ExitCode::from(2) };
            let checked = hypra::from_html::check(&html);
            let sources = [Source { path: file.clone(), text: html }];
            report(&checked.diagnostics, &sources, file, json_format, &mut all);
            for note in &checked.notes {
                if json_format {
                    all.push(json!({ "severity": "note", "message": note.message, "file": file, "line": note.line }));
                } else {
                    eprintln!("note: {}\n --> {file}:{}\n", note.message, note.line);
                }
            }
            let found = checked.diagnostics.iter().filter(|d| d.is_error()).count();
            errors += found;
            warnings += checked.diagnostics.len() - found;
            continue;
        }
        let stem = Path::new(file).file_stem().and_then(|s| s.to_str()).unwrap_or("page").to_string();
        let (diagnostics, sources, files): Built = match target {
            // without data there's nothing to render, so check everything else
            Target::Static if cmd == "check" && data_path.is_none() => {
                let result = check_file(file);
                (result.diagnostics, result.sources, None)
            }
            Target::Static => {
                let result = compile_file(file, &data);
                let files = result.output.map(|out| static_files(&stem, &out));
                (result.diagnostics, result.sources, files)
            }
            Target::Php => generated(php_file(file), &stem, "php"),
            Target::Js => {
                // .mjs is a module in every project, with or without "type": "module"; .d.mts types it for TypeScript
                let (diagnostics, sources, mut files) = generated(js_file(file), &stem, "mjs");
                let types =
                    "import type { Page } from \"hypra/runtime\";\n\ndeclare const page: Page;\nexport default page;\n";
                files.iter_mut().for_each(|files| files.insert(1, (format!("{stem}.d.mts"), types.to_string())));
                (diagnostics, sources, files)
            }
        };

        report(&diagnostics, &sources, file, json_format, &mut all);
        let found = diagnostics.iter().filter(|d| d.is_error()).count();
        errors += found;
        warnings += diagnostics.len() - found;

        if cmd == "build"
            && let Some(files) = files
        {
            let dir = out_dir.join(out);
            if let Err(e) = write_files(&dir, files) {
                eprintln!("can't write output: {e}");
                return ExitCode::from(2);
            }
        }
    }

    if json_format {
        println!("{}", serde_json::to_string_pretty(&all).unwrap_or_default());
    } else {
        let files = if inputs.len() > 1 { format!("{}, ", plural(inputs.len(), "file")) } else { String::new() };
        eprintln!("{files}{}, {}", plural(errors, "error"), plural(warnings, "warning"));
    }
    if errors > 0 || (strict && warnings > 0) { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

/// `hypra from-html index.html`: writes index.hypra next to it, or into `--out`, and reports what's wrong with the
/// page. The mistakes were in the HTML, so finding some isn't a failure.
fn from_html(args: &[String]) -> ExitCode {
    let (mut files, mut out) = (vec![], None);
    let mut options = hypra::from_html::Options::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if arg == "--fields" {
            options.fields = true;
        } else if arg == "--out" {
            out = it.next().filter(|v| !v.starts_with("--"));
            if out.is_none() {
                eprintln!("--out needs a value\n{USAGE}");
                return ExitCode::from(2);
            }
        } else if arg.starts_with('-') && arg != "-" {
            eprintln!("unknown argument `{arg}`\n{USAGE}");
            return ExitCode::from(2);
        } else {
            files.push(arg.as_str());
        }
    }
    let stdin = files == ["-"];
    if files.is_empty() || (!stdin && files.contains(&"-")) || (stdin && out.is_some()) {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    if files.iter().any(|f| Path::new(f).is_dir()) {
        let ([folder], Some(out)) = (files.as_slice(), out) else {
            eprintln!("a folder is converted by itself, into a new one: hypra from-html old-site --out new-site");
            return ExitCode::from(2);
        };
        return from_html_site(Path::new(folder), Path::new(out), options);
    }
    let target = |file: &str| {
        let path = Path::new(file).with_extension("hypra");
        out.map_or(path.clone(), |out| Path::new(out).join(path.file_name().unwrap_or_default()))
    };
    let mut targets = std::collections::HashSet::new();
    if let Some(twice) = files.iter().map(|f| target(f)).find(|t| !targets.insert(t.clone())) {
        eprintln!("two pages would be written to {}; give each its own --out folder", twice.display());
        return ExitCode::from(2);
    }
    let (mut errors, mut warnings, mut skipped) = (0, 0, false);
    for file in &files {
        let html = if stdin {
            let mut bytes = vec![];
            std::io::Read::read_to_end(&mut std::io::stdin(), &mut bytes).map(|_| bytes)
        } else {
            fs::read(file)
        };
        let Some(html) = html_text(file, html) else { return ExitCode::from(2) };
        let converted = hypra::from_html::convert_with(&html, options);
        let mut path = target(file);
        if stdin {
            path = PathBuf::from("page.hypra");
            print!("{}", converted.source);
        } else {
            // someone may have worked on it since
            if path.exists() {
                eprintln!(
                    "{} already exists, so {file} is skipped; remove it, or give --out another folder\n",
                    path.display()
                );
                skipped = true;
                continue;
            }
            let folder = path.parent().filter(|p| !p.as_os_str().is_empty());
            let saved = folder.map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(&path, &converted.source));
            if let Err(e) = saved {
                eprintln!("can't write {}: {e}", path.display());
                return ExitCode::from(2);
            }
            eprintln!("✔ {}", path.display());
        }
        for note in &converted.notes {
            let line = if note.line > 0 { format!(":{}", note.line) } else { String::new() };
            eprintln!("note: {}\n --> {}{line}", note.message, if stdin { "stdin" } else { file });
        }
        if !converted.notes.is_empty() {
            eprintln!();
        }
        let name = path.to_string_lossy();
        let result = hypra::compile_with(&name, &json!({}), &|_| Ok(converted.source.clone()));
        report(&result.diagnostics, &result.sources, &name, false, &mut vec![]);
        let found = result.diagnostics.iter().filter(|d| d.is_error()).count();
        errors += found;
        warnings += result.diagnostics.len() - found;
    }
    eprintln!("{}, {}", plural(errors, "error"), plural(warnings, "warning"));
    if skipped { ExitCode::from(2) } else { ExitCode::SUCCESS }
}

/// `hypra from-html old-site --out new-site`: the pages in `pages/`, what they share in `layouts/`, and all other
/// files in `public/`. Nothing in the old folder changes.
fn from_html_site(folder: &Path, out: &Path, options: hypra::from_html::Options) -> ExitCode {
    let failed = |message: String| {
        eprintln!("{message}");
        ExitCode::from(2)
    };
    if fs::read_dir(out).is_ok_and(|mut files| files.next().is_some()) || out.is_file() {
        return failed(format!("{} already exists; give --out a new folder", out.display()));
    }
    // the new folder isn't there yet, so the one it goes into says where it is
    let real = |p: &Path| fs::canonicalize(if p.as_os_str().is_empty() { Path::new(".") } else { p }).ok();
    let parent = out.ancestors().find(|p| real(p).is_some()).unwrap_or(Path::new(""));
    if out.strip_prefix(parent).is_ok_and(|new| new.components().any(|c| c == std::path::Component::ParentDir)) {
        return failed(format!("{} goes through a folder that isn't there", out.display()));
    }
    let parent = real(parent);
    if fs::canonicalize(folder).is_ok_and(|folder| parent.is_some_and(|p| p.starts_with(folder))) {
        return failed(format!("{} is inside the old site; give --out a folder outside it", out.display()));
    }
    let (mut pages, mut others, mut left_out) = (vec![], vec![], vec![]);
    if let Err(e) = old_files(folder, "", &mut others, &mut left_out) {
        return failed(format!("can't read {}: {e}", folder.display()));
    }
    let mut unread = false;
    others.sort();
    for name in others.extract_if(.., |name| hypra::from_html::is_page(Path::new(name))) {
        let file = folder.join(&name);
        match html_text(&file.to_string_lossy(), fs::read(&file)) {
            Some(html) => pages.push((name, html)),
            None => unread = true,
        }
    }
    let converted = hypra::from_html::convert_site(&pages, options);
    if converted.kept.len() == pages.len() {
        return failed(format!("{} has no HTML pages", folder.display()));
    }
    others.extend(converted.kept.iter().cloned());
    // Hypra writes a Markdown and a JSON version of each page next to it
    let own: std::collections::HashSet<String> = converted
        .files
        .keys()
        .filter_map(|name| name.strip_prefix("pages/")?.strip_suffix(".hypra"))
        .map(|page| if page == "index" { String::new() } else { format!("{page}/") })
        .flat_map(|folder| [format!("{folder}index.md"), format!("{folder}index.json")])
        .collect();
    let copies = others.extract_if(.., |name| own.contains(name)).count();
    // an old list of addresses would replace the one Hypra writes
    let sitemap = others.iter().position(|name| name == "sitemap.xml");
    let listed = converted.files.contains_key("data/site.json");
    if let Some(at) = sitemap.filter(|_| listed) {
        others.remove(at);
    }
    let written = converted.files.iter().try_for_each(|(name, text)| {
        let path = out.join(name);
        fs::create_dir_all(path.parent().unwrap_or(out))?;
        fs::write(path, text)
    });
    let copied = written.and_then(|()| {
        others.iter().try_for_each(|name| {
            let path = out.join("public").join(name);
            fs::create_dir_all(path.parent().unwrap_or(out))?;
            fs::copy(folder.join(name), path).map(|_| ())
        })
    });
    if let Err(e) = copied {
        return failed(format!("can't write the site to {}: {e}", out.display()));
    }
    for name in converted.files.keys() {
        eprintln!("✔ {}", out.join(name).display());
    }
    if !others.is_empty() {
        eprintln!("✔ {} in {}", plural(others.len(), "other file"), out.join("public").display());
    }
    eprintln!();
    for (page, note) in &converted.notes {
        let line = if note.line > 0 { format!(":{}", note.line) } else { String::new() };
        let place = if page.is_empty() { folder.to_path_buf() } else { folder.join(page) };
        eprintln!("note: {}\n --> {}{line}", note.message, place.display());
    }
    if copies > 0 {
        let files = plural(copies, "index.md or index.json file");
        eprintln!("note: {files} left out: Hypra writes these for every page\n --> {}", folder.display());
    }
    if sitemap.is_some() {
        let message = match listed {
            true => "left out: `hypra site` writes a new one",
            false => "this has the old addresses; with a url in data/site.json, `hypra site` writes a new one",
        };
        eprintln!("note: {message}\n --> {}", folder.join("sitemap.xml").display());
    }
    for name in &left_out {
        eprintln!(
            "note: left out, as it may not be for visitors; if it is, copy it to public/\n --> {}",
            folder.join(name).display()
        );
    }
    let site = hypra::site::build(out, None, false);
    let errors = site.errors();
    eprintln!(
        "\n{}, {}: `hypra site {}` lists them and builds the site, `hypra dev {2}` shows it",
        plural(errors, "error"),
        plural(site.messages.len() - errors, "warning"),
        out.display()
    );
    if unread { ExitCode::from(2) } else { ExitCode::SUCCESS }
}

/// Types of files that sites publish. Anything else may be a backup, a key or a database, which nobody meant to.
const PUBLIC: &[&str] = &[
    "html",
    "htm",
    "css",
    "js",
    "mjs",
    "map",
    "json",
    "jsonld",
    "geojson",
    "webmanifest",
    "xml",
    "xsl",
    "rss",
    "atom",
    "txt",
    "md",
    "csv",
    "tsv",
    "vtt",
    "srt",
    "ics",
    "vcf",
    "wasm",
    "glb",
    "gltf",
    "svg",
    "png",
    "apng",
    "jpg",
    "jpeg",
    "gif",
    "webp",
    "avif",
    "ico",
    "bmp",
    "tif",
    "tiff",
    "woff",
    "woff2",
    "ttf",
    "otf",
    "eot",
    "mp3",
    "m4a",
    "ogg",
    "oga",
    "opus",
    "wav",
    "flac",
    "mp4",
    "m4v",
    "webm",
    "ogv",
    "mov",
    "pdf",
    "epub",
    "doc",
    "docx",
    "xls",
    "xlsx",
    "ppt",
    "pptx",
    "odt",
    "ods",
    "odp",
    "zip",
    "gz",
    "tgz",
    "xz",
    "7z",
    "dmg",
    "exe",
    "msi",
    "apk",
    "deb",
    "rpm",
];

/// Whether visitors were meant to get a file. `CNAME` and `_redirects` have no type, and keys like `id_rsa` neither.
fn is_public(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let mut parts = name.split('.').skip(1);
    let code = |part: &str| part.starts_with("php") || matches!(part, "phtml" | "sql" | "sqlite" | "db" | "inc");
    match name.rsplit_once('.') {
        Some((_, "html" | "htm")) => true,
        Some((_, kind)) => PUBLIC.contains(&kind) && !parts.any(code),
        None => !name.starts_with("id_") && !name.ends_with('~'),
    }
}

/// The files of an old site by their path in it. Hidden ones, like `.git` and `.env`, and those that may not be meant
/// for visitors are left out: in `public/`, anyone could read them.
fn old_files(folder: &Path, prefix: &str, found: &mut Vec<String>, left_out: &mut Vec<String>) -> std::io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = format!("{prefix}{name}");
        let hidden = name.starts_with('.') && name != ".well-known";
        // a link can lead out of the site
        let kind = entry.file_type()?;
        if hidden || name == "node_modules" || kind.is_symlink() || (!kind.is_dir() && !is_public(&name)) {
            if !matches!(name.as_str(), ".DS_Store" | ".git") {
                left_out.push(path);
            }
        } else if kind.is_dir() {
            old_files(&entry.path(), &format!("{path}/"), found, left_out)?;
        } else {
            found.push(path);
        }
    }
    Ok(())
}

/// The text of an HTML file, or `None` after saying why it can't be read.
fn html_text(file: &str, bytes: std::io::Result<Vec<u8>>) -> Option<String> {
    let bytes = bytes.map_err(|e| eprintln!("can't read {file}: {e}")).ok()?;
    match hypra::from_html::text(&bytes) {
        Ok((text, guessed)) => {
            if guessed {
                eprintln!("note: {file} isn't UTF-8, so it's read as Windows-1252\n");
            }
            Some(text)
        }
        Err(encoding) => {
            eprintln!("{file} is in {encoding}; save it as UTF-8 first");
            None
        }
    }
}

/// `hypra new my-site`.
fn new_site(args: &[String]) -> ExitCode {
    let [folder] = args else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    if folder.starts_with('-') {
        eprintln!("unknown argument `{folder}`\n{USAGE}");
        return ExitCode::from(2);
    }
    if let Err(e) = site::start::create(Path::new(folder)) {
        eprintln!("can't start a site in {folder}: {e}");
        return ExitCode::from(2);
    }
    eprintln!("✔ {folder}\n\nPreview it, and see changes as you save them:\n  hypra dev {folder}");
    ExitCode::SUCCESS
}

/// `hypra dev` and `hypra site`, which take the site's folder, or the current one.
fn whole_site(dev: bool, args: &[String]) -> ExitCode {
    let mut folder: Option<&String> = None;
    let (mut out, mut url, mut port) = (None, None, None);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let slot = match arg.as_str() {
            "--out" if !dev => &mut out,
            "--url" => &mut url,
            "--port" if dev => &mut port,
            _ if arg.starts_with('-') || folder.is_some() => {
                eprintln!("unknown argument `{arg}`\n{USAGE}");
                return ExitCode::from(2);
            }
            _ => {
                folder = Some(arg);
                continue;
            }
        };
        let Some(value) = it.next().filter(|v| !v.starts_with("--")) else {
            eprintln!("{arg} needs a value\n{USAGE}");
            return ExitCode::from(2);
        };
        *slot = Some(value.as_str());
    }
    let root = Path::new(folder.map_or(".", String::as_str));
    if !root.join("pages").is_dir() {
        eprintln!("{} has no pages/ folder; start a site with `hypra new my-site`", root.display());
        return ExitCode::from(2);
    }
    let out = out.map_or(root.join("dist"), PathBuf::from);
    if dev {
        let Ok(number) = port.unwrap_or("3000").parse::<u16>() else {
            eprintln!("--port needs a number up to 65535");
            return ExitCode::from(2);
        };
        let served = site::dev::listen(number, port.is_some()).and_then(|listener| {
            eprintln!("http://localhost:{}\n", listener.local_addr()?.port());
            site::dev::serve(root, &out, url, listener, report_site)
        });
        if let Err(e) = served {
            eprintln!("can't serve on port {number}: {e}");
        }
        return ExitCode::from(2);
    }
    if let Some(problem) = site::unusable_output(root, &out) {
        eprintln!("{problem}");
        return ExitCode::from(2);
    }
    let built = site::build(root, url, false);
    if built.errors() == 0 {
        if let Err(e) = site::write(&built, &out) {
            eprintln!("can't write the site to {}: {e}", out.display());
            return ExitCode::from(2);
        }
        eprintln!("✔ {}", out.display());
    }
    report_site(&built);
    if built.errors() > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

fn report_site(site: &Site) {
    for message in &site.messages {
        eprintln!("{}", message.text);
    }
    let warnings = site.messages.len() - site.errors();
    eprintln!("{}, {}, {}", plural(site.pages, "page"), plural(site.errors(), "error"), plural(warnings, "warning"));
}

fn is_html(file: &str) -> bool {
    Path::new(file).extension().is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"))
}

/// A file to check or build, and the folder under `--out` its files go to.
struct Input {
    file: String,
    out: PathBuf,
}

/// The files the paths name: a file as it is, a folder as every `.hypra` file in it and its subfolders, which
/// keep their place under `--out`. A folder without any can be a built site, so `check` takes its HTML pages. A build leaves out files that hold only components and layouts, since the
/// pages that import them build them, so a folder of them builds nothing.
fn inputs(paths: &[String], build: bool) -> Result<Vec<Input>, String> {
    let mut inputs = vec![];
    for path in paths {
        let root = Path::new(path);
        if !root.is_dir() {
            inputs.push(Input { file: path.clone(), out: PathBuf::new() });
            continue;
        }
        let files = match folder(path, is_hypra)? {
            files if files.is_empty() && !build => folder(path, is_html)?,
            files => files,
        };
        if files.is_empty() {
            return Err(format!("{path} has no .hypra files{}", if build { "" } else { " or HTML pages" }));
        }
        for file in files {
            if build && fs::read_to_string(&file).is_ok_and(|src| is_library(&src)) {
                continue;
            }
            let out = file.parent().and_then(|p| p.strip_prefix(root).ok()).unwrap_or(Path::new("")).to_path_buf();
            inputs.push(Input { file: file.to_string_lossy().into_owned(), out });
        }
    }
    if inputs.is_empty() {
        return Err(format!(
            "no pages to build in {}: files with only components and layouts are built by the pages that use them",
            paths.join(", ")
        ));
    }
    Ok(inputs)
}

/// The files of one kind in a folder and its subfolders, in order.
fn folder(path: &str, wanted: fn(&str) -> bool) -> Result<Vec<PathBuf>, String> {
    let mut found = vec![];
    collect_files(Path::new(path), wanted, &mut found).map_err(|e| format!("can't read {path}: {e}"))?;
    found.sort();
    Ok(found)
}

fn is_hypra(file: &str) -> bool {
    Path::new(file).extension().is_some_and(|e| e == "hypra")
}

/// Every wanted file under `dir`, leaving out hidden folders and installed packages.
fn collect_files(dir: &Path, wanted: fn(&str) -> bool, found: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path.is_dir() {
            if !name.starts_with('.') && !matches!(name, "node_modules" | "vendor") {
                collect_files(&path, wanted, found)?;
            }
        } else if wanted(name) {
            found.push(path);
        }
    }
    Ok(())
}

/// Whether a file holds only components and layouts.
fn is_library(src: &str) -> bool {
    lexer::lex(src, 0).and_then(parser::parse).is_ok_and(|items| check::is_library(&items))
}

/// What a build found, the files it read, and the files to write as (name, contents) when it found no error.
type Built = (Vec<Diagnostic>, Vec<Source>, Option<Vec<(String, String)>>);

/// A page compiled to code: the code, and the files it was built from, so a server knows when to rebuild it.
fn generated(result: Generated, stem: &str, ext: &str) -> Built {
    let paths: Vec<&str> = result.sources.iter().map(|s| s.path.as_str()).collect();
    let manifest = format!("{}\n", serde_json::to_string(&paths).expect("paths are strings"));
    let files =
        result.code.map(|code| vec![(format!("{stem}.{ext}"), code), (format!("{stem}.sources.json"), manifest)]);
    (result.diagnostics, result.sources, files)
}

/// What `build` and `check` were asked to do.
struct Options {
    paths: Vec<String>,
    data_path: Option<String>,
    out_dir: PathBuf,
    json_format: bool,
    /// Warnings fail too.
    strict: bool,
    target: Target,
}

/// Reads the options of `build` and `check`; on a mistake, says what's wrong and gives the exit code.
fn parse_options(cmd: &str, rest: &[String]) -> Result<Options, ExitCode> {
    let mut paths: Vec<String> = vec![];
    let mut data_path: Option<String> = None;
    let mut out_dir = PathBuf::from("dist");
    let mut json_format = false;
    let mut strict = false;
    let mut target = Target::Static;
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        let option = arg.as_str();
        if matches!(option, "--data" | "--out" | "--format" | "--target") {
            let Some(value) = it.next().filter(|v| !v.starts_with("--")) else {
                eprintln!("{option} needs a value\n{USAGE}");
                return Err(ExitCode::from(2));
            };
            let unknown = |expected: &str| {
                eprintln!("unknown {} `{value}`, expected {expected}", &option[2..]);
                ExitCode::from(2)
            };
            match (option, value.as_str()) {
                ("--data", _) => data_path = Some(value.clone()),
                ("--out", _) => out_dir = PathBuf::from(value),
                ("--format", "text") => json_format = false,
                ("--format", "json") => json_format = true,
                ("--format", _) => return Err(unknown("`text` or `json`")),
                ("--target", "static") => target = Target::Static,
                ("--target", "php") => target = Target::Php,
                ("--target", "js") => target = Target::Js,
                _ => return Err(unknown("`static`, `php` or `js`")),
            }
        } else if option == "--strict" && cmd == "check" {
            strict = true;
        } else if !option.starts_with("--") {
            paths.push(arg.clone());
        } else {
            eprintln!("unknown argument `{option}`\n{USAGE}");
            return Err(ExitCode::from(2));
        }
    }
    if paths.is_empty() || !matches!(cmd, "build" | "check") {
        eprintln!("{USAGE}");
        return Err(ExitCode::from(2));
    }
    if target != Target::Static && data_path.is_some() {
        eprintln!("--data doesn't apply to --target php or js: the page receives its data when it renders");
        return Err(ExitCode::from(2));
    }
    Ok(Options { paths, data_path, out_dir, json_format, strict, target })
}

/// Formats files in place, or with `--check` lists the ones that aren't formatted and changes nothing.
fn format_files(args: &[String]) -> ExitCode {
    if args == ["-"] {
        let mut src = String::new();
        if let Err(e) = std::io::Read::read_to_string(&mut std::io::stdin(), &mut src) {
            eprintln!("can't read stdin: {e}");
            return ExitCode::from(2);
        }
        return match hypra::fmt::format(&src) {
            Ok(formatted) => {
                print!("{formatted}");
                ExitCode::SUCCESS
            }
            Err(d) => {
                eprint!("{}", d.render("<stdin>", &src));
                ExitCode::FAILURE
            }
        };
    }
    let check = args.iter().any(|a| a == "--check");
    let paths: Vec<&String> = args.iter().filter(|a| *a != "--check").collect();
    if paths.is_empty() || paths.iter().any(|f| f.starts_with("--")) {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    let mut files = vec![];
    for path in paths {
        if !Path::new(path).is_dir() {
            files.push(path.clone());
            continue;
        }
        match folder(path, is_hypra) {
            Ok(found) if found.is_empty() => {
                eprintln!("{path} has no .hypra files");
                return ExitCode::from(2);
            }
            Ok(found) => files.extend(found.iter().map(|f| f.to_string_lossy().into_owned())),
            Err(message) => {
                eprintln!("{message}");
                return ExitCode::from(2);
            }
        }
    }
    let mut failed = false;
    for file in &files {
        let src = match fs::read_to_string(file) {
            Ok(src) => src,
            Err(e) => {
                eprintln!("can't read {file}: {e}");
                return ExitCode::from(2);
            }
        };
        let formatted = match hypra::fmt::format(&src) {
            Ok(formatted) => formatted,
            Err(d) => {
                eprint!("{}", d.render(file, &src));
                failed = true;
                continue;
            }
        };
        if formatted == src {
            continue;
        }
        if check {
            println!("{file}");
            failed = true;
        } else if let Err(e) = fs::write(file, formatted) {
            eprintln!("can't write {file}: {e}");
            return ExitCode::from(2);
        }
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

/// Prints diagnostics, each pointing into the file it came from (the page or one of its imports).
/// With `--format json`, adds them to `all`, which is printed at the end.
fn report(diagnostics: &[Diagnostic], sources: &[Source], entry: &str, json_format: bool, all: &mut Vec<Json>) {
    let source_of =
        |d: &Diagnostic| sources.get(d.pos.file).map(|s| (s.path.as_str(), s.text.as_str())).unwrap_or((entry, ""));
    if json_format {
        all.extend(diagnostics.iter().map(|d| d.to_json(source_of(d).0)));
    } else {
        for d in diagnostics {
            let (path, text) = source_of(d);
            eprintln!("{}", d.render(path, text));
        }
    }
}

fn static_files(stem: &str, out: &hypra::interp::Output) -> Vec<(String, String)> {
    let pretty = |j: &Json| serde_json::to_string_pretty(j).unwrap_or_default() + "\n";
    vec![
        (format!("{stem}.html"), out.html.clone()),
        (format!("{stem}.md"), out.markdown.clone()),
        (format!("{stem}.json"), pretty(&out.json)),
        (format!("{stem}.webmcp.json"), pretty(&out.webmcp)),
    ]
}

fn write_files(dir: &Path, files: Vec<(String, String)>) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    for (name, content) in files {
        let path = dir.join(name);
        fs::write(&path, content)?;
        eprintln!("✔ {}", path.display());
    }
    Ok(())
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 { format!("1 {word}") } else { format!("{n} {word}s") }
}
