// The compiler's messages, as `hypra check` prints them.

export const escape = (text) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
export const count = (n, word) => `${n} ${word}${n === 1 ? "" : "s"}`;

/** Each message with its colors; its location calls `jump` with the message. */
export function list(diagnostics, jump) {
  const pre = document.createElement("pre");
  const code = document.createElement("code");
  for (const d of diagnostics) {
    const lines = escape(d.text.trimEnd()).split("\n").map((line) => {
      if (/^error\[/.test(line)) return `<span class="e">${line}</span>`;
      if (/^warning\[/.test(line)) return `<span class="w">${line}</span>`;
      if (/^\s*= help/.test(line)) return `<span class="h">${line}</span>`;
      if (/^\s*= docs/.test(line)) return `<span class="m">${line.replace(/https:\S+/, (url) => `<a href="${url}">${url}</a>`)}</span>`;
      if (/^\s*--&gt;/.test(line)) return `<button type="button" class="jump">${line}</button>`;
      if (/^\s*(\||\d+ \|)/.test(line)) return `<span class="m">${line}</span>`;
      return line;
    });
    const item = document.createElement("div");
    item.innerHTML = `${lines.join("\n")}\n\n`;
    item.querySelector(".jump")?.addEventListener("click", () => jump(d));
    code.append(item);
  }
  pre.append(code);
  return pre;
}
