//! The allow-lists the checker enforces on html and svg, in one place.
//!
//! The Designer prompt (P3-T05) mirrors these tables: what is not named here
//! blocks with `html_not_allowed`. Names are lower case, as the tokenizer
//! lowers every element and attribute name.

/// Elements the subset refuses outright.
pub const BANNED_ELEMENTS: &[&str] = &[
    "plaintext",
    "xmp",
    "noembed",
    "noframes",
    "noscript",
    "iframe",
    "frame",
    "frameset",
    "object",
    "embed",
    "applet",
    "base",
    "math",
    "template",
    "textarea",
    "form",
    "input",
    "script",
];

/// The only html elements a page may use (`<svg>` and what is inside it is
/// judged by [`SVG_ELEMENTS`]). Any other element blocks. Elements that are
/// listed because they are inert here: `button` and `label` (no form, no
/// script, so they only look like controls), `map` and `area` (local links
/// only), `details` and `summary`.
pub const HTML_ELEMENTS: &[&str] = &[
    // The document.
    "html",
    "head",
    "body",
    "meta",
    "title",
    "link",
    "style",
    // Sections and text blocks.
    "header",
    "nav",
    "main",
    "section",
    "article",
    "aside",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "p",
    "div",
    "address",
    "blockquote",
    "pre",
    "figure",
    "figcaption",
    "hr",
    // Lists.
    "ul",
    "ol",
    "li",
    "dl",
    "dt",
    "dd",
    // Inline text.
    "a",
    "span",
    "strong",
    "em",
    "b",
    "i",
    "u",
    "s",
    "small",
    "mark",
    "sub",
    "sup",
    "br",
    "wbr",
    "abbr",
    "cite",
    "code",
    "kbd",
    "samp",
    "var",
    "dfn",
    "q",
    "bdi",
    "bdo",
    "time",
    "data",
    // Images.
    "img",
    "picture",
    "source",
    "map",
    "area",
    // Tables.
    "table",
    "thead",
    "tbody",
    "tfoot",
    "tr",
    "th",
    "td",
    "caption",
    "colgroup",
    "col",
    // Inert widgets.
    "details",
    "summary",
    "button",
    "label",
];

/// The only elements allowed inside `<svg>` (`use` is left out on purpose: a
/// chain of `use` elements is an exponential fan-out for the browser).
pub const SVG_ELEMENTS: &[&str] = &[
    "svg",
    "g",
    "path",
    "circle",
    "rect",
    "line",
    "polyline",
    "polygon",
    "ellipse",
    "defs",
    "lineargradient",
    "radialgradient",
    "stop",
    "clippath",
    "mask",
    "symbol",
];

/// Attributes any element may carry. `aria-*` and `data-*` are allowed too
/// (see [`GLOBAL_ATTRIBUTE_PREFIXES`]). `style` is judged as css.
pub const GLOBAL_ATTRIBUTES: &[&str] = &[
    "id",
    "class",
    "style",
    "lang",
    "dir",
    "title",
    "hidden",
    "tabindex",
    "role",
    "translate",
];

/// Attribute name prefixes any element may carry.
pub const GLOBAL_ATTRIBUTE_PREFIXES: &[&str] = &["aria-", "data-"];

/// Extra attributes per html element, besides the global ones. An element that
/// is not listed (and is not banned) may carry only the global attributes.
pub const HTML_ATTRIBUTES: &[(&str, &[&str])] = &[
    (
        "meta",
        &["charset", "name", "content", "http-equiv", "media"],
    ),
    ("link", &["rel", "href", "type", "media", "sizes"]),
    ("style", &["media", "type"]),
    ("a", &["href", "target", "rel", "hreflang", "type"]),
    ("area", &["href", "alt", "coords", "shape", "target", "rel"]),
    ("map", &["name"]),
    (
        "img",
        &[
            "src",
            "srcset",
            "sizes",
            "alt",
            "width",
            "height",
            "loading",
            "decoding",
            "fetchpriority",
            "usemap",
            "ismap",
        ],
    ),
    (
        "source",
        &["srcset", "sizes", "media", "type", "width", "height"],
    ),
    ("td", &["colspan", "rowspan", "headers", "scope", "abbr"]),
    ("th", &["colspan", "rowspan", "headers", "scope", "abbr"]),
    ("col", &["span"]),
    ("colgroup", &["span"]),
    ("ol", &["start", "type", "reversed"]),
    ("li", &["value"]),
    ("blockquote", &["cite"]),
    ("q", &["cite"]),
    ("time", &["datetime"]),
    ("data", &["value"]),
    ("details", &["open"]),
    ("button", &["type", "name", "value", "disabled"]),
    ("label", &["for"]),
];

/// Attributes an svg element may carry besides the global ones: geometry and
/// presentation. There is no `href` and no `xlink:href` on any svg element, so
/// no gradient or pattern can be chained to another.
pub const SVG_ATTRIBUTES: &[&str] = &[
    "xmlns",
    "xmlns:xlink",
    "xml:lang",
    "xml:space",
    "version",
    "viewbox",
    "preserveaspectratio",
    "width",
    "height",
    "focusable",
    "x",
    "y",
    "x1",
    "y1",
    "x2",
    "y2",
    "cx",
    "cy",
    "r",
    "rx",
    "ry",
    "fx",
    "fy",
    "d",
    "points",
    "transform",
    "pathlength",
    "fill",
    "fill-opacity",
    "fill-rule",
    "stroke",
    "stroke-width",
    "stroke-opacity",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "opacity",
    "color",
    "display",
    "visibility",
    "clip-path",
    "clip-rule",
    "clippathunits",
    "mask",
    "maskunits",
    "maskcontentunits",
    "offset",
    "stop-color",
    "stop-opacity",
    "gradientunits",
    "gradienttransform",
    "spreadmethod",
];

/// Attributes that load or send something, or that Chrome's ad and measurement
/// features read. They are refused on every element, even where an unknown
/// attribute would be refused anyway; this list only names them in the finding.
pub const REFUSED_ATTRIBUTES: &[&str] = &[
    "ping",
    "attributionsrc",
    "browsingtopics",
    "sharedstoragewritable",
    "adauctionheaders",
    "privatetoken",
    "background",
    "poster",
    "action",
    "formaction",
    "srcdoc",
    "manifest",
    "xlink:href",
];

/// Css at-rules a stylesheet may use. `@import` and every other at-rule block.
pub const CSS_AT_RULES: &[&str] = &["media", "keyframes", "-webkit-keyframes", "font-face"];

/// Css properties that never pass, named so the finding can say why: they make
/// the browser do work the page size does not show (nested multicolumn layout
/// doubles per level, filters and blends re-rasterise every element, css masks
/// and clip paths chain like the svg ones).
pub const CSS_NEVER_PROPERTIES: &[&str] = &[
    "filter",
    "backdrop-filter",
    "mix-blend-mode",
    "clip-path",
    "columns",
    "mask",
    "stroke-dasharray",
    "stroke-dashoffset",
];

/// Css properties by group. A declaration whose property is on none of these
/// (and is not a custom property `--name`) blocks as `html_not_allowed`.
pub const CSS_PROPERTIES: &[&[&str]] = &[
    // Box model and layout.
    &[
        "display",
        "position",
        "top",
        "right",
        "bottom",
        "left",
        "inset",
        "inset-block",
        "inset-block-start",
        "inset-block-end",
        "inset-inline",
        "inset-inline-start",
        "inset-inline-end",
        "z-index",
        "float",
        "clear",
        "overflow",
        "overflow-x",
        "overflow-y",
        "visibility",
        "box-sizing",
        "width",
        "height",
        "min-width",
        "min-height",
        "max-width",
        "max-height",
        "aspect-ratio",
        "margin",
        "margin-top",
        "margin-right",
        "margin-bottom",
        "margin-left",
        "margin-block",
        "margin-block-start",
        "margin-block-end",
        "margin-inline",
        "margin-inline-start",
        "margin-inline-end",
        "padding",
        "padding-top",
        "padding-right",
        "padding-bottom",
        "padding-left",
        "padding-block",
        "padding-block-start",
        "padding-block-end",
        "padding-inline",
        "padding-inline-start",
        "padding-inline-end",
        "object-fit",
        "object-position",
        "vertical-align",
        "order",
        "cursor",
        "pointer-events",
        "user-select",
        "scroll-behavior",
        "scroll-margin-top",
        "scroll-padding-top",
        "table-layout",
        "caption-side",
        "empty-cells",
        "list-style",
        "list-style-type",
        "list-style-position",
        "content",
    ],
    // Flex and grid. `gap` sets both gaps; `column-gap` is allowed, `columns`
    // and every other `column-*` property is not.
    &[
        "flex",
        "flex-basis",
        "flex-direction",
        "flex-flow",
        "flex-grow",
        "flex-shrink",
        "flex-wrap",
        "align-content",
        "align-items",
        "align-self",
        "justify-content",
        "justify-items",
        "justify-self",
        "place-content",
        "place-items",
        "place-self",
        "gap",
        "row-gap",
        "grid-gap",
        "grid-row-gap",
        "grid",
        "grid-area",
        "grid-auto-columns",
        "grid-auto-flow",
        "grid-auto-rows",
        "grid-column",
        "grid-column-end",
        "grid-column-start",
        "grid-row",
        "grid-row-end",
        "grid-row-start",
        "grid-template",
        "grid-template-areas",
        "grid-template-columns",
        "grid-template-rows",
    ],
    // Typography. `src`, `font-display` and `unicode-range` are the
    // descriptors of an `@font-face`.
    &[
        "font",
        "font-family",
        "font-size",
        "font-style",
        "font-weight",
        "font-variant",
        "font-display",
        "src",
        "unicode-range",
        "letter-spacing",
        "line-height",
        "word-spacing",
        "text-align",
        "text-decoration",
        "text-decoration-color",
        "text-decoration-line",
        "text-decoration-style",
        "text-decoration-thickness",
        "text-underline-offset",
        "text-transform",
        "text-indent",
        "text-overflow",
        "text-shadow",
        "white-space",
        "word-break",
        "overflow-wrap",
        "word-wrap",
        "hyphens",
        "direction",
        "text-size-adjust",
        "-webkit-text-size-adjust",
        "-webkit-font-smoothing",
        "-moz-osx-font-smoothing",
    ],
    // Colour and background (an image is a `url()` or a gradient; `url()` is
    // judged on its own).
    &[
        "color",
        "opacity",
        "accent-color",
        "background",
        "background-attachment",
        "background-clip",
        "background-color",
        "background-image",
        "background-origin",
        "background-position",
        "background-position-x",
        "background-position-y",
        "background-repeat",
        "background-size",
        "fill",
        "fill-opacity",
        "stroke",
        "stroke-width",
        "stroke-linecap",
        "stroke-linejoin",
        "stroke-opacity",
    ],
    // Border, outline and shadow (`box-shadow` and `text-shadow`: at most 4 layers).
    &[
        "border",
        "border-top",
        "border-right",
        "border-bottom",
        "border-left",
        "border-color",
        "border-style",
        "border-width",
        "border-top-color",
        "border-right-color",
        "border-bottom-color",
        "border-left-color",
        "border-top-style",
        "border-right-style",
        "border-bottom-style",
        "border-left-style",
        "border-top-width",
        "border-right-width",
        "border-bottom-width",
        "border-left-width",
        "border-radius",
        "border-top-left-radius",
        "border-top-right-radius",
        "border-bottom-left-radius",
        "border-bottom-right-radius",
        "border-collapse",
        "border-spacing",
        "outline",
        "outline-color",
        "outline-offset",
        "outline-style",
        "outline-width",
        "box-shadow",
    ],
    // Movement.
    &[
        "transform",
        "transform-origin",
        "translate",
        "rotate",
        "scale",
        "transition",
        "transition-delay",
        "transition-duration",
        "transition-property",
        "transition-timing-function",
        "animation",
        "animation-delay",
        "animation-direction",
        "animation-duration",
        "animation-fill-mode",
        "animation-iteration-count",
        "animation-name",
        "animation-play-state",
        "animation-timing-function",
    ],
    // Added by R90b: gap between columns (not `columns`), line clamping, text
    // wrapping, logical sizes and borders, scroll snapping.
    &[
        "column-gap",
        "grid-column-gap",
        "-webkit-line-clamp",
        "line-clamp",
        "-webkit-box-orient",
        "text-wrap",
        "font-variant-numeric",
        "inline-size",
        "block-size",
        "min-inline-size",
        "min-block-size",
        "max-inline-size",
        "max-block-size",
        "scroll-snap-type",
        "scroll-snap-align",
        "scroll-snap-stop",
        "border-inline",
        "border-block",
        "border-inline-start",
        "border-inline-end",
        "border-block-start",
        "border-block-end",
        "border-inline-color",
        "border-inline-style",
        "border-inline-width",
        "border-block-color",
        "border-block-style",
        "border-block-width",
        "border-inline-start-color",
        "border-inline-start-style",
        "border-inline-start-width",
        "border-inline-end-color",
        "border-inline-end-style",
        "border-inline-end-width",
        "border-block-start-color",
        "border-block-start-style",
        "border-block-start-width",
        "border-block-end-color",
        "border-block-end-style",
        "border-block-end-width",
        "border-start-start-radius",
        "border-start-end-radius",
        "border-end-start-radius",
        "border-end-end-radius",
    ],
];

/// Longest `font-family` value, in bytes.
pub const CSS_FONT_FAMILY_BYTES: usize = 200;
/// Most names in one `font-family` value.
pub const CSS_FONT_FAMILY_NAMES: usize = 8;
/// Most distinct font family names (generic keywords not counted) in a bundle.
pub const CSS_FAMILIES_PER_BUNDLE: usize = 16;
/// Most `@font-face` rules in a bundle.
pub const CSS_FONT_FACES_PER_BUNDLE: usize = 16;
/// Longest `content` value, in bytes.
pub const CSS_CONTENT_BYTES: usize = 64;
/// Most `<link rel=stylesheet>` elements on one page.
pub const PAGE_STYLESHEET_LINKS: usize = 8;
/// Most css text one page may use, in bytes: its own style elements and style
/// attributes, plus every css file it links, each counted once.
pub const CSS_PAGE_BYTES: usize = 200_000;
/// Most css text the checker reads in a whole bundle (every style element,
/// style attribute and css file together), in bytes. Past it, css is not read.
pub const CSS_BUNDLE_BYTES: usize = 1024 * 1024;
/// Largest blur or spread of a `box-shadow` or `text-shadow` layer, in px.
pub const CSS_SHADOW_PX: f64 = 64.0;
/// Most nested `(`, `[` and rule blocks css may hold.
pub const CSS_NESTING: usize = 32;

/// One megapixel (2^20 pixels, so a 4096 x 4096 image is exactly 16).
pub const MEGAPIXEL: u64 = 1024 * 1024;
/// Most pixels one image may have: 16 megapixels.
pub const IMAGE_MAX_PIXELS: u64 = 16 * MEGAPIXEL;
/// Most pixels the images of one page may have, each counted once per use:
/// 60 megapixels.
pub const PAGE_MAX_PIXELS: u64 = 60 * MEGAPIXEL;
/// Most uses of svg files on one page, all svg files together: each `img src`,
/// `srcset` entry, svg `image` and icon link counts once. An svg file may not be
/// used from css `url()` at all.
pub const SVG_USES_PER_PAGE: usize = 20;
/// Most elements one page may hold.
pub const PAGE_ELEMENTS: usize = 5_000;
/// Most visible text one page may hold, in bytes after character references
/// are decoded (white space is not counted).
pub const PAGE_TEXT_BYTES: usize = 100_000;

/// The properties a `transition` or `transition-property` may name (or
/// `none`): movement, opacity and paint-only colour changes. `all` and every
/// other property (anything that moves layout) is refused.
pub const CSS_TRANSITION_PROPERTIES: &[&str] = &[
    "transform",
    "opacity",
    "color",
    "background-color",
    "border-color",
    "border-top-color",
    "border-right-color",
    "border-bottom-color",
    "border-left-color",
    "outline-color",
    "text-decoration-color",
    "fill",
    "stroke",
    "none",
];

/// Most layers a `box-shadow` or `text-shadow` may have.
pub const CSS_SHADOW_LAYERS: usize = 4;

/// May a declaration use the css property `name` (any case)? A custom property
/// `--name` is allowed (it cannot sit in a `url()`: every url argument is a
/// plain path).
#[must_use]
pub fn css_property_allowed(name: &str) -> bool {
    use std::collections::HashSet;
    use std::sync::OnceLock;
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    if name.len() > 64 {
        return false;
    }
    if let Some(custom) = name.strip_prefix("--") {
        return !custom.is_empty()
            && custom
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'));
    }
    let set = SET.get_or_init(|| {
        CSS_PROPERTIES
            .iter()
            .flat_map(|g| g.iter().copied())
            .collect()
    });
    if name.bytes().any(|c| c.is_ascii_uppercase()) {
        set.contains(name.to_ascii_lowercase().as_str())
    } else {
        set.contains(name)
    }
}

/// Is `name` (any case) on the never list: `filter`, `backdrop-filter`,
/// `mix-blend-mode`, `clip-path`, `columns`, `stroke-dasharray`,
/// `stroke-dashoffset` and any `column-*` (but `column-gap`) or `mask*`
/// property?
#[must_use]
pub fn css_property_never(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    let n = n.trim_start_matches("-webkit-").trim_start_matches("-moz-");
    CSS_NEVER_PROPERTIES.contains(&n)
        || (n.starts_with("column-") && n != "column-gap")
        || n.starts_with("mask-")
}

/// Is `name` a global attribute?
fn is_global(name: &str) -> bool {
    GLOBAL_ATTRIBUTES.contains(&name)
        || GLOBAL_ATTRIBUTE_PREFIXES
            .iter()
            .any(|p| name.len() > p.len() && name.starts_with(p))
}

/// The extra attributes of the html element `element` (empty when it has none).
#[must_use]
pub fn element_attributes(element: &str) -> &'static [&'static str] {
    HTML_ATTRIBUTES
        .iter()
        .find(|(e, _)| *e == element)
        .map_or(&[], |(_, attrs)| attrs)
}

/// May the html element `element` carry the attribute `name`?
///
/// `in_svg` is true for every element inside an svg (and the svg element
/// itself). Event handlers (`on*`) are never allowed; the caller names them
/// separately.
#[must_use]
pub fn attribute_allowed(element: &str, name: &str, in_svg: bool) -> bool {
    attribute_allowed_in(element_attributes(element), name, in_svg)
}

/// Like [`attribute_allowed`], with the element's extra attributes looked up
/// once by the caller (a tag with many attributes asks for each of them).
pub(crate) fn attribute_allowed_in(extra: &[&str], name: &str, in_svg: bool) -> bool {
    if name.starts_with("on") {
        return false;
    }
    if is_global(name) {
        return true;
    }
    if in_svg {
        return SVG_ATTRIBUTES.contains(&name);
    }
    extra.contains(&name)
}

/// Is `name` one of the attributes named in [`REFUSED_ATTRIBUTES`]?
#[must_use]
pub fn attribute_refused(name: &str) -> bool {
    REFUSED_ATTRIBUTES.contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globals_elements_and_svg_are_told_apart() {
        assert!(attribute_allowed("div", "class", false));
        assert!(attribute_allowed("div", "aria-label", false));
        assert!(attribute_allowed("div", "data-x", false));
        assert!(!attribute_allowed("div", "aria-", false));
        assert!(!attribute_allowed("div", "data-", false));
        assert!(!attribute_allowed("div", "href", false));
        assert!(attribute_allowed("a", "href", false));
        assert!(!attribute_allowed("a", "src", false));
        assert!(attribute_allowed("img", "srcset", false));
        assert!(!attribute_allowed("img", "ping", false));
        assert!(!attribute_allowed("a", "ping", false));
        assert!(!attribute_allowed("a", "onclick", false));
        assert!(!attribute_allowed("video", "poster", false));
        assert!(!attribute_allowed("div", "attributionsrc", false));
        assert!(attribute_allowed("path", "d", true));
        assert!(!attribute_allowed("path", "href", true));
        assert!(!attribute_allowed("lineargradient", "xlink:href", true));
        assert!(!attribute_allowed("lineargradient", "href", true));
        assert!(!attribute_allowed("pattern", "href", true));
        assert!(!attribute_allowed("path", "filter", true));
        assert!(!attribute_allowed("div", "xlink:href", false));
    }

    #[test]
    fn every_element_with_attributes_is_an_allowed_element() {
        for (e, _) in HTML_ATTRIBUTES {
            assert!(HTML_ELEMENTS.contains(e), "{e}");
        }
        for e in BANNED_ELEMENTS {
            assert!(!HTML_ELEMENTS.contains(e), "{e}");
        }
        assert!(!HTML_ELEMENTS.contains(&"svg"));
    }

    #[test]
    fn css_properties() {
        for ok in [
            "color",
            "COLOR",
            "Background-Color",
            "--accent",
            "--a-b_1",
            "gap",
            "box-shadow",
            "grid-template-columns",
            "column-gap",
            "COLUMN-GAP",
            "line-clamp",
            "-webkit-line-clamp",
            "text-wrap",
            "font-variant-numeric",
            "inline-size",
            "max-block-size",
            "scroll-snap-type",
            "border-inline-start-width",
            "border-end-end-radius",
        ] {
            assert!(css_property_allowed(ok), "{ok}");
        }
        for bad in [
            "filter",
            "backdrop-filter",
            "columns",
            "column-count",
            "column-width",
            "column-fill",
            "stroke-dasharray",
            "stroke-dashoffset",
            "mix-blend-mode",
            "mask",
            "mask-image",
            "-webkit-mask-image",
            "clip-path",
            "-webkit-backdrop-filter",
            "-webkit-box-shadow",
            "foo",
            "",
            "--",
            "--a b",
            "--a:b",
            "background-blend-mode",
            "all",
            "perspective",
        ] {
            assert!(!css_property_allowed(bad), "{bad}");
        }
        for never in [
            "filter",
            "FILTER",
            "backdrop-filter",
            "-webkit-backdrop-filter",
            "columns",
            "column-count",
            "stroke-dasharray",
            "stroke-dashoffset",
            "mask",
            "mask-image",
            "-webkit-mask-image",
            "clip-path",
            "mix-blend-mode",
        ] {
            assert!(css_property_never(never), "{never}");
        }
        assert!(!css_property_never("color"));
        assert!(!css_property_never("column-gap"));
        // Nothing on the list is also on the never list.
        for group in CSS_PROPERTIES {
            for p in *group {
                assert!(!css_property_never(p), "{p}");
                assert_eq!(*p, p.to_ascii_lowercase());
            }
        }
    }

    #[test]
    fn every_listed_name_is_lower_case() {
        let mut all: Vec<&str> = Vec::new();
        all.extend(HTML_ELEMENTS);
        all.extend(BANNED_ELEMENTS);
        all.extend(SVG_ELEMENTS);
        all.extend(GLOBAL_ATTRIBUTES);
        all.extend(SVG_ATTRIBUTES);
        all.extend(REFUSED_ATTRIBUTES);
        for (e, attrs) in HTML_ATTRIBUTES {
            all.push(e);
            all.extend(*attrs);
        }
        for n in all {
            assert_eq!(n, n.to_ascii_lowercase(), "{n}");
        }
    }
}
