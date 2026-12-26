//! `hypra from-html`: an HTML page as Hypra, with nothing lost and its mistakes still in it.

use hypra::from_html::{Converted, Options, check, convert, convert_site, convert_with};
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
    let expected = [
        ("SEO-001", 1, 1, 6),
        ("SEM-013", 1, 1, 6),
        ("A11Y-007", 5, 9, 11),
        ("A11Y-001", 6, 17, 4),
        ("A11Y-015", 7, 21, 14),
    ];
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

#[test]
fn tags_close_where_a_browser_closes_them() {
    for (html, hypra) in [
        // a heading ends with any heading's closing tag, a forgotten button with the element around it
        ("<h1>A</h2><p>b</p>", "h1 \"A\"\np \"b\"\n"),
        ("<div><button>Go</div><p>next</p>", "div { button \"Go\" }\np \"next\"\n"),
        ("<!--><p>a</p><!-- c -->", "p \"a\"\n// c\n"),
        ("<ul><?php foreach ($a as $k => $v): ?><li><?= $v->name ?>x</li><% a > b %></ul>", "ul {\n  li \"x\"\n}\n"),
        (
            "<svg><foreignObject><p>a</p></foreignObject><style/><path d=M0 /></svg><p>b",
            "svg {\n  foreignObject {\n    p \"a\"\n  }\n  style\n  path(d: \"M0\")\n}\np \"b\"\n",
        ),
        (
            "<table><tr><th>H<tbody><tr><td>b</table>",
            "table {\n  tr {\n    th \"H\"\n  }\n  tbody {\n    tr {\n      td \"b\"\n    }\n  }\n}\n",
        ),
        (
            "<object data=a><param name=m value=x><param name=n><embed src=z></object>",
            "object(data: \"a\") {\n  param(name: \"m\", value: \"x\")\n  param(name: \"n\")\n  embed(\"z\")\n}\n",
        ),
    ] {
        assert_eq!(body(html), hypra, "{html}");
    }
}

#[test]
fn hypras_own_words_are_not_elements() {
    // `raw` would write its text as HTML
    let converted = convert("<raw>&lt;script&gt;alert(1)&lt;/script&gt;</raw><if>a</if><slot>b</slot>");
    let html = compiled(&converted);
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;ab") && !html.contains("<script"), "{html}");
    assert!(converted.notes.iter().any(|n| n.message.contains("`<raw>`")));
    // where these are elements, they stay
    assert!(body("<svg><use href='#a'/></svg>").contains("use(href: \"#a\")"));
    assert!(body("<my-card><template shadowrootmode=open><slot></slot></template></my-card>").contains("slot"));
}

#[test]
fn nothing_the_head_says_is_lost_quietly() {
    let page = |head: &str| convert(&format!("<html lang=en title=x><head><title>A</title>{head}</head><body>x"));
    let robots = page("<meta name=robots content=noindex><meta name=robots content=nofollow>");
    assert!(robots.source.contains("robots: \"noindex, nofollow\""), "{}", robots.source);
    assert!(!robots.source.contains("title: \"x\"") && robots.notes[0].message.contains("`title` on `<html>`"));
    let images = page("<meta property=og:image content=/a.png><meta property=og:image content=/b.png>").source;
    assert!(images.contains("content: \"/a.png\"") && images.contains("content: \"/b.png\""), "{images}");
    let twice = page("<meta name=description content=one><meta name=description content=two>");
    assert!(twice.source.contains("\"one\"") && twice.notes.iter().any(|n| n.message.contains("second description")));
}

#[test]
fn web_components_keep_their_values() {
    assert_eq!(
        body("<my-tabs selected=\"2\" open=\"false\" loop=3 wide></my-tabs>"),
        "my-tabs(selected: \"2\", open: \"false\", loop: \"3\", wide: true)\n"
    );
}

#[test]
fn every_named_character_is_known() {
    assert_eq!(body("<p>&lang;&rightarrow;&NotEqualTilde;&half;&half &notit;</p>"), "p \"⟨→≂̸½&half ¬it;\"\n");
}

#[test]
fn old_encodings_are_read_or_refused() {
    use hypra::from_html::text;
    assert_eq!(text("Été".as_bytes()), Ok(("Été".to_string(), false)));
    assert_eq!(
        text(b"<meta charset=\"iso-8859-1\">\xc9t\xe9 \x80"),
        Ok(("<meta charset=\"iso-8859-1\">Été €".into(), true))
    );
    assert_eq!(text(b"<meta charset=shift_jis>\x83\x81"), Err("shift_jis".into()));
    assert_eq!(text(b"\xff\xfea\0"), Err("UTF-16".into()));
}

#[test]
fn many_scripts_take_no_longer_than_as_much_text() {
    let html = "<script>let a = 1;</script><p>word</p>".repeat(20_000);
    let start = std::time::Instant::now();
    assert!(convert(&html).source.len() > html.len() / 2);
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}

fn fields(html: &str) -> Converted {
    convert_with(&format!("<form action=/news method=post>{html}</form>"), Options { fields: true })
}

#[test]
fn labels_and_inputs_become_fields() {
    for (html, field) in [
        (
            "<label for=e>Email</label> <input id=e type=email name=email required maxlength=80>",
            "\"email\", type: Email(max: 80), label: \"Email\", id: \"e\"",
        ),
        (
            "<label>Name <input name=n value=Ada placeholder=You></label>",
            "\"n\", type: String, label: \"Name\", optional: true, default: \"Ada\", placeholder: \"You\"",
        ),
        (
            "<label>Age <input type=number name=a min=1 max=9 required></label>",
            "\"a\", type: Int(1..9), label: \"Age\"",
        ),
        (
            "<label>Day <input type=date name=d min=2026-01-01></label>",
            "\"d\", type: Date(min: \"2026-01-01\"), label: \"Day\", optional: true",
        ),
        (
            "<label>Note <textarea name=t>a {b}</textarea></label>",
            "\"t\", type: Text, label: \"Note\", optional: true, default: \"a {{b}}\"",
        ),
        (
            "<label>Size <select name=s><option value=s>Small<option value=l selected>Large</select></label>",
            "\"s\", type: Choice(s: \"Small\", l: \"Large\"), label: \"Size\", optional: true, default: \"l\"",
        ),
        (
            "<label><input type=checkbox name=ok value=1 required> I agree</label>",
            "\"ok\", type: Accept, label: \"I agree\"",
        ),
    ] {
        let converted = fields(html);
        assert!(converted.source.contains(&format!("field({field})\n")), "{html}\n{}", converted.source);
        assert!(converted.source.contains("name: \"news\"") && converted.notes.len() == 1, "{:?}", converted.notes);
        compiled(&converted);
    }
}

#[test]
fn inputs_that_fields_cannot_write_stay() {
    for (html, reason) in [
        ("<label>A <input type=radio name=a value=1></label>", "type `radio`"),
        ("<label>A <input></label>", "it has no name"),
        ("<label class=big>A <input name=a></label>", "its label has `class`"),
        ("<label>A <input type=number name=a step=5></label>", "`step`"),
        ("<label><input type=checkbox name=a value=yes> A</label>", "ticked"),
        ("<label>A <select name=a required><option>x<option>y</select></label>", "first option"),
        ("<label>A <select name=a><optgroup label=g><option>x</optgroup></select></label>", "groups"),
        ("<label>A <select name=a multiple><option>x</select></label>", "one choice"),
        ("<label for=x>A</label><input id=x name=a label=b>", "`label`"),
        ("<label>A <input type=file name=a></label>", "the file's name only"),
        ("<label>A <input name=a maxlength=-1></label>", "`maxlength`"),
        ("<label>A <select name=a><option value=x>1<option value=x>2</select></label>", "two options"),
        ("<label>A <select name=a required><option value=''>Pick<option>x</select></label>", "empty option"),
    ] {
        let converted = fields(html);
        assert!(!converted.source.contains("field("), "{html}\n{}", converted.source);
        assert!(converted.notes.iter().any(|n| n.message.contains(reason)), "{html} {:?}", converted.notes);
    }
    // only when asked, and only in forms
    assert!(!body("<form><label>A <input name=a></label></form>").contains("field"));
    let outside = convert_with("<label>A <input name=a></label>", Options { fields: true });
    assert!(!outside.source.contains("field(") && outside.notes.len() == 1, "{:?}", outside.notes);
}

fn site(pages: &[(&str, &str)]) -> hypra::from_html::ConvertedSite {
    let pages: Vec<_> = pages.iter().map(|(name, html)| (name.to_string(), html.to_string())).collect();
    convert_site(&pages, Options::default())
}

#[test]
fn what_pages_share_becomes_a_layout() {
    let page = |title: &str, up: &str, on: &str, main: &str| {
        format!(
            "<!doctype html><html lang=de><title>{title} | Rye</title><link rel=stylesheet href={up}a.css>\
             <link rel=canonical href=https://rye.example/{title}.html><body class=b><div id=page><nav><a {on} \
             href='{up}index.html'>Home</a></nav><main>{main}</main></div><footer>Bye</footer>"
        )
    };
    let site = site(&[
        ("index.html", &page("index", "", "class=active", "<h1>Home</h1><a href='blog/one.html?a=1#b'>One</a>")),
        (
            "blog/index.html",
            &page("blog/index", "../", "", "<h1>Blog</h1><img src=x.png alt=x srcset='x.png 1x, ../y.png 2x'>"),
        ),
        (
            "blog/one.html",
            &page("blog/one", "../", "", "<h1>One</h1><a href=./>Blog</a><a href=#c>C</a><a href=//x.org/a>X</a>"),
        ),
        ("alone.html", "<title>Alone</title><p>x"),
    ]);
    assert_eq!(
        site.files["layouts/site.hypra"],
        "layout Site(title_suffix: \" | Rye\", lang: \"de\") {\n  head {\n    link(rel: \"stylesheet\", href: \
         \"/a.css\")\n  }\n  body(class: \"b\")\n  div(id: \"page\") {\n    nav { a(\"/\") \"Home\" }\n    main {\n      \
         slot\n    }\n  }\n  footer \"Bye\"\n}\n"
    );
    assert_eq!(
        site.files["pages/index.hypra"],
        "use \"../layouts/site.hypra\"\n\npage(layout: Site, title: \"index\") {\n  h1 \"Home\"\n  \
         a(\"/blog/one/?a=1#b\") \"One\"\n}\n"
    );
    let blog = &site.files["pages/blog.hypra"];
    assert!(blog.contains("img(\"/blog/x.png\"") && blog.contains("\"/blog/x.png 1x, /y.png 2x\""), "{blog}");
    let one = &site.files["pages/blog/one.hypra"];
    assert!(one.starts_with("use \"../../layouts/site.hypra\"") && one.contains("a(\"/blog/\") \"Blog\""), "{one}");
    assert!(one.contains("a(\"#c\")") && one.contains("a(\"//x.org/a\")"), "{one}");
    assert!(site.files["pages/alone.hypra"].starts_with("page(title: \"Alone\")"));
    assert!(site.files["data/site.json"].contains("https://rye.example"));
    assert_eq!(site.notes.iter().filter(|(_, n)| n.message.contains("menu marked")).count(), 1);
}

#[test]
fn styles_keep_their_order_in_a_layout() {
    // the last style wins, so the shared one can't move in front of a page's own
    let page = |own: &str| {
        format!(
            "<title>T</title><link rel=icon href=/i.svg><link rel=stylesheet href=/first.css><style>{own}</style>\
                 <link rel=stylesheet href=/last.css><nav>n</nav><p>{own}</p><footer>f</footer>"
        )
    };
    let site = site(&[("a.html", &page("a")), ("b.html", &page("b"))]);
    let layout = &site.files["layouts/site.hypra"];
    assert!(layout.contains("/first.css") && layout.contains("/i.svg") && !layout.contains("/last.css"), "{layout}");
    assert!(site.files["pages/a.hypra"].contains("/last.css"));
}

#[test]
fn pages_with_one_address_are_said() {
    let site = site(&[
        ("a.html", "<title>1</title>"),
        ("a/index.html", "<title>2</title>"),
        ("a b.html", "<title>3</title><a href=a%20b.html>x</a>"),
    ]);
    assert!(site.files["pages/a.hypra"].contains("\"1\""));
    assert!(site.notes.iter().any(|(page, n)| page == "a/index.html" && n.message.contains("a.html")));
    assert!(site.files["pages/a-b.hypra"].contains("a(\"/a-b/\")"), "{:?}", site.files);
}

#[test]
fn code_with_a_hash_in_the_policy_stays_exact() {
    let policy = "<meta http-equiv=Content-Security-Policy content=\"style-src 'sha256-x'\">";
    let style = "\n    a { color: red }\n    b { content: \"\\201C\" }\n  ";
    let html = compiled(&convert(&format!("<title>T</title>{policy}<style>{style}</style><h1>x</h1>")));
    assert!(html.contains(&format!("<style>{style}</style>")), "{html}");
}

#[test]
fn a_field_changes_nothing_a_visitor_reads_or_sends() {
    // text on both sides of an input, or after it, can't be a label in front of it
    for html in ["<label>From <input name=a> km</label>", "<label><input name=a> km</label>"] {
        assert!(!fields(html).source.contains("field("), "{html}");
    }
    let indented = fields("<label>A <select name=a><option>&nbsp;Sub</select></label>").source;
    assert!(indented.contains("Choice(\"\u{a0}Sub\")"), "{indented}");
    let form =
        "<form action=/a method=post enctype=multipart/form-data><label>A <input type=file name=a></label></form>";
    let html = compiled(&convert_with(form, Options { fields: true }));
    assert_eq!(html.matches("enctype").count(), 1, "{html}");
}

#[test]
fn text_that_starts_with_a_line_break_keeps_it() {
    for html in ["<textarea aria-label=a>\n\na</textarea>", "<pre>\n\na</pre>"] {
        let built = compiled(&convert(html));
        assert!(built.contains(">\n\na</"), "{built}");
    }
}

/// The body and head of the page `a.html` in a site with `b.html` and `sub/c.html`.
fn moved(html: &str) -> String {
    let html = format!("<html><title>A</title>{html}");
    let site = site(&[("sub/a.html", &html), ("b.html", "<title>B</title>"), ("sub/c.html", "<title>C</title>")]);
    site.files["pages/sub/a.hypra"].clone()
}

#[test]
fn every_kind_of_address_moves() {
    for (html, expected) in [
        (
            "<img alt=x src=p.png srcset='https://c.io/w_1,h_5/a.jpg 100w, b,1.png 2x,c.png'>",
            "\"https://c.io/w_1,h_5/a.jpg 100w, /sub/b,1.png 2x, /sub/c.png\"",
        ),
        ("<svg><use xlink:href='../i.svg#a'/></svg>", "\"/i.svg#a\""),
        ("<meta http-equiv=refresh content='5; url=../b.html'>", "\"5; url=/b/\""),
        ("<meta property=og:image content=../p.png>", "image: \"/p.png\""),
        ("<body style='background:URL(../p.png)'><p>x", "URL(/p.png)"),
        ("<img alt=x src=/x.png data-src=y.png>", "data-src: \"/sub/y.png\""),
        (
            "<style>@import 's.css';@import url(\"t.css\");a{b:url( ../u.png )}</style>",
            "@import '/sub/s.css';@import url(\\\"/sub/t.css\\\");a{b:url( /u.png)}",
        ),
        ("<base href=../><a href=b.html>x</a>", "a(\"/b/\")"),
        ("<base href=/><a href='#t'>x</a>", "a(\"/#t\")"),
        ("<base href=https://x.org/><a href=b.html>x</a>", "a(\"b.html\")"),
    ] {
        let page = moved(html);
        let plain = page.replace("\"\"\"", "");
        assert!(plain.contains(expected) || plain.contains(&expected.replace("\\\"", "\"")), "{html}\n{page}");
    }
}

#[test]
fn links_with_the_sites_own_domain_move_too() {
    let a = "<title>A</title><link rel=canonical href=http://ex.com/a.html><a href=https://ex.com/b.html#x>B</a>";
    let b = "<title>B</title><link rel=canonical href=https://ex.com/b.html><meta property=og:url content=https://ex.com/b.html>\
             <a href=https://ex.com/f.pdf>F</a>";
    let site_ = site(&[("a.html", a), ("b.html", b)]);
    assert!(site_.files["data/site.json"].contains("https://ex.com"));
    assert!(site_.files["pages/a.hypra"].contains("a(\"/b/#x\")"));
    let b = &site_.files["pages/b.hypra"];
    assert!(!b.contains("canonical") && !b.contains("og:url") && b.contains("https://ex.com/f.pdf"), "{b}");
    // with nothing that replaces it, it stays
    let only = site(&[("a.html", "<title>A</title><meta property=og:url content=https://ex.com/a>")]);
    assert!(only.files["pages/a.hypra"].contains("og:url"));
}

#[test]
fn a_layout_takes_only_what_is_the_same() {
    // no line of text is cut in two
    let page = |end: &str| format!("<title>T</title><header>h</header><div>un<b>{end}</b></div>");
    let text = site(&[("a.html", &page("do")), ("b.html", &page("til"))]);
    assert!(text.files["pages/a.hypra"].contains("\"un\" b \"do\""), "{}", text.files["pages/a.hypra"]);
    // a class that's the same on every page isn't the mark of the current one
    let page = |on: &str| {
        format!(
            "<title>T</title><nav><a class='{on}' href=/x>x</a></nav><div class='tab active'>1</div><main>{on}</main>"
        )
    };
    let tabs = site(&[("a.html", &page("active")), ("b.html", &page(""))]);
    let layout = &tabs.files["layouts/site.hypra"];
    assert!(layout.contains("tab active") && !layout.contains("class: \"active\""), "{layout}");
    // one odd page doesn't cost the others their layout
    let page = |top: &str, end: &str| format!("<title>T</title><header>{top}</header><p>x</p><footer>{end}</footer>");
    let (same, top, end) = (page("h", "f"), page("other", "f"), page("h", "other"));
    let odd = site(&[("a.html", &same), ("b.html", &same), ("c.html", &same), ("d.html", &top), ("e.html", &end)]);
    let layout = &odd.files["layouts/site.hypra"];
    assert!(layout.contains("header \"h\"") && layout.contains("footer \"f\""), "{layout}");
    assert_eq!(odd.files.values().filter(|f| f.contains("layout: Site,")).count(), 3);
    // a script can't get in front of the policy it's under
    let page = |hash: &str| {
        format!(
            "<title>T</title><meta http-equiv=content-security-policy content={hash}><script>x()</script><nav>n</nav><p>{hash}</p><footer>f</footer>"
        )
    };
    let policy = site(&[("a.html", &page("a")), ("b.html", &page("b"))]);
    assert!(!policy.files["layouts/site.hypra"].contains("x()"));
}

#[test]
fn files_get_an_address_or_stay_files() {
    let page = "<title>T</title><a href=old.html>o</a><a href='c%23.html'>c</a>";
    let site = site(&[
        ("index.html", page),
        ("old.htm", "<title>htm</title>"),
        ("old.html", "<title>html</title>"),
        ("c#.html", "<title>C</title>"),
        ("index/index.html", "<title>I</title>"),
        ("google1.html", "google-site-verification: google1.html"),
    ]);
    let index = &site.files["pages/index.hypra"];
    assert!(index.contains("a(\"/old/\")") && index.contains("a(\"/c/\")"), "{index}");
    assert!(site.files["pages/old.hypra"].contains("\"html\"") && site.files.contains_key("pages/c.hypra"));
    assert!(site.files.contains_key("pages/index/index.hypra"));
    assert_eq!(site.kept, ["google1.html"]);
}
