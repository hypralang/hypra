# Changelog

Hypra is pre-1.0: a minor version (0.2, 0.3) may change the language or its output, a patch version (0.1.1) only
fixes and adds checks.

## 0.8.2

- `hypra check dist` checks every HTML page in a folder that has no `.hypra` files, like the output of another tool
- `hypra check --strict` fails on warnings too, for CI

## 0.8.1

Every rule was compared with axe-core on 50 real pages.

- Five new warnings: Tab stops at something hidden from screen readers (`A11Y-016`), a list with something other than
  items (`A11Y-017`), a heading without text (`A11Y-018`), a misspelled ARIA attribute or role (`A11Y-019`), and a
  button in a link or the other way round (`A11Y-020`)
- Names that say nothing no longer count: `aria-label: ""`, text in an `aria-hidden` element, and a `label` without
  text
- Image buttons, image map areas and `input(type: "button")` need text too, a `track` with chapters isn't captions,
  and `audio(autoplay: true)` is reported like video
- `hypra check index.html` says when a page has no `lang`
- No more messages about what nobody reads: links, buttons, images, iframes and headings that are hidden, titles and
  descriptions of `noindex` pages, and `id`s in an SVG drawing
- No more messages about forms a script works with, submit buttons outside their form, images with only a `srcset` or
  `data-src`, `More` links whose `title` says the rest, and links in a sentence that share their text
- An `id` that is used ten times is reported once

## 0.8.0

- `hypra from-html old-site --out new-site` turns a whole folder of HTML pages into a Hypra site: what the pages share
  becomes a layout, links get their new addresses, and the other files go to `public/`. See
  [Convert a whole site](docs/from-html.md#convert-a-whole-site)
- `hypra from-html --fields` writes a label and its input as one `field`, where nothing gets lost
- `hypra from-html` keeps scripts and styles to the byte in pages whose security policy lists their hashes; before, a
  browser could block them
- A `pre` or `textarea` whose text starts with an empty line keeps it
- `hypra site` no longer warns about links like `/play/#code=...`, whose last part is for a script

## 0.7.0

- `hypra check index.html` checks HTML pages: every message points at the tag and says how to fix it in HTML
- `hypra from-html index.html` writes an HTML page as Hypra and lists its mistakes: missing alt text, inputs without
  a label, tags that are never closed. It also runs in the browser, on [Check your HTML](https://hypralang.dev/from-html/).
  See [HTML and Hypra](docs/from-html.md)
- No more messages about what screen readers don't read: a place to jump to like `a(name: "prices")`, a link or button
  with `hidden: true`, and an image with `aria-hidden: true`. The same `id` in two `template`s isn't a repeat either
- Text next to a block stays on one line: `li { "See " a("/faq") "the FAQ" "." ul { ... } }` no longer writes a space
  before the full stop

## 0.6.0

- Whole sites without a server or JavaScript: `hypra new my-site` starts one, `hypra dev` previews it and reloads the
  page when a file changes, and `hypra site` builds it to static files. `pages/` become HTML, Markdown and JSON,
  `data/` holds JSON and Markdown the pages read, and `pages/posts/[post].hypra` makes a page per post. A build adds
  a sitemap, a feed and `llms.txt`, checks images, links and headings in Markdown, and warns about links to pages the
  site doesn't have. See [Build a site](docs/sites.md)
- A layout can declare the data it uses with `props(...)`, so pages don't have to repeat it
- `raw(markdown: post.markdown) "{post.html}"` says what the Markdown version of a page shows for raw HTML. Pages that
  use it need the `hypra` npm package or `hypra/runtime` of this version

## 0.5.0

- `field(..., description: "...")` describes a field to AI agents when its label alone doesn't say enough. It
  writes WebMCP's `toolparamdescription`, and every field's schema in the page's tools now has a `description`:
  its own, or else its label, as browsers do
- `form(..., autosubmit: true)` writes WebMCP's `toolautosubmit`, so an agent's call sends the form instead of
  only filling it in. A form with `autosubmit` but no name gets FORM-004

- [The playground](https://hypralang.dev/play/): write Hypra in the browser and see the page, its HTML, Markdown,
  JSON and tools, and every message, as you type. It runs the compiler as WebAssembly, opens with examples, and
  "Copy link" shares what you wrote. The examples on the website have a "Try it" link that opens them there

## 0.4.1

- The preview of a layout or component shows a page that uses it, instead of an error that it has no page

## 0.4.0

- The VS Code extension previews a page next to the editor (Ctrl+K V): as a browser shows it, and the Markdown
  and JSON it compiles to. It's rendered again on every save, with the data from `product.json` next to
  `product.hypra` if there is one
- [starter](starter): a small, styled site to start from, with pages, a layout, a component, dark mode and a
  Node server that answers in HTML, Markdown and JSON: `npx degit hypralang/hypra/starter my-site`. The
  instructions for agents point to it as an example to build from, not a site to copy.
- "From HTML" in the reference shows how HTML is written in Hypra, and the instructions for agents say to design
  pages as they would in HTML

## 0.3.1

- `hypra fmt` takes folders too, like `check` and `build`
- A build given a folder of only components and layouts passes over it instead of stopping:
  `hypra build pages layouts` builds the pages

## 0.3.0

- `hypra check` and `hypra build` take several files, and folders: `hypra check views` checks every `.hypra`
  file in it, and `hypra build views --target js --out dist` builds every page, in the same subfolders
- The reference says how to style pages: Hypra writes no CSS, so a page needs a stylesheet or a framework like
  Tailwind, best in its layout

## 0.2.1

- The VS Code extension finds the compiler a project installed, with `npm install hypra` or
  `php artisan hypra:install`, so it works without `hypra` on the `PATH`. In a folder VS Code doesn't trust, it
  highlights `.hypra` files without running a compiler; before, it stayed off there.

## 0.2.0

- JavaScript: `hypra build --target js` compiles a page to an ES module that renders at request time in Node, Bun
  and Deno, exactly like the static build. The `hypra` npm package has the runtime, with types, and the compiler
  for every system: `npx hypra build`. `output.negotiate(accept)` serves HTML, Markdown or JSON from one URL.
- [Hypra with AI coding agents](https://hypralang.dev/docs/agents/): what to tell Claude Code, Codex, Cursor and
  Copilot so they write Hypra, and [llms-full.txt](https://hypralang.dev/llms-full.txt) with all the docs in one file
- Every rule has a page on [hypralang.dev/rules](https://hypralang.dev/rules/), with an example that breaks it and
  the fix, and every message links to it: `= docs:` in the terminal, `docs` in `--format json`, and the code in
  the editor
- A link or button that holds only an icon, like a decorative image, has no name for screen readers: A11Y-002
  and A11Y-005 now report it. A link with an `aria-label` and no content no longer gets A11Y-002.
- Link and alt text checks know French, Spanish, Portuguese, Italian and Dutch
- New errors A11Y-014, a click handler on something that isn't a control, like `div(onclick: ...)`, and A11Y-015,
  an `input`, `select` or `textarea` without a label

## 0.1.1

- Link and alt text are checked against the words of the page's `lang`, English or German, and a page in another
  language isn't checked against English words. Components are checked in the language of the page that uses
  them.
- New check A11Y-013: links with the same text that go to different places, unless a list item, table row or card
  around each link tells them apart
- Titles and descriptions are measured by how wide they show in search results: Chinese, Japanese and Korean
  characters count twice
- `php artisan hypra:compile` says "1 page" for one page

## 0.1.0

The first release: the language and its compiler, the static build to HTML, Markdown, JSON and WebMCP, the PHP
target with `hypra/runtime`, the Laravel package `hypra/laravel`, `hypra fmt`, the language server `hypra lsp`
and the extension for VS Code and Cursor.
