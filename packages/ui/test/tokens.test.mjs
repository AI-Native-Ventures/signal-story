import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import {
  buildCss,
  buildTs,
  buildVariables,
  isCssValue,
} from "../scripts/build-tokens.mjs";
import { tokens as tsTokens } from "../src/tokens/tokens.ts";

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const tokensDir = path.join(root, "src", "tokens");
const read = (file) => readFileSync(path.join(tokensDir, file), "utf8");
const readJson = (file) => JSON.parse(read(file));

const tokens = readJson("tokens.json");
const snapshot = readJson("palette-from-boards.json");
const states = readJson("component-states.json");
const corrections = readJson("canvas-corrections.json");
const css = read("tokens.css");

const COLOR_RE = /#[0-9A-Fa-f]{6}\b|rgba\([^)]*\)/g;
const norm = (c) => c.toUpperCase().replace(/\s/g, "");
const colorsIn = (text) => new Set((text.match(COLOR_RE) ?? []).map(norm));

const boardsDir = path.join(root, "..", "..", "ui-refs", "html");
const boardStyles = () => {
  const out = [];
  for (const surface of readdirSync(boardsDir)) {
    for (const file of readdirSync(path.join(boardsDir, surface))) {
      const text = readFileSync(path.join(boardsDir, surface, file), "utf8");
      for (const m of text.matchAll(/style="([^"]*)"/g)) {
        const decls = {};
        for (const d of m[1].split(";")) {
          const i = d.indexOf(":");
          if (i > 0) decls[d.slice(0, i).trim()] = d.slice(i + 1).trim();
        }
        out.push(decls);
      }
    }
  }
  return out;
};

test("accent and fonts", () => {
  assert.equal(tokens.color.accent, "#FF6709");
  assert.match(tokens.font.text, /^"DM Sans"/);
  assert.match(tokens.font.logo.family, /^"Poppins"/);
  assert.equal(tokens.font.logo.weight, 600);
});

test("only board colours: the palette is the corrected boards snapshot", () => {
  const expected = snapshot.colors.map((c) => c.value);
  assert.equal(snapshot.count, 50);
  assert.equal(Object.keys(tokens.palette).length, expected.length);
  assert.deepEqual(new Set(Object.keys(tokens.palette)), new Set(expected));
});

test("the palette matches the colours drawn on the boards", () => {
  const onBoards = new Set();
  for (const surface of readdirSync(boardsDir)) {
    if (surface === "journey") continue;
    for (const file of readdirSync(path.join(boardsDir, surface))) {
      for (const c of colorsIn(
        readFileSync(path.join(boardsDir, surface, file), "utf8"),
      ))
        onBoards.add(c);
    }
  }
  assert.deepEqual(onBoards, new Set(Object.keys(tokens.palette).map(norm)));
});

test("every colour used in roles, borders, shadows and components is in the palette", () => {
  const palette = new Set(Object.keys(tokens.palette).map(norm));
  const { palette: _palette, componentNotes: _notes, ...rest } = tokens;
  for (const c of colorsIn(JSON.stringify(rest)))
    assert.ok(palette.has(c), `${c} is not in the palette`);
  const roleValues = new Set(Object.values(tokens.color).map(norm));
  for (const c of palette)
    assert.ok(roleValues.has(c), `palette colour ${c} has no colour role`);
  for (const name of [
    ...Object.values(tokens.border.preset).map((b) => b.color),
    tokens.focus.color,
  ]) {
    assert.ok(
      name === "transparent" || name in tokens.color,
      `unknown colour role ${name}`,
    );
  }
});

test("corrections are applied: replaced colours are gone, introduced colours exist", () => {
  assert.equal(corrections.length, 2167);
  const palette = new Set(Object.keys(tokens.palette).map(norm));
  const introduced = new Set();
  for (const e of corrections) {
    if (["color", "background", "border", "stroke"].includes(e.property)) {
      for (const c of colorsIn(e.new)) introduced.add(c);
    }
  }
  for (const c of introduced)
    assert.ok(
      palette.has(c),
      `correction colour ${c} is missing from the palette`,
    );
  for (const gone of ["#8C1D18", "#1F4E79", "#E6F0F8"]) {
    assert.ok(
      !JSON.stringify(tokens).includes(gone),
      `${gone} was corrected away`,
    );
  }
});

test("components: one entry per approved component, 8 states each", () => {
  const { _notes, ...approved } = states;
  assert.equal(Object.keys(tokens.components).length, 55);
  assert.deepEqual(tokens.components, approved);
  assert.deepEqual(tokens.componentNotes, _notes);
  for (const [name, entry] of Object.entries(tokens.components)) {
    assert.deepEqual(
      Object.keys(entry),
      [
        "default",
        "hover",
        "focus",
        "pressed",
        "selected",
        "disabled",
        "error",
        "loading",
      ],
      name,
    );
  }
});

test("component radii and gaps sit on the radius and space scales", () => {
  const radii = new Set(
    Object.values(tokens.radius).filter((v) => typeof v === "number"),
  );
  const shapes = new Set(Object.values(tokens.radiusShape));
  const space = new Set(Object.values(tokens.space));
  for (const [name, entry] of Object.entries(tokens.components)) {
    for (const body of Object.values(entry)) {
      if (!body) continue;
      if (body["border-radius"] && !/\s/.test(body["border-radius"])) {
        assert.ok(
          radii.has(Number.parseFloat(body["border-radius"])),
          `${name} radius ${body["border-radius"]}`,
        );
      } else if (body["border-radius"]) {
        assert.ok(
          shapes.has(body["border-radius"]),
          `${name} radius shape ${body["border-radius"]}`,
        );
      }
      if (body.gap)
        assert.ok(
          space.has(Number.parseFloat(body.gap)),
          `${name} gap ${body.gap}`,
        );
    }
  }
});

test("every shadow drawn on the boards is a shadow token", () => {
  const known = new Set(Object.values(tokens.shadow));
  const seen = new Set(
    boardStyles()
      .map((d) => d["box-shadow"])
      .filter((v) => v && v !== "none"),
  );
  assert.ok(seen.size > 0);
  for (const s of seen) assert.ok(known.has(s), `shadow not in tokens: ${s}`);
});

test("every type token is drawn on a board", () => {
  const styles = boardStyles();
  for (const [name, t] of Object.entries(tokens.type)) {
    const hit = styles.some((d) => {
      let size = d["font-size"];
      let weight = d["font-weight"];
      let lh = d["line-height"];
      const shorthand = d.font?.match(/^(\d+)\s+(\d+)px(?:\/(\S+))?/);
      if (shorthand) {
        weight ??= shorthand[1];
        size ??= `${shorthand[2]}px`;
        lh ??= shorthand[3];
      }
      if (size !== `${t.size}px`) return false;
      if (t.weight !== 400 && Number(weight) !== t.weight) return false;
      if (t.weight === 400 && weight !== undefined && Number(weight) !== 400)
        return false;
      if (t.lineHeight !== "normal" && lh !== `${t.lineHeight}px`) return false;
      if (t.tracking && d["letter-spacing"] !== t.tracking) return false;
      return true;
    });
    assert.ok(hit, `type token ${name} is not on any board`);
  }
});

test("css is generated and light only", () => {
  assert.equal(css, buildCss(tokens));
  assert.equal(buildCss(tokens), buildCss(structuredClone(tokens)));
  assert.doesNotMatch(css, /prefers-color/);
  assert.doesNotMatch(css, /@media/);
});

test("tokens.ts is generated and equals tokens.json", () => {
  assert.equal(read("tokens.ts"), buildTs(tokens));
  assert.deepEqual(JSON.parse(JSON.stringify(tsTokens)), tokens);
});

test("css variables: names the library relies on", () => {
  const has = (name) =>
    assert.ok(css.includes(`  ${name}:`), `missing ${name}`);
  has("--ss-color-accent");
  has("--ss-font-text");
  has("--ss-font-logo");
  for (const n of Object.keys(tokens.radius)) has(`--ss-radius-${n}`);
  for (const n of Object.keys(tokens.space)) has(`--ss-space-${n}`);
  for (const n of Object.keys(tokens.shadow)) has(`--ss-shadow-${n}`);
  for (const role of Object.keys(tokens.color)) has(`--ss-color-${role}`);
  has("--ss-admin-button-primary-background");
  has("--ss-admin-button-primary-hover-background");
  has("--ss-admin-button-primary-focus-outline");
  has("--ss-phone-field-code-digit-selected-confirmed-border");
  has("--ss-phone-field-text-error-message-color");
  assert.match(css, /--ss-color-accent: #FF6709;/);
  assert.match(css, /--ss-admin-button-primary-height: 2\.5rem;/);
});

test("lengths are rem except borders, outlines, rings and transform nudges", () => {
  const { vars } = buildVariables(tokens);
  for (const [name, value] of vars) {
    if (!/\d(px)\b/.test(value) || name === "--ss-radius-full") continue;
    const ok =
      /border|outline|transform|focus-ring/.test(name) ||
      /^(inset )?0 0 0 [\d.]+px /.test(value);
    assert.ok(ok, `${name}: ${value} should be rem`);
  }
  assert.match(css, /--ss-type-h1-admin-size: 1\.75rem;/);
  assert.match(css, /--ss-admin-button-primary-border: 1\.5px solid #FF6709;/);
});

test("only notes stay out of the stylesheet", () => {
  const notes = new Set([
    "ring",
    "spinner",
    "label",
    "tick",
    "text",
    "icon",
    "chevron",
    "knob",
    "track-border",
    "note",
    "width-note",
    "confirmed-note",
    "dot",
    "accent-bar",
  ]);
  const { skipped } = buildVariables(tokens);
  assert.ok(skipped.length > 0);
  for (const key of skipped)
    assert.ok(
      notes.has(key.split(".").pop()),
      `${key} should have been emitted`,
    );
  assert.ok(isCssValue("2px solid #0B0B0E"));
  assert.ok(isCssValue("400 15px 'DM Sans', sans-serif"));
  assert.ok(!isCssValue("16px ring, 2px, #0B0B0E"));
  assert.ok(!isCssValue("replaced by 16px ring"));
});

test("fonts.css declares the stored files and nothing remote", () => {
  const fonts = readFileSync(path.join(root, "src", "fonts.css"), "utf8");
  assert.doesNotMatch(fonts, /https?:|\/\//);
  const faces = [
    ...fonts.matchAll(
      /font-family: "([^"]+)";[^}]*font-weight: (\d+);[^}]*url\("([^"]+)"\)/g,
    ),
  ];
  assert.deepEqual(
    faces.map((f) => `${f[1]} ${f[2]}`),
    ["DM Sans 400", "DM Sans 500", "DM Sans 600", "DM Sans 700", "Poppins 600"],
  );
  for (const f of faces)
    assert.ok(existsSync(path.join(root, "src", f[3])), `${f[3]} is missing`);
});
