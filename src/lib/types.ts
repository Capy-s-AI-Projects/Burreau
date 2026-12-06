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

export type MatchKind = "filter" | "words" | "typo";

export interface Hit {
  note: NoteSummary;
  /** Matched words are wrapped in \u0002 … \u0003. */
  snippet: string;
  score: number;
  kind: MatchKind;
}

export interface ListFilter {
  tags?: string[];
  trash?: boolean;
  limit?: number;
  offset?: number;
}

export interface SearchQuery {
  text: string;
  tags?: string[];
  limit?: number;
}

export interface ImportReport {
  imported: number;
  skipped: [string, string][];
}

export interface AppStatus {
  vault: "none" | "keychain" | "passphrase";
  unlocked: boolean;
  version: string;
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
