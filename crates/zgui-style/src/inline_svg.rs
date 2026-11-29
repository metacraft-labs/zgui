//! The SVG document of a `vector` element whose drawing is written as child elements, composed
//! from their attributes and their computed paint properties.
//!
//! The cascade lives here, so the document is built here. Each element of the drawing is written
//! out with its own attributes, and each SVG paint property the cascade gave it is written as an
//! attribute too, replacing the presentation attribute of the same name: a presentation attribute
//! is an author declaration of specificity zero (SVG 2 §6.6), so any rule that matched the element
//! wins over it. The properties arrive as the custom properties
//! [`svg_paint`](zgui_dom::side::svg_paint) rewrites them to.
//!
//! A paint property inherits (SVG 2 §13). The document the parser reads does the inheriting from
//! one element to the next, so a property is written on an element only where its value differs
//! from the one its parent element computed: that is where a rule declared it. Where the values
//! are equal the property is inherited, and an element's own presentation attribute then keeps
//! its place, as inheritance gives way to it in a browser. On the `vector` itself every paint
//! property that has a value is written, because it may have come from an ancestor outside the
//! drawing.
//!
//! `currentColor` is written as it is. The drawing's parser makes it the colour the `vector`
//! element is painted with, so a change of `color` repaints the drawing without composing it again.

use zgui_dom::side::svg_paint::{PAINT_PROPERTIES, PREFIX, ROOT, is_part};
use zgui_dom::{Document, NodeIndex};

/// The attributes the document never carries: they style the element in the page, and the
/// drawing is styled through the computed values instead.
const SKIPPED: [&str; 4] = ["class", "style", "id", "xmlns"];

/// The SVG document `vector` draws, or nothing when it has no element children to compose one
/// from.
///
/// `vector` names a `vector` element. A drawing given as a document property and no child
/// elements is left to that property.
pub fn compose(document: &Document, vector: NodeIndex) -> Option<String> {
    let node = document.node(vector);
    if node.record().local_name().as_str() != ROOT {
        return None;
    }
    node.first_element_child_handle()?;
    let mut out = String::with_capacity(256);
    write(document, vector, None, &mut out);
    Some(out)
}

/// The computed text of each paint property of `node`, in [`PAINT_PROPERTIES`] order.
fn paint_of(document: &Document, node: NodeIndex) -> [Option<String>; PAINT_PROPERTIES.len()] {
    let style = document.node(node).primary_style();
    core::array::from_fn(|at| {
        let style = style.as_ref()?;
        let name = format!("{}{}", &PREFIX[2..], PAINT_PROPERTIES[at]);
        zgui_css::values::custom::text(style, &name).map(|text| text.trim().to_owned())
    })
}

/// Appends the markup of `node` and of the parts under it. `parent` is the paint its parent
/// element computed, or nothing for the `vector`.
fn write(
    document: &Document,
    index: NodeIndex,
    parent: Option<&[Option<String>; PAINT_PROPERTIES.len()]>,
    out: &mut String,
) {
    let node = document.node(index);
    let root = parent.is_none();
    let tag = if root {
        "svg"
    } else {
        node.record().local_name().as_str()
    };
    let paint = paint_of(document, index);
    out.push('<');
    out.push_str(tag);
    if root {
        out.push_str(" xmlns=\"http://www.w3.org/2000/svg\"");
    }
    let declared = |at: usize| match (&paint[at], parent) {
        (Some(value), None) => Some(value),
        (Some(value), Some(parent)) if parent[at].as_ref() != Some(value) => Some(value),
        _ => None,
    };
    for attr in node.attrs() {
        let name = attr.name.as_str();
        if SKIPPED.contains(&name) {
            continue;
        }
        if let Some(at) = PAINT_PROPERTIES.iter().position(|p| *p == name)
            && declared(at).is_some()
        {
            continue;
        }
        attribute(name, attr.value.as_str(), out);
    }
    for (at, name) in PAINT_PROPERTIES.iter().enumerate() {
        if let Some(value) = declared(at) {
            attribute(name, value, out);
        }
    }
    out.push('>');
    let mut child = node.first_element_child_handle();
    while let Some(here) = child {
        if is_part(here.record().local_name().as_str()) {
            write(document, here.index(), Some(&paint), out);
        }
        child = here.next_element_sibling();
    }
    out.push_str("</");
    out.push_str(tag);
    out.push('>');
}

/// Appends ` name="value"`, with the value escaped for a double-quoted attribute.
fn attribute(name: &str, value: &str, out: &mut String) {
    out.push(' ');
    out.push_str(name);
    out.push_str("=\"");
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' => out.push_str("&quot;"),
            other => out.push(other),
        }
    }
    out.push('"');
}
