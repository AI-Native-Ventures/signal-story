// Builds the string catalogue t() reads: the shared locales/en.json (the library's own strings, both surfaces) plus one file per screen.
//
//   locales/ss-client/<file>.en.json        ->  keys under  client.<file>
//   locales/ss-entrepreneur/<file>.en.json  ->  keys under  entrepreneur.<file>
//   locales/ss-admin/<file>.en.json         ->  keys under  admin.<file>
//
// A screen task adds ONE new file and never edits a shared JSON, so two screens never conflict. The rules are strict,
// because they hold for every screen from here on, and the failure is at load time (the app or the harness does not
// start, the test fails), never a blank label on a screen:
//   - the file name is lower case letters, digits and hyphens, then `.en.json` (English only until Phase 6);
//   - the folder is ss-client, ss-entrepreneur or ss-admin;
//   - two files with the same prefix (also when they differ only by letter case, or when en.json already owns the
//     prefix) fail with `duplicate locale file: <prefix>`;
//   - the file is a JSON object whose leaves are all strings;
//   - a key that is not in the catalogue still throws `missing translation: <key>` (see t() in index.ts).

export type LocaleFile = {
  /** `<folder>/<name>.en.json`, always with forward slashes, for example `ss-client/terms.en.json`. */
  path: string;
  json: unknown;
};

const FOLDERS: Readonly<Record<string, string>> = {
  "ss-client": "client",
  "ss-entrepreneur": "entrepreneur",
  "ss-admin": "admin",
};
const FOLDERS_BY_PREFIX: Readonly<Record<string, string>> = {
  client: "ss-client",
  entrepreneur: "ss-entrepreneur",
  admin: "ss-admin",
};
/**
 * Two files in ss-admin do not get a prefix; their keys go to the catalogue root, names unchanged. Only the ss-admin
 * condition loads them, so the client portal bundle never holds them.
 *  - `legacy.en.json`: the keys of the first desktop screens (discovery.*, addLead.*, ...), written before the per-screen
 *    files. Each screen that moves to its own file takes its keys out of it. Top-level keys may not repeat a shared key.
 *  - `library.en.json`: the keys of library components that only the admin portal draws (shells.adminNav, shells.settingsLayout,
 *    ...). It sits beside the shared en.json keys of the same groups, so it is merged key by key; a leaf may not repeat one.
 */
const ROOT_FOLDER = "ss-admin";
const LEGACY_STEM = "legacy";
const LIBRARY_STEM = "library";
const FILE_NAME = /^([a-z][a-z0-9]*(?:-[a-z0-9]+)*)\.en\.json$/;

const isObject = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === "object" && !Array.isArray(value);

/** `client.terms` from `ss-client/Terms.en.json`, or null when the path is too odd to say. Only for finding duplicates. */
function looseKey(path: string): string | null {
  const m = /^([^/]+)\/(.+)\.en\.json$/i.exec(path);
  if (!m) return null;
  const prefix = Object.hasOwn(FOLDERS, m[1] as string) ? FOLDERS[m[1] as string] : undefined;
  return prefix === undefined ? null : `${prefix}.${(m[2] as string).toLowerCase()}`;
}

function checkLeaves(file: string, node: Record<string, unknown>, trail: string): void {
  for (const [key, value] of Object.entries(node)) {
    const here = trail === "" ? key : `${trail}.${key}`;
    if (typeof value === "string") continue;
    if (isObject(value)) checkLeaves(file, value, here);
    else throw new Error(`${file}: ${here} must be a string or a group`);
  }
}

/** Deep merge of `source` into `target`; a leaf that is already there is a duplicate. */
function mergeInto(target: Record<string, unknown>, source: Record<string, unknown>, file: string, trail: string): void {
  for (const [key, value] of Object.entries(source)) {
    const here = trail === "" ? key : `${trail}.${key}`;
    if (!Object.hasOwn(target, key)) {
      target[key] = value;
      continue;
    }
    const existing = target[key];
    if (isObject(existing) && isObject(value)) mergeInto(existing, value, file, here);
    else throw new Error(`duplicate locale file: ${here} (${file} and en.json)`);
  }
}

/** The catalogue: `base` (en.json) plus every file, each under its own prefix. Throws on any broken rule above. */
export function buildCatalogue(base: unknown, files: readonly LocaleFile[]): Record<string, unknown> {
  if (!isObject(base)) throw new Error("the shared locale file must hold a JSON object");
  const catalogue = structuredClone(base);

  const seen = new Map<string, string>();
  for (const file of files) {
    const key = looseKey(file.path);
    if (key === null) continue;
    const owner = seen.get(key);
    if (owner !== undefined) throw new Error(`duplicate locale file: ${key} (${owner} and ${file.path})`);
    seen.set(key, file.path);
  }

  for (const file of files) {
    const slash = file.path.indexOf("/");
    const folder = slash < 0 ? "" : file.path.slice(0, slash);
    const name = slash < 0 ? file.path : file.path.slice(slash + 1);
    const match = FILE_NAME.exec(name);
    if (slash < 0 || !match) {
      throw new Error(
        `bad locale file name: ${file.path} (use ss-client/<name>.en.json, ss-entrepreneur/<name>.en.json or ss-admin/<name>.en.json, lower case letters, digits and hyphens)`,
      );
    }
    const prefix = Object.hasOwn(FOLDERS, folder) ? FOLDERS[folder] : undefined;
    if (prefix === undefined) throw new Error(`unknown locale folder: ${folder} (in ${file.path})`);
    if (!isObject(file.json)) throw new Error(`${file.path} must hold a JSON object`);
    checkLeaves(file.path, file.json, "");

    const stem = match[1] as string;
    if (folder === ROOT_FOLDER && stem === LEGACY_STEM) {
      for (const [key, value] of Object.entries(file.json)) {
        if (Object.hasOwn(FOLDERS_BY_PREFIX, key)) throw new Error(`${file.path}: ${key} is reserved for per-screen files`);
        if (Object.hasOwn(catalogue, key)) throw new Error(`duplicate locale file: ${key} (${file.path} and en.json)`);
        catalogue[key] = value;
      }
      continue;
    }
    if (folder === ROOT_FOLDER && stem === LIBRARY_STEM) {
      for (const key of Object.keys(file.json)) {
        if (Object.hasOwn(FOLDERS_BY_PREFIX, key)) throw new Error(`${file.path}: ${key} is reserved for per-screen files`);
      }
      mergeInto(catalogue, file.json, file.path, "");
      continue;
    }
    const group = catalogue[prefix] ?? {};
    if (!isObject(group)) throw new Error(`duplicate locale file: ${prefix}.${stem} (en.json owns ${prefix} as a string)`);
    if (Object.hasOwn(group, stem)) throw new Error(`duplicate locale file: ${prefix}.${stem} (${file.path} and en.json)`);
    group[stem] = file.json;
    catalogue[prefix] = group;
  }
  return catalogue;
}
