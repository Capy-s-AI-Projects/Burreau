// The app's state and actions. Components read from `app` and call its methods; all talk to the
// core goes through here.

import { api, inTauri, toCmdError } from "./api";
import type {
  AppStatus, CmdError, DateField, DateMatch, DateRange, Hit, Note, Settings, TagColour, TagInfo,
} from "./types";

export type Row =
  | { kind: "note"; hit: Hit }
  | { kind: "create"; text: string }
  | { kind: "trash"; count: number };

/** Autosave waits this long after the last keystroke. */
const SAVE_DELAY = 500;
/** The plain list (no search) loads at most this many notes; the list itself is virtualised. */
const LIST_LIMIT = 5000;

export interface Toast {
  text: string;
  action?: { label: string; run: () => void };
}

class App {
  status = $state<AppStatus | null>(null);
  settings = $state<Settings>({ theme: "system", fontSize: 16, listCollapsed: false });

  query = $state("");
  tagFilters = $state<string[]>([]);
  trashView = $state(false);
  rows = $state<Row[]>([]);

  /** A date phrase found in the query ("last summer"); its words are not searched for. */
  date = $state<DateMatch | null>(null);
  /** A phrase the user turned back into words (× on its chip), while it stays in the query. */
  dateDismissed = $state<string | null>(null);
  /** A range picked on the calendar; replaces any phrase. */
  dateManual = $state<DateRange | null>(null);
  /** Filter by the created or the edited date. */
  dateField = $state<DateField>("created");
  /** Notes close in meaning to the open one. */
  related = $state<Hit[]>([]);
  meshOpen = $state(false);
  /** The highlighted row (keyboard focus in the list). */
  cursor = $state(0);
  loading = $state(false);

  note = $state<Note | null>(null);
  tags = $state<TagInfo[]>([]);
  trashCount = $state(0);
  settingsOpen = $state(false);
  toast = $state<Toast | null>(null);
  error = $state<string | null>(null);

  /** Bumped to ask the search box / editor to take focus. */
  focusSearch = $state(0);
  focusEditor = $state(0);

  /** The note createNote just made: its editor starts at the end, below the typed title. */
  freshId: string | null = null;

  private pendingBody: string | null = null;
  private saveTimer: ReturnType<typeof setTimeout> | null = null;
  private saving: Promise<void> = Promise.resolve();
  private searchSeq = 0;
  private lastRefresh: Promise<void> = Promise.resolve();
  private toastTimer: ReturnType<typeof setTimeout> | null = null;

  tagColour(name: string): TagColour | null {
    const lower = name.toLowerCase();
    return this.tags.find((t) => t.name.toLowerCase() === lower)?.colour ?? null;
  }

  get selectedId(): string | null {
    return this.note?.id ?? null;
  }

  /** The date filter in force, if any. */
  get range(): DateRange | null {
    const r = this.dateManual ?? this.date?.range ?? null;
    return r ? { ...r, field: this.dateField } : null;
  }

  /** Anything narrowing the list: words, tags or dates. */
  get searching(): boolean {
    return this.query.trim() !== "" || this.tagFilters.length > 0 || this.range !== null;
  }

  // ---- start-up -------------------------------------------------------------------------------

  async start() {
    try {
      this.settings = await api.getSettings();
    } catch {
      /* defaults */
    }
    this.status = await api.appStatus();
    if (this.status.vault === "keychain" && !this.status.unlocked) {
      try {
        await api.unlock({ method: "keychain" });
        this.status = { ...this.status, unlocked: true };
      } catch (e) {
        // Shown on the unlock screen, which offers the recovery key.
        this.error = describe(toCmdError(e));
      }
    }
    if (this.status.unlocked) await this.afterUnlock();
    if (inTauri) {
      // The indexer embedded notes: meaning results and related notes may have changed.
      void import("@tauri-apps/api/event").then((m) => m.listen("notes-embedded", () => this.onEmbedded()));
    }
  }

  private onEmbedded() {
    if (this.query.trim() && !this.trashView) void this.refresh();
    void this.loadRelated();
  }

  async afterUnlock() {
    this.status = await api.appStatus();
    await Promise.all([this.refresh(), this.refreshTags(), this.refreshTrashCount()]);
    this.focusSearch++;
  }

  async saveSettings(patch: Partial<Settings>) {
    this.settings = { ...this.settings, ...patch };
    try {
      this.settings = await api.setSettings(this.settings);
    } catch (e) {
      this.showError(e);
    }
  }

  // ---- list and search ------------------------------------------------------------------------

  setQuery(text: string) {
    this.query = text;
    this.cursor = 0;
    void this.refresh();
  }

  addTagFilter(name: string) {
    if (this.trashView) this.trashView = false;
    if (!this.tagFilters.some((t) => t.toLowerCase() === name.toLowerCase())) {
      this.tagFilters = [...this.tagFilters, name];
    }
    this.cursor = 0;
    void this.refresh();
    this.focusSearch++;
  }

  removeTagFilter(name: string) {
    this.tagFilters = this.tagFilters.filter((t) => t !== name);
    this.cursor = 0;
    void this.refresh();
  }

  /** Resolves once the latest list/search has arrived (Enter must act on current results). */
  settled(): Promise<void> {
    return this.lastRefresh;
  }

  refresh(): Promise<void> {
    this.lastRefresh = this.load();
    return this.lastRefresh;
  }

  /** Splits a date phrase off the query (unless dismissed or a calendar range is set). */
  private async words(seq: number): Promise<string | null> {
    const text = this.query;
    if (this.dateDismissed && !text.toLowerCase().includes(this.dateDismissed)) this.dateDismissed = null;
    if (this.dateManual || !text.trim() || this.trashView) {
      this.date = null;
      return text;
    }
    const parsed = await api.parseQuery(text);
    if (seq !== this.searchSeq) return null;
    if (parsed.date && parsed.date.phrase.toLowerCase() !== this.dateDismissed) {
      this.date = parsed.date;
      return parsed.text;
    }
    this.date = null;
    return text;
  }

  private async load() {
    const seq = ++this.searchSeq;
    this.loading = true;
    try {
      let rows: Row[];
      const text = await this.words(seq);
      if (text === null) return; // a newer search has started
      const range = this.range;
      if (this.trashView) {
        const list = await api.listNotes({ trash: true });
        rows = list.map((note) => ({ kind: "note", hit: { note, snippet: note.preview, score: 0, kind: "filter" } }));
      } else if (!text.trim() && this.tagFilters.length === 0 && !range) {
        const list = await api.listNotes({ limit: LIST_LIMIT });
        rows = list.map((note) => ({ kind: "note", hit: { note, snippet: note.preview, score: 0, kind: "filter" } }));
      } else {
        // Keep a trailing space: it tells the core the last word is finished.
        const hits = await api.search({ text, tags: this.tagFilters, range, limit: 200 });
        rows = hits.map((hit) => ({ kind: "note", hit }));
      }
      if (seq !== this.searchSeq) return; // a newer search has started
      if (!this.trashView && this.query.trim()) rows.push({ kind: "create", text: this.query.trim() });
      if (!this.trashView && this.trashCount > 0 && !this.searching) {
        rows.push({ kind: "trash", count: this.trashCount });
      }
      this.rows = rows;
      this.cursor = Math.min(this.cursor, Math.max(0, rows.length - 1));
    } catch (e) {
      if (seq === this.searchSeq) this.showError(e);
    } finally {
      if (seq === this.searchSeq) this.loading = false;
    }
  }

  // ---- dates ----------------------------------------------------------------------------------

  /** × on the date chip: a phrase goes back to being words; a calendar range goes away. */
  dismissDate() {
    if (this.dateManual) this.dateManual = null;
    else if (this.date) this.dateDismissed = this.date.phrase.toLowerCase();
    this.cursor = 0;
    void this.refresh();
  }

  /** A range picked on the calendar. The phrase it replaces leaves the search box. */
  setDateRange(range: DateRange | null) {
    if (this.date) {
      const q = this.query;
      this.query = `${q.slice(0, this.date.start)} ${q.slice(this.date.end)}`.split(/\s+/).filter(Boolean).join(" ");
      this.date = null;
    }
    this.dateManual = range;
    this.cursor = 0;
    void this.refresh();
  }

  setDateField(field: DateField) {
    this.dateField = field;
    void this.refresh();
  }

  private clearDates() {
    this.date = null;
    this.dateDismissed = null;
    this.dateManual = null;
  }

  // ---- related notes and the mesh -------------------------------------------------------------

  async loadRelated() {
    const n = this.note;
    if (!n || n.deletedAt || !this.status?.meaning) {
      this.related = [];
      return;
    }
    try {
      const hits = await api.related(n.id);
      if (this.note?.id === n.id) this.related = hits;
    } catch {
      this.related = []; // not worth an error message
    }
  }

  async refreshTags() {
    try {
      this.tags = await api.tags();
    } catch (e) {
      this.showError(e);
    }
  }

  async refreshTrashCount() {
    this.trashCount = await api.trashCount();
  }

  moveCursor(delta: number) {
    if (this.rows.length === 0) return;
    this.cursor = Math.max(0, Math.min(this.rows.length - 1, this.cursor + delta));
  }

  /** Enter on the highlighted row (or a click on it). */
  async activate(index = this.cursor, focusEditor = true) {
    const row = this.rows[index];
    if (!row) return;
    this.cursor = index;
    if (row.kind === "note") {
      await this.open(row.hit.note.id);
      if (focusEditor && !this.trashView) this.focusEditor++;
    } else if (row.kind === "create") {
      await this.createNote(row.text);
    } else {
      await this.showTrash(true);
    }
  }

  async showTrash(on: boolean) {
    await this.flush();
    this.trashView = on;
    this.query = "";
    this.tagFilters = [];
    this.clearDates();
    this.cursor = 0;
    this.note = null;
    await this.refresh();
    if (on && this.rows[0]?.kind === "note") await this.open(this.rows[0].hit.note.id);
  }

  // ---- the open note --------------------------------------------------------------------------

  async open(id: string) {
    if (this.note?.id === id) return;
    await this.closeCurrent();
    try {
      this.note = await api.getNote(id);
      void this.loadRelated();
    } catch (e) {
      this.showError(e);
    }
  }

  /** Opens a note picked outside the list (the map, related notes) and highlights its row. */
  async show(id: string) {
    this.meshOpen = false;
    const i = this.rows.findIndex((r) => r.kind === "note" && r.hit.note.id === id);
    if (i >= 0) this.cursor = i;
    await this.open(id);
  }

  /** Saves the open note, and forgets it if it was left empty. */
  private async closeCurrent() {
    await this.flush();
    const n = this.note;
    if (n && !n.deletedAt && n.body.trim() === "") {
      try {
        await api.deleteForever(n.id);
        this.rows = this.rows.filter((r) => !(r.kind === "note" && r.hit.note.id === n.id));
      } catch {
        /* not worth bothering anyone */
      }
    }
    this.note = null;
    this.related = [];
  }

  async createNote(text = "") {
    await this.closeCurrent();
    try {
      // A typed search becomes the title, with the cursor on the line below.
      const body = text ? `${text}\n` : "";
      const note = await api.createNote(body);
      this.freshId = note.id;
      this.query = "";
      this.tagFilters = [];
      this.clearDates();
      this.trashView = false;
      this.meshOpen = false;
      this.cursor = 0;
      this.note = note;
      await this.refresh();
      this.cursor = Math.max(0, this.rows.findIndex((r) => r.kind === "note" && r.hit.note.id === note.id));
      this.focusEditor++;
    } catch (e) {
      this.showError(e);
    }
  }

  /** Called by the editor on every change. */
  edit(body: string) {
    if (!this.note) return;
    this.note.body = body;
    this.pendingBody = body;
    if (this.saveTimer) clearTimeout(this.saveTimer);
    this.saveTimer = setTimeout(() => void this.flush(), SAVE_DELAY);
  }

  /** Saves now if there are unsaved changes. */
  async flush() {
    if (this.saveTimer) {
      clearTimeout(this.saveTimer);
      this.saveTimer = null;
    }
    const body = this.pendingBody;
    const note = this.note;
    if (body === null || !note) return this.saving;
    this.pendingBody = null;
    this.saving = this.saving.then(async () => {
      try {
        const saved = await api.updateBody(note.id, body);
        // Keep the editor's text (newer typing may be in it); take everything else.
        if (this.note?.id === saved.id) {
          this.note = { ...saved, body: this.note.body };
        }
        this.updateRow(saved);
        if (saved.tags.some((t) => !this.tags.some((x) => x.name.toLowerCase() === t.name.toLowerCase()))) {
          void this.refreshTags();
        }
      } catch (e) {
        this.pendingBody ??= body; // try again with the next save
        this.showError(e);
      }
    });
    return this.saving;
  }

  private updateRow(n: Note) {
    const i = this.rows.findIndex((r) => r.kind === "note" && r.hit.note.id === n.id);
    if (i < 0) return;
    const row = this.rows[i] as { kind: "note"; hit: Hit };
    const preview = n.body.split("\n").map((l) => l.trim()).filter(Boolean).slice(1).join(" ").slice(0, 160);
    row.hit = {
      ...row.hit,
      note: { ...row.hit.note, title: n.title, updatedAt: n.updatedAt, tags: n.tags, preview },
      snippet: row.hit.kind === "filter" ? preview : row.hit.snippet,
    };
  }

  async togglePin() {
    const n = this.note;
    if (!n) return;
    await this.flush();
    await this.run(() => api.setPinned(n.id, !n.pinned));
    this.note = { ...n, pinned: !n.pinned };
    await this.refresh();
  }

  async trashCurrent() {
    const n = this.note;
    if (!n || n.deletedAt) return;
    await this.flush();
    const index = this.cursor;
    if (n.body.trim() === "") {
      await this.closeCurrent();
    } else {
      await this.run(() => api.trashNote(n.id));
      this.note = null;
      this.showToast({
        text: `“${n.title || "Untitled"}” moved to the Trash.`,
        action: { label: "Undo", run: () => void this.restore(n.id, true) },
      });
    }
    await this.refreshTrashCount();
    await this.refresh();
    await this.refreshTags();
    // Open the note that took its place.
    this.cursor = Math.min(index, Math.max(0, this.rows.length - 1));
    const next = this.rows[this.cursor];
    if (next?.kind === "note") await this.open(next.hit.note.id);
    else this.focusSearch++;
  }

  async restore(id: string, reopen = false) {
    await this.run(() => api.restoreNote(id));
    await this.refreshTrashCount();
    if (this.trashView && this.trashCount === 0) {
      await this.showTrash(false);
    } else {
      if (this.note?.id === id) this.note = null;
      await this.refresh();
    }
    await this.refreshTags();
    if (reopen) await this.open(id);
  }

  async deleteForever(id: string) {
    await this.run(() => api.deleteForever(id));
    if (this.note?.id === id) this.note = null;
    await this.refreshTrashCount();
    if (this.trashView && this.trashCount === 0) await this.showTrash(false);
    else await this.refresh();
  }

  async emptyTrash() {
    await this.run(() => api.emptyTrash());
    await this.refreshTrashCount();
    await this.showTrash(false);
  }

  async addTag(name: string) {
    const n = this.note;
    if (!n) return;
    const added = await this.run(() => api.addTag(n.id, name));
    if (added) await this.reloadNote();
  }

  async removeTag(name: string) {
    const n = this.note;
    if (!n) return;
    await this.run(() => api.removeTag(n.id, name));
    await this.reloadNote();
  }

  async setTagColour(name: string, colour: TagColour | null) {
    await this.run(() => api.setTagColour(name, colour));
    await this.refreshTags();
    await this.refresh();
    if (this.note) await this.reloadNote();
  }

  private async reloadNote() {
    const n = this.note;
    if (!n) return;
    await this.flush();
    const fresh = await api.getNote(n.id);
    if (fresh && this.note?.id === fresh.id) this.note = { ...fresh, body: this.note.body };
    if (fresh) this.updateRow(fresh);
    await this.refreshTags();
  }

  async lock() {
    await this.closeCurrent();
    await api.lock();
    this.rows = [];
    this.status = await api.appStatus();
  }

  // ---- messages -------------------------------------------------------------------------------

  showToast(t: Toast, ms = 6000) {
    this.toast = t;
    if (this.toastTimer) clearTimeout(this.toastTimer);
    this.toastTimer = setTimeout(() => (this.toast = null), ms);
  }

  showError(e: unknown) {
    this.showToast({ text: describe(toCmdError(e)) }, 8000);
  }

  private async run<T>(f: () => Promise<T>): Promise<T | undefined> {
    try {
      return await f();
    } catch (e) {
      this.showError(e);
      return undefined;
    }
  }
}

export function describe(e: CmdError): string {
  switch (e.kind) {
    case "wrongPassphrase": return "That passphrase is not right.";
    case "wrongRecoveryKey": return "That recovery key doesn't open these notes.";
    case "keyMissing": return "The key for your notes is missing from the system keychain.";
    case "wrongKey": return "These notes can't be opened with this key, or the file is damaged.";
    case "locked": return "Your notes are locked.";
    case "notFound": return "That note no longer exists.";
    default: return e.message.charAt(0).toUpperCase() + e.message.slice(1);
  }
}

export const app = new App();
