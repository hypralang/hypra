// How code looks in the site's editors: colors from the site's stylesheet, so they follow dark mode.
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { EditorView } from "@codemirror/view";
import { tags as t } from "@lezer/highlight";

const highlight = HighlightStyle.define([
  { tag: [t.keyword, t.operator], color: "var(--hl-keyword)" },
  { tag: [t.string, t.special(t.string)], color: "var(--hl-string)" },
  { tag: [t.tagName, t.heading], color: "var(--hl-tag)", fontWeight: "600" },
  { tag: [t.attributeName, t.propertyName], color: "var(--hl-attribute)" },
  { tag: [t.typeName, t.className], color: "var(--hl-type)" },
  { tag: [t.number, t.bool, t.atom], color: "var(--hl-number)" },
  { tag: [t.special(t.variableName), t.escape], color: "var(--hl-variable)" },
  { tag: [t.comment, t.meta, t.processingInstruction], color: "var(--hl-comment)", fontStyle: "italic" },
  { tag: [t.link, t.url], color: "var(--hl-string)", textDecoration: "underline" },
  { tag: t.strong, fontWeight: "700" },
  { tag: t.emphasis, fontStyle: "italic" },
]);
const theme = EditorView.theme({
  "&": { height: "100%", fontSize: "14px", backgroundColor: "var(--color-code)", color: "var(--color-ink)" },
  ".cm-scroller": { fontFamily: "var(--font-mono)", lineHeight: "1.6" },
  ".cm-gutters": { backgroundColor: "var(--color-code)", color: "var(--color-mute)", border: "none" },
  ".cm-activeLine, .cm-activeLineGutter": { backgroundColor: "color-mix(in srgb, var(--color-ink) 5%, transparent)" },
  ".cm-content": { caretColor: "var(--color-ink)" },
  "&.cm-focused .cm-cursor": { borderLeftColor: "var(--color-ink)" },
  "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection": {
    backgroundColor: "color-mix(in srgb, var(--color-pass) 25%, transparent) !important",
  },
});
export const looks = [theme, syntaxHighlighting(highlight)];
