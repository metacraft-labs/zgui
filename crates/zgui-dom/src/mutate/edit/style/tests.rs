//! What an element's own declarations do to the block and to the engine's hint.

use style::invalidation::element::restyle_hints::RestyleHint;
use zgui_interned::{CustomPropertyName, ElementName};

use crate::arena::document::Document;
use crate::id::node_key::NodeIndex;
use crate::mutate::filter::EverythingMatters;
use crate::node::kind::NodeKind;

/// A document with one element, styled once so a hint has somewhere to land.
fn one() -> (Document, NodeIndex) {
    let mut document = Document::new();
    let root = document.append(
        document.document_index(),
        NodeKind::Element,
        ElementName::new("root"),
    );
    document.node(root).establish_style_data();
    (document, root)
}

/// How many declarations `node` carries of its own.
fn declarations(document: &Document, node: NodeIndex) -> usize {
    let key = document.store().key_of(node);
    let guard = document.store().lock().read();
    document
        .store()
        .columns()
        .inline_style
        .get(key)
        .and_then(Option::as_ref)
        .map_or(0, |block| block.read_with(&guard).len())
}

/// The hint the element is carrying.
fn hint(document: &Document, node: NodeIndex) -> RestyleHint {
    document
        .node(node)
        .borrow_style_data()
        .expect("the element has data")
        .hint
}

#[test]
fn inline_style_text_replaces_the_whole_block_and_asks_for_a_cascade_only() {
    let (document, root) = one();
    document
        .edit(&EverythingMatters, |edit| {
            edit.set_inline_style(root, Some("color: red; display: flex"));
        })
        .expect("not poisoned");
    assert_eq!(declarations(&document, root), 2);
    assert!(hint(&document, root).contains(RestyleHint::RESTYLE_STYLE_ATTRIBUTE));
    assert!(!hint(&document, root).contains(RestyleHint::RESTYLE_SELF));

    document
        .edit(&EverythingMatters, |edit| {
            edit.set_inline_style(root, None);
        })
        .expect("not poisoned");
    assert_eq!(declarations(&document, root), 0);
}

#[test]
fn one_property_is_replaced_without_disturbing_the_others() {
    let (document, root) = one();
    document
        .edit(&EverythingMatters, |edit| {
            assert!(edit.set_style_property(root, "color", Some("red")));
            assert!(edit.set_style_property(root, "display", Some("flex")));
            assert!(edit.set_style_property(root, "color", Some("blue")));
        })
        .expect("not poisoned");
    assert_eq!(declarations(&document, root), 2);

    document
        .edit(&EverythingMatters, |edit| {
            assert!(edit.set_style_property(root, "color", None));
        })
        .expect("not poisoned");
    assert_eq!(declarations(&document, root), 1);
}

/// The whole point of the return value: `vector { marker-start: … }` has to be reportable, and a
/// property gated to another engine is not a property this build has.
#[test]
fn a_property_this_build_does_not_have_is_refused_rather_than_dropped_silently() {
    let (document, root) = one();
    document
        .edit(&EverythingMatters, |edit| {
            assert!(!edit.set_style_property(root, "marker-start", Some("none")));
            assert!(!edit.set_style_property(root, "paint-order", Some("stroke")));
            assert!(!edit.set_style_property(root, "colour", Some("red")));
            assert!(!edit.set_style_property(root, "color", Some("not-a-colour")));
        })
        .expect("not poisoned");
    assert_eq!(declarations(&document, root), 0);
}

#[test]
fn a_custom_property_re_cascades_the_element_and_tells_nothing_below() {
    let (document, root) = one();
    document
        .edit(&EverythingMatters, |edit| {
            assert!(edit.set_custom_property(
                root,
                CustomPropertyName::new("zgui-fill"),
                Some("red")
            ));
        })
        .expect("not poisoned");
    assert_eq!(declarations(&document, root), 1);
    assert!(hint(&document, root).contains(RestyleHint::RESTYLE_STYLE_ATTRIBUTE));
    assert!(
        !hint(&document, root).contains(RestyleHint::RECASCADE_DESCENDANTS),
        "the traversal hands the new map down by name; a blanket recascade is what it replaces"
    );
}

#[test]
fn writing_the_same_declaration_twice_asks_the_engine_for_nothing_the_second_time() {
    let (document, root) = one();
    document
        .edit(&EverythingMatters, |edit| {
            edit.set_style_property(root, "color", None);
        })
        .expect("not poisoned");
    assert!(
        hint(&document, root).is_empty(),
        "removing a declaration that was never there is not a change"
    );
}

/// `getAttribute("style")`: what the element declares of its own, serialized, whichever way it
/// was written.
#[test]
fn the_style_attribute_reads_back_every_way_the_block_is_written() {
    let (document, root) = one();
    assert_eq!(document.store().style_attribute(root), None);

    document
        .edit(&EverythingMatters, |edit| {
            edit.set_inline_style(
                root,
                Some("position: absolute; visibility: hidden; pointer-events: none"),
            );
        })
        .expect("not poisoned");
    assert_eq!(
        document.store().style_attribute(root).as_deref(),
        Some("position: absolute; visibility: hidden; pointer-events: none;")
    );

    document
        .edit(&EverythingMatters, |edit| {
            assert!(edit.set_style_property(root, "visibility", Some("visible")));
            assert!(edit.set_style_property(root, "position", None));
        })
        .expect("not poisoned");
    assert_eq!(
        document.store().style_attribute(root).as_deref(),
        Some("visibility: visible; pointer-events: none;")
    );

    let block = document
        .edit(&EverythingMatters, |edit| {
            edit.parse_style_block("display: flex; color: red")
        })
        .expect("not poisoned");
    document
        .edit(&EverythingMatters, |edit| {
            edit.set_inline_style_block(root, Some(block));
        })
        .expect("not poisoned");
    assert_eq!(
        document.store().style_attribute(root).as_deref(),
        Some("display: flex; color: red;")
    );

    document
        .edit(&EverythingMatters, |edit| {
            edit.set_inline_style(root, None);
        })
        .expect("not poisoned");
    assert_eq!(document.store().style_attribute(root), None);
}

/// A paint-only value after the first is held beside the block; the attribute shows it in the
/// declaration's place, as a browser's would after `element.style.backgroundColor = …`.
#[test]
fn a_held_paint_value_reads_back_in_its_declarations_place() {
    let (document, root) = one();
    document
        .edit(&EverythingMatters, |edit| {
            edit.set_inline_style(root, Some("display: block"));
            assert!(edit.set_paint(root, "background-color", Some("red")));
            assert!(edit.set_paint(root, "background-color", Some("rgb(0, 128, 255)")));
            assert!(edit.set_paint(root, "opacity", Some("0.5")));
            assert!(edit.set_paint(root, "opacity", Some("0.25")));
        })
        .expect("not poisoned");
    assert_eq!(
        document.store().style_attribute(root).as_deref(),
        Some("display: block; background-color: rgb(0, 128, 255); opacity: 0.25;")
    );
}

/// One declaration written over a block keeps its place when the block already declares it and
/// is appended when it does not, as the CSSOM's `setProperty` writes it: the attribute reads back
/// in the order Chromium shows.
#[test]
fn a_rewritten_declaration_keeps_its_place_and_a_new_one_is_appended() {
    let (document, root) = one();
    let block = document
        .edit(&EverythingMatters, |edit| {
            edit.parse_style_block("display: flex; color: red; width: 10px")
        })
        .expect("not poisoned");
    document
        .edit(&EverythingMatters, |edit| {
            edit.set_inline_style_block(root, Some(block));
            assert!(edit.set_style_property(root, "color", Some("blue")));
            assert!(edit.set_style_property(root, "height", Some("5px")));
        })
        .expect("not poisoned");
    assert_eq!(
        document.store().style_attribute(root).as_deref(),
        Some("display: flex; color: blue; width: 10px; height: 5px;")
    );
}

/// A shorthand written over one of its longhands, and a longhand over its shorthand, read back as
/// Chromium 143 answers `getAttribute("style")` after the same `setProperty`.
#[test]
fn a_shorthand_over_its_longhand_and_a_longhand_over_its_shorthand_read_back_as_chromium() {
    let (document, root) = one();
    document
        .edit(&EverythingMatters, |edit| {
            edit.set_inline_style(root, Some("margin: 0; margin-left: 5px"));
            assert!(edit.set_style_property(root, "margin", Some("2px")));
        })
        .expect("not poisoned");
    assert_eq!(
        document.store().style_attribute(root).as_deref(),
        Some("margin: 2px;")
    );

    document
        .edit(&EverythingMatters, |edit| {
            edit.set_inline_style(root, Some("margin-left: 5px; margin: 0"));
            assert!(edit.set_style_property(root, "margin-left", Some("7px")));
        })
        .expect("not poisoned");
    assert_eq!(
        document.store().style_attribute(root).as_deref(),
        Some("margin: 0px 0px 0px 7px;")
    );
}

/// The text a whole-text write kept is forgotten once one declaration is written alone, and only
/// then: a declaration that does not parse leaves it.
#[test]
fn the_kept_style_text_is_forgotten_once_a_declaration_is_written_alone() {
    let (document, root) = one();
    let kept = |document: &Document| {
        document
            .node(root)
            .attrs()
            .find(|attr| attr.name.as_str() == "style")
            .map(|attr| attr.value.as_str().to_owned())
    };
    document
        .edit(&EverythingMatters, |edit| {
            edit.set_inline_style(root, Some("left: 0"));
        })
        .expect("not poisoned");
    assert_eq!(kept(&document).as_deref(), Some("left: 0"));
    document
        .edit(&EverythingMatters, |edit| {
            assert!(!edit.set_style_property(root, "left", Some("not-a-length")));
        })
        .expect("not poisoned");
    assert_eq!(kept(&document).as_deref(), Some("left: 0"));
    document
        .edit(&EverythingMatters, |edit| {
            assert!(edit.set_style_property(root, "top", Some("1px")));
        })
        .expect("not poisoned");
    assert_eq!(kept(&document), None);
    assert_eq!(
        document.store().style_attribute(root).as_deref(),
        Some("left: 0px; top: 1px;")
    );
}

/// An SVG paint property is gated to another engine too, and is carried as the custom property an
/// inline SVG's drawing is composed from (`side::svg_paint`), so writing one lands.
#[test]
fn an_svg_paint_property_lands_as_the_custom_property_it_travels_in() {
    let (document, root) = one();
    document
        .edit(&EverythingMatters, |edit| {
            assert!(edit.set_style_property(root, "fill", Some("red")));
            assert!(edit.set_style_property(root, "Stroke-Width", Some("2px")));
        })
        .expect("not poisoned");
    assert_eq!(declarations(&document, root), 2);
}
