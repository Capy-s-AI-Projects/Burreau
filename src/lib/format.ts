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

const DAY_MS = 86_400_000;

function dayOf(ms: number): Date {
  const d = new Date(ms);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate());
}

function fmt(d: Date, withYear: boolean): string {
  return d.toLocaleDateString(undefined, { day: "numeric", month: "short", ...(withYear ? { year: "numeric" } : {}) });
}

/** A date range for a chip: "5 Dec 2026", "Mar 2026", "2025", "1 Jun – 31 Aug 2026", "since 1 Jun 2026". */
export function rangeLabel(r: { start: number | null; end: number | null }): string {
  if (r.start === null && r.end === null) return "Any time";
  if (r.start === null) return `until ${fmt(dayOf(r.end! - 1), true)}`;
  if (r.end === null) return `since ${fmt(dayOf(r.start), true)}`;
  const a = dayOf(r.start);
  const last = dayOf(r.end - 1); // the end is exclusive
  const nextDay = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1);
  const firstOfMonth = a.getDate() === 1;
  const lastOfMonth = nextDay(last).getDate() === 1;
  if (a.getTime() === last.getTime()) return fmt(a, true);
  if (firstOfMonth && lastOfMonth && a.getMonth() === 0 && last.getMonth() === 11 && a.getFullYear() === last.getFullYear()) {
    return String(a.getFullYear());
  }
  const month = (d: Date, y: boolean) => d.toLocaleDateString(undefined, { month: "short", ...(y ? { year: "numeric" } : {}) });
  if (firstOfMonth && lastOfMonth) {
    if (a.getFullYear() === last.getFullYear() && a.getMonth() === last.getMonth()) return month(a, true);
    return `${month(a, a.getFullYear() !== last.getFullYear())} – ${month(last, true)}`;
  }
  if (a.getFullYear() === last.getFullYear() && a.getMonth() === last.getMonth()) {
    return `${a.getDate()}–${fmt(last, true)}`; // "13–25 Nov 2026"
  }
  return `${fmt(a, a.getFullYear() !== last.getFullYear())} – ${fmt(last, true)}`;
}

/** Local midnight at the start of the day containing `ms`. */
export function startOfDay(ms: number): number {
  return dayOf(ms).getTime();
}

export { DAY_MS };
