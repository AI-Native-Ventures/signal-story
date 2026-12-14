// What `#locale-files` looks like to the TypeScript compiler. Node and Vite pick files.node.ts or files.vite.ts by
// condition (package.json `imports`); the compiler takes this one, so a consumer's typecheck never needs the Node or
// Vite type packages just to read a locale list.
import type { LocaleFile } from "./catalogue.ts";

export const localeFiles: LocaleFile[];
