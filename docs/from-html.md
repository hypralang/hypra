# From HTML to Hypra

`hypra from-html` writes an HTML page as a Hypra page and lists the mistakes in it. To try it without installing
anything, [paste a page in the browser](https://hypralang.dev/from-html/).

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
overwrites a `.hypra` file. The mistakes were in the page before, so finding some isn't a failure: the file is
written, and the exit code is 0. `hypra build` refuses the page until its errors are fixed.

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

## After converting

The result is one page that says everything itself. What makes Hypra worth it comes next: move the header and footer
that every page shares into a [`layout`](spec.md#layout), write lists with `for` from data, and replace an `input` and
its label with a [`field`](spec.md#forms), which also describes the form to AI agents.
