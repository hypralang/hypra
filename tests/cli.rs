//! The command line: usage errors exit with 2 and never write anything.

use std::process::Command;

fn hypra(args: &[&str]) -> (i32, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_hypra")).current_dir(env!("CARGO_MANIFEST_DIR")).args(args).output().unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn options_need_their_values() {
    for (args, message) in [
        (&["build", "examples/product.hypra", "--out"][..], "--out needs a value"),
        (&["check", "examples/product.hypra", "--data"], "--data needs a value"),
        (&["check", "examples/product.hypra", "--format", "xml"], "unknown format `xml`"),
        (&["build", "examples/product.hypra", "--target", "python"], "unknown target `python`"),
        (&["build", "examples/product.hypra", "--target", "js", "--data", "x.json"], "--data doesn't apply"),
        (&["build", "examples/product.hypra", "--out", "--data", "x.json"], "--out needs a value"),
        (&["check", "examples", "--data", "examples/product.json"], "--data is the data of one page"),
        (&["check", "examples/product.hypra", "examples/broken.hypra", "--data", "x.json"], "data of one page"),
        (&["check", "src"], "src has no .hypra files"),
        (&["fmt", "--check", "src"], "src has no .hypra files"),
        (&["build", "examples/layouts", "--target", "js"], "no pages to build in examples/layouts"),
    ] {
        let (code, stderr) = hypra(args);
        assert_eq!(code, 2, "{args:?}");
        assert!(stderr.contains(message), "{args:?}: {stderr}");
    }
}

#[test]
fn check_reports_problems_with_exit_code_1() {
    let (code, stderr) = hypra(&["check", "examples/broken.hypra"]);
    assert_eq!(code, 1, "{stderr}");
}

#[test]
fn the_php_target_lists_its_sources() {
    let out = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cli-php");
    let (code, stderr) = hypra(&["build", "examples/product.hypra", "--target", "php", "--out", out.to_str().unwrap()]);
    assert_eq!(code, 0, "{stderr}");
    let sources: Vec<String> =
        serde_json::from_str(&std::fs::read_to_string(out.join("product.sources.json")).unwrap()).unwrap();
    assert!(sources[0].ends_with("examples/product.hypra"), "{sources:?}");
    assert!(sources.len() > 1, "imports are listed too: {sources:?}");
    assert!(out.join("product.php").exists());
}

#[test]
fn the_js_target_writes_a_module_with_its_types() {
    let out = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cli-js");
    let (code, stderr) = hypra(&["build", "examples/product.hypra", "--target", "js", "--out", out.to_str().unwrap()]);
    assert_eq!(code, 0, "{stderr}");
    let module = std::fs::read_to_string(out.join("product.mjs")).unwrap();
    assert!(module.contains("import { Page } from \"hypra/runtime\";"), "{module}");
    let types = std::fs::read_to_string(out.join("product.d.mts")).unwrap();
    assert!(types.contains("declare const page: Page;"), "{types}");
    assert!(out.join("product.sources.json").exists());
}

#[test]
fn a_folder_is_every_hypra_file_in_it() {
    let (code, stderr) = hypra(&["check", "examples"]);
    assert_eq!(code, 1, "broken.hypra has errors: {stderr}");
    assert!(stderr.contains("4 files, 6 errors, 0 warnings"), "{stderr}");
}

#[test]
fn building_a_folder_keeps_its_subfolders_and_skips_components() {
    let out = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cli-folder");
    let (code, stderr) = hypra(&["build", "site/pages", "--target", "js", "--out", out.to_str().unwrap()]);
    assert_eq!(code, 0, "{stderr}");
    assert!(out.join("index.mjs").exists() && out.join("docs/index.mjs").exists(), "{stderr}");

    // the examples' layouts and components are built into the pages that import them
    let out = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cli-folder-php");
    let (_, stderr) = hypra(&["build", "examples", "--target", "php", "--out", out.to_str().unwrap()]);
    assert!(stderr.contains("2 files"), "{stderr}");
    assert!(out.join("product.php").exists() && !out.join("components").exists(), "{stderr}");
}

#[test]
fn a_build_passes_over_folders_of_components() {
    let out = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cli-components");
    let args = ["build", "site/pages", "examples/layouts", "examples/components", "--target", "js", "--out"];
    let (code, stderr) = hypra(&[&args[..], &[out.to_str().unwrap()]].concat());
    assert_eq!(code, 0, "{stderr}");
    assert!(out.join("index.mjs").exists(), "{stderr}");
}

#[test]
fn the_starter_is_clean() {
    let (code, stderr) = hypra(&["check", "starter/pages", "starter/layouts", "starter/components"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stderr.contains("0 errors, 0 warnings"), "{stderr}");
    let (code, stderr) = hypra(&["fmt", "--check", "starter"]);
    assert_eq!(code, 0, "{stderr}");
}

#[test]
fn fmt_takes_folders() {
    let (code, stderr) = hypra(&["fmt", "--check", "examples", "site/pages"]);
    assert_eq!(code, 0, "{stderr}");
}

#[test]
fn two_pages_with_one_name_dont_overwrite_each_other() {
    let out = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cli-twice");
    let args = ["build", "site/pages/index.hypra", "site/pages/docs/index.hypra", "--target", "js", "--out"];
    let (code, stderr) = hypra(&[&args[..], &[out.to_str().unwrap()]].concat());
    assert_eq!(code, 2, "{stderr}");
    assert!(stderr.contains("two pages build to"), "{stderr}");
    assert!(!out.exists(), "nothing is written");
}

#[test]
fn fmt_reads_stdin_for_editors() {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_hypra"))
        .args(["fmt", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"p(class:\"x\"){b \"y\"}").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "p(class: \"x\") { b \"y\" }\n");
}

#[test]
fn from_html_writes_the_page_once_and_reports_its_mistakes() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cli-from-html");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (page, out) = (dir.join("a.html"), dir.join("out"));
    std::fs::write(&page, "<title>A</title><h1>A</h1>\n<img src=/a.jpg></b>").unwrap();
    let args = ["from-html", page.to_str().unwrap(), "--out", out.to_str().unwrap()];
    let (code, stderr) = hypra(&args);
    assert_eq!(code, 0, "{stderr}");
    assert!(stderr.contains("error[A11Y-001]") && stderr.contains("a.html:2"), "{stderr}");
    assert!(std::fs::read_to_string(out.join("a.hypra")).unwrap().contains("img(\"/a.jpg\")"));

    let (code, stderr) = hypra(&args);
    assert_eq!(code, 2);
    assert!(stderr.contains("already exists"), "{stderr}");
    // the pages after one that exists are still written
    let next = dir.join("b.html");
    std::fs::write(&next, "<title>B</title>").unwrap();
    let (code, _) =
        hypra(&["from-html", page.to_str().unwrap(), next.to_str().unwrap(), "--out", out.to_str().unwrap()]);
    assert!(code == 2 && out.join("b.hypra").exists());
    assert_eq!(hypra(&["from-html"]).0, 2);
    assert_eq!(hypra(&["from-html", "--out"]).0, 2);
    assert_eq!(hypra(&["from-html", "missing.html"]).0, 2);
}

#[test]
fn html_pages_are_checked_but_never_built() {
    let page = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("check.html");
    std::fs::write(&page, "<p>Hi\n<img src=/a.jpg></b>").unwrap();
    let page = page.to_str().unwrap();
    let (code, stderr) = hypra(&["check", page]);
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("check.html:2:1") && stderr.contains("note: `</b>` closes nothing"), "{stderr}");
    for args in [&["build", page][..], &["check", page, "--data", "x.json"]] {
        let (code, stderr) = hypra(args);
        assert!(code == 2 && stderr.contains("is HTML"), "{stderr}");
    }
}

#[test]
fn a_built_site_is_checked_and_strict_fails_on_warnings() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cli-built");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("shop")).unwrap();
    std::fs::write(dir.join("index.html"), "<p>Hi</p>").unwrap();
    std::fs::write(dir.join("shop/index.HTML"), "<p id=a>x</p><p id=a>y</p>").unwrap();
    std::fs::write(dir.join("app.js"), "1").unwrap();
    let path = dir.to_str().unwrap();
    let (code, stderr) = hypra(&["check", path]);
    assert!(code == 0 && stderr.contains("2 files, 0 errors, 1 warning"), "{stderr}");
    assert_eq!(hypra(&["check", path, "--strict"]).0, 1);
    assert_eq!(hypra(&["check", "--strict", "--format", "json", path]).0, 1);
    assert_eq!(hypra(&["check", dir.join("index.html").to_str().unwrap(), "--strict"]).0, 0);
    let (code, stderr) = hypra(&["build", path]);
    assert!(code == 2 && stderr.contains("has no .hypra files"), "{stderr}");
    assert_eq!(hypra(&["build", "examples/product.hypra", "--strict"]).0, 2);

    // next to Hypra files, HTML is what they were built into
    std::fs::write(dir.join("a.hypra"), "component A() { p \"x\" }").unwrap();
    let (code, stderr) = hypra(&["check", path, "--strict"]);
    assert!(code == 0 && stderr.contains("0 errors, 0 warnings"), "{stderr}");
}

#[test]
fn from_html_turns_a_folder_into_a_site() {
    let dir = std::env::temp_dir().join(format!("hypra-old-site-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (old, new) = (dir.join("old"), dir.join("new"));
    std::fs::create_dir_all(old.join("css")).unwrap();
    for name in ["index", "about"] {
        let html = format!(
            "<!doctype html><html lang=en><title>{name}</title><meta name=description content=\"The {name} page of a \
             small site that shows how a folder is converted.\"><link rel=stylesheet href=css/a.css><nav>\
             <a href=about.html>About</a></nav><main><h1>{name}</h1></main>"
        );
        std::fs::write(old.join(format!("{name}.html")), html).unwrap();
    }
    for (name, text) in [
        ("css/a.css", "a{}"),
        (".env", "KEY=1"),
        ("send.php", "<?php"),
        ("index.json", "{}"),
        ("a.php~", "x"),
        ("server.key", "x"),
        ("dump.sql.gz", "x"),
        ("id_rsa", "x"),
        ("CNAME", "x"),
    ] {
        std::fs::write(old.join(name), text).unwrap();
    }
    let (from, to) = (old.to_str().unwrap(), new.to_str().unwrap());
    let (code, out) = hypra(&["from-html", from, "--out", to]);
    assert!(code == 0 && out.contains("0 errors, 0 warnings"), "{out}");
    assert!(new.join("layouts/site.hypra").exists() && new.join("public/css/a.css").exists());
    // what a server doesn't send isn't published, and Hypra writes a page's JSON itself
    assert!(new.join("public/CNAME").exists());
    for name in [".env", "send.php", "index.json", "a.php~", "server.key", "dump.sql.gz", "id_rsa"] {
        assert!(!new.join("public").join(name).exists(), "{name}");
    }
    assert_eq!(hypra(&["site", to]).0, 0);
    // never over something, never into the old site, never without a folder for it
    assert_eq!(hypra(&["from-html", from, "--out", to]).0, 2);
    assert_eq!(hypra(&["from-html", from, "--out", old.join("x/../y").to_str().unwrap()]).0, 2);
    assert_eq!(hypra(&["from-html", from, "--out", dir.join("no/../old/y").to_str().unwrap()]).0, 2);
    assert!(!old.join("y").exists());
    assert_eq!(hypra(&["from-html", from]).0, 2);
    std::fs::remove_dir_all(&dir).unwrap();
}
