//! The SVG document of a `vector` drawn from child elements, composed from the cascade.
//!
//! Every expectation was measured in headless Chromium 147.0.7727.137 on the equivalent inline
//! `<svg>`, with `getComputedStyle` on the child element and by reading the pixels of a
//! screenshot. In SVG 2 the paint properties are CSS properties (§13 "Painting") and a
//! presentation attribute is an author declaration of specificity zero (§6.6), so:
//!
//! | case | Chromium computes |
//! |---|---|
//! | `#a line { stroke: rgb(255, 0, 0) }`, no attribute | `stroke: rgb(255, 0, 0)` |
//! | `#b path { fill: rgb(0, 0, 255) }` | `fill: rgb(0, 0, 255)` |
//! | `#c path { fill: rgb(0, 128, 0) }` over `fill="rgb(255,0,0)"` | `fill: rgb(0, 128, 0)` |
//! | `#d line { stroke-width: 4 }` over `stroke-width="0.5"` | `stroke-width: 4px` |
//! | `#e { stroke: rgb(255, 0, 255) }` on the `svg` | the `line` inherits `rgb(255, 0, 255)` |
//! | `#f g { fill: rgb(0, 255, 255) }` | the `path` in the `g` inherits `rgb(0, 255, 255)` |
//! | `#h { color: rgb(255, 128, 0) } #h path { fill: currentColor }` | `fill: rgb(255, 128, 0)` |
//! | `#j { stroke: rgb(255, 0, 255) }` and `stroke="rgb(0, 0, 255)"` on the `line` | `rgb(0, 0, 255)`: the attribute beats inheritance |
//! | `#k line { stroke: rgb(0, 0, 255) }` and `style="stroke: rgb(0, 128, 0)"` | `rgb(0, 128, 0)`: the style attribute beats the rule |

#[path = "support/mod.rs"]
mod support;

use support::Harness;
use zgui_dom::NodeIndex;
use zgui_interned::AttrName;
use zgui_vocab::SharedString;

/// Sets attribute `name` of `node` to `value`.
fn set(harness: &mut Harness, node: NodeIndex, name: &str, value: &str) {
    harness.edit(|edit| {
        edit.set_attribute(node, AttrName::new(name), Some(SharedString::from(value)));
    });
}

/// A `vector` with the id `id` holding one element `part` with `attributes`, and the vector.
fn drawing(harness: &mut Harness, id: &str, part: &str, attributes: &[(&str, &str)]) -> NodeIndex {
    let vector = harness.append(harness.root, "vector");
    harness.edit(|edit| edit.set_id(vector, Some(zgui_interned::Ident::new(id))));
    set(harness, vector, "viewBox", "0 0 10 10");
    let child = harness.append(vector, part);
    for (name, value) in attributes {
        set(harness, child, name, value);
    }
    vector
}

/// The composed document of `vector`.
fn composed(harness: &Harness, vector: NodeIndex) -> String {
    zgui_style::inline_svg::compose(&harness.document, vector).expect("the vector has parts")
}

#[test]
fn a_rule_paints_a_part_and_wins_over_its_presentation_attribute() {
    let mut harness = Harness::new();
    harness.add_author(
        "#a line { stroke: rgb(255, 0, 0) }
         #c path { fill: rgb(0, 128, 0) }
         #d line { stroke-width: 4 }",
    );
    let line = [("x1", "0"), ("y1", "5"), ("x2", "10"), ("y2", "5")];
    let a = drawing(&mut harness, "a", "line", &line);
    let c = drawing(
        &mut harness,
        "c",
        "path",
        &[("d", "M0 0H10V10H0Z"), ("fill", "rgb(255,0,0)")],
    );
    let d = drawing(
        &mut harness,
        "d",
        "line",
        &[
            line[0],
            line[1],
            line[2],
            line[3],
            ("stroke", "red"),
            ("stroke-width", "0.5"),
        ],
    );
    harness.frame();

    assert_eq!(
        composed(&harness, a),
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\">\
         <line x1=\"0\" y1=\"5\" x2=\"10\" y2=\"5\" stroke=\"rgb(255, 0, 0)\"></line></svg>"
    );
    let c = composed(&harness, c);
    assert!(c.contains("fill=\"rgb(0, 128, 0)\""), "{c}");
    assert!(
        !c.contains("rgb(255,0,0)"),
        "the attribute gives way to the rule: {c}"
    );
    let d = composed(&harness, d);
    assert!(
        d.contains("stroke-width=\"4\"") && !d.contains("0.5"),
        "{d}"
    );
    assert!(
        d.contains("stroke=\"red\""),
        "an attribute no rule overrides stays: {d}"
    );
}

#[test]
fn a_paint_property_inherits_from_the_vector_and_from_a_group() {
    let mut harness = Harness::new();
    harness.add_author(
        "#e { stroke: rgb(255, 0, 255) }
         #f g { fill: rgb(0, 255, 255) }
         #h { color: rgb(255, 128, 0) } #h path { fill: currentColor }",
    );
    let e = drawing(
        &mut harness,
        "e",
        "line",
        &[("x2", "10"), ("stroke", "blue")],
    );
    let f = drawing(&mut harness, "f", "g", &[]);
    let g = harness
        .document
        .node(f)
        .first_element_child_handle()
        .unwrap()
        .index();
    let path = harness.append(g, "path");
    set(&mut harness, path, "d", "M0 0H10V10H0Z");
    let h = drawing(&mut harness, "h", "path", &[("d", "M0 0H10V10H0Z")]);
    harness.frame();

    let e = composed(&harness, e);
    assert!(e.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\" stroke=\"rgb(255, 0, 255)\">"), "{e}");
    // The line inherits the value and its own attribute keeps its place, as in a browser, where a
    // presentation attribute beats an inherited value.
    assert!(e.contains("<line x2=\"10\" stroke=\"blue\">"), "{e}");
    let f = composed(&harness, f);
    assert!(
        f.contains("<g fill=\"rgb(0, 255, 255)\"><path d=\"M0 0H10V10H0Z\"></path></g>"),
        "{f}"
    );
    let h = composed(&harness, h);
    assert!(h.contains("fill=\"currentColor\""), "{h}");
}

#[test]
fn a_style_attribute_on_a_part_wins_over_a_rule() {
    let mut harness = Harness::new();
    harness.add_author("#k line { stroke: rgb(0, 0, 255) }");
    let k = drawing(&mut harness, "k", "line", &[("x2", "10")]);
    let line = harness
        .document
        .node(k)
        .first_element_child_handle()
        .unwrap()
        .index();
    harness.edit(|edit| edit.set_inline_style(line, Some("stroke: rgb(0, 128, 0)")));
    harness.frame();
    let k = composed(&harness, k);
    assert!(k.contains("stroke=\"rgb(0, 128, 0)\""), "{k}");
}

#[test]
fn a_vector_with_no_parts_and_an_element_outside_every_drawing_compose_nothing() {
    let mut harness = Harness::new();
    let vector = harness.append(harness.root, "vector");
    let other = harness.append(harness.root, "box");
    harness.frame();
    assert_eq!(
        zgui_style::inline_svg::compose(&harness.document, vector),
        None
    );
    assert_eq!(
        zgui_style::inline_svg::compose(&harness.document, other),
        None
    );
}
