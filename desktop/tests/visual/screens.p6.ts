// SCREENS_P6: the Phase 6 screens, collected from every desktop/tests/visual/p6/*.screens.ts file. Each Phase 6 UI task adds
// ONE file there (an exported `SCREENS` record, one line per board, the same shape as the registry in
// src/ss/harness/screens.ts) and never edits a shared list. The registry spreads SCREENS_P6 in with one line, so the
// harness, the pixel check and the Electron harness all walk Phase 6 screens too.
//
// Two readers, one rule. The Vite harness has no filesystem, so it asks Vite for the files (`import.meta.glob`). Node (the
// pixel check's spec, the registry tests) has no `import.meta.glob`, so it reads the folder. Node only needs the keys; the
// loaders it collects are never called there.
import type { ScreenLoader } from "../../src/ss/harness/screens.ts";

export type P6Part = Record<string, ScreenLoader>;

// The parts of the Node built-ins used below. Declared here because this folder is type-checked without Node's types.
type NodeFs = { readdirSync(dir: string): string[] };
type NodePath = { join(...parts: string[]): string };
type NodeUrl = {
  pathToFileURL(file: string): { href: string };
  fileURLToPath(url: URL): string;
};

/** `<surface>/<Board>`, the same shape the registry requires. */
const KEY = /^(admin|client|entrepreneur)\/[A-Za-z0-9]+$/;

/**
 * Join every file's entries into one record, sorted by key. A board in two files, or a key that is not
 * `<surface>/<Board>`, is an error that names the files, so two tasks never silently shadow each other.
 */
export function mergeP6Parts(parts: Record<string, P6Part>): P6Part {
  const owner = new Map<string, string>();
  const merged: P6Part = {};
  for (const file of Object.keys(parts).sort()) {
    for (const [key, load] of Object.entries(parts[file] ?? {})) {
      if (!KEY.test(key)) {
        throw new Error(
          `${file}: "${key}" is not <surface>/<Board> (admin, client or entrepreneur)`,
        );
      }
      const first = owner.get(key);
      if (first !== undefined) {
        throw new Error(`${key} is registered twice: ${first} and ${file}`);
      }
      owner.set(key, file);
      merged[key] = load;
    }
  }
  return Object.fromEntries(
    Object.entries(merged).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)),
  );
}

/** Node side: import every `*.screens.ts` in a folder (other files, such as .gitkeep, are ignored). */
export async function readP6PartsFromDisk(
  dir: string,
): Promise<Record<string, P6Part>> {
  // Held in variables so Vite's import analysis leaves the Node built-ins alone; this path never runs in a browser.
  const fsName = "node:fs";
  const pathName = "node:path";
  const urlName = "node:url";
  const fs = (await import(/* @vite-ignore */ fsName)) as NodeFs;
  const path = (await import(/* @vite-ignore */ pathName)) as NodePath;
  const url = (await import(/* @vite-ignore */ urlName)) as NodeUrl;
  const files = fs
    .readdirSync(dir)
    .filter((name) => name.endsWith(".screens.ts"))
    .sort();
  const parts: Record<string, P6Part> = {};
  for (const name of files) {
    const mod = (await import(
      /* @vite-ignore */ url.pathToFileURL(path.join(dir, name)).href
    )) as { SCREENS?: P6Part };
    if (mod.SCREENS === undefined) {
      throw new Error(`p6/${name} must export const SCREENS`);
    }
    parts[`./p6/${name}`] = mod.SCREENS;
  }
  return parts;
}

/** Vite side: the files come from `import.meta.glob`. Undefined when this is not running under Vite (Node has no glob). */
function readP6PartsFromVite(): Record<string, P6Part> | undefined {
  try {
    return import.meta.glob<P6Part>("./p6/*.screens.ts", {
      eager: true,
      import: "SCREENS",
    });
  } catch {
    return undefined;
  }
}

async function collect(): Promise<Record<string, P6Part>> {
  const viaVite = readP6PartsFromVite();
  if (viaVite !== undefined) return viaVite;
  const urlName = "node:url";
  const url = (await import(/* @vite-ignore */ urlName)) as NodeUrl;
  return readP6PartsFromDisk(
    url.fileURLToPath(new URL("./p6/", import.meta.url)),
  );
}

export const SCREENS_P6: P6Part = mergeP6Parts(await collect());
