//! A `vector` whose drawing is written as child elements is painted by the style sheet's SVG paint
//! rules, and drawn again when a rule, an attribute or a part changes.
//!
//! CodeTracer's Call Trace guide lines are `<svg><line x1 y1 x2 y2 stroke-width="0.5"/></svg>`
//! whose colour comes only from `.calltrace-view line { stroke: … }`. In SVG 2 the paint
//! properties are CSS properties (§13) and a presentation attribute has specificity zero (§6.6):
//! headless Chromium 147.0.7727.137 computes `stroke: rgb(255, 0, 0)` for such a line and draws a
//! 2-device-pixel band for `stroke-width="0.5"` in a 40 px box with `viewBox="0 0 10 10"`. A
//! line with no stroke paints nothing.
//!
//! What is asserted is the document the frame composes for the `vector`: its SVG paint properties
//! come from the cascade, and every change composes it again. Where the composed drawing lands on
//! the screen is asserted in pixels by `zgui`'s `inline_svg_pixels` test. A display-list rectangle
//! is the wrong instrument for that: once a drawing has changed a few times it may be composited
//! through a cached layer covering its whole box, so a rectangle in the list does not say where
//! the line is.

mod support;

use zgui_interned::{AttrName, ClassName, ElementName};
use zgui_view::{BuildCx, Dom, IntoView, View};

const CSS: &str = "root { display: block; width: 400px; height: 300px }
                   column { display: block }
                   vector { display: block; width: 40px; height: 40px }
                   .calltrace-view line { stroke: rgb(255, 0, 0) }";

/// The SVG document the frame composed for `vector`, if it composed one.
fn document_of(
    harness: &zgui_platform_headless::Harness<zgui_runtime::Runtime>,
    vector: zgui_view::NodeId,
) -> Option<String> {
    let window = &harness.app().windows()[0];
    let index = window.dom().index_of(vector);
    let document = window.document().borrow();
    let store = document.store();
    zgui_dom::side::drawing::document_text(store, store.key_of(index)).map(|text| text.to_string())
}

#[test]
fn a_rule_strokes_a_line_part_and_a_change_to_the_rule_or_the_part_draws_again() {
    let mut harness = support::app(CSS, |cx: &mut BuildCx<'_>| {
        Box::new(zgui_elements::column().class("root").into_view().build(cx))
    });
    harness.settle(8);
    let dom = std::rc::Rc::clone(harness.app().windows()[0].dom());
    let root = dom.root_node();
    let view = dom.create_element(ElementName::new("column"));
    dom.set_classes(view, &[ClassName::new("calltrace-view")]);
    let vector = dom.create_element(ElementName::new("vector"));
    dom.set_attribute(vector, AttrName::new("viewBox"), Some("0 0 10 10"));
    let line = dom.create_element(ElementName::new("line"));
    for (name, value) in [
        ("x1", "0"),
        ("y1", "5"),
        ("x2", "10"),
        ("y2", "5"),
        ("stroke-width", "0.5"),
    ] {
        dom.set_attribute(line, AttrName::new(name), Some(value));
    }
    dom.insert(vector, line, None);
    dom.insert(view, vector, None);
    dom.insert(root, view, None);
    harness.settle(8);

    assert!(
        document_of(&harness, vector)
            .is_some_and(|text| text.contains("stroke=\"rgb(255, 0, 0)\"")),
        "{:?}",
        document_of(&harness, vector)
    );

    // Out of the rule's reach, the line has no stroke and draws nothing.
    dom.set_classes(view, &[]);
    harness.settle(8);
    assert!(
        document_of(&harness, vector).is_some_and(|text| !text.contains("stroke=")),
        "{:?}",
        document_of(&harness, vector)
    );

    // A presentation attribute alone strokes it again, and moving the line composes it again.
    dom.set_attribute(line, AttrName::new("stroke"), Some("blue"));
    harness.settle(8);
    for (name, value) in [("y1", "1"), ("y2", "1")] {
        dom.set_attribute(line, AttrName::new(name), Some(value));
    }
    harness.settle(8);
    assert!(
        document_of(&harness, vector)
            .is_some_and(|text| text.contains("y1=\"1\"") && text.contains("stroke=\"blue\"")),
        "{:?}",
        document_of(&harness, vector)
    );

    // Removing the last part takes the composed document away, so nothing is drawn.
    dom.detach(line);
    harness.settle(8);
    assert_eq!(document_of(&harness, vector), None);
}
