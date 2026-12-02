//! Reading a node's children back through the node-tree seam.
//!
//! A caller that drives the document from outside the view layer keeps no tree of its own. It asks
//! the document for a node's first child and for the sibling after a node, and the answers follow
//! every insert, move and detach.

use std::cell::RefCell;
use std::rc::Rc;

use zgui_dom::Document;
use zgui_interned::ElementName;
use zgui_view::{Dom, NodeId};
use zgui_view_dom::DocumentDom;

/// The children of `node`, read one step at a time through the seam.
fn walk(dom: &dyn Dom, node: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut next = dom.first_child(node);
    while let Some(child) = next {
        out.push(child);
        next = dom.next_sibling(child);
    }
    out
}

#[test]
fn the_seam_lists_children_in_order_through_inserts_moves_and_detaches() {
    let document = Rc::new(RefCell::new(Document::new()));
    let dom = DocumentDom::new(Rc::clone(&document));
    let list = dom.create_element(ElementName::new("column"));
    dom.insert(dom.root(list), list, None);
    assert_eq!(dom.first_child(list), None);

    let a = dom.create_element(ElementName::new("row"));
    let b = dom.create_text("b");
    let c = dom.create_element(ElementName::new("row"));
    dom.insert(list, a, None);
    dom.insert(list, c, None);
    dom.insert(list, b, Some(c));
    assert_eq!(walk(&dom, list), vec![a, b, c]);
    assert_eq!(walk(&dom, list), dom.children(list));

    // A move is an insert of a node already in the tree.
    dom.insert(list, c, Some(a));
    assert_eq!(walk(&dom, list), vec![c, a, b]);

    dom.detach(a);
    assert_eq!(walk(&dom, list), vec![c, b]);
    assert_eq!(dom.next_sibling(a), None, "a detached node has no siblings");

    // A node that has gone answers nothing, rather than panicking.
    dom.end_frame();
    assert!(!dom.is_live(a));
    assert_eq!(dom.first_child(a), None);
    assert_eq!(dom.next_sibling(a), None);
}

#[test]
fn a_view_root_has_no_sibling_among_the_window_roots() {
    let document = Rc::new(RefCell::new(Document::new()));
    let dom = DocumentDom::new(Rc::clone(&document));
    let probe = dom.create_element(ElementName::new("box"));
    let root = dom.root(probe);
    assert_eq!(dom.next_sibling(root), None);
}

#[test]
fn attributes_read_back_and_class_reads_the_class_list() {
    let document = Rc::new(RefCell::new(Document::new()));
    let dom = DocumentDom::new(Rc::clone(&document));
    let el = dom.create_element(ElementName::new("box"));
    dom.set_attribute(el, zgui_interned::AttrName::new("data-kind"), Some("info"));
    dom.set_classes(
        el,
        &[
            zgui_interned::ClassName::new("card"),
            zgui_interned::ClassName::new("wide"),
        ],
    );
    assert_eq!(
        dom.attribute(el, zgui_interned::AttrName::new("data-kind")),
        Some("info".to_owned())
    );
    assert_eq!(
        dom.attribute(el, zgui_interned::AttrName::new("class")),
        Some("card wide".to_owned())
    );
    assert_eq!(
        dom.attribute(el, zgui_interned::AttrName::new("missing")),
        None
    );
    dom.set_classes(el, &[]);
    assert_eq!(
        dom.attribute(el, zgui_interned::AttrName::new("class")),
        None
    );
}

/// `style` reads back as a browser's attribute does: the text it was written with, until one
/// declaration is written alone; from then on the declarations, serialized. Expected values are
/// what Chromium 143's `getAttribute("style")` answers for the same writes.
#[test]
fn the_style_attribute_reads_back_as_written_until_a_declaration_is_written_alone() {
    let document = Rc::new(RefCell::new(Document::new()));
    let dom = DocumentDom::new(Rc::clone(&document));
    let el = dom.create_element(ElementName::new("box"));
    let style = zgui_interned::AttrName::new("style");
    assert_eq!(dom.attribute(el, style), None);

    dom.set_attribute(el, style, Some("position: absolute; left: 0"));
    assert_eq!(
        dom.attribute(el, style).as_deref(),
        Some("position: absolute; left: 0")
    );

    dom.set_style_text(el, Some("visibility: hidden"));
    assert_eq!(
        dom.attribute(el, style).as_deref(),
        Some("visibility: hidden")
    );

    dom.set_style_property(el, "width", Some("10px"));
    assert_eq!(
        dom.attribute(el, style).as_deref(),
        Some("visibility: hidden; width: 10px;")
    );

    dom.set_attribute(el, style, None);
    assert_eq!(dom.attribute(el, style), None);
}

/// A template's shared style reads back as its literal; one declaration written over it, and the
/// attribute is the declarations serialized: the rewritten property in its place, the new one
/// after, as Chromium serializes them.
#[test]
fn a_templates_style_and_one_declaration_over_it_read_back_in_chromiums_order() {
    let document = Rc::new(RefCell::new(Document::new()));
    let dom = DocumentDom::new(Rc::clone(&document));
    let el = dom.create_element(ElementName::new("box"));
    let style = zgui_interned::AttrName::new("style");
    let shared = zgui_view::StyleId::new("display: flex; color: red; width: 10px");
    dom.set_style(el, Some(&shared));
    assert_eq!(
        dom.attribute(el, style).as_deref(),
        Some("display: flex; color: red; width: 10px")
    );
    dom.set_style_property(el, "color", Some("blue"));
    dom.set_style_property(el, "height", Some("5px"));
    assert_eq!(
        dom.attribute(el, style).as_deref(),
        Some("display: flex; color: blue; width: 10px; height: 5px;")
    );
}
