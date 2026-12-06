// Native dialogs in the app; plain browser stand-ins in UI development.

import { inTauri } from "./api";

export async function confirmAsk(message: string, okLabel: string, title = "Burreau"): Promise<boolean> {
  if (!inTauri) return window.confirm(message);
  const { ask } = await import("@tauri-apps/plugin-dialog");
  return ask(message, { title, kind: "warning", okLabel, cancelLabel: "Cancel" });
}

/** A path to save to, or null if cancelled. */
export async function savePath(defaultPath: string, ext: string, name: string): Promise<string | null> {
  if (!inTauri) return window.prompt("Save to (mock)", defaultPath);
  const { save } = await import("@tauri-apps/plugin-dialog");
  return save({ defaultPath, filters: [{ name, extensions: [ext] }] });
}

/** Markdown files, or one folder, to import. */
export async function importPaths(folder: boolean): Promise<string[]> {
  if (!inTauri) return ["mock.md"];
  const { open } = await import("@tauri-apps/plugin-dialog");
  const picked = await open(
    folder
      ? { directory: true, title: "Import a folder of notes" }
      : { multiple: true, title: "Import notes", filters: [{ name: "Markdown or text", extensions: ["md", "markdown", "txt"] }] },
  );
  if (!picked) return [];
  return Array.isArray(picked) ? picked : [picked];
}

export async function openLink(url: string) {
  if (!/^(https?:|mailto:)/i.test(url)) return; // nothing else leaves the app
  if (inTauri) {
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl(url);
  } else {
    window.open(url, "_blank", "noopener");
  }
}

export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}
