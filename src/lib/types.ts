// Mirrors of the core's types, as the Tauri commands send them (camelCase).

export type Millis = number;

export type TagColour =
  | "red" | "orange" | "amber" | "green" | "teal" | "blue" | "indigo" | "purple" | "pink" | "grey";

export const TAG_COLOURS: TagColour[] = [
  "red", "orange", "amber", "green", "teal", "blue", "indigo", "purple", "pink", "grey",
];

export interface TagRef {
  name: string;
  colour: TagColour | null;
  inline: boolean;
}

export interface TagInfo {
  name: string;
  colour: TagColour | null;
  count: number;
}

export interface Note {
  id: string;
  title: string;
  body: string;
  createdAt: Millis;
  updatedAt: Millis;
  pinned: boolean;
  deletedAt: Millis | null;
  rev: number;
  tags: TagRef[];
}

export interface NoteSummary {
  id: string;
  title: string;
  preview: string;
  createdAt: Millis;
  updatedAt: Millis;
  pinned: boolean;
  deletedAt: Millis | null;
  tags: TagRef[];
}

export type MatchKind = "filter" | "words" | "typo" | "related";

export interface Hit {
  note: NoteSummary;
  /** Matched words are wrapped in \u0002 … \u0003. */
  snippet: string;
  score: number;
  kind: MatchKind;
}

export interface ListFilter {
  tags?: string[];
  range?: DateRange | null;
  trash?: boolean;
  limit?: number;
  offset?: number;
}

export type DateField = "created" | "updated";

/** `start <= t < end` in milliseconds; either side open. */
export interface DateRange {
  start: Millis | null;
  end: Millis | null;
  field: DateField;
}

export interface DateMatch {
  range: DateRange;
  /** The words as typed. */
  phrase: string;
  start: number;
  end: number;
}

export interface ParsedQuery {
  /** The query without the date phrase. */
  text: string;
  date: DateMatch | null;
}

export interface SearchQuery {
  text: string;
  tags?: string[];
  range?: DateRange | null;
  limit?: number;
}

export interface MeshPoint {
  id: string;
  title: string;
  x: number;
  y: number;
  cluster: number;
  tag: string | null;
  colour: TagColour | null;
}

export interface Mesh {
  points: MeshPoint[];
  clusters: { label: string[]; size: number }[];
  links: [number, number, number][];
  leftOut: number;
}

export interface ImportReport {
  imported: number;
  skipped: [string, string][];
}

export interface AppStatus {
  vault: "none" | "keychain" | "passphrase";
  unlocked: boolean;
  version: string;
  /** The embedding model is there: meaning search, related notes, the mesh. */
  meaning: boolean;
}

export interface Settings {
  theme: "system" | "light" | "dark";
  fontSize: number;
  listCollapsed: boolean;
}

export type UnlockArgs =
  | { method: "keychain" }
  | { method: "passphrase"; passphrase: string }
  | { method: "recoveryKey"; recoveryKey: string; newPassphrase: string | null };

export interface CmdError {
  kind: "wrongKey" | "wrongPassphrase" | "wrongRecoveryKey" | "keyMissing" | "notFound" | "locked" | "other";
  message: string;
}
