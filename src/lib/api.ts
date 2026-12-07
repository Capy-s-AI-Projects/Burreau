// Calls into the Rust core. In a plain browser (UI development without Tauri) an in-memory mock
// answers instead; it is never part of a production build.

import type {
  AppStatus, CmdError, DateField, Hit, ImportReport, ListFilter, Mesh, Note, NoteSummary, ParsedQuery, SearchQuery,
  Settings, TagColour, TagInfo, UnlockArgs,
} from "./types";

type Invoke = (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;

export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

let invokeImpl: Promise<Invoke> | null = null;

function backend(): Promise<Invoke> {
  if (!invokeImpl) {
    invokeImpl = inTauri
      ? import("@tauri-apps/api/core").then((m) => m.invoke as Invoke)
      : import.meta.env.DEV
        ? import("./mock").then((m) => m.invoke)
        : Promise.reject(new Error("Burreau must run inside its app"));
  }
  return invokeImpl;
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const invoke = await backend();
  try {
    return (await invoke(cmd, args)) as T;
  } catch (e) {
    throw toCmdError(e);
  }
}

export function toCmdError(e: unknown): CmdError {
  if (e && typeof e === "object" && "kind" in e && "message" in e) return e as CmdError;
  return { kind: "other", message: String(e instanceof Error ? e.message : e) };
}

export const api = {
  appStatus: () => call<AppStatus>("app_status"),
  createVault: (passphrase: string | null) => call<string>("create_vault", { passphrase }),
  unlock: (args: UnlockArgs) => call<void>("unlock", { args }),
  lock: () => call<void>("lock"),
  setProtection: (passphrase: string | null, currentPassphrase: string | null) =>
    call<void>("set_protection", { passphrase, currentPassphrase }),
  recoveryKey: (currentPassphrase: string | null) => call<string>("recovery_key", { currentPassphrase }),

  listNotes: (filter: ListFilter) => call<NoteSummary[]>("list_notes", { filter }),
  search: (query: SearchQuery) => call<Hit[]>("search", { query }),
  parseQuery: (text: string) => call<ParsedQuery>("parse_query", { text }),
  related: (id: string) => call<Hit[]>("related", { id }),
  dayCounts: (field: DateField, start: number, end: number) =>
    call<[string, number][]>("day_counts", { field, start, end }),
  mesh: () => call<Mesh>("mesh"),
  getNote: (id: string) => call<Note | null>("get_note", { id }),
  createNote: (body: string) => call<Note>("create_note", { body }),
  updateBody: (id: string, body: string) => call<Note>("update_body", { id, body }),
  setPinned: (id: string, pinned: boolean) => call<void>("set_pinned", { id, pinned }),
  reorderPins: (ids: string[]) => call<void>("reorder_pins", { ids }),
  trashNote: (id: string) => call<void>("trash_note", { id }),
  restoreNote: (id: string) => call<void>("restore_note", { id }),
  deleteForever: (id: string) => call<void>("delete_forever", { id }),
  emptyTrash: () => call<number>("empty_trash"),
  trashCount: () => call<number>("trash_count"),

  tags: () => call<TagInfo[]>("tags"),
  addTag: (id: string, name: string) => call<string | null>("add_tag", { id, name }),
  removeTag: (id: string, name: string) => call<boolean>("remove_tag", { id, name }),
  setTagColour: (name: string, colour: TagColour | null) => call<void>("set_tag_colour", { name, colour }),

  exportNote: (id: string, path: string) => call<void>("export_note", { id, path }),
  exportAll: (path: string) => call<number>("export_all", { path }),
  importPaths: (paths: string[]) => call<ImportReport>("import_paths", { paths }),

  getSettings: () => call<Settings>("get_settings"),
  setSettings: (settings: Settings) => call<Settings>("set_settings", { settings }),
};
