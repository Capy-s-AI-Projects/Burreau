// "Live" Markdown: formatting shows as you type, and the marks (**, #, >, [](…)) hide when the
// cursor is on another line. Checklist items become checkboxes and #tags are coloured.

import { syntaxTree } from "@codemirror/language";
import { type EditorState, type Range, StateEffect } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate, WidgetType } from "@codemirror/view";
import type { SyntaxNode, SyntaxNodeRef } from "@lezer/common";

/** Dispatch to redraw decorations when something outside the document changed (tag colours). */
export const redraw = StateEffect.define<null>();

export interface LiveOptions {
  tagColour: (name: string) => string | null;
}

const hidden = Decoration.replace({});

class BulletWidget extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const s = document.createElement("span");
    s.className = "cm-bullet";
    s.textContent = "•";
    s.setAttribute("aria-hidden", "true");
    return s;
  }
}

class CheckboxWidget extends WidgetType {
  constructor(readonly checked: boolean) {
    super();
  }
  eq(other: CheckboxWidget) {
    return other.checked === this.checked;
  }
  toDOM() {
    const box = document.createElement("input");
    box.type = "checkbox";
    box.className = "cm-task";
    box.checked = this.checked;
    box.setAttribute("aria-label", this.checked ? "Done: click to mark as not done" : "Click to mark as done");
    return box;
  }
  ignoreEvent() {
    return false;
  }
}

class RuleWidget extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const hr = document.createElement("span");
    hr.className = "cm-rule";
    return hr;
  }
}

const bullet = Decoration.replace({ widget: new BulletWidget() });
const rule = Decoration.replace({ widget: new RuleWidget() });
const lineClass = (cls: string) => Decoration.line({ class: cls });

/** Line numbers that hold a cursor or selection: their marks stay visible for editing. */
function activeLines(state: EditorState): Set<number> {
  const lines = new Set<number>();
  for (const r of state.selection.ranges) {
    const first = state.doc.lineAt(r.from).number;
    const last = state.doc.lineAt(r.to).number;
    for (let l = first; l <= last; l++) lines.add(l);
  }
  return lines;
}

const TAG_RE = /(^|[\s([{,;"'])#(\p{L}[\p{L}\p{N}_\-/]*)/gu;
const CODE_NODES = new Set(["InlineCode", "FencedCode", "CodeBlock", "CodeText", "URL", "Autolink", "LinkLabel"]);

function build(view: EditorView, opts: LiveOptions): DecorationSet {
  const { state } = view;
  const active = view.hasFocus ? activeLines(state) : new Set<number>();
  const decos: Range<Decoration>[] = [];
  const lineOf = (pos: number) => state.doc.lineAt(pos).number;
  const isActive = (pos: number) => active.has(lineOf(pos));

  for (const { from, to } of view.visibleRanges) {
    syntaxTree(state).iterate({
      from,
      to,
      enter: (node: SyntaxNodeRef) => {
        const name = node.name;
        if (name.startsWith("ATXHeading")) {
          decos.push(lineClass(`cm-h cm-h${name.slice(-1)}`).range(state.doc.lineAt(node.from).from));
        } else if (name === "HeaderMark") {
          if (!isActive(node.from)) {
            // "## " → hide the marks and the space after them.
            const after = state.doc.sliceString(node.to, node.to + 1) === " " ? node.to + 1 : node.to;
            decos.push(hidden.range(node.from, after));
          }
        } else if (name === "EmphasisMark" || name === "StrikethroughMark") {
          if (!isActive(node.from)) decos.push(hidden.range(node.from, node.to));
        } else if (name === "CodeMark") {
          const parent = node.node.parent?.name;
          if (parent === "InlineCode" && !isActive(node.from)) decos.push(hidden.range(node.from, node.to));
        } else if (name === "FencedCode") {
          for (let l = lineOf(node.from); l <= lineOf(node.to); l++) {
            decos.push(lineClass("cm-codeblock").range(state.doc.line(l).from));
          }
        } else if (name === "Blockquote") {
          for (let l = lineOf(node.from); l <= lineOf(node.to); l++) {
            decos.push(lineClass("cm-quote").range(state.doc.line(l).from));
          }
        } else if (name === "QuoteMark") {
          if (!isActive(node.from)) {
            const after = state.doc.sliceString(node.to, node.to + 1) === " " ? node.to + 1 : node.to;
            decos.push(hidden.range(node.from, after));
          }
        } else if (name === "Link") {
          const link = node.node;
          const marks = link.getChildren("LinkMark");
          const url = link.getChild("URL");
          if (marks.length >= 2) {
            const labelFrom = marks[0].to;
            const labelTo = marks[1].from;
            const href = url ? state.doc.sliceString(url.from, url.to) : "";
            if (labelTo > labelFrom) {
              decos.push(
                Decoration.mark({ class: "cm-link-label", attributes: { "data-url": href, title: `${href} (⌘-click to open)` } })
                  .range(labelFrom, labelTo),
              );
            }
            if (!isActive(node.from)) {
              decos.push(hidden.range(link.from, labelFrom));
              decos.push(hidden.range(labelTo, link.to));
            }
          }
          return false;
        } else if (name === "URL" && node.node.parent?.name !== "Link") {
          const href = state.doc.sliceString(node.from, node.to);
          decos.push(
            Decoration.mark({ class: "cm-link-label", attributes: { "data-url": href, title: `${href} (⌘-click to open)` } })
              .range(node.from, node.to),
          );
        } else if (name === "ListMark") {
          const item = node.node.parent;
          const task = item?.getChild("Task");
          if (task) {
            // "- [ ] text": the dash goes, the box stays.
            if (!isActive(node.from)) decos.push(hidden.range(node.from, task.from));
          } else if (item?.parent?.name === "BulletList" && !isActive(node.from)) {
            decos.push(bullet.range(node.from, node.to));
          }
        } else if (name === "TaskMarker") {
          const checked = /x/i.test(state.doc.sliceString(node.from, node.to));
          decos.push(Decoration.replace({ widget: new CheckboxWidget(checked) }).range(node.from, node.to));
          if (checked) {
            const line = state.doc.lineAt(node.from);
            if (node.to + 1 < line.to) decos.push(Decoration.mark({ class: "cm-task-done" }).range(node.to + 1, line.to));
          }
        } else if (name === "HorizontalRule") {
          if (!isActive(node.from)) decos.push(rule.range(node.from, node.to));
        }
      },
    });

    // #tags, outside code and links.
    const text = state.doc.sliceString(from, to);
    for (const m of text.matchAll(TAG_RE)) {
      const start = from + (m.index ?? 0) + m[1].length;
      const tag = m[2].replace(/[-/_]+$/, "");
      const end = start + 1 + tag.length;
      let skip = false;
      for (let n: SyntaxNode | null = syntaxTree(state).resolveInner(start + 1, 1); n; n = n.parent) {
        if (CODE_NODES.has(n.name)) {
          skip = true;
          break;
        }
      }
      if (skip) continue;
      const colour = opts.tagColour(tag);
      decos.push(
        Decoration.mark({
          class: `cm-hashtag${colour ? ` tag-${colour}` : ""}`,
          attributes: { "data-tag": tag, title: `#${tag} (⌘-click to show all notes with it)` },
        }).range(start, end),
      );
    }
  }
  return Decoration.set(decos, true);
}

export function livePreview(opts: LiveOptions) {
  return ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;
      constructor(view: EditorView) {
        this.decorations = build(view, opts);
      }
      update(u: ViewUpdate) {
        if (
          u.docChanged || u.viewportChanged || u.selectionSet || u.focusChanged ||
          u.transactions.some((t) => t.effects.some((e) => e.is(redraw)))
        ) {
          this.decorations = build(u.view, opts);
        }
      }
    },
    {
      decorations: (v) => v.decorations,
      eventHandlers: {
        mousedown(e, view) {
          const target = e.target as HTMLElement;
          if (target instanceof HTMLInputElement && target.classList.contains("cm-task")) {
            // Toggle "[ ]" ↔ "[x]".
            const pos = view.posAtDOM(target);
            const marker = view.state.doc.sliceString(pos, pos + 3);
            if (/^\[[ xX]\]$/.test(marker)) {
              view.dispatch({ changes: { from: pos + 1, to: pos + 2, insert: marker[1] === " " ? "x" : " " } });
            }
            e.preventDefault();
            return true;
          }
          return false;
        },
      },
    },
  );
}
