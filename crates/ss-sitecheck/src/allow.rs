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
/// presentation. `href` and `xlink:href` are allowed only on the gradients,
/// with a local `#id` (see [`SVG_HREF_ELEMENTS`]).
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
    "stroke-dasharray",
    "stroke-dashoffset",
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

/// The svg elements whose `href` / `xlink:href` may name a local `#id`.
pub const SVG_HREF_ELEMENTS: &[&str] = &["lineargradient", "radialgradient"];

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
];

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
    attribute_allowed_in(element_attributes(element), element, name, in_svg)
}

/// Like [`attribute_allowed`], with the element's extra attributes looked up
/// once by the caller (a tag with many attributes asks for each of them).
pub(crate) fn attribute_allowed_in(
    extra: &[&str],
    element: &str,
    name: &str,
    in_svg: bool,
) -> bool {
    if name.starts_with("on") {
        return false;
    }
    if is_global(name) {
        return true;
    }
    if in_svg {
        if matches!(name, "href" | "xlink:href") {
            return SVG_HREF_ELEMENTS.contains(&element);
        }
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
        assert!(attribute_allowed("lineargradient", "xlink:href", true));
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
