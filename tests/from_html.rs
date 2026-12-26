//! `hypra from-html`: an HTML page as Hypra, with nothing lost and its mistakes still in it.

use hypra::from_html::{Converted, check, convert};
use hypra::{compile_with, fmt, lexer, parser};
use serde_json::json;

/// What's inside the page, for HTML that is a piece of one.
fn body(html: &str) -> String {
    let source = convert(html).source;
    let inner = source.split_once("{\n").unwrap().1.strip_suffix("}\n").unwrap();
    inner.lines().map(|l| format!("{}\n", l.strip_prefix("  ").unwrap_or(l))).collect()
}

/// The compiled HTML, with every rule about mistakes switched off.
fn compiled(converted: &Converted) -> String {
    let mut allows = vec![];
    loop {
        let (page, rest) = converted.source.split_once("{\n").unwrap();
        let allowed: String = allows.iter().map(|code| format!("allow(\"{code}\") \"a test\"\n")).collect();
        let source = format!("{page}{{\n{allowed}{rest}");
        let result = compile_with("page.hypra", &json!({}), &|_| Ok(source.clone()));
        if let Some(output) = result.output {
            return output.html;
        }
        let before = allows.len();
        for d in result.diagnostics.iter().filter(|d| d.is_error()) {
            if !allows.contains(&d.code.to_string()) {
                allows.push(d.code.to_string());
            }
        }
        assert!(
            allows.len() > before,
            "{source}\n{:?}",
            result.diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }
}

fn notes(html: &str) -> Vec<(usize, String)> {
    let made_up = "this is a piece of a page";
    convert(html).notes.into_iter().filter(|n| !n.message.starts_with(made_up)).map(|n| (n.line, n.message)).collect()
}

#[test]
fn html_becomes_the_hypra_someone_would_write() {
    for (html, hypra) in [
        ("<h1>Welcome</h1>", "h1 \"Welcome\"\n"),
        ("<p>Open <b>every day</b> from 9.</p>", "p { \"Open \" b \"every day\" \" from 9.\" }\n"),
        ("<a href=\"/g\" class=button>Read &amp; learn</a>", "a(\"/g\", class: \"button\") \"Read & learn\"\n"),
        ("<img src=/a.jpg alt=\"\">", "img(\"/a.jpg\", decorative: true)\n"),
        ("<img src=/a.jpg alt='A \"b\"' width=600>", "img(\"/a.jpg\", alt: \"A \\\"b\\\"\", width: 600)\n"),
        (
            "<button @click=\"open = !open\" data-menu>x</button>",
            "button(\"@click\": \"open = !open\", data-menu: \"\") \"x\"\n",
        ),
        ("<ul><li>A<li>B</ul>", "ul {\n  li \"A\"\n  li \"B\"\n}\n"),
        ("<!-- the menu --><p>x", "// the menu\np \"x\"\n"),
        ("<nav>\n<a href=/>\n Home </a>\n<a href=/b>B</a></nav>", "nav { a(\"/\") \"Home\" \" \" a(\"/b\") \"B\" }\n"),
    ] {
        assert_eq!(body(html), hypra, "{html}");
    }
}

#[test]
fn what_hypra_does_by_itself_is_switched_off_where_html_doesnt() {
    // a form without a method sends a GET, and a video has no controls unless it says so
    assert!(body("<form action=/s></form>").contains("form(\"/s\", method: \"get\")"));
    assert!(body("<video src=/a.mp4></video>").contains("controls: false"));
    assert!(!body("<video src=/a.mp4 controls></video>").contains("controls"));
    // any value turns these on
    assert!(body("<input disabled=\"false\" checked=checked>").contains("disabled: true, checked: true"));
    assert!(
        body("<div aria-hidden=\"true\" aria-busy=\"false\"></div>").contains("aria-hidden: true, aria-busy: false")
    );
    assert!(body("<img src=a fetchpriority=high alt=b>").contains("priority: true"));
}

#[test]
fn text_is_never_read_as_data_or_as_the_content_of_another_element() {
    let html = compiled(&convert("<p title='{a}'>{name} {{x}} C:\\n</p><p><i class=icon></i>Text<b></b> \"end\"</p>"));
    assert!(html.contains("<p title=\"{a}\">{name} {{x}} C:\\n</p>"), "{html}");
    assert!(html.contains("<p><i class=\"icon\"></i>Text<b></b> &quot;end&quot;</p>"), "{html}");
    // JSON has no other way to write it that isn't data
    let html = compiled(&convert("<script type=\"application/ld+json\">{\"a\":{\"b\":\"{name}\"}}</script>"));
    assert!(html.contains("{\"a\":{\"b\":\"\\u007bname}\"}}"), "{html}");
    let html = compiled(&convert("<script>if (a < b) { say(`\n  {x}\\n`) }</script>"));
    assert!(html.contains("if (a < b) { say(`\n  {x}\\n`) }"), "{html}");
    let html = compiled(&convert("<pre>\nfn a() {\n    \"\"\"\n}\n</pre>"));
    assert!(html.contains("<pre>fn a() {\n    &quot;&quot;&quot;\n}\n</pre>"), "{html}");
}

#[test]
fn the_head_becomes_page_settings() {
    let html = "<!DOCTYPE html><html lang=de class=dark><head><meta charset=utf-8><title>A\n B</title>\
        <meta name=viewport content='width=device-width,initial-scale=1.0'><meta name=description content='About'>\
        <meta property=og:title content='A B'><meta property=og:type content=article>\
        <link rel=canonical href=https://x.example/><link rel=stylesheet href=/a.css></head><body class=x><p>Hi</body></html>";
    let converted = convert(html);
    assert_eq!(
        converted.source,
        "page(\n  title: \"A B\",\n  description: \"About\",\n  canonical: \"https://x.example/\",\n  \
         lang: \"de\",\n  class: \"dark\",\n) {\n  \
         head {\n    meta(property: \"og:type\", content: \"article\")\n    link(rel: \"stylesheet\", href: \"/a.css\")\n  }\n  \
         body(class: \"x\")\n  p \"Hi\"\n}\n"
    );
    assert_eq!(converted.notes, []);
}

#[test]
fn mistakes_stay_and_repairs_are_noted() {
    let source = convert("<title>Trail running shoes</title><img src=a.jpg><div onclick=buy()>Buy</div>").source;
    let result = compile_with("page.hypra", &json!({}), &|_| Ok(source.clone()));
    let codes: Vec<String> = result.diagnostics.iter().filter(|d| d.is_error()).map(|d| d.code.to_string()).collect();
    assert_eq!(codes, ["SEO-001", "A11Y-001", "A11Y-014"], "{source}");

    assert_eq!(notes("<div>\n<section><p>x</div>"), [(2, "`<section>` is never closed".into())]);
    assert_eq!(notes("a\n</span>"), [(2, "`</span>` closes nothing".into())]);
    assert_eq!(notes("<p id=a id=b>x"), [(1, "`<p>` has `id` twice; browsers use the first".into())]);
    assert!(notes("<div/>x</div>")[0].1.contains("doesn't close itself"));
    assert!(notes("<center>x</center>")[0].1.contains("so it's a `div`"));
    assert!(notes("<?php echo 1 ?>x")[0].1.contains("isn't HTML"));
}

#[test]
fn a_line_keeps_its_spaces_next_to_a_block() {
    let html = compiled(&convert("<li>See <a href=/x>this</a>, v<!-- -->4. <ul><li>x</ul>"));
    assert!(html.contains("See <a href=\"/x\">this</a>, v4.\n"), "{html}");
}

#[test]
fn character_references_are_characters() {
    assert_eq!(body("<p>&eacute;&#233;&#xe9;&#128;&copy 1 &nosuch; &lt;b&gt;</p>"), "p \"ééé€© 1 &nosuch; <b>\"\n");
    assert_eq!(body("<a href='/?a=1&copy=2&amp;b'>x</a>"), "a(\"/?a=1&copy=2&b\") \"x\"\n");
}

/// Random HTML with every kind of mistake: the result always parses, is formatted, compiles, and keeps every word.
#[test]
fn any_html_becomes_hypra() {
    const PIECES: &[&str] = &[
        "<p>",
        "</p>",
        "<div class=\"a{b}\">",
        "</div>",
        "<b>",
        "</b>",
        "<i>",
        "</i>",
        "<a href=/x>",
        "</a>",
        "<ul>",
        "<li>",
        "</li>",
        "</ul>",
        "<table>",
        "<tr>",
        "<td>",
        "</td>",
        "</table>",
        "<br>",
        "<img src=x alt=y>",
        "<svg viewBox='0 0 1 1'>",
        "<path d='M0'/>",
        "</svg>",
        "<form>",
        "</form>",
        "<button>",
        "</button>",
        "<select>",
        "<option>",
        "</select>",
        "<pre>\n",
        "</pre>",
        "<textarea>\n a\n</textarea>",
        "<script>let a = {b};\n\"\"\"</script>",
        "<style>a{b:c}</style>",
        "<!-- c\nd -->",
        "<!--",
        "<x:y>",
        "<my-tag a B=1>",
        "</my-tag>",
        "<center>",
        "</center>",
        "<h1>",
        "</h2>",
        "<template>",
        "</template>",
        "<title>T</title>",
        "<body id=b>",
        "</body>",
        "<html lang=fr>",
        "<head>",
        " ",
        "\n  ",
        "w1",
        "w2 ",
        " w3",
        "{w4}",
        "{{w5}}",
        "w6\"",
        "w7\\n",
        "&amp;",
        "&lt;",
        "< ",
        ">",
        "&",
        "\"",
        "é\u{a0}",
        "<a b='",
        "<p \"=1>",
        "<dl><dt>",
        "<dd>",
        "\t",
        "\r\n",
    ];
    let mut state = 7u64;
    let mut next = |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % n as u64) as usize
    };
    for round in 0..3000 {
        let html: String = (0..next(40)).map(|_| PIECES[next(PIECES.len())]).collect();
        let converted = convert(&html);
        let parsed = lexer::lex(&converted.source, 0).and_then(parser::parse);
        assert!(parsed.is_ok(), "{round}: {:?}\n{html}\n---\n{}", parsed.err(), converted.source);
        assert_eq!(fmt::format(&converted.source).ok().as_ref(), Some(&converted.source), "{round}: {html}");
        if round % 10 == 0 && !html.contains("<!--") {
            let output = compiled(&converted);
            for word in ["w1", "w2", "w3", "w4", "w5", "w6", "w7"] {
                // what an unfinished tag swallows is gone in a browser too
                let tail = html.find("<a b='").unwrap_or(html.len());
                let count = html[..tail].matches(word).count();
                assert!(output.matches(word).count() >= count, "{round}: {word}\n{html}\n---\n{output}");
            }
        }
    }
}

#[test]
fn deep_nesting_is_flattened() {
    // the parser needs more room than a test's thread has; the command has it too
    let test = || {
        let converted = convert(&"<div>".repeat(5000));
        assert!(converted.notes.iter().any(|n| n.message.contains("levels deep")));
        assert!(lexer::lex(&converted.source, 0).and_then(parser::parse).is_ok());
    };
    std::thread::Builder::new().stack_size(64 << 20).spawn(test).unwrap().join().unwrap();
}

#[test]
fn a_check_points_at_the_tag_in_the_html() {
    let html = "<html>\n<head><title>Trail running shoes</title>\n</head>\n<body>\n  <h1>é <a href=/x>Click here</a></h1>\n  \
                <p>Hi <center><img\n src=a.jpg></center><input name=q>\n</body></html>";
    let found: Vec<(String, usize, usize, usize)> =
        check(html).diagnostics.into_iter().map(|d| (d.code, d.pos.line, d.pos.col, d.len)).collect();
    let expected = [("SEO-001", 1, 1, 6), ("A11Y-007", 5, 9, 11), ("A11Y-001", 6, 17, 4), ("A11Y-015", 7, 21, 14)];
    assert_eq!(found, expected.map(|(code, line, col, len)| (code.to_string(), line, col, len)));

    // in HTML's words
    let checked = check("<img src=a.jpg><b>");
    assert!(checked.diagnostics[0].help.as_deref().unwrap().contains("alt=\"\""));
    assert_eq!(checked.diagnostics.len(), 1, "a piece of a page has no title to miss");
    assert_eq!(checked.notes.len(), 1);
}

#[test]
fn a_message_about_minified_html_shows_what_is_around_the_tag() {
    let html = format!("{}<img src=a.jpg>{}", "<p>word</p>".repeat(100), "<p>word</p>".repeat(100));
    let d = &check(&html).diagnostics[0];
    let shown = d.render("a.html", &html);
    assert!(shown.contains("a.html:1:1101"), "{shown}");
    let lines: Vec<&str> = shown.lines().collect();
    let (code, caret) = (lines[3], lines[4]);
    assert!(code.chars().count() < 140, "{shown}");
    let at = caret.chars().position(|c| c == '^').unwrap();
    assert!(code.chars().skip(at).collect::<String>().starts_with("<img src=a.jpg>"), "{shown}");
}
