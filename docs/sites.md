# Build a site

Hypra builds a whole site by itself: a folder of pages, Markdown and data becomes static files for any host. There's
no server to write, and nothing to install but the compiler.

```console
$ hypra new my-site
$ hypra dev my-site     # http://localhost:3000, reloaded when a file changes
$ hypra site my-site    # builds my-site/dist
```

For pages rendered by an app with a database, use [Node](../js/README.md) or [Laravel](../php/laravel/README.md)
instead.

## The folders

| Folder | What it holds |
| --- | --- |
| `pages/` | the pages: `pages/about.hypra` is served at `/about/`, `pages/index.hypra` at `/` |
| `data/` | what the pages read: JSON files, and folders of Markdown |
| `public/` | files published as they are: styles, images, fonts |

Layouts and components can be anywhere; `layouts/` and `components/` are the usual places. `pages/404.hypra` is the
page most hosts show for an address that doesn't exist.

## Data

A page declares the data it uses with `props`, and gets the file of that name in `data/`:

```json
[
  { "name": "Ada", "role": "Baker" },
  { "name": "Sam", "role": "Deliveries" }
]
```

```hypra
// pages/team.hypra, with the list above in data/team.json
page(title: "Our team", description: "The people who bake the bread, and the ones who bring it to your door.") {
  props(team: List)
  h1 "Our team"
  ul { for person in team { li "{person.name}, {person.role}" } }
}
```

A folder is a list with an item per file. `data/posts/` with Markdown files in it is `posts`, and each file starts with
its fields:

```markdown
---
title: Why we switched to rye
description: Rye keeps longer and tastes of more. What changed in the bakery when we made the switch.
date: 2026-12-06
tags: [rye, baking]
---

It started with **one sack** of flour.
```

| Field | What it is |
| --- | --- |
| the fields of the file | text, numbers, `true` and `false`, lists as `[a, b]` or lines of `- a`; for nested data, use a `.json` file |
| `html`, `markdown` | the text, rendered and as it's written |
| `slug` | the name of the file, unless the file has a `slug` of its own |
| `url` | the address of the item's page, if it has one |

- The list is sorted by `order` when every item has one, or with the newest first when every item has a `date`, and by
  file name otherwise.
- A field that only some items have is empty in the others, so `if post.image { ... }` works.
- `draft: true` leaves an item out of the site; `hypra dev` still shows it. Any value but `true` or `false` is an error.

Two names are special: `site`, from `data/site.json`, describes the site, and `path` is the address of the page being
built, like `/about/`. A layout can use both:

```hypra
layout Site(title_suffix: " | {site.name}", site_name: "{site.name}") {
  props(site: Site, path: Text)
  nav(aria-label: "Main") {
    if path == "/about/" { a("/about/", aria-current: "page") "About" } else { a("/about/") "About" }
  }
  main { slot }
}
```

## A page for every item

A file named in brackets makes a page for each item of a list. The list is named like the folder, and the item like
the file: `pages/posts/[post].hypra` makes `/posts/<slug>/` for every item of `posts`.

```hypra
// pages/posts/[post].hypra
page(title: "{post.title}", description: "{post.description}") {
  props(post: Post)
  article {
    h1 "{post.title}"
    allow("SEC-002") "the posts are this site's own files"
    raw(markdown: post.markdown) "{post.html}"
  }
}
```

Each list has one such file. Link to its pages with the item's `url`: `for post in posts { a(post.url) "{post.title}" }`. The list can also be a JSON file,
like `data/posts.json`, whose items each have a `slug`.

## What's built

Every page is written three times, like any Hypra page: `/about/index.html`, `index.md` for AI agents and `index.json`.
The HTML links the Markdown. The site also gets:

| File | What it is |
| --- | --- |
| `llms.txt` | every page with its description, for AI agents |
| `sitemap.xml`, `robots.txt` | for search engines |
| `posts/feed.xml` | an Atom feed of each list whose items have a `date` and a page |

The last three, and each page's canonical link, need the site's address, in `data/site.json` or as `--url`:

```json
{
  "name": "Rye & Co",
  "description": "A small bakery that bakes bread by hand every night.",
  "url": "https://rye.example"
}
```

A page with `robots: "noindex"` is left out of all of them. A file of the same name in `public/`, like your own
`robots.txt`, is used instead.

The site is built for the root of a domain, so `https://example.com` works and `https://example.com/blog` doesn't.

## What's checked

The pages get every check of the [language](spec.md). Building the whole site adds what one page can't know:

```console
$ hypra site
warning: `/abuot/` isn't in the site
 --> pages/index.hypra (on / and 3 more pages)
  = help: fix the link, or add the page or file
```

- Links, images, scripts and stylesheets that point to something the site doesn't have, and links to a part of a page
  that isn't there, are warnings, since something else may answer at that address.
- In Markdown, an image without alt text, a link without text and a second `h1` are errors; a skipped heading is a
  warning. The page's title is its `h1`, so headings in the text start at `##`.
- A date that isn't one, two items with one slug, or two files that build to the same address are errors.

A site with an error isn't written, so `dist/` always holds the last one that worked. A build removes the files of the
previous build that are gone, and nothing else in the folder.

## Publish it

Upload `dist/` to any static host. On GitHub Pages with its own domain, a workflow does it on every push:

```yaml
on: { push: { branches: [main] } }
permissions: { contents: read, pages: write, id-token: write }
jobs:
  deploy:
    runs-on: ubuntu-latest
    environment: github-pages
    steps:
      - uses: actions/checkout@v7
      - run: npx --yes hypra site
      - uses: actions/upload-pages-artifact@v5
        with: { path: dist }
      - uses: actions/deploy-pages@v5
```

Forms and `action` buttons need a server at the address they send to. A static site can send them to another service.
