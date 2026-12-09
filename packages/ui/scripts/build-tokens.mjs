// Build tokens.css and tokens.ts from src/tokens/tokens.json.
//
// Run: pnpm -C packages/ui build:tokens        (writes both files)
//      pnpm -C packages/ui build:tokens --check (exit 1 when the committed files are out of date)
//
// The output is deterministic: sections come in a fixed order, names inside a section are sorted
// (numbers in names sort by value), and numbers print with at most 6 decimals. Running it twice
// gives byte-identical files.
//
// Units. Lengths are written in rem at a 16px root (px / 16): screens are pixel exact at the default
// browser zoom and still follow the user's zoom. These stay in px: border widths, outline widths and
// offsets, ring shadows (0 0 0 Npx, they stand in for a border), and transform nudges.
//
// Variable names (every name starts with --ss-):
//   --ss-font-text, --ss-font-logo, --ss-font-logo-weight
//   --ss-color-<role>                         one per colour role
//   --ss-type-<name>-<size|line-height|weight|tracking|transform>
//   --ss-radius-<n> (n is the px value), --ss-radius-<round|full|shape name>
//   --ss-space-<n> (n is the px value)
//   --ss-border-width-<name>, --ss-border-<preset>, --ss-focus-ring[-width|-offset|-color]
//   --ss-shadow-<name>
//   --ss-icon-<n> (size), --ss-icon-stroke-<name>
//   --ss-motion-duration-<name> (seconds)
//   --ss-<group>-<step>-<key>                 the size ladders (avatar, dot, icon-tile, check-badge, step,
//                                             progress): one rem length per key, for example --ss-avatar-36-font
//   --ss-layout-<admin|phone>-<name>
//   Components, one entry per key of tokens.components (dots become dashes):
//     --ss-<component>-<property>                  for the default look
//     --ss-<component>-<state>-<property>          for every state that is not null
//   For example admin.button.primary gives --ss-admin-button-primary-background and
//   --ss-admin-button-primary-hover-background; phone.field.code-digit, state selected, key
//   confirmed-border gives --ss-phone-field-code-digit-selected-confirmed-border.
//   A nested object in a state (message, on, selected) adds its key to the name, for example
//   --ss-phone-field-text-error-message-color.
//   Keys that are notes and not CSS (spinner, knob, tick, note, text in a message, ...) stay in
//   tokens.json and tokens.ts. A value becomes a variable only when it is a valid CSS value
//   (see isCssValue); everything else is listed by buildVariables().skipped.

import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const tokensDir = path.join(here, "..", "src", "tokens");

const STATE_ORDER = [
  "default",
  "hover",
  "focus",
  "pressed",
  "selected",
  "disabled",
  "error",
  "loading",
];

const KEYWORDS = new Set([
  "none",
  "solid",
  "dashed",
  "dotted",
  "inset",
  "transparent",
  "normal",
  "auto",
  "inherit",
  "flex",
  "inline-flex",
  "block",
  "inline-block",
  "grid",
  "center",
  "flex-start",
  "flex-end",
  "space-between",
  "stretch",
  "left",
  "right",
  "row",
  "column",
  "relative",
  "absolute",
  "nowrap",
  "wrap",
  "pointer",
  "not-allowed",
  "grab",
  "default",
  "border-box",
  "content-box",
  "underline",
  "uppercase",
  "sans-serif",
  "system-ui",
]);

/** Format a number with at most 6 decimals and no trailing zeros (6, so 97.390625px is exact to a 64th of a pixel). */
export function fmt(n) {
  return String(Number(n.toFixed(6)));
}

/** px number to a rem string at a 16px root. */
export function rem(px) {
  return px === 0 ? "0" : `${fmt(px / 16)}rem`;
}

/** Compare names so that "2", "10", "12" sort by number and the rest by code unit. */
function natural(a, b) {
  const pa = a.split(/(\d+)/);
  const pb = b.split(/(\d+)/);
  for (let i = 0; i < Math.min(pa.length, pb.length); i++) {
    if (pa[i] === pb[i]) continue;
    if (i % 2 === 1) return Number(pa[i]) - Number(pb[i]);
    return pa[i] < pb[i] ? -1 : 1;
  }
  return pa.length - pb.length;
}

const sorted = (obj) => Object.keys(obj).sort(natural);
const kebab = (s) => s.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`);

/** True when a string is a plain CSS value: colours, lengths, keywords, quoted font names. */
export function isCssValue(value) {
  if (typeof value !== "string" || value === "") return false;
  const s = value
    .replace(/calc\([\d.%\s+*/px-]*\)/g, "K")
    .replace(/rgba\([\d.,\s]+\)/g, "C")
    .replace(/'[^']*'|"[^"]*"/g, "F")
    .replace(/translateY\(-?[\d.]+px\)/g, "T")
    .replace(/,\s*(sans-serif|system-ui)/g, " $1");
  return s
    .split(/[\s/]+/)
    .filter(Boolean)
    .every(
      (tok) =>
        tok === "C" ||
        tok === "K" ||
        tok === "F" ||
        tok === "T" ||
        /^#[0-9A-Fa-f]{6}$/.test(tok) ||
        /^-?\d*\.?\d+(px|%|em)?$/.test(tok) ||
        KEYWORDS.has(tok),
    );
}

/** Replace every Npx with rem. */
function toRem(value) {
  return value.replace(/(-?\d*\.?\d+)px/g, (_, n) => rem(Number(n)));
}

/** Keep px for borders, outlines, ring shadows and transform nudges. */
function keepsPx(property, value) {
  if (property === "border-radius") return false;
  if (/(^|-)(border|outline)(-|$)/.test(property) || property === "transform")
    return true;
  return property === "box-shadow" && /^(inset )?0 0 0 [\d.]+px /.test(value);
}

/** Value for a component key, or null when it is not a CSS value. */
function componentValue(property, value) {
  if (!isCssValue(value)) return null;
  return keepsPx(property, value) ? value : toRem(value);
}

function colorRef(name) {
  return name === "transparent" ? name : `var(--ss-color-${name})`;
}

function shadowValue(value) {
  return keepsPx("box-shadow", value) ? value : toRem(value);
}

/** Flatten a state object into [pathParts, value] pairs; nested objects extend the path. */
function flatten(obj, prefix = []) {
  const out = [];
  for (const key of sorted(obj)) {
    const v = obj[key];
    if (v !== null && typeof v === "object")
      out.push(...flatten(v, [...prefix, key]));
    else out.push([[...prefix, key], v]);
  }
  return out;
}

/**
 * All CSS variables as [name, value] pairs in output order, plus the component entries that are
 * not CSS values and so stay out of the stylesheet.
 */
export function buildVariables(tokens) {
  const vars = [];
  const skipped = [];
  const add = (name, value) => vars.push([`--ss-${name}`, value]);

  add("font-text", tokens.font.text);
  add("font-logo", tokens.font.logo.family);
  add("font-logo-weight", String(tokens.font.logo.weight));

  for (const role of sorted(tokens.color))
    add(`color-${role}`, tokens.color[role]);

  for (const name of sorted(tokens.type)) {
    const t = tokens.type[name];
    add(`type-${name}-size`, rem(t.size));
    add(
      `type-${name}-line-height`,
      t.lineHeight === "normal" ? "normal" : rem(t.lineHeight),
    );
    add(`type-${name}-weight`, String(t.weight));
    if (t.tracking) add(`type-${name}-tracking`, t.tracking);
    if (t.transform) add(`type-${name}-transform`, t.transform);
  }

  for (const n of sorted(tokens.radius)) {
    const v = tokens.radius[n];
    add(`radius-${n}`, typeof v === "number" ? rem(v) : v);
  }
  for (const n of sorted(tokens.radiusShape))
    add(`radius-${n}`, toRem(tokens.radiusShape[n]));

  for (const n of sorted(tokens.space)) add(`space-${n}`, rem(tokens.space[n]));

  for (const n of sorted(tokens.border.width))
    add(`border-width-${n}`, `${fmt(tokens.border.width[n])}px`);
  for (const n of sorted(tokens.border.preset)) {
    const b = tokens.border.preset[n];
    add(`border-${n}`, `${fmt(b.width)}px ${b.style} ${colorRef(b.color)}`);
  }

  const f = tokens.focus;
  add("focus-ring", `${fmt(f.width)}px ${f.style} ${colorRef(f.color)}`);
  add("focus-ring-color", colorRef(f.color));
  add("focus-ring-offset", `${fmt(f.offset)}px`);
  add("focus-ring-width", `${fmt(f.width)}px`);

  for (const n of sorted(tokens.shadow))
    add(`shadow-${n}`, shadowValue(tokens.shadow[n]));

  for (const n of sorted(tokens.icon.size))
    add(`icon-${n}`, rem(tokens.icon.size[n]));
  for (const n of sorted(tokens.icon.strokeWidth))
    add(`icon-stroke-${n}`, fmt(tokens.icon.strokeWidth[n]));

  for (const n of sorted(tokens.motion.duration))
    add(`motion-duration-${n}`, `${fmt(tokens.motion.duration[n])}s`);

  for (const group of sorted(tokens.ladder ?? {}))
    for (const step of sorted(tokens.ladder[group]))
      for (const key of sorted(tokens.ladder[group][step]))
        add(`${group}-${step}-${key}`, rem(tokens.ladder[group][step][key]));

  for (const surface of sorted(tokens.layout)) {
    for (const key of sorted(tokens.layout[surface])) {
      const v = tokens.layout[surface][key];
      add(
        `layout-${surface}-${kebab(key)}`,
        typeof v === "number" ? rem(v) : toRem(v),
      );
    }
  }

  for (const component of sorted(tokens.components)) {
    const base = component.replaceAll(".", "-");
    const states = tokens.components[component];
    for (const state of STATE_ORDER) {
      const body = states[state];
      if (body === null || body === undefined) continue;
      for (const [parts, value] of flatten(body)) {
        const name = `${base}${state === "default" ? "" : `-${state}`}-${parts.join("-")}`;
        const css = componentValue(parts[parts.length - 1], value);
        if (css === null)
          skipped.push(`${component}.${state}.${parts.join(".")}`);
        else add(name, css);
      }
    }
  }

  return { vars, skipped };
}

const HEADER =
  "Generated by scripts/build-tokens.mjs from tokens.json. Do not edit by hand.";

/** The stylesheet text. Light theme only, a single :root block. */
export function buildCss(tokens) {
  const { vars } = buildVariables(tokens);
  const body = vars.map(([name, value]) => `  ${name}: ${value};`).join("\n");
  return `/* ${HEADER} */\n:root {\n${body}\n}\n`;
}

/** The TypeScript module text: tokens.json as a typed constant. */
export function buildTs(tokens) {
  return `// ${HEADER}\nexport const tokens = ${JSON.stringify(tokens, null, 2)} as const;\n\nexport type Tokens = typeof tokens;\n`;
}

function main() {
  const tokens = JSON.parse(
    readFileSync(path.join(tokensDir, "tokens.json"), "utf8"),
  );
  const outputs = [
    ["tokens.css", buildCss(tokens)],
    ["tokens.ts", buildTs(tokens)],
  ];
  if (process.argv.includes("--check")) {
    const stale = outputs.filter(
      ([file, text]) =>
        readFileSync(path.join(tokensDir, file), "utf8") !== text,
    );
    if (stale.length > 0) {
      console.error(
        `out of date: ${stale.map(([file]) => file).join(", ")} (run pnpm -C packages/ui build:tokens)`,
      );
      process.exit(1);
    }
    console.log("tokens are up to date");
    return;
  }
  for (const [file, text] of outputs)
    writeFileSync(path.join(tokensDir, file), text);
  console.log(`wrote ${outputs.map(([file]) => file).join(", ")}`);
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
)
  main();
