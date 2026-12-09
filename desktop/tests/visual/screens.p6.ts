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
 * Join every file's entries into one record, sorted by key, and say which file wrote each key. A board in two files, or
 * a key that is not `<surface>/<Board>`, is an error that names the files, so two tasks never silently shadow each other.
 */
export function collectP6Parts(parts: Record<string, P6Part>): {
  screens: P6Part;
  owners: Record<string, string>;
} {
  const owners: Record<string, string> = {};
  const merged: P6Part = {};
  for (const file of Object.keys(parts).sort()) {
    for (const [key, load] of Object.entries(parts[file] ?? {})) {
      if (!KEY.test(key)) {
        throw new Error(
          `${file}: "${key}" is not <surface>/<Board> (admin, client or entrepreneur)`,
        );
      }
      const first = owners[key];
      if (first !== undefined) {
        throw new Error(`${key} is registered twice: ${first} and ${file}`);
      }
      owners[key] = file;
      merged[key] = load;
    }
  }
  return { screens: sortKeys(merged), owners };
}

/** The Phase 6 screens only (see `collectP6Parts`). */
export function mergeP6Parts(parts: Record<string, P6Part>): P6Part {
  return collectP6Parts(parts).screens;
}

function sortKeys(record: P6Part): P6Part {
  return Object.fromEntries(
    Object.entries(record).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)),
  );
}

/** Where the Phase 1 to 5 entries are written, for the error below. */
export const BASE_REGISTRY_FILE = "desktop/src/ss/harness/screens.ts";

/**
 * The registry the harness walks: the Phase 1 to 5 entries plus the Phase 6 ones, sorted for display. A board written in
 * both is an error at load that names the key and both files (a Phase 6 file must never silently replace a screen).
 * The source files stay the place the order is kept and tested: screens.test.mjs reads them as text.
 */
export function mergeRegistries(
  base: P6Part,
  p6: P6Part,
  owners: Record<string, string>,
  baseFile: string = BASE_REGISTRY_FILE,
): P6Part {
  for (const key of Object.keys(p6)) {
    if (Object.hasOwn(base, key)) {
      throw new Error(
        `${key} is registered twice: ${baseFile} and ${owners[key] ?? "a p6 file"}`,
      );
    }
  }
  return sortKeys({ ...base, ...p6 });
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

const collected = collectP6Parts(await collect());

export const SCREENS_P6: P6Part = collected.screens;
/** For each Phase 6 key, the p6 file that wrote it. */
export const SCREENS_P6_FILES: Record<string, string> = collected.owners;

/** The Phase 1 to 5 entries plus SCREENS_P6; throws when a key is in both. */
export function addPhase6(base: P6Part): P6Part {
  return mergeRegistries(base, SCREENS_P6, SCREENS_P6_FILES);
}
