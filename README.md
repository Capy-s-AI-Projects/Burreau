# Burreau

**Private notes that you can find by meaning.** Search "animal sanctuary trip" and Burreau finds
the note that says "Today I went to the zoo". Search "zoo last summer" and it also knows when.
Everything stays on your computer, encrypted. *Say it like "burrow".*

> Burreau is an AI-built project: it is planned and written with Claude Code. It is early: the
> app runs from source, but there is no release yet. The plan and what is done so far are in [`PLAN.md`](PLAN.md).

## Status

Milestones **M0** (de-risking spikes, [`docs/M0.md`](docs/M0.md)), **M1** (the core library:
encrypted storage, keys, notes, tags, history, word search, Markdown export and import,
[`docs/M1.md`](docs/M1.md)) and **M2** (the app shell: search bar, list, live-Markdown editor,
autosave, pins, tags, Trash, light/dark, settings, [`docs/M2.md`](docs/M2.md)) and **M3** (search
by meaning and by date, *Related* results, related notes, the date calendar and the tag mesh,
[`docs/M3.md`](docs/M3.md)) are done. Next is M4, polish. There is no app to download yet.

What is planned for v0.1 (see [`PLAN.md`](PLAN.md) for the details):

- **Find by meaning as well as words.** Word search and meaning search run side by side; notes
  found only by meaning are marked *Related*. A small embedding model ships inside the app, so
  nothing is ever sent anywhere.
- **Find by date without syntax.** "notes from march", "meeting before june" or "yesterday" turn
  into a date chip you can adjust or remove.
- **Open → type.** Autosave, automatic titles, no folders. Coloured tags you can filter by, and a
  playful tag mesh that maps your notes by meaning.
- **Private.** One encrypted database (SQLCipher); the key lives in your OS keychain, or behind a
  passphrase if you prefer. A recovery key is shown once at setup. No telemetry, no network calls.
- **Light.** A Tauri app (the OS's own web view, not a bundled browser) with a Rust core.

## Build from source

You need [Rust](https://rustup.rs) (1.88 or newer) and [Node.js](https://nodejs.org) (22 or newer),
plus the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.

Get the embedding model (downloads potion-base-32M, about 130 MB, and builds the 16 MB copy the
app ships; both are checked against `models/checksums.txt`):

```bash
scripts/fetch-model.sh --app
```

Run the app (your notes go in the app's data folder; set `BURREAU_DATA_DIR` to use another):

```bash
npm install
npm run tauri dev
```

To try it with 90 sample notes, make a test folder and open it without typing (debug builds only):

```bash
cargo run -p burreau-core --example dev_vault -- /tmp/burreau-try try-it-out
```

```bash
BURREAU_DATA_DIR=/tmp/burreau-try BURREAU_DEV_PASSPHRASE=try-it-out npm run tauri dev
```

Work on the interface in a browser, against an in-memory stand-in for the core (add `?mock=new`
for first run, `?mock=passphrase` for the unlock screen; the passphrase is `test`):

```bash
npm run dev
```

Tests and checks:

```bash
cargo test -p burreau-core
cargo test -p burreau-app
npm run check
```

Save, search and meaning-search timings at 10 000 notes, and the model's memory:

```bash
cargo bench -p burreau-core --bench store
```

```bash
cargo run --release -p burreau-core --example model_memory
```

The M0 numbers can be reproduced with:

```bash
scripts/fetch-model.sh potion-base-32M
cargo run --release -p burreau-core --example m0 potion-base-32M --dims=256
```

## Licence

[MIT](LICENSE).
