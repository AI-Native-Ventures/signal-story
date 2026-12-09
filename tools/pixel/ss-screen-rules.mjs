// Source scan for the Signal Story screens (desktop/src/ss/screens and portals/client/src/screens): a screen is built from @signal-story/ui components and tokens, so it must not
// carry its own look. Used by screens.test.mjs (every real screen) and ss-screen-rules.test.mjs (the rules themselves).
//
// Refused: className or class, Tailwind, imports other than react, @signal-story/ui, @signal-story/i18n and local files,
// literal colours (hex, rgb, hsl, named), and literal font-size, font-weight, line-height, letter-spacing, border-radius,
// box-shadow and font values (these come from var(--ss-...) tokens or from library components).
// Allowed: literal layout sizes (width, height, gap, padding, margin, top, left) where the board's value has no token,
// and plain layout elements (div, main, section, form).
//
// Strings (R42): with `options.keys` the scan also checks every t() call (t(, t (, t?.(, i18n.t(, x.t() and that t is imported as plain { t }. A screen may only read the keys of its OWN
// per-screen file (Terms.tsx: client.terms.*, AddLead.tsx: admin.add-lead.*) and the shared common file of its surface
// (client.common.*, admin.common.*). Another screen's file, the other surface (admin.* in a client screen) and the old
// global en.json are refused. A client screen's key must be a literal (or a template whose literal start names the
// file) so the scan can read it. `legacyKeys: true` (desktop screens written before the per-screen files) also lets
// un-prefixed en.json keys and computed keys through, until each screen moves to its own file.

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

/** `AddLead.tsx` as `add-lead`, `Terms.tsx` as `terms`: the name of the screen's own string file. */
export function ownFileName(file) {
  const stem = file.replace(/^.*[\\/]/, "").split(".")[0] ?? "";
  return stem
    .replace(/([a-z0-9])([A-Z])/g, "$1-$2")
    .replace(/([A-Z]+)([A-Z][a-z])/g, "$1-$2")
    .toLowerCase();
}

/**
 * @param {string} file name, for messages
 * @param {string} source
 * @param {{
 *   allowImport?: (specifier: string) => boolean,
 *   keys?: { surface: "client" | "admin", legacyKeys?: boolean },
 * }} [options]
 *   allowImport: also accept a relative import the caller has checked (a Phase 6 screen imports the shared parts one
 *   folder up, such as ../AgentFrame.tsx). Without it only `./File` is accepted, as for the screens in
 *   desktop/src/ss/screens.
 *   keys: also check every t() call and how t is imported (the strings rules at the top of this file).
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

  if (options.keys) {
    const { surface, legacyKeys = false } = options.keys;
    const own = `${surface}.${ownFileName(file)}.`;
    const common = `${surface}.common.`;
    const other = surface === "client" ? "admin." : "client.";
    // t must come into the file as plain `t` and be called by that name: an alias would hide the call from this scan.
    for (const m of text.matchAll(/import\s+(type\s+)?([^"';]*?)\s*from\s*["']@signal-story\/i18n["']/g)) {
      if (m[1] === undefined && /^\{\s*t\s*\}$/.test(m[2].trim())) continue;
      add(
        "i18n-import",
        m.index,
        `import ${m[2].trim()} from "@signal-story/i18n": a screen imports exactly { t }, under that name`,
      );
    }
    for (const m of text.matchAll(/\{[^{}]*\bt\s*:\s*[\w$]+[^{}]*\}\s*=/g))
      add("i18n-import", m.index, "t renamed by destructuring: call it as t");
    for (const m of text.matchAll(/=\s*(?:[\w$]+\s*\.\s*)*t\s*(?=[;,)\n]|$)/g))
      add("i18n-import", m.index, "t assigned to another name: call it as t");
    // Every call named t: t(, t (, t?.(, i18n.t(, a.b.t(. (The lookbehind keeps format( and split( out.)
    for (const m of text.matchAll(/(?<![\w$])t\s*(?:\?\.\s*)?\(\s*(["'`])?/g)) {
      const quote = m[1];
      if (quote === undefined) {
        if (!legacyKeys)
          add(
            "literal-key",
            m.index,
            `t() needs a literal key so the scan can check it belongs to ${own}* or ${common}*`,
          );
        continue;
      }
      const rest = text.slice(m.index + m[0].length);
      const end = quote === "`" ? rest.search(/`|\$\{/) : rest.indexOf(quote);
      const key = end < 0 ? rest : rest.slice(0, end);
      if (key.startsWith(own) || key.startsWith(common)) continue;
      const legacy = !/^(?:client|admin)\./.test(key);
      if (legacyKeys && legacy) continue;
      const why = key.startsWith(other)
        ? `${other}* is the other surface's strings`
        : legacy
          ? "the global en.json is not for screens"
          : "another screen's strings";
      add(
        "foreign-key",
        m.index,
        `t("${key}"): ${why}. ${file} reads ${own}* and ${common}* only`,
      );
    }
  }
  return found;
}
