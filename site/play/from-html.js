// hypralang.dev/from-html/: an HTML page as Hypra, and what's wrong with it. The compiler runs in the browser, so the
// HTML never leaves it.
import { html } from "@codemirror/lang-html";
import { setDiagnostics } from "@codemirror/lint";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { basicSetup } from "codemirror";
import { call } from "./compiler.js";
import { hypra } from "./hypra-lang.js";
import { encode } from "./link.js";
import { looks } from "./look.js";
import { count, escape, list } from "./messages.js";

const $ = (id) => document.getElementById(id);
// a page with the usual mistakes, until someone pastes their own
const example = `<!DOCTYPE html>
<html>
<head>
  <title>Trailhead</title>
</head>
<body>
  <h1>Shoes for the long way up</h1>
  <img src="/hero.jpg">
  <p>Grip for wet rock. <a href="/shoes">Click here</a>
  <div class="btn" onclick="buy(42)">Buy now</div>

  <h3>Stay in touch</h3>
  <form action="/newsletter" method="post">
    <input name="email" placeholder="Email">
    <button>Sign up</button>
  </form>
</body>
</html>
`;

const viewer = new EditorView({ parent: $("hypra") });
const input = new EditorView({
  parent: $("html"),
  state: EditorState.create({
    doc: example,
    extensions: [
      basicSetup,
      html(),
      looks,
      EditorView.updateListener.of((update) => update.docChanged && changed()),
      EditorView.contentAttributes.of({ "aria-label": "Your HTML" }),
    ],
  }),
});

let timer = 0;
let source = "";
function changed() {
  clearTimeout(timer);
  timer = setTimeout(convert, 150);
}

function convert() {
  const text = input.state.doc.toString();
  const status = $("status");
  const box = $("problems");
  if (!text.trim()) {
    source = "";
    show();
    status.textContent = "Paste some HTML";
    status.dataset.state = "";
    box.replaceChildren();
    return;
  }
  const answer = call("from_html", { html: text });
  if (answer.crashed) {
    status.textContent = "The converter crashed on this page";
    status.dataset.state = "fail";
    box.innerHTML = `<pre><code><span class="e">${escape(answer.crashed)}</span>\nThat's a bug in Hypra. Please <a href="https://github.com/hypralang/hypra/issues/new">open an issue</a> with the HTML that caused it.</code></pre>`;
    return;
  }
  source = answer.source;
  show();
  const marks = answer.diagnostics.map((d) => ({ ...range(d), severity: d.severity, message: `${d.code}: ${d.message}${d.help ? `\n${d.help}` : ""}` }));
  input.dispatch(setDiagnostics(input.state, marks));
  const errors = answer.diagnostics.filter((d) => d.severity === "error").length;
  const warnings = answer.diagnostics.length - errors;
  status.textContent = `${count(errors, "error")}, ${count(warnings, "warning")}`;
  status.dataset.state = errors ? "fail" : warnings ? "warn" : "pass";
  const found = list(answer.diagnostics, jump);
  if (!answer.diagnostics.length) found.firstChild.innerHTML = `<span class="h">No mistakes found: this page compiles as it is.</span>\n\n`;
  for (const note of answer.notes) {
    const where = note.line ? `line ${note.line} of the HTML: ` : "";
    found.firstChild.append(`note: ${where}${note.message}\n`);
  }
  box.replaceChildren(found);
}

function show() {
  viewer.setState(
    EditorState.create({
      doc: source,
      extensions: [basicSetup, hypra, looks, EditorState.readOnly.of(true), EditorView.contentAttributes.of({ "aria-label": "The page as Hypra" })],
    }),
  );
}

/** The tag a message is about. */
function range(d) {
  const line = input.state.doc.line(Math.min(Math.max(d.line, 1), input.state.doc.lines));
  const from = Math.min(line.from + Math.max(d.col - 1, 0), line.to);
  return { from, to: Math.min(from + d.len, line.to) };
}

function jump(d) {
  const { from, to } = range(d);
  input.dispatch({ selection: { anchor: from, head: to }, scrollIntoView: true });
  input.focus();
}

$("clear").addEventListener("click", () => {
  input.dispatch({ changes: { from: 0, to: input.state.doc.length } });
  input.focus();
});
$("copy").addEventListener("click", async () => {
  await navigator.clipboard.writeText(source);
  $("copy").textContent = "Copied";
  setTimeout(() => ($("copy").textContent = "Copy"), 1500);
});
$("open").addEventListener("click", async () => {
  location.href = `/play/#code=${await encode({ files: [["page.hypra", source]], data: "{}\n" })}`;
});
convert();
