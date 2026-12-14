// Node loader hooks that let `node --test` import .tsx files (screens, library components). Node strips the types of a
// .ts file itself but cannot read JSX, so a .tsx file is compiled here with the TypeScript compiler (JSX as react-jsx,
// types dropped, imports untouched). A side-effect CSS import becomes an empty module. Nothing else changes.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import ts from "typescript";

export async function load(url, context, nextLoad) {
  if (url.startsWith("file:") && url.endsWith(".tsx")) {
    const fileName = fileURLToPath(url);
    const { outputText } = ts.transpileModule(readFileSync(fileName, "utf8"), {
      fileName,
      compilerOptions: {
        jsx: ts.JsxEmit.ReactJSX,
        module: ts.ModuleKind.ESNext,
        target: ts.ScriptTarget.ES2022,
        verbatimModuleSyntax: false,
      },
    });
    return { format: "module", shortCircuit: true, source: outputText };
  }
  if (url.startsWith("file:") && url.endsWith(".css")) {
    return { format: "module", shortCircuit: true, source: "" };
  }
  return nextLoad(url, context);
}
