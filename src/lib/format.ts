// Dates and snippets for display.

const sameDay = (a: Date, b: Date) =>
  a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();

/** "14:02" today, "Yesterday", "Jul 14", or "Jul 14 2025" in another year. */
export function shortDate(ms: number, now = new Date()): string {
  const d = new Date(ms);
  if (sameDay(d, now)) return d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
  const y = new Date(now);
  y.setDate(now.getDate() - 1);
  if (sameDay(d, y)) return "Yesterday";
  const opts: Intl.DateTimeFormatOptions = { month: "short", day: "numeric" };
  if (d.getFullYear() !== now.getFullYear()) opts.year = "numeric";
  return d.toLocaleDateString(undefined, opts);
}

/** "Monday 14 July 2026, 10:22". */
export function longDate(ms: number): string {
  return new Date(ms).toLocaleString(undefined, {
    weekday: "long", day: "numeric", month: "long", year: "numeric", hour: "2-digit", minute: "2-digit",
  });
}

export interface Segment {
  text: string;
  mark: boolean;
}

/** Markdown syntax out of a one-line snippet (search snippets come straight from the text). */
export function plain(s: string): string {
  return s
    .replace(/!?\[([^\]\n]*)\]\([^)\n]*\)?/g, "$1")
    .replace(/(^|\s)[-*+] \[[xX]\] /g, "$1☑ ")
    .replace(/(^|\s)[-*+] \[ \] /g, "$1☐ ")
    .replace(/(^|\s)(#{1,6}|>|[-*+]) (?=\S)/g, "$1")
    .replace(/\*\*|__|~~|`/g, "")
    .replace(/(^|[\s(\u0002])[*_](?=\S)/g, "$1")
    .replace(/(\S)[*_](?=[\s.,;:!?)\u0003]|$)/g, "$1");
}

/** Splits a snippet with \u0002…\u0003 marks into plain and highlighted parts. */
export function segments(snippet: string): Segment[] {
  snippet = plain(snippet);
  const out: Segment[] = [];
  let mark = false;
  let buf = "";
  for (const ch of snippet) {
    if (ch === "\u0002" || ch === "\u0003") {
      if (buf) out.push({ text: buf, mark });
      buf = "";
      mark = ch === "\u0002";
    } else {
      buf += ch;
    }
  }
  if (buf) out.push({ text: buf, mark });
  return out;
}

export const isMac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);
export const mod = isMac ? "⌘" : "Ctrl";

const isWindows = typeof navigator !== "undefined" && /Win/.test(navigator.platform || navigator.userAgent);
/** What the OS calls its secret store. */
export const keychainName = isMac ? "the macOS Keychain" : isWindows ? "Windows Credential Manager" : "the system keyring";

/** The recovery key as four lines of four groups, for reading off the screen. */
export function keyLines(key: string): string {
  const groups = key.split("-");
  const lines: string[] = [];
  for (let i = 0; i < groups.length; i += 4) lines.push(groups.slice(i, i + 4).join("-"));
  return lines.join("\n");
}
