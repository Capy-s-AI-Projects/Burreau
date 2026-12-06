// An in-memory stand-in for the Rust core, so the UI can be developed and tested in a plain
// browser (`npm run dev`). Only loaded in development builds outside Tauri. Search here is a
// crude word match; the real ranking lives in the core.
//
// URL options: ?mock=new (first run), ?mock=passphrase (locked, passphrase "test"),
// ?mock=empty (unlocked, no notes). Default: unlocked with sample notes.

import type { Hit, Note, NoteSummary, TagColour, TagInfo, TagRef } from "./types";

const DAY = 86_400_000;
const mode = new URLSearchParams(location.search).get("mock") ?? "";

let vault: "none" | "keychain" | "passphrase" = mode === "new" ? "none" : mode === "passphrase" ? "passphrase" : "keychain";
let unlocked = mode === "" || mode === "empty";
let passphrase = "test";
const notes = new Map<string, Note>();
const colours = new Map<string, TagColour>([["family", "teal"], ["work", "indigo"]]);
let pinCounter = 0;
let settings = { theme: "system", fontSize: 16, listCollapsed: false };

function parseTags(body: string): string[] {
  const out: string[] = [];
  for (const m of body.matchAll(/(^|[\s([{,;"'])#(\p{L}[\p{L}\p{N}_\-/]*)/gu)) {
    const t = m[2].replace(/[-/_]+$/, "");
    if (!out.some((o) => o.toLowerCase() === t.toLowerCase())) out.push(t);
  }
  return out;
}

function titleOf(body: string): string {
  const line = body.split("\n").map((l) => l.trim()).find((l) => l) ?? "";
  return line.replace(/^(#+\s*|>\s*|[-*+]\s+(\[[ xX]\]\s+)?|\d+[.)]\s+)+/, "").replace(/\*\*|__|`/g, "").slice(0, 120);
}

function previewOf(body: string): string {
  const lines = body.split("\n").map((l) => l.trim()).filter((l) => l);
  return lines.slice(1).join(" ").replace(/^#+\s*/, "").replace(/\*\*|__|`/g, "").slice(0, 160);
}

function tagRefs(n: Note): TagRef[] {
  return n.tags.map((t) => ({ ...t, colour: colours.get(t.name.toLowerCase()) ?? null }));
}

function summary(n: Note): NoteSummary {
  return {
    id: n.id, title: n.title, preview: previewOf(n.body), createdAt: n.createdAt, updatedAt: n.updatedAt,
    pinned: n.pinned, deletedAt: n.deletedAt, tags: tagRefs(n),
  };
}

let idCounter = 0;
function make(body: string, at: number, manual: string[] = []): Note {
  const id = `mock-${++idCounter}`;
  const n: Note = {
    id, title: titleOf(body), body, createdAt: at, updatedAt: at, pinned: false, deletedAt: null, rev: 1,
    tags: [...parseTags(body).map((name) => ({ name, colour: null, inline: true })),
      ...manual.map((name) => ({ name, colour: null, inline: false }))],
  };
  notes.set(id, n);
  return n;
}

function sync(n: Note) {
  const manual = n.tags.filter((t) => !t.inline);
  n.tags = [...parseTags(n.body).map((name) => ({ name, colour: null, inline: true })),
    ...manual.filter((m) => !parseTags(n.body).some((t) => t.toLowerCase() === m.name.toLowerCase()))];
  n.tags.sort((a, b) => a.name.localeCompare(b.name));
}

function seed() {
  const now = Date.now();
  const samples = [
    "Today I went to the zoo\n\nSaw the **red pandas**, they were asleep the whole time. The penguins were fed at 2pm and the kids loved the reptile house. #family\n\n- [x] Buy tickets online\n- [ ] Send photos to Gran",
    "Groceries\n\n- [ ] eggs\n- [ ] oat milk\n- [x] spinach\n- [ ] coffee beans",
    "# Q3 budget review\n\nMarketing spend is *12% over*. Need to cut two campaigns or move them to Q4. Finance wants numbers by Friday. #work\n\n> Keep the brand campaign if we can.",
    "Weekend plans\n\nHike up Helvellyn if the weather holds, otherwise the [Natural History Museum](https://www.nhm.ac.uk). #family",
    "Book club: The Remains of the Day\n\nDiscussed Stevens' loyalty and repression. Next month: Klara and the Sun.",
    "Sourdough attempt #3\n\nStarter was more active this time. Proofed overnight in the fridge: much better crust and an open crumb.\n\n```\n500g flour\n350g water\n100g starter\n10g salt\n```",
    "Interview prep #work\n\n1. Research the company's products\n2. Examples for conflict, leadership and a failure\n3. Ask about team size",
    "Gift for Tom\n\nHe's into vinyl and coffee. Maybe a hand grinder or a Bowie record.",
  ];
  samples.forEach((b, i) => make(b, now - (samples.length - i) * 3 * DAY));
  const g = [...notes.values()].find((n) => n.title === "Groceries");
  if (g) g.pinned = (++pinCounter) > 0;
  const old = make("Old meeting notes\n\nNothing important.", now - 40 * DAY);
  old.deletedAt = now - 2 * DAY;
}

if (unlocked && mode !== "empty") seed();

function live(): Note[] {
  return [...notes.values()].filter((n) => n.deletedAt === null);
}

function sortList(list: Note[]): Note[] {
  return list.sort((a, b) => (b.pinned ? 1 : 0) - (a.pinned ? 1 : 0) || b.updatedAt - a.updatedAt);
}

function hasTags(n: Note, tags: string[] = []): boolean {
  return tags.every((t) => n.tags.some((x) => x.name.toLowerCase() === t.toLowerCase()));
}

function words(text: string): string[] {
  return text.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean);
}

function snippet(body: string, ws: string[]): string {
  const flat = body.replace(/\s+/g, " ");
  const lower = flat.toLowerCase();
  const at = Math.max(0, Math.min(...ws.map((w) => lower.indexOf(w)).filter((i) => i >= 0)));
  let out = flat.slice(Math.max(0, at - 40), at + 100);
  for (const w of ws) out = out.replace(new RegExp(`(${w}\\p{L}*)`, "giu"), "\u0002$1\u0003");
  return (at > 40 ? "…" : "") + out;
}

function need<T>(v: T | undefined): T {
  if (v === undefined) throw { kind: "notFound", message: "note not found" };
  return v;
}

function guard() {
  if (!unlocked) throw { kind: "locked", message: "the notes are locked" };
}

const delay = (ms: number) => new Promise((r) => setTimeout(r, ms));

export async function invoke(cmd: string, a: Record<string, any> = {}): Promise<unknown> {
  await delay(5);
  switch (cmd) {
    case "app_status": return { vault, unlocked, version: "0.0.1-mock" };
    case "get_settings": return settings;
    case "set_settings": settings = a.settings; return settings;
    case "create_vault":
      vault = a.passphrase ? "passphrase" : "keychain";
      if (a.passphrase) passphrase = a.passphrase;
      unlocked = true;
      return "A1B2-C3D4-E5F6-0718-293A-4B5C-6D7E-8F90-0123-4567-89AB-CDEF-FEDC-BA98-7654-3210";
    case "unlock": {
      const u = a.args;
      if (u.method === "passphrase" && u.passphrase !== passphrase) throw { kind: "wrongPassphrase", message: "that passphrase is not right" };
      if (u.method === "recoveryKey" && u.recoveryKey.replace(/[^0-9a-f]/gi, "").length !== 64) throw { kind: "wrongRecoveryKey", message: "that recovery key is not right" };
      if (u.method === "recoveryKey") vault = u.newPassphrase ? "passphrase" : "keychain";
      unlocked = true;
      if (notes.size === 0) seed();
      return;
    }
    case "lock": unlocked = false; return;
    case "set_protection":
      if (vault === "passphrase" && a.currentPassphrase !== passphrase) throw { kind: "wrongPassphrase", message: "that passphrase is not right" };
      vault = a.passphrase ? "passphrase" : "keychain";
      if (a.passphrase) passphrase = a.passphrase;
      return;
    case "recovery_key":
      if (vault === "passphrase" && a.currentPassphrase !== passphrase) throw { kind: "wrongPassphrase", message: "that passphrase is not right" };
      return "A1B2-C3D4-E5F6-0718-293A-4B5C-6D7E-8F90-0123-4567-89AB-CDEF-FEDC-BA98-7654-3210";
  }
  guard();
  switch (cmd) {
    case "list_notes": {
      const f = a.filter ?? {};
      const list = f.trash
        ? [...notes.values()].filter((n) => n.deletedAt !== null).sort((x, y) => y.deletedAt! - x.deletedAt!)
        : sortList(live().filter((n) => hasTags(n, f.tags)));
      return list.slice(f.offset ?? 0, f.limit ? (f.offset ?? 0) + f.limit : undefined).map(summary);
    }
    case "search": {
      const q = a.query;
      const ws = words(q.text);
      const pool = live().filter((n) => hasTags(n, q.tags));
      if (ws.length === 0) return sortList(pool).map((n) => ({ note: summary(n), snippet: previewOf(n.body), score: 0, kind: "filter" }));
      const hits: Hit[] = [];
      for (const n of pool) {
        const nw = words(n.title + " " + n.body);
        const ok = ws.every((w, i) => nw.some((x) => (i === ws.length - 1 && !q.text.endsWith(" ") ? x.startsWith(w) : x === w || x.startsWith(w))));
        if (ok) hits.push({ note: summary(n), snippet: snippet(n.body, ws), score: ws.filter((w) => n.title.toLowerCase().includes(w)).length, kind: "words" });
      }
      return hits.sort((x, y) => y.score - x.score).slice(0, q.limit ?? 50);
    }
    case "get_note": { const n = notes.get(a.id); return n ? { ...n, tags: tagRefs(n) } : null; }
    case "create_note": { const n = make(a.body, Date.now()); return { ...n, tags: tagRefs(n) }; }
    case "update_body": {
      const n = need(notes.get(a.id));
      if (n.body !== a.body) { n.body = a.body; n.title = titleOf(a.body); n.updatedAt = Date.now(); n.rev++; sync(n); }
      return { ...n, tags: tagRefs(n) };
    }
    case "set_pinned": { const n = need(notes.get(a.id)); n.pinned = a.pinned; return; }
    case "reorder_pins": return;
    case "trash_note": { const n = need(notes.get(a.id)); n.deletedAt = Date.now(); n.pinned = false; return; }
    case "restore_note": { need(notes.get(a.id)).deletedAt = null; return; }
    case "delete_forever": notes.delete(a.id); return;
    case "empty_trash": {
      const gone = [...notes.values()].filter((n) => n.deletedAt !== null);
      gone.forEach((n) => notes.delete(n.id));
      return gone.length;
    }
    case "trash_count": return [...notes.values()].filter((n) => n.deletedAt !== null).length;
    case "tags": {
      const counts = new Map<string, TagInfo>();
      for (const n of live()) for (const t of n.tags) {
        const k = t.name.toLowerCase();
        const e = counts.get(k) ?? { name: t.name, colour: colours.get(k) ?? null, count: 0 };
        e.count++;
        counts.set(k, e);
      }
      for (const [k, c] of colours) if (!counts.has(k)) counts.set(k, { name: k, colour: c, count: 0 });
      return [...counts.values()].sort((x, y) => y.count - x.count || x.name.localeCompare(y.name));
    }
    case "add_tag": {
      const n = need(notes.get(a.id));
      const name = String(a.name).trim().replace(/^#/, "").replace(/[^\p{L}\p{N}_\-/]/gu, "");
      if (!/^\p{L}/u.test(name)) return null;
      if (!n.tags.some((t) => t.name.toLowerCase() === name.toLowerCase())) n.tags.push({ name, colour: null, inline: false });
      n.tags.sort((x, y) => x.name.localeCompare(y.name));
      return name;
    }
    case "remove_tag": {
      const n = need(notes.get(a.id));
      const before = n.tags.length;
      n.tags = n.tags.filter((t) => t.inline || t.name !== a.name);
      return n.tags.length < before;
    }
    case "set_tag_colour":
      if (a.colour) colours.set(String(a.name).toLowerCase(), a.colour);
      else colours.delete(String(a.name).toLowerCase());
      return;
    case "export_note": case "export_all": return live().length;
    case "import_paths": return { imported: 0, skipped: [] };
  }
  throw { kind: "other", message: `mock: unknown command ${cmd}` };
}
