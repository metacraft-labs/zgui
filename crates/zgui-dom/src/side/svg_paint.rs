//! Inline SVG: a `vector` element whose drawing is written as child elements, and the SVG paint
//! properties a style sheet sets on them.
//!
//! A view can build an icon the way a browser's DOM does: a `vector` element (an `<svg>`) with
//! `path`, `line`, `g` and other SVG elements under it. Their attributes are the drawing, and a
//! style sheet can paint them: in SVG 2, `fill`, `stroke`, `stroke-width` and the other paint
//! properties are CSS properties (SVG 2 §13 "Painting"), and a presentation attribute such as
//! `stroke="red"` is a declaration of author origin with specificity zero (SVG 2 §6.6 "Presentation
//! attributes"), so any matching rule wins over it, and the properties inherit.
//!
//! The style engine in this build drops the SVG paint properties when it parses a sheet. So every
//! declaration of one is rewritten before parsing into a custom property of the same name under
//! [`PREFIX`]: `stroke: #e8e8e8` becomes `--zgui-svg-stroke: #e8e8e8`. A custom property cascades
//! and inherits like the property it stands for. The drawing is then composed from the elements'
//! attributes and these computed values; see `zgui_style::inline_svg`.
//!
//! This module holds what the document needs for that: the rewrite, which element names are part
//! of a drawing, and which `vector` element a change inside one belongs to.

use std::borrow::Cow;

use crate::arena::document::Document;
use crate::id::node_key::NodeIndex;

/// The prefix of the custom property each SVG paint property is carried in.
pub const PREFIX: &str = "--zgui-svg-";

/// The SVG paint properties a sheet may set on the elements of a drawing (SVG 2 §13).
pub const PAINT_PROPERTIES: [&str; 11] = [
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
];

/// The element names that are part of a drawing written as child elements.
const PARTS: [&str; 20] = [
    "g",
    "path",
    "line",
    "circle",
    "ellipse",
    "rect",
    "polyline",
    "polygon",
    "defs",
    "use",
    "symbol",
    "clipPath",
    "clippath",
    "mask",
    "linearGradient",
    "lineargradient",
    "radialGradient",
    "radialgradient",
    "stop",
    "title",
];

/// The element name a drawing's root goes by.
pub const ROOT: &str = "vector";

/// Whether an element called `name` is part of a drawing when it is inside a `vector`.
pub fn is_part(name: &str) -> bool {
    PARTS.contains(&name)
}

/// The `vector` element at or above `node` whose drawing `node` is part of, if any.
///
/// The walk stops at the first element that is neither a part nor a `vector`, so asking costs
/// nothing for an element outside every drawing.
pub fn drawing_root(document: &Document, node: NodeIndex) -> Option<NodeIndex> {
    let mut at = Some(document.node(node));
    while let Some(here) = at {
        if !here.kind().in_element_chain() {
            return None;
        }
        let name = here.record().local_name().as_str();
        if name == ROOT {
            return Some(here.index());
        }
        if !is_part(name) {
            return None;
        }
        at = here.parent_node_handle();
    }
    None
}

/// `css`, a style sheet, with every SVG paint property declaration rewritten to its custom
/// property. Borrows `css` unchanged when it names none.
pub fn rewrite_sheet(css: &str) -> Cow<'_, str> {
    rewrite(css, false)
}

/// `css`, a declaration list such as a `style` attribute, with every SVG paint property
/// declaration rewritten to its custom property. Borrows `css` unchanged when it names none.
pub fn rewrite_declarations(css: &str) -> Cow<'_, str> {
    rewrite(css, true)
}

/// The rewrite, starting inside a declaration list when `in_declarations`.
///
/// A declaration name is an identifier at the start of a declaration: after `{` or `;` outside
/// parentheses, strings and comments, with only white space and comments before it, followed by a
/// colon. Only such a name is rewritten, so a selector, a value or a string that happens to spell
/// `fill` is left as it is.
fn rewrite(css: &str, in_declarations: bool) -> Cow<'_, str> {
    let bytes = css.as_bytes();
    let mut out = String::with_capacity(css.len() + 64);
    let mut copied = 0;
    let mut at = 0;
    let mut start = in_declarations;
    let mut parens = 0usize;
    while at < bytes.len() {
        match bytes[at] {
            b'/' if bytes.get(at + 1) == Some(&b'*') => {
                at = css[at + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |end| at + 2 + end + 2);
                continue;
            }
            quote @ (b'"' | b'\'') => {
                start = false;
                at += 1;
                while at < bytes.len() && bytes[at] != quote {
                    at += if bytes[at] == b'\\' { 2 } else { 1 };
                }
                at += 1;
                continue;
            }
            b'(' => {
                parens += 1;
                start = false;
            }
            b')' => {
                parens = parens.saturating_sub(1);
                start = false;
            }
            b'{' | b';' if parens == 0 => start = true,
            b'}' => start = true,
            b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' => {}
            byte if start && (byte.is_ascii_alphabetic() || byte == b'-') => {
                let end = at
                    + css[at..]
                        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
                        .unwrap_or(css.len() - at);
                let name = &css[at..end];
                let colon = css[end..].trim_start().starts_with(':');
                if colon
                    && PAINT_PROPERTIES
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case(name))
                {
                    out.push_str(&css[copied..at]);
                    out.push_str(PREFIX);
                    out.push_str(&name.to_ascii_lowercase());
                    copied = end;
                }
                start = false;
                at = end;
                continue;
            }
            _ => start = false,
        }
        at += 1;
    }
    if copied == 0 {
        return Cow::Borrowed(css);
    }
    out.push_str(&css[copied..]);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::{rewrite_declarations, rewrite_sheet};

    #[test]
    fn a_paint_property_declaration_becomes_its_custom_property() {
        assert_eq!(
            rewrite_sheet(".calltrace-view line { stroke: #e8e8e8; stroke-width:4 !important }"),
            ".calltrace-view line { --zgui-svg-stroke: #e8e8e8; --zgui-svg-stroke-width:4 !important }"
        );
        assert_eq!(
            rewrite_sheet("@media (min-width: 1px) { svg path { FILL: red } }"),
            "@media (min-width: 1px) { svg path { --zgui-svg-fill: red } }"
        );
        assert_eq!(
            rewrite_declarations("stroke: red; color: blue"),
            "--zgui-svg-stroke: red; color: blue"
        );
    }

    #[test]
    fn a_selector_a_value_a_string_or_a_comment_that_spells_one_is_left_alone() {
        for css in [
            ".fill { color: red }",
            "a { background: url(data:image/svg+xml;utf8,<svg fill='red'/>) }",
            "a { content: \"stroke: red\" }",
            "a { /* stroke: red */ color: red }",
            "a { --zgui-fill: red; font-family: stroke }",
        ] {
            assert_eq!(rewrite_sheet(css), css, "{css}");
        }
    }
}
