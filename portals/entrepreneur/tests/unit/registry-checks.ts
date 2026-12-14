// The checks harness.test.ts runs over harness/registry.ts, as plain functions so a test can also feed them a bad entry.
// Mirrors desktop/src/ss/harness/screens.test.mjs: every entry has a board, a fixture and a screen file that follows
// the convention (screens/<Name>.tsx exports <Name>Screen, with a <Name>.vm.ts beside it).
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";

export const repoRoot = path.resolve(import.meta.dirname, "../../../..");
export const entrepreneurRoot = path.resolve(import.meta.dirname, "../..");

const ENTRY =
  /import\("\.\.\/src\/screens\/([A-Za-z0-9]+)\.tsx"\)\.then\(\(m\) => m\.([A-Za-z0-9]+)\)/;

/** What is wrong with the registry entries `keys`, one sentence each. Empty when every entry is complete. */
export function registryProblems(
  keys: readonly string[],
  registrySource: string,
  roots: { repo: string; entrepreneur: string } = { repo: repoRoot, entrepreneur: entrepreneurRoot },
): string[] {
  const problems: string[] = [];
  for (const key of keys) {
    if (!/^entrepreneur\/[A-Za-z0-9]+$/.test(key)) problems.push(`bad key ${key}: use entrepreneur/<Board>`);
    if (!existsSync(path.join(roots.repo, "ui-refs", "fixtures", `${key}.json`)))
      problems.push(`no fixture for ${key}`);
    if (!existsSync(path.join(roots.repo, "ui-refs", "html", `${key}.html`)))
      problems.push(`no board for ${key}`);
    const line = registrySource.split("\n").find((l) => l.trimStart().startsWith(`"${key}":`));
    const m = line === undefined ? null : ENTRY.exec(line);
    if (m === null) {
      problems.push(`${key}: write the entry on one line as import("../src/screens/<Name>.tsx").then((m) => m.<Name>Screen)`);
      continue;
    }
    if (m[2] !== `${m[1]}Screen`) problems.push(`${key}: the component must be ${m[1]}Screen`);
    for (const file of [`${m[1]}.tsx`, `${m[1]}.vm.ts`])
      if (!existsSync(path.join(roots.entrepreneur, "src", "screens", file)))
        problems.push(`${key}: missing src/screens/${file}`);
  }
  return problems;
}

export const readRegistrySource = () =>
  readFileSync(path.join(entrepreneurRoot, "harness", "registry.ts"), "utf8");
