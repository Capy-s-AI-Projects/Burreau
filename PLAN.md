# Burreau: project plan

*Say it like "burrow": a cosy, safe place your notes live, dressed up as a very formal French
office. In the logo it's split as **burr·eau**.*

A private, local-first notes app that finds notes by meaning as well as by words, and by when you
wrote them. You search "animal sanctuary trip" and it finds the note that says "Today I went to the
zoo". It should be light enough to leave running all day without noticing it.

> This is a vibe-coded project: it is planned and written with Claude Code (AI). This file is the
> plan; the coding happens in a separate chat that starts from it.

---

## 0. Decisions so far

| Topic | Decision | Status |
|---|---|---|
| Repo | `Capy-s-AI-Projects/Burreau` on GitHub. **Never** the main personal account. | Confirmed by you |
| Vibe-coded notice | Clearly stated in the README, repo description and About screen | Confirmed by you |
| Cloud | Not yet. Local only, but designed so end-to-end encrypted sync can be added | Confirmed by you |
| Platforms | Desktop first: macOS, Windows, Linux. Core written so iOS/Android can follow | **Default: change if you like** |
| Local protection | Encrypted on disk; key kept in the OS keychain (no prompt by default); optional passphrase mode | **Default: change if you like** |
| Storage | One encrypted SQLite database; export to Markdown at any time | **Default: change if you like** |
| Name | **Burreau** (pronounced like "burrow"; see §11) | Confirmed by you |
| Repo visibility | Public | Confirmed by you |
| Licence | MIT | Confirmed by you |
| Languages | English only in v1; a "search in [language]" option may come later | Confirmed by you |
| Embedding model | `potion-base-32M` truncated to 256 dimensions, table stored as int8 (M0: 88.3 % top-5; the 8M model scored 81.7 %) | Confirmed by you after M0 |
| Background RAM | One process; closed-to-tray budget raised to < 35 MB (M0 measured ~33 MB; < 25 MB would need a separate tray helper) | Confirmed by you after M0 |
| Date parsing | Hand-written parser in the core (M0: no crate handles "last summer", "in march", "before june") | Decided in M0 |
| Organising | Coloured tags you can create and filter by, plus a playful **tag mesh** view (§2); no folders | Confirmed by you |

The remaining open question (code signing) is in §12.

---

## 1. Stack

**Tauri 2 + Rust core + Svelte 5 UI.**

| Layer | Choice | Why |
|---|---|---|
| App shell | [Tauri 2](https://tauri.app) | Uses the OS's own web view instead of bundling Chromium, so it uses a fraction of Electron's RAM and download size. One codebase for macOS, Windows and Linux, and Tauri 2 also targets iOS and Android. The org's Mabode is already a Tauri app. |
| Core logic | Rust library crate (`core`), **no Tauri dependency** | Storage, encryption, search and date parsing live here. It can be reused unchanged by a mobile app, a CLI, a sync server or a fully native UI. Porting means writing a new UI, not new logic. |
| UI | Svelte 5 + TypeScript + Vite | Compiles to small plain JS with no virtual DOM, so runtime and memory stay small. |
| Editor | CodeMirror 6 with "live" Markdown styling | Fast with long notes, Markdown is the stored format (portable, diff-friendly), and formatting shows as you type: `**bold**` becomes **bold** and the marks hide when the cursor leaves. Users never need to know Markdown; a small selection bubble offers bold / italic / link / checklist. |
| Database | SQLite via `rusqlite`, built with **SQLCipher** | One file, transactional, fast. SQLCipher encrypts every page (notes, search index and vectors alike). |
| Text search | SQLite **FTS5** (BM25 ranking, Unicode + Porter stemming, prefix matching) | Built in, tiny, instant. |
| Meaning search | **Model2Vec static embeddings** (`potion-base-32M`, first 256 dimensions) via the `model2vec-rs` crate | See §3: about 16 MB on disk as int8, no neural network at runtime, microseconds per note. |
| Key storage | `keyring` crate (macOS Keychain, Windows Credential Manager, Linux Secret Service) | No password prompt by default, and the key never sits in a file. |
| Crypto | `argon2` (passphrase mode), `chacha20poly1305` (backup files, later sync), `zeroize` | Small, audited, pure-Rust crates. |

**Rejected:** Electron (RAM), a fully native app per OS (three codebases), a Python sidecar for
search (heavy runtime), ONNX transformer models as the default (bigger and slower; kept as a
fallback, see §3).

---

## 2. User experience

### Principles
1. **Open → type.** The app opens to the search bar with the cursor in it. Typing searches; the
   last result is always "Create note '…'".
2. **Nothing to save, nothing to file.** Autosave, automatic titles (first line), no folders
   required.
3. **One screen.** A list of notes on the left, the note on the right. No ribbons, no tab strips,
   no nested menus.
4. **Everything visible is clickable.** Every shortcut has a mouse equivalent. Shortcuts are a
   bonus, not a requirement.

### Layout
```
┌───────────────────────────────────────────────────────────────┐
│ 🔍  zoo last summer      [📅 Jun–Aug 2026 ×]            ⚙︎      │
├──────────────────────┬────────────────────────────────────────┤
│ 📌 Groceries          │  Today I went to the zoo                │
│ Today I went to th…   │                                        │
│   Jul 14 · #family    │  Saw the red pandas, they were asleep… │
│ Weekend plans         │                                        │
│   Related · Jun 2     │                                        │
│ + Create "zoo last…"  │  ─────────────                          │
│                       │  Related: Safari park ideas · Aquarium │
└──────────────────────┴────────────────────────────────────────┘
```
- **Search bar** is also the date picker: date phrases become a removable chip (§4).
- **List**: pinned notes on top, then results (or all notes, newest first). Each row shows the
  title, a snippet with the matching words highlighted, the date and tags. Rows found by meaning
  only are marked *Related* so the user can see why they appear.
- **Note view**: the editor fills the pane. A single **⋯** menu holds pin, tags, history, export
  and delete. A quiet **Related** strip under the note shows 3 notes with similar meaning
  (no extra cost: the vectors are already there).
- **⚙︎ Settings**: one page, about 8 settings in total (theme, font size, protection mode,
  recovery key, quick-capture hotkey, run in background, export all, about).
- The left list can be collapsed for a distraction-free writing view.

### Shortcuts (the whole list)
| Keys | Action |
|---|---|
| ⌘/Ctrl K | Focus search (from anywhere in the app) |
| ⌘/Ctrl N | New note |
| ↑ ↓ / Enter | Move through results / open |
| Esc | Back to search |
| ⌘/Ctrl ⌫ | Move note to Trash |
| *one global hotkey, off by default* | Quick capture: a small floating box; Enter saves and it disappears |

Standard text-editing keys (⌘B, ⌘I, ⌘Z…) work as everywhere else and are not "learned".

### Organising without menus
- **Tags**: type `#family` anywhere in a note, or add one from ⋯. Each tag can be given a colour
  (a small palette of ~10 that work in both themes) by clicking it. Tags are clickable and appear
  as filter chips in the search bar; several chips combine (AND). Tag colours show as a dot on
  list rows.
- **Tag mesh** (a fun view, one button next to the search bar): notes drawn as dots in a
  gently animated 2D map, placed by meaning (their average vector, projected to 2D), coloured by
  tag, with soft clusters labelled by their most typical words. Hovering a cluster shows its notes;
  clicking a dot opens the note. It reuses the vectors already in the database, so it costs nothing
  until it is opened, and respects reduced motion.
- **Pin**: from ⋯ or by dragging to the top.
- **Trash**: deleted notes stay 30 days; the Trash appears as a row at the bottom of the list only
  when it is not empty.
- **No folders in v1** (search + tags + pins cover it). Optional "collections" can come later if
  missed (§12).

### Feature set for v1 (competitive, still small)
- Markdown editing with headings, lists, **checklists**, quotes, code blocks, simple tables, links
- Meaning + word search, date search, related notes
- Autosave and **version history** per note (restore any earlier version)
- Tags, pins, trash
- Light / dark following the OS; adjustable font size
- Export one note or everything as Markdown (zip); import Markdown / .txt files and folders
- Encrypted backup file (export / restore)
- Quick capture and "run in background" (menu-bar / tray icon)
- First-run: one screen (choose protection mode, save the recovery key), then a welcome note that
  demonstrates meaning search

**Later (§10):** images and attachments, links between notes (`[[note]]`) with backlinks, mobile,
encrypted sync, Touch ID / Windows Hello app lock, PDF export, more languages.

### Accessibility
Full keyboard navigation, screen-reader labels, visible focus, respects reduced motion and the OS
text size, contrast checked in both themes.

---

## 3. Search: how "zoo" finds "animal sanctuary trip"

Two searches run side by side and their results are merged.

### a) Word search: SQLite FTS5
- BM25 ranking, stemming ("went" ≈ "go" is *not* covered, but "walking" ≈ "walk" is), prefix
  matching for search-as-you-type, title matches boosted.
- Typo tolerance ("zooo", "sanctary") when exact matching finds little: misspelt words are
  compared (by shared letter triples) with the words the notes actually use, and the search runs
  again with the closest ones. The word list is a small FTS5 index without positions; a full
  trigram index was tried in M1 and dropped because it doubled the database size.

### b) Meaning search: static embeddings
- **Model (chosen in M0):** Model2Vec `potion-base-32M`, keeping its first **256 dimensions**
  (they are PCA components, so this is a PCA reduction and scored the same as all 512 in M0). The
  table is converted to int8 at build time: **~16 MB**. The originally planned `potion-base-8M`
  scored 81.7 % top-5, below the 85 % target; see [docs/M0.md](docs/M0.md). It is distilled from a sentence-transformer, but at
  runtime it is only a lookup table: each word piece maps to a vector and a text's vector is
  their average. No neural network runs, so it is extremely fast (thousands of sentences a second
  on one CPU core) and needs no GPU or ML runtime.
- **Chunking:** each note is split into passages of about 1–3 paragraphs (~150 words); each
  passage plus the title gets a vector. Long notes are then still found by the part that matches.
- **Storage:** vectors are quantised to int8 (256 bytes per passage) inside the encrypted
  database. 10,000 notes × ~3 passages ≈ **8 MB**. No vector database, no ANN index: a plain scan
  of 30,000 vectors takes a few milliseconds. (An index only becomes worth it past roughly 200k
  passages.)
- **When:** a note is re-embedded 2 s after you stop typing, on a low-priority background thread.
  Only changed passages are recomputed.
- **RAM:** the model is loaded on first use and **unloaded after 5 minutes idle**, so the app's
  resting memory doesn't include it.
- **Model upgrades:** each vector records the model version; a new model triggers a quiet
  background re-index.

### c) Merging the two
- **Reciprocal Rank Fusion** of the word list and the meaning list, plus small boosts for title
  matches, pinned notes and recency (as a tie-breaker only).
- A **minimum similarity threshold** keeps meaning-only junk out; those results are labelled
  *Related* and their snippet shows the passage that matched.
- Target: results update on every keystroke in under 50 ms at 10k notes.

### d) Risk and fallback (first thing to test, milestone M0)
Static embeddings are a little weaker than full transformer models at subtle paraphrase. M0 builds
a test set of ~60 note/query pairs (including zoo ↔ animal sanctuary trip, "dentist" ↔ "teeth
cleaning appointment", "went running" ↔ "jog") and measures how often the right note is in the
top 5.
- If `potion-base-8M` passes (target ≥ 85 % top-5): use it.
- If not, try the larger `potion-base-32M` (~4× the size, same speed class).
- Last resort: `all-MiniLM-L6-v2` (int8 ONNX, ~23 MB model + ONNX runtime, ~5–15 ms per passage),
  still loaded lazily and unloaded when idle.

The test set stays in the repo as an automated quality check, so a later change can't silently
make search worse.

---

## 4. Date search

No syntax to learn. The search bar recognises date phrases and turns them into a chip:

| You type | Chip | Remaining search |
|---|---|---|
| `zoo last summer` | 📅 Jun 1 – Aug 31 2026 | zoo |
| `notes from march` | 📅 Mar 2026 | *(all notes in March)* |
| `yesterday` | 📅 Dec 5 2026 | — |
| `meeting before june` | 📅 … – May 31 2026 | meeting |
| `2025` | 📅 2025 | — |
| `3 weeks ago` | 📅 week of Nov 15 | — |

- Created date by default; clicking the chip lets you switch to "edited" or adjust the range on a
  small calendar. The calendar shades days by how many notes were written, so it doubles as a
  timeline.
- Clicking × on the chip turns the words back into plain search text. If "may" in "I may go" were
  ever wrongly read as a month, it is visible and one click to undo. Bare words like "may",
  "march" or "sun" only become dates when the context is clear ("in may", "may 2025").
- Ambiguous ranges ("last summer" in December) pick the most recent past match.
- Parsing lives in the Rust core with its own test table: a small hand-written parser. M0
  evaluated `two_timer`, `chrono-english` and `interim`; none handles seasons, "in march",
  "before june" or finding a date inside other words (docs/M0.md §3).
- Search results with a date filter can be grouped by day/month headers.

---

## 5. Performance budgets

Measured on an Apple-silicon Mac and a mid-range Windows laptop; checked in CI where possible.

| Metric | Target |
|---|---|
| Launch to typing | < 500 ms |
| RAM, window open, idle | < 90 MB total (most of it is the OS web view) |
| RAM, **running in background** (window closed to tray) | < 35 MB: the web view is destroyed when the window closes and recreated on open (M0: ~33 MB; WebKit stays loaded in the process) |
| CPU when idle | ~0 %: no polling, no timers while hidden, file/DB work only on events |
| Search (10k notes / 100k notes) | < 50 ms / < 150 ms |
| Keystroke to screen | < 16 ms (one frame) |
| Save | debounced 500 ms, in a transaction; re-embed 2 s after typing stops |
| Installer size | < 35 MB including the ~16 MB model |
| Database size | roughly 2–3× the raw text |

Techniques: the model is loaded lazily and unloaded when idle; the note list is virtualised (only
visible rows exist); notes are loaded on demand; work runs on a single low-priority worker thread;
no frameworks beyond Svelte and CodeMirror.

---

## 6. Security

### Threat model
| Threat | Covered by |
|---|---|
| Lost or stolen laptop, disk copied | Database encrypted (SQLCipher, AES-256); key in OS keychain or derived from passphrase |
| Other apps or a sync folder reading the files | The database is unreadable without the key; no plaintext caches or temp files |
| Someone at your unlocked computer | Optional app lock with auto-lock after idle (passphrase in v1; Touch ID / Windows Hello later) |
| Malicious content in an imported note (script injection) | Markdown rendered without raw HTML, strict Content-Security-Policy, no remote content loaded, links open in the browser only after a click |
| Malicious dependency | Few dependencies, lockfiles committed, `cargo audit` + `npm audit` in CI, Tauri capability allowlist (only the commands the UI needs; no shell or arbitrary file access) |
| Leaks through the OS | Notes are not exposed to Spotlight/Windows Search; crash logs never include note text; exports warn that they are unencrypted |
| Malware already running as you (keylogger etc.) | **Not covered**: no app can defend against that; stated honestly in the README |

### Keys
- First launch generates a random 256-bit database key.
- **Keychain mode (default):** the key is stored in the OS keychain. The app opens with no prompt.
- **Passphrase mode:** the key is wrapped with a key derived from your passphrase (Argon2id);
  you type it at launch.
- **Recovery key:** shown once at setup (with a "save as file / copy" option) and available again
  in Settings after re-authenticating. Without it, losing the keychain entry or the passphrase
  means losing the notes, and the app says so plainly.
- Keys are wiped from memory (`zeroize`) when the app locks or quits.
- Note: unsigned macOS builds get weaker keychain access control than signed ones. Signing is
  listed under §12.

### Ready for cloud later (not built now)
- **End-to-end encrypted:** each note is encrypted on the device (XChaCha20-Poly1305) before it
  leaves; the server only stores opaque blobs and never sees text, titles, tags or dates beyond
  what sync strictly needs.
- **Search stays on the device.** Vectors reveal meaning, so they are never uploaded; each device
  builds its own index.
- Prepared now so sync is not a rewrite: note IDs are UUIDv7, every change records
  `updated_at`, `device_id` and a revision number, and deletes are kept as tombstones.

### No telemetry
No analytics, no network calls at all in v1 (the model ships inside the app). Update checks, if
added, are opt-in.

---

## 7. Data model (SQLite, all inside the encrypted file)

```
notes        id (uuidv7) · title · body_md · created_at · updated_at · pinned · archived
             · deleted_at · rev · device_id
tags         id · name · colour
note_tags    note_id · tag_id
versions     note_id · rev · body_md · saved_at          -- earlier texts (the current one is only in notes):
                                                          -- the last of each 5-minute window, thinned over time
                                                          -- (all for 1 day, hourly for a week, daily after)
passages     note_id · idx · start · end · vec (int8 BLOB) · scale · model_id
notes_fts    FTS5 index over title + body (external content, kept in sync by triggers)
notes_words  FTS5 word list without positions (typo tolerance); notes_vocab reads it
tombstones   id · deleted_at · device_id                 -- deleted-forever notes, for a future sync
meta         schema_version · embed_model_id · created_with_version
```
Migrations are numbered and run at startup inside a transaction, after an automatic backup of the
file.

---

## 8. Project layout

```
Burreau/
├─ Cargo.toml                 Rust workspace
├─ crates/
│  └─ core/                   Storage, crypto, search, dates. No Tauri; fully unit-tested
│     ├─ src/{db,crypto,search,embed,dates,notes,export}.rs
│     ├─ tests/search_quality.rs   the zoo ↔ animal-sanctuary test set
│     └─ benches/             search and save benchmarks against the budgets in §5
├─ src-tauri/                 Thin layer: Tauri commands → core, tray, global hotkey, window life cycle
├─ src/                       Svelte UI (search bar, list, editor, settings)
├─ models/                    Embedding model + checksum (fetched by a script at build time, not committed)
├─ docs/                      USING.md, DEVELOPMENT.md, SECURITY.md, TESTING.md, images/
├─ README.md · PLAN.md · LICENSE
└─ .github/workflows/         Test + build for macOS / Windows / Linux
```

---

## 9. Milestones

| # | Milestone | Done when |
|---|---|---|
| **M0** ✅ | **Spikes** (done 2026-12-06; results in [docs/M0.md](docs/M0.md)) | Embedding quality test passes (§3d); SQLCipher + FTS5 + keychain build and work on all 3 OSes; idle/background RAM measured in a bare Tauri window; date-parser crates evaluated |
| M1 ✅ | Core library (done 2026-12-06; see [docs/M1.md](docs/M1.md)) | Create/edit/delete/restore notes, encryption + key handling + recovery key, word search, version history, export/import; all with unit tests |
| M2 ✅ | App shell (done 2026-12-06; see [docs/M2.md](docs/M2.md)) | Search bar, list, editor, autosave, pins, tags, trash, light/dark, settings page |
| M3 ✅ | Smart search (done 2026-12-07; see [docs/M3.md](docs/M3.md)) | Embedding pipeline, hybrid ranking, *Related* labels, related-notes strip, date chips + calendar, tag mesh view |
| M4 | Polish | Onboarding, quick capture, background/tray mode, history UI, backups, accessibility pass, performance budgets met |
| M5 | Release v0.1 | README (org template, vibe-coded notice), screenshots, docs, GitHub Actions builds for 3 OSes, first Release |

## 10. Later
Images and attachments (stored encrypted in the database) · links between notes and backlinks ·
iOS/Android (new Svelte layouts on the same core) · end-to-end encrypted sync (§6) · Touch ID /
Windows Hello lock · PDF export · multilingual model (`potion-multilingual` family) · optional
collections/folders · signed and notarised builds · a "search in [language]" option.

---

## 11. Name

**Chosen: Burreau.** Your own twist on "Burrow": it reads "burr-oh" (like burrow) but looks like
the French *bureau* (office), which gives it a playfully formal feel. The double r is what tells
it apart from "bureau". The logo splits it as **burr·eau**, and the About screen and README say
"say it like burrow". A web search found no app, software or brand with this exact spelling,
only French surnames and places. That is not a trademark check: do a proper search before any
wider release. Plain "Burrow" was dropped because it is crowded: a CRM, an anonymous chat app
and a remote-access app already use it. Alternatives considered: Burreaux (reads even more like
"bureaux") and Burrowe (loses the pun).

Brand ideas for the coding chat: a small burrow/doorway mark, warm paper-like colours, and a
deadpan-formal tone in empty states ("Your bureau is empty. Shall we begin?").

The first shortlist, for the record:

| Name | Idea | Notes from the search |
|---|---|---|
| **Mullo** | To *mull* something over; soft and friendly | No app found with this name |
| **Recollo** | From *recollect*; it finds what you half-remember | No exact match; similar to the notes apps "Recollect" and "Recollectr" |
| **Siftnote** | It sifts your notes for what you mean | No exact match; similar to an existing private notes app called "Driftnote" |
| **Burrow** | A safe, cosy place your notes live | No notes app; an unrelated iOS remote-access app uses the name, and it is a common word |

Checked and dropped because they are taken: Notii, Jottr, Murmr, Remmi, Ostra, Quillo, Hushlet,
Kapsul (≈ Kapsule).

---

## 12. Open questions (for you, before or during coding)
Answered on 2026-12-06: public repo, MIT, English only, coloured tags + tag mesh instead of
folders (all recorded in §0). Still open:

1. **Code signing:** stay unsigned like Mabode (users click "Open Anyway"), or pay for an Apple
   Developer account later?
2. Any of the defaults in §0 you'd like changed.

---

## 13. Notes for the coding chat
- Create the GitHub repo **only** under the `Capy-s-AI-Projects` org (never the personal account)
  and confirm with the user before creating it.
- README follows Mabode's layout, with an AI-built / vibe-coded notice right under the first
  paragraph; the repo description says it too.
- Log big or temporary downloads (Rust `target/`, `node_modules/`, the model files, toolchains) in
  `~/AI-downloads-you-can-delete.txt`, per the user's global instructions.
- Start with M0 and report its numbers before building on top of them.
