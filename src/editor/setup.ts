// Builds the note editor: CodeMirror 6 with Markdown (GitHub flavour) and live styling.

import { defaultKeymap, history, historyKeymap, indentLess, indentMore } from "@codemirror/commands";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { Compartment, EditorState } from "@codemirror/state";
import { EditorView, drawSelection, keymap, placeholder } from "@codemirror/view";
import { tags as t } from "@lezer/highlight";

import { toggleChecklist, toggleWrap } from "./commands";
import { livePreview, redraw } from "./live";

export interface EditorHooks {
  onChange: (doc: string) => void;
  onSelection: (view: EditorView) => void;
  onEscape: () => void;
  onTag: (name: string) => void;
  onLink: (url: string) => void;
  tagColour: (name: string) => string | null;
}

const style = HighlightStyle.define([
  { tag: t.heading1, class: "tok-h1" },
  { tag: t.heading2, class: "tok-h2" },
  { tag: [t.heading3, t.heading4, t.heading5, t.heading6], class: "tok-h3" },
  { tag: t.strong, fontWeight: "700" },
  { tag: t.emphasis, fontStyle: "italic" },
  { tag: t.strikethrough, textDecoration: "line-through" },
  { tag: t.monospace, class: "tok-code" },
  { tag: [t.processingInstruction, t.meta, t.contentSeparator], class: "tok-mark" },
  { tag: t.quote, class: "tok-quote" },
  { tag: [t.link, t.url], class: "tok-link" },
]);

const readOnly = new Compartment();

export function createEditor(parent: HTMLElement, doc: string, hooks: EditorHooks, isReadOnly: boolean): EditorView {
  const view = new EditorView({
    parent,
    state: EditorState.create({
      doc,
      extensions: [
        history(),
        drawSelection(),
        EditorView.lineWrapping,
        // The base theme sets a monospace font on the scroller; notes are set in the note face.
        EditorView.theme({ ".cm-scroller": { fontFamily: "inherit", lineHeight: "1.65" } }),
        markdown({ base: markdownLanguage, addKeymap: true }),
        syntaxHighlighting(style),
        livePreview({ tagColour: hooks.tagColour }),
        placeholder("Start with a title, then write…"),
        readOnly.of([EditorState.readOnly.of(isReadOnly), EditorView.editable.of(!isReadOnly)]),
        EditorView.contentAttributes.of({ "aria-label": "Note text", spellcheck: "true", autocapitalize: "sentences" }),
        keymap.of([
          { key: "Mod-b", run: (v) => toggleWrap(v, "**") },
          { key: "Mod-i", run: (v) => toggleWrap(v, "*") },
          { key: "Mod-Shift-x", run: (v) => toggleWrap(v, "~~") },
          { key: "Mod-Shift-c", run: toggleChecklist },
          { key: "Tab", run: indentMore, shift: indentLess },
          { key: "Escape", run: () => (hooks.onEscape(), true) },
          ...defaultKeymap,
          ...historyKeymap,
        ]),
        EditorView.updateListener.of((u) => {
          if (u.docChanged) hooks.onChange(u.state.doc.toString());
          if (u.selectionSet || u.focusChanged || u.docChanged) hooks.onSelection(u.view);
        }),
        EditorView.domEventHandlers({
          click(e) {
            if (!(e.metaKey || e.ctrlKey)) return false;
            const el = (e.target as HTMLElement).closest<HTMLElement>("[data-tag],[data-url]");
            if (!el) return false;
            if (el.dataset.tag) hooks.onTag(el.dataset.tag);
            else if (el.dataset.url) hooks.onLink(el.dataset.url);
            e.preventDefault();
            return true;
          },
        }),
      ],
    }),
  });
  return view;
}

/** Redraws tag colours after they change. */
export function refreshDecorations(view: EditorView) {
  view.dispatch({ effects: redraw.of(null) });
}
