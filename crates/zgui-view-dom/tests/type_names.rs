//! An element created through the view seam with a type name is matched by it, on both paths.
//!
//! A consumer writing HTML creates a `button` as a zgui `control` through
//! `Dom::create_typed_element`, or through a template node carrying `type_name`. Either way type
//! selectors see `button` (Selectors 4 §5.1: a type selector matches the element's name in its
//! document language), and the element's classes and attributes come with it.
//!
//! No mocks: the real backend over a real document, and the real style engine.

mod support;

use std::sync::Arc;

use zgui_css::values::color;
use zgui_geom::CssPx;
use zgui_interned::{AttrName, ClassName, ElementName};
use zgui_style::{SheetOrigin, SheetSource, StyleEngine, Viewport};
use zgui_text::FixedMetrics;
use zgui_view::{Dom, NodeId, TemplateNode, TreeTemplate};

use crate::support::Window;

/// The colour `node` was styled with.
fn colour(window: &Window, node: NodeId) -> [u8; 3] {
    let index = window.backend.index_of(node);
    let document = window.document.borrow();
    let style = document
        .node(index)
        .primary_style()
        .expect("the element was styled");
    let [r, g, b, _] = color::to_color(color::current(&style)).to_premultiplied_srgb();
    [
        (r * 255.0).round() as u8,
        (g * 255.0).round() as u8,
        (b * 255.0).round() as u8,
    ]
}

/// Restyles `window`'s document against `css`, and holds the engine and the sheet.
fn styled(window: &Window, css: &str) -> (StyleEngine, zgui_style::SheetHandle) {
    let mut engine = {
        let document = window.document.borrow();
        StyleEngine::new(
            &document,
            Arc::new(FixedMetrics::new()),
            Viewport::new(CssPx(800.0), CssPx(600.0)),
        )
    };
    let handle = {
        let document = window.document.borrow();
        let (handle, diagnostics) =
            engine.add_sheet(&document, SheetOrigin::Author, SheetSource::Text(css));
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        handle
    };
    {
        let mut document = window.document.borrow_mut();
        engine.restyle(&mut document, None);
    }
    (engine, handle)
}

const CSS: &str = "button.go { color: rgb(1, 2, 3) }\n\
                   button[data-kind=\"stop\"] { color: rgb(4, 5, 6) }\n\
                   control { color: rgb(9, 9, 9) }\n";

#[test]
fn a_typed_element_created_one_call_at_a_time_is_matched_by_its_type_name() {
    let window = Window::open();
    let dom = &window.backend;
    let go = dom.create_typed_element(ElementName::new("control"), ElementName::new("button"));
    dom.set_classes(go, &[ClassName::new("go")]);
    dom.insert(window.root, go, None);
    let stop = dom.create_typed_element(ElementName::new("control"), ElementName::new("button"));
    dom.set_attribute(stop, AttrName::new("data-kind"), Some("stop"));
    dom.insert(window.root, stop, None);
    let native = dom.create_element(ElementName::new("control"));
    dom.insert(window.root, native, None);

    let _engine = styled(&window, CSS);
    assert_eq!(colour(&window, go), [1, 2, 3], "`button.go` matches");
    assert_eq!(
        colour(&window, stop),
        [4, 5, 6],
        "and an attribute selector on `button`"
    );
    assert_eq!(
        colour(&window, native),
        [9, 9, 9],
        "a native control is still a `control`"
    );
}

#[test]
fn a_typed_element_built_from_a_template_is_matched_by_its_type_name_and_keeps_its_attributes() {
    let window = Window::open();
    let dom = &window.backend;
    let mut row = TemplateNode::element(None, ElementName::new("div"));
    row.classes = vec![ClassName::new("row")];
    let mut go = TemplateNode::element(Some(0), ElementName::new("control"));
    go.type_name = Some(ElementName::new("button"));
    go.classes = vec![ClassName::new("go")];
    let mut stop = TemplateNode::element(Some(0), ElementName::new("control"));
    stop.type_name = Some(ElementName::new("button"));
    stop.attributes = vec![(AttrName::new("data-kind"), String::from("stop"))];
    let native = TemplateNode::element(Some(0), ElementName::new("control"));
    let nodes = dom.create_tree(&TreeTemplate {
        nodes: vec![row, go, stop, native],
    });
    dom.insert(window.root, nodes[0], None);
    assert_eq!(
        dom.attribute(nodes[2], AttrName::new("data-kind"))
            .as_deref(),
        Some("stop"),
        "the template's attribute reached the element"
    );

    let _engine = styled(&window, CSS);
    assert_eq!(colour(&window, nodes[1]), [1, 2, 3]);
    assert_eq!(colour(&window, nodes[2]), [4, 5, 6]);
    assert_eq!(colour(&window, nodes[3]), [9, 9, 9]);
}
