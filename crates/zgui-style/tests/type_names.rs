//! An element created with a type name is matched by that name, not by its element name.
//!
//! A consumer that writes HTML creates a `button` as a zgui `control`, an `input` as a `field`, a
//! `textarea` as an `editor`, an `img` as an `image` and an `svg` as a `vector`, so that each gets
//! zgui's behaviour; its style sheets were written for the web and say `button`, `input`, `img`.
//! Type selectors match the name the document language gave the element (Selectors 4 §5.1), so
//! the element is created with that as its type name: `button` matches it and `control` does not.
//! An element created without one is matched by its own name, as before.
//!
//! No mocks: a real document, the real cascade and the real style engine.

#[path = "support/mod.rs"]
mod support;

use support::{Harness, background, color};
use zgui_interned::ElementName;

/// The renamed HTML tags, each with the zgui element it is created as.
const RENAMED: [(&str, &str); 7] = [
    ("button", "control"),
    ("select", "control"),
    ("summary", "control"),
    ("input", "field"),
    ("textarea", "editor"),
    ("img", "image"),
    ("svg", "vector"),
];

/// Appends a `zgui` element under `parent` that type selectors match as `html`.
fn append_typed(
    harness: &mut Harness,
    parent: zgui_dom::NodeIndex,
    zgui: &str,
    html: &str,
) -> zgui_dom::NodeIndex {
    harness.edit(|edit| {
        let node = if zgui == "image" {
            edit.create_typed_replaced_element(ElementName::new(zgui), ElementName::new(html))
        } else {
            edit.create_typed_element(ElementName::new(zgui), ElementName::new(html))
        };
        edit.insert_before(parent, node, None);
        node
    })
}

#[test]
fn each_renamed_tag_is_matched_by_its_html_name_and_not_by_its_zgui_name() {
    for (html, zgui) in RENAMED {
        let mut harness = Harness::new();
        let root = harness.root;
        let typed = append_typed(&mut harness, root, zgui, html);
        harness.add_author(&format!(
            "{html} {{ color: rgb(1, 2, 3) }}\n{zgui} {{ background-color: rgb(9, 9, 9) }}\n"
        ));
        harness.frame();
        assert_eq!(
            color(&harness, typed),
            (1, 2, 3),
            "`{html}` matches the {zgui} created for it"
        );
        assert_ne!(
            background(&harness, typed),
            (9, 9, 9),
            "`{zgui}` does not match an element created as `{html}`"
        );
    }
}

#[test]
fn an_element_created_without_a_type_name_is_matched_by_its_own_name() {
    for (html, zgui) in RENAMED {
        let mut harness = Harness::new();
        let native = harness.append(harness.root, zgui);
        harness.add_author(&format!(
            "{zgui} {{ color: rgb(1, 2, 3) }}\n{html} {{ background-color: rgb(9, 9, 9) }}\n"
        ));
        harness.frame();
        assert_eq!(
            color(&harness, native),
            (1, 2, 3),
            "a native `{zgui}` keeps its own name"
        );
        assert_ne!(
            background(&harness, native),
            (9, 9, 9),
            "and `{html}` does not match it"
        );
    }
}

#[test]
fn a_type_name_is_what_descendant_and_of_type_selectors_see() {
    // The descendant combinator goes through the ancestor filter, which is keyed by the same name,
    // and `:nth-of-type` counts siblings by it: two buttons and a native control between them make
    // the second button the second of its type.
    let mut harness = Harness::new();
    let toolbar = harness.append(harness.root, "div");
    let first = append_typed(&mut harness, toolbar, "control", "button");
    let native = harness.append(toolbar, "control");
    let second = append_typed(&mut harness, toolbar, "control", "button");
    harness.add_author(
        "div button { color: rgb(1, 2, 3) }\n\
         button:nth-of-type(2) { background-color: rgb(4, 5, 6) }\n",
    );
    harness.frame();
    assert_eq!(color(&harness, first), (1, 2, 3));
    assert_eq!(color(&harness, second), (1, 2, 3));
    assert_ne!(
        color(&harness, native),
        (1, 2, 3),
        "the native control is no `button`"
    );
    assert_eq!(background(&harness, second), (4, 5, 6));
    assert_ne!(background(&harness, first), (4, 5, 6));
}
