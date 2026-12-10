// Source scan for desktop/src/ss/screens/**: a screen is built from @signal-story/ui components and tokens, so it must not
// carry its own look. Used by screens.test.mjs (every real screen) and ss-screen-rules.test.mjs (the rules themselves).
//
// Refused: className or class, Tailwind, imports other than react, @signal-story/ui, @signal-story/i18n and local files,
// literal colours (hex, rgb, hsl, named), and literal font-size, font-weight, line-height, letter-spacing, border-radius,
// box-shadow and font values (these come from var(--ss-...) tokens or from library components).
// Allowed: literal layout sizes (width, height, gap, padding, margin, top, left) where the board's value has no token,
// and plain layout elements (div, main, section, form).

import path from "node:path";
import { fileURLToPath } from "node:url";

// The hooks every area shares: desktop/src/ss/shared. They hold no markup and no colours.
const SHARED_DIR = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../src/ss/shared",
);

/** A relative import of a file that sits directly in desktop/src/ss/shared, resolved from the importing file's folder. */
const importsShared = (spec, dir) =>
  dir !== undefined &&
  spec.startsWith(".") &&
  /\.ts$/.test(spec) &&
  path.dirname(path.resolve(dir, spec)) === SHARED_DIR;

const NAMED_COLOURS = new Set(
  `aliceblue antiquewhite aqua aquamarine azure beige bisque black blanchedalmond blue blueviolet brown burlywood cadetblue
chartreuse chocolate coral cornflowerblue cornsilk crimson cyan darkblue darkcyan darkgoldenrod darkgray darkgreen darkgrey
darkkhaki darkmagenta darkolivegreen darkorange darkorchid darkred darksalmon darkseagreen darkslateblue darkslategray
darkslategrey darkturquoise darkviolet deeppink deepskyblue dimgray dimgrey dodgerblue firebrick floralwhite forestgreen
fuchsia gainsboro ghostwhite gold goldenrod gray green greenyellow grey honeydew hotpink indianred indigo ivory khaki lavender
lavenderblush lawngreen lemonchiffon lightblue lightcoral lightcyan lightgoldenrodyellow lightgray lightgreen lightgrey
lightpink lightsalmon lightseagreen lightskyblue lightslategray lightslategrey lightsteelblue lightyellow lime limegreen
linen magenta maroon mediumaquamarine mediumblue mediumorchid mediumpurple mediumseagreen mediumslateblue mediumspringgreen
mediumturquoise mediumvioletred midnightblue mintcream mistyrose moccasin navajowhite navy oldlace olive olivedrab orange
orangered orchid palegoldenrod palegreen paleturquoise palevioletred papayawhip peachpuff peru pink plum powderblue purple
rebeccapurple red rosybrown royalblue saddlebrown salmon sandybrown seagreen seashell sienna silver skyblue slateblue
slategray slategrey snow springgreen steelblue tan teal thistle tomato turquoise violet wheat white whitesmoke yellow
yellowgreen`.split(/\s+/),
);

const COLOUR_PROPS =
  "color|background(?:Color)?|background-color|border(?:Top|Right|Bottom|Left)?(?:Color)?|border(?:-(?:top|right|bottom|left))?(?:-color)?|outline(?:Color)?|outline(?:-color)?|fill|stroke|boxShadow|box-shadow|textShadow|text-shadow";
const TYPE_PROPS =
  "fontSize|font-size|fontWeight|font-weight|lineHeight|line-height|letterSpacing|letter-spacing|border\\w*Radius|border-[a-z-]*radius|boxShadow|box-shadow|textShadow|text-shadow|font";

// A property value: a quoted string or an expression up to the next comma, semicolon, brace or line end.
const VALUE =
  "(\"(?:[^\"\\\\]|\\\\.)*\"|'(?:[^'\\\\]|\\\\.)*'|`(?:[^`\\\\]|\\\\.)*`|[^,;}\\n]+)";
const KEYWORDS = new Set([
  "inherit",
  "normal",
  "none",
  "0",
  "initial",
  "unset",
  "transparent",
  "currentcolor",
]);

/** Blanks comments but keeps line breaks, so line numbers stay true. */
export function stripComments(source) {
  return source.replace(
    /\/\*[\s\S]*?\*\/|(^|[^:"'`\w])\/\/.*$/gm,
    (m, lead) =>
      (lead ?? "") + m.slice((lead ?? "").length).replace(/[^\n]/g, " "),
  );
}

export const lineOf = (text, index) => text.slice(0, index).split("\n").length;
const unquote = (v) => v.trim().replace(/^["'`]|["'`]$/g, "");

/**
 * @param {string} file name, for messages
 * @param {string} source
 * @param {{ allowImport?: (specifier: string) => boolean, dir?: string }} [options] dir: the absolute folder of the file, so an
 *   import of a hook in desktop/src/ss/shared can be resolved and allowed (and one that only looks like it is refused).
 *   allowImport: also accept a relative import the caller
 *   has checked (a Phase 6 screen imports the shared parts one folder up, such as ../AgentFrame.tsx). Without it only
 *   `./File` is accepted, as for the screens in desktop/src/ss/screens.
 * @returns {{ rule: string, line: number, message: string }[]}
 */
export function scanScreenSource(file, source, options = {}) {
  const text = stripComments(source);
  const found = [];
  const add = (rule, index, message) =>
    found.push({
      rule,
      line: lineOf(text, index),
      message: `${file}: ${message}`,
    });

  for (const m of text.matchAll(/\bclassName\s*=|\bclass\s*=/g)) {
    add(
      "no-class",
      m.index,
      "no CSS class in a screen, use a library component",
    );
  }
  for (const m of text.matchAll(/tailwind|\btw-/gi))
    add("no-tailwind", m.index, "no Tailwind in a screen");

  for (const m of text.matchAll(
    /(?:\bfrom|\bimport)\s*\(?\s*["']([^"']+)["']/g,
  )) {
    const spec = m[1];
    const ok =
      spec === "react" ||
      spec === "@signal-story/ui" ||
      spec === "@signal-story/i18n" ||
      /^\.\/[A-Za-z0-9.]+\.(?:vm\.ts|tsx|ts)$/.test(spec) ||
      importsShared(spec, options.dir) ||
      options.allowImport?.(spec) === true;
    if (!ok)
      add(
        "imports",
        m.index,
        `import "${spec}" is not allowed (react, @signal-story/ui, @signal-story/i18n, local files)`,
      );
  }

  for (const m of text.matchAll(
    /#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3,4})(?![\w-])/g,
  )) {
    add(
      "no-colour",
      m.index,
      `literal colour ${m[0]}, use a var(--ss-color-...) token`,
    );
  }
  for (const m of text.matchAll(
    /\b(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color)\(/g,
  )) {
    if (
      m[0] === "color(" &&
      /[\w-]color\($/.test(text.slice(m.index - 1, m.index + 6))
    )
      continue;
    add(
      "no-colour",
      m.index,
      `literal colour ${m[0]}...), use a var(--ss-color-...) token`,
    );
  }
  for (const m of text.matchAll(
    new RegExp(`(?<![\\w-])(?:${COLOUR_PROPS})\\s*:\\s*${VALUE}`, "g"),
  )) {
    const words = unquote(m[1])
      .replace(/var\([^)]*\)/g, " ")
      .toLowerCase()
      .split(/[^a-z]+/);
    const name = words.find((w) => NAMED_COLOURS.has(w));
    if (name)
      add(
        "no-colour",
        m.index,
        `literal colour "${name}", use a var(--ss-color-...) token`,
      );
  }

  for (const m of text.matchAll(
    new RegExp(`(?<![\\w-])(${TYPE_PROPS})\\s*:\\s*${VALUE}`, "g"),
  )) {
    const value = unquote(m[2]);
    // Only tokens (nothing left once the var(...) parts and calc operators are gone), a plain keyword, or a variable.
    const onlyTokens =
      value.includes("var(--ss-") &&
      value.replace(/var\([^)]*\)/g, "").replace(/calc|[()+\-*/\s,]/g, "") ===
        "";
    const variable =
      /^[A-Za-z_$][\w$.]*$/.test(value) &&
      !/^(?:bold|bolder|lighter|small|large|medium)$/.test(value);
    const ok = onlyTokens || KEYWORDS.has(value.toLowerCase()) || variable;
    if (!ok)
      add(
        "no-literal-style",
        m.index,
        `${m[1]}: ${value} is a literal, use a var(--ss-...) token or a library component`,
      );
  }
  return found;
}
