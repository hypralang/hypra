# HTML and Hypra

Hypra's compiler also reads HTML. `hypra check` lists the mistakes in an HTML page, and `hypra from-html` turns the
page into Hypra. To try both without installing anything, [paste a page in the browser](https://hypralang.dev/from-html/).

## Check HTML

```console
$ npx hypra check index.html
error[A11Y-001]: image has no alt text
 --> index.html:8:3
  |
8 |   <img src="/hero.jpg">
  |   ^^^^^^^^^^^^^^^^^^^^^
  = help: add alt="..." that says what it shows, or alt="" if it only decorates
  = docs: https://hypralang.dev/rules/a11y-001/

1 error, 0 warnings
```

This works on any HTML, also what another tool built: `hypra check dist` checks every page in a folder and its
subfolders. In CI it fails when a page has an error, and with `--strict` also for a warning, like an `id` used twice:

```yaml
- run: npx hypra check dist --strict
```

`--format json` writes the messages for other programs. It writes no files and changes nothing. It reads the
page as text, so it doesn't see what scripts add or how the page looks; for that, use a tool that runs a browser, like
[axe](https://github.com/dequelabs/axe-core).

## Convert HTML

```console
$ npx hypra from-html index.html
✔ index.hypra
error[A11Y-001]: image has no alt text
 --> index.hypra:4:7
  |
4 |   img("/hero.jpg")
  |       ^^^^^^^^^^^
  = help: add alt: "..." or decorative: true
  = docs: https://hypralang.dev/rules/a11y-001/

1 error, 0 warnings
```

From this HTML, for example:

```html
<div class="card">
  <h2>Opening hours</h2>
  <p>Open <b>every day</b> from 9.
  <a href="/visit" class="button">Plan your visit</a>
</div>
```

it writes:

```hypra
div(class: "card") {
  h2 "Opening hours"
  p { "Open " b "every day" " from 9. " a("/visit", class: "button") "Plan your visit" }
}
```

It takes several files, `--out dir` for another folder, and `-` to read from stdin and write to stdout. It never
overwrites a `.hypra` file: a page that has one is skipped. The messages point into the new file, where you fix them.
The mistakes were in the page before, so finding some isn't a failure: the file is written, and the exit code is 0. `hypra build` refuses the page until its errors are fixed.

### Labels and inputs as fields

With `--fields`, a label and its input become one [`field`](spec.md#forms), which also describes the form to AI agents:

```html
<form action="/newsletter" method="post">
  <label for="email">Email</label>
  <input id="email" type="email" name="email" required>
  <button>Sign up</button>
</form>
```

```hypra
form("/newsletter", method: "post", name: "newsletter") {
  field("email", type: Email, label: "Email", id: "email")
  button "Sign up"
}
```

The label goes around the input in the new HTML, so styles for `label + input` need a look. That's why it's a choice.
An input that a field can't write in full, like a group of radio buttons, stays as it is, and a note says why.

## Convert a whole site

Give it the folder of a site made of HTML files, and a new folder for the [Hypra site](sites.md):

```console
$ npx hypra from-html old-site --out new-site
✔ new-site/layouts/site.hypra
✔ new-site/pages/about.hypra
✔ new-site/pages/blog/first.hypra
✔ new-site/pages/index.hypra
✔ 12 other files in new-site/public

0 errors, 1 warning: `hypra site new-site` lists them and builds the site, `hypra dev new-site` shows it
```

- **Layouts:** what the pages start and end with, like the menu and the footer, is written once, in
  `layouts/site.hypra`, with the styles and the part of the title they share. Pages with another frame get a layout of
  their own, or none.
- **Addresses:** `about.html` is served at `/about/` now, and `blog/first.html` at `/blog/first/`. Links between the
  pages follow. Links from other sites don't, so set up redirects where you host the site if the old addresses ended
  in `.html`.
- **Other files** are copied to `public/` with the names they had, if they're of a type that sites publish. The rest is
  left out and listed: hidden files like `.env`, code, keys, databases and backups. Everyone can read what's in
  `public/`.
- **The page a visitor is on:** when the menu marks it, with `aria-current` or a class like `active`, the shared menu
  loses the mark. [Data](sites.md#data) shows how a layout does that with `path`.

The old folder stays as it is.

## What stays the same

The page's elements, their attributes and its text. Tags that HTML lets you leave out, like `</p>` and `</li>`, are
where a browser puts them.

- `<title>`, the description, the canonical link, `robots` and `og:image` become settings of the `page`.
- What Hypra writes by itself is left out: the charset, the viewport, and Open Graph tags that repeat the title or
  the description.
- Text like `{name}` is written `{{name}}`, so it isn't read as data.

## What changes

- **Images load when they come into view.** Hypra writes `loading="lazy"`, unless an image has `loading` or
  `fetchpriority="high"`, which becomes `priority: true`.
- **Elements HTML has dropped** become what replaced them: `<center>` is a `div` with `text-align: center`, `<font>` a
  `span`, `<strike>` an `s`.
- **Spaces:** each element that isn't inside a line of text goes on a line of its own, which counts as a space.
- **Left out:** comments inside a line of text, comments for old versions of Internet Explorer, and code of other
  languages, like `<?php ... ?>`.

The command says so when it had to repair or change something, with the line of the HTML:

```console
note: `<div>` is never closed
 --> index.html:12
```

- **Hashes in a security policy:** when a page has them in a `<meta>`, its scripts and styles stay the same to the
  byte, unless a relative address in a style had to change, which a note says. If your server sends the policy, it needs the hashes of the new scripts and styles.

## After converting

A converted page says everything itself. What makes Hypra worth it comes next: write what repeats as a
[`component`](spec.md#component), and lists with `for` from data.
