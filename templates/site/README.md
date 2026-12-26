# My site

A site built with [Hypra](https://hypralang.dev).

```console
$ hypra dev     # preview at http://localhost:3000, reloaded when a file changes
$ hypra site    # build into dist/, ready for any static host
```

| Folder | What's in it |
| --- | --- |
| `pages/` | a `.hypra` file per page; `pages/posts/[post].hypra` makes one per file in `data/posts` |
| `data/` | what the pages read: JSON, and folders of Markdown files |
| `layouts/` | the frame around every page |
| `public/` | files to publish as they are: styles, images, fonts |

The language is described at [hypralang.dev/docs](https://hypralang.dev/docs/), and how sites are built at
[hypralang.dev/docs/sites](https://hypralang.dev/docs/sites/).
