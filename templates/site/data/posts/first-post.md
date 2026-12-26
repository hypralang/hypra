---
title: The first post
description: How this site is put together, and what to change first to make it your own.
date: 2026-01-15
---

This text is in `data/posts/first-post.md`. Every Markdown file in that folder is a page, and the home page lists
them with the newest first.

## Write another one

Copy this file, give it a new name and change the lines at the top. The file's name is the page's address:
`second-post.md` is at `/posts/second-post/`.

Add `draft: true` to see a post in the preview and leave it out of the site.

## Make it yours

- The name of the site is in `data/site.json`. Add your address there as `"url": "https://example.com"` to get a
  sitemap and a feed.
- The colours and fonts are at the top of `public/styles.css`.
- The [about page](/about/) is `pages/about.hypra`.
