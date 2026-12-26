# Hypra with AI coding agents

Coding agents like Claude Code, Codex, Cursor and GitHub Copilot write Hypra well when they have two things: the
language reference, and the compiler's errors after every change. In the [benchmark](../bench), a small model wrote
19 of 20 pages correctly on the first try from the reference alone, and all 20 after reading the compiler's errors.

## Tell the agent about Hypra

Agents read a file of instructions at the root of a project: `AGENTS.md` for Codex, Cursor, Copilot and most
others, `CLAUDE.md` for Claude Code. Add this to it:

```markdown
## Views

The views in this project are Hypra (.hypra files), not HTML or Blade.

- The language: https://hypralang.dev/llms-full.txt. Read it before writing a .hypra file.
- Design pages exactly as you would in HTML, with the same layout, classes and CSS or Tailwind: Hypra changes how a page is written, not how it looks, and writes no CSS of its own. "From HTML" in the language reference shows how HTML is written in Hypra.
- For how a whole project is laid out (pages, a layout, components, a stylesheet, a server), see the example at https://github.com/hypralang/hypra/tree/main/starter. Build the site that was asked for; don't copy the example.
- If the project has a `pages/` and a `data/` folder, it's a site built by Hypra itself: read https://hypralang.dev/docs/sites/index.md, and run `hypra site` to build and check it.
- To turn an existing HTML page into Hypra, run `hypra from-html page.html` (a whole site: `hypra from-html old-site --out new-site`) and fix what it reports, rather than rewriting the page by hand.
- After changing .hypra files, run `hypra check` on them (a folder works too) and fix every error and warning. Each one has a code, a line and a help line that says what to change.
- Don't silence a check with `allow` unless the page really needs it; give the reason.
```

For Claude Code, a `CLAUDE.md` with the line `@AGENTS.md` reads the same instructions, so they're kept in one place.

## Or install the plugin

For Cursor and Claude Code, [hypra-plugin](https://github.com/hypralang/hypra-plugin) bundles the same guidance:
a skill the agent loads for `.hypra` files, Cursor rules, and the language server, so the agent sees the
compiler's errors as it edits. In Claude Code:

```console
/plugin marketplace add hypralang/hypra-plugin
/plugin install hypra@hypra
```

## What the agent reads

| URL | What it is |
| --- | --- |
| [`/llms-full.txt`](https://hypralang.dev/llms-full.txt) | the whole documentation in one Markdown file: the language, Laravel, PHP, the editors, security and the guides |
| [`/llms.txt`](https://hypralang.dev/llms.txt) | a list of every page, with a line on each, for agents that read only what they need |
| [`/docs/index.md`](https://hypralang.dev/docs/index.md) | the [language reference](spec.md) alone; every page of the docs has its Markdown at `index.md` |

## Checking its work

`hypra check` exits with 1 when a page has an error (with `--strict` also for a warning), so an agent sees that something is wrong even if it doesn't
read the output. Every error links to a page about its rule, with an example and the fix:

```console
$ hypra check shoes.hypra
error[A11Y-001]: image has no alt text
 --> shoes.hypra:3:7
  |
3 |   img("/shoe.jpg")
  |       ^^^^^^^^^^^
  = help: add alt: "..." or decorative: true
  = docs: https://hypralang.dev/rules/a11y-001/

1 error, 0 warnings
```

Scripts and tools that read the errors get them as JSON with `--format json`:

```json
[
  {
    "severity": "error",
    "code": "A11Y-001",
    "message": "image has no alt text",
    "file": "shoes.hypra",
    "line": 3,
    "col": 7,
    "len": 11,
    "help": "add alt: \"...\" or decorative: true",
    "docs": "https://hypralang.dev/rules/a11y-001/"
  }
]
```

In Cursor and VS Code, the [extension](../editors/vscode) shows the same errors in the editor as the agent writes,
and Cursor's agent reads them from there too.

## Pages for agents, too

This page is about agents that *write* Hypra. Pages written in Hypra also answer agents that *read* the web: in
Markdown and JSON, and with WebMCP tools for their forms and buttons. See
[Serve Markdown to LLMs from Laravel](guides/markdown-for-llms-in-laravel.md) and
[Add WebMCP tools to your website](guides/webmcp-tools-for-your-website.md).
