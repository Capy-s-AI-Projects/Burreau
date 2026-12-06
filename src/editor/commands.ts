// Formatting commands for the selection bubble and shortcuts. They edit Markdown text; users see
// the result styled, never the syntax they didn't type.

import { EditorSelection, type ChangeSpec } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";

/** Wraps each selection in `mark` (e.g. "**"), or unwraps it if it is already wrapped. */
export function toggleWrap(view: EditorView, mark: string): boolean {
  const { state } = view;
  const tr = state.changeByRange((range) => {
    const n = mark.length;
    const before = state.sliceDoc(range.from - n, range.from);
    const after = state.sliceDoc(range.to, range.to + n);
    if (before === mark && after === mark) {
      return {
        changes: [{ from: range.from - n, to: range.from }, { from: range.to, to: range.to + n }],
        range: EditorSelection.range(range.from - n, range.to - n),
      };
    }
    const inner = state.sliceDoc(range.from, range.to);
    if (inner.length >= 2 * n && inner.startsWith(mark) && inner.endsWith(mark)) {
      return {
        changes: { from: range.from, to: range.to, insert: inner.slice(n, -n) },
        range: EditorSelection.range(range.from, range.to - 2 * n),
      };
    }
    return {
      changes: [{ from: range.from, insert: mark }, { from: range.to, insert: mark }],
      range: EditorSelection.range(range.from + n, range.to + n),
    };
  });
  view.dispatch(state.update(tr, { scrollIntoView: true, userEvent: "input.format" }));
  view.focus();
  return true;
}

/** Turns the selection into a link and selects the address, ready to paste over. */
export function makeLink(view: EditorView): boolean {
  const { state } = view;
  const range = state.selection.main;
  const label = state.sliceDoc(range.from, range.to) || "link";
  const placeholder = "https://";
  const insert = `[${label}](${placeholder})`;
  const urlFrom = range.from + label.length + 3;
  view.dispatch({
    changes: { from: range.from, to: range.to, insert },
    selection: EditorSelection.range(urlFrom, urlFrom + placeholder.length),
    userEvent: "input.format",
  });
  view.focus();
  return true;
}

/** Makes the selected lines checklist items, or plain lines again if they all are. */
export function toggleChecklist(view: EditorView): boolean {
  const { state } = view;
  const lines = new Set<number>();
  for (const r of state.selection.ranges) {
    for (let l = state.doc.lineAt(r.from).number; l <= state.doc.lineAt(r.to).number; l++) lines.add(l);
  }
  const task = /^(\s*)[-*+] \[[ xX]\] /;
  const bullet = /^(\s*)[-*+] /;
  const all = [...lines].every((l) => task.test(state.doc.line(l).text));
  const changes: ChangeSpec[] = [];
  for (const l of lines) {
    const line = state.doc.line(l);
    const t = line.text.match(task);
    const b = line.text.match(bullet);
    if (all && t) changes.push({ from: line.from + t[1].length, to: line.from + t[0].length });
    else if (!t && b) changes.push({ from: line.from + b[0].length, insert: "[ ] " });
    else if (!t) changes.push({ from: line.from + (line.text.match(/^\s*/)?.[0].length ?? 0), insert: "- [ ] " });
  }
  view.dispatch({ changes, userEvent: "input.format" });
  view.focus();
  return true;
}
