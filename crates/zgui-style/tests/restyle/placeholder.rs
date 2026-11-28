//! The `::placeholder` of a field and an editor: its style, its text, and when it shows.

use zgui_dom::NodeIndex;
use zgui_interned::AttrName;
use zgui_vocab::SharedString;

use crate::support::{Harness, color};

/// A field under the root with `placeholder` set, styled once.
fn field(harness: &mut Harness, name: &str, placeholder: &str) -> NodeIndex {
    let node = harness.append(harness.root, name);
    harness.edit(|edit| {
        edit.set_attribute(
            node,
            AttrName::new("placeholder"),
            Some(SharedString::from(placeholder)),
        );
    });
    harness.frame();
    node
}

/// The text and the colour of the box the element's placeholder is shown in, if it shows one.
fn shown(harness: &Harness, node: NodeIndex) -> Option<(String, (u8, u8, u8))> {
    let style = harness.document.node(node).before_style()?;
    let style::values::generics::counters::Content::Items(items) = &style.get_counters().content
    else {
        return None;
    };
    let text = items
        .items
        .iter()
        .map(|item| match item {
            style::values::generics::counters::GenericContentItem::String(text) => text.to_string(),
            _ => String::new(),
        })
        .collect();
    let [r, g, b, _] = *style
        .get_inherited_text()
        .clone_color()
        .into_srgb_legacy()
        .raw_components();
    let rgb = |v: f32| (v * 255.0).round() as u8;
    Some((text, (rgb(r), rgb(g), rgb(b))))
}

#[test]
fn an_empty_field_shows_its_placeholder_in_dark_gray() {
    let mut harness = Harness::new();
    let node = field(&mut harness, "field", "Find event");
    assert_eq!(
        shown(&harness, node),
        Some(("Find event".to_owned(), (0xa9, 0xa9, 0xa9)))
    );
}

#[test]
fn a_placeholder_rule_sets_the_colour_and_the_element_keeps_its_own() {
    let mut harness = Harness::new();
    harness
        .add_author("field { color: rgb(0, 0, 255) } field::placeholder { color: rgb(255, 0, 0) }");
    let node = field(&mut harness, "field", "Search");
    assert_eq!(
        shown(&harness, node),
        Some(("Search".to_owned(), (255, 0, 0)))
    );
    assert_eq!(color(&harness, node), (0, 0, 255));
}

#[test]
fn placeholder_shown_matches_while_the_placeholder_shows() {
    let mut harness = Harness::new();
    harness.add_author(
        "field { background-color: rgb(0, 0, 0) }
         field:placeholder-shown { background-color: rgb(0, 128, 0) }",
    );
    let node = field(&mut harness, "field", "Search");
    assert_eq!(crate::support::background(&harness, node), (0, 128, 0));

    let text = harness.append_text(node, "x");
    harness.frame();
    assert_eq!(crate::support::background(&harness, node), (0, 0, 0));
    harness.edit(|edit| edit.set_text(text, ""));
    harness.frame();
    assert_eq!(crate::support::background(&harness, node), (0, 128, 0));
}

#[test]
fn typing_hides_the_placeholder_and_clearing_shows_it_again() {
    // No rule names `:placeholder-shown`, so nothing but the placeholder itself restyles the field.
    let mut harness = Harness::new();
    let node = field(&mut harness, "editor", "Notes");
    assert!(shown(&harness, node).is_some());

    let text = harness.append_text(node, "");
    harness.frame();
    assert!(shown(&harness, node).is_some(), "an empty text node hid it");

    harness.edit(|edit| edit.set_text(text, "a"));
    harness.frame();
    assert_eq!(shown(&harness, node), None, "typing did not hide it");

    harness.edit(|edit| edit.set_text(text, ""));
    harness.frame();
    assert!(shown(&harness, node).is_some(), "clearing did not show it");

    harness.edit(|edit| {
        edit.set_attribute(
            node,
            AttrName::new("placeholder"),
            Some(SharedString::from("Other")),
        );
    });
    harness.frame();
    assert_eq!(
        shown(&harness, node).map(|(text, _)| text).as_deref(),
        Some("Other")
    );
}

#[test]
fn an_element_that_is_not_a_field_shows_no_placeholder_and_keeps_its_before() {
    let mut harness = Harness::new();
    harness.add_author("box::before { content: \"b\" }");
    let node = field(&mut harness, "box", "Search");
    assert_eq!(
        shown(&harness, node).map(|(text, _)| text).as_deref(),
        Some("b")
    );
}

#[test]
fn a_rule_on_the_webkit_spelling_styles_the_placeholder() {
    let mut harness = Harness::new();
    harness.add_author("field::-webkit-input-placeholder { color: rgb(0, 255, 0) }");
    let node = field(&mut harness, "field", "Search");
    assert_eq!(
        shown(&harness, node).map(|(_, colour)| colour),
        Some((0, 255, 0))
    );
}

/// A field created as an HTML `input`, as a consumer that writes HTML creates it, with `placeholder`
/// set.
fn input(harness: &mut Harness, placeholder: &str) -> NodeIndex {
    let root = harness.root;
    let node = harness.edit(|edit| {
        let node = edit.create_typed_element(
            zgui_interned::ElementName::new("field"),
            zgui_interned::ElementName::new("input"),
        );
        edit.set_attribute(
            node,
            AttrName::new("placeholder"),
            Some(SharedString::from(placeholder)),
        );
        edit.insert_before(root, node, None);
        node
    });
    harness.frame();
    node
}

#[test]
fn an_empty_input_with_a_placeholder_does_not_match_not_placeholder_shown() {
    // The rule a sheet written for the web uses to mark an input that holds a value. An input that
    // shows its placeholder must not take it.
    let mut harness = Harness::new();
    harness.add_author(
        "input { background-color: rgb(0, 0, 0) }
         input:not(:placeholder-shown):not(:disabled) { background-color: rgb(99, 102, 241) }",
    );
    let node = input(&mut harness, "Find event");
    assert_eq!(crate::support::background(&harness, node), (0, 0, 0));

    let text = harness.append_text(node, "x");
    harness.frame();
    assert_eq!(
        crate::support::background(&harness, node),
        (99, 102, 241),
        "an input that holds a value does not match the rule"
    );
    harness.edit(|edit| edit.set_text(text, ""));
    harness.frame();
    assert_eq!(crate::support::background(&harness, node), (0, 0, 0));
}

#[test]
fn an_input_placeholder_takes_the_rules_written_for_input() {
    let mut harness = Harness::new();
    let node = input(&mut harness, "Search");
    assert_eq!(
        shown(&harness, node),
        Some(("Search".to_owned(), (0xa9, 0xa9, 0xa9))),
        "an input does not show its placeholder in dark gray"
    );

    let mut harness = Harness::new();
    harness.add_author("input::placeholder { color: rgb(255, 0, 0) }");
    let node = input(&mut harness, "Search");
    assert_eq!(
        shown(&harness, node).map(|(_, colour)| colour),
        Some((255, 0, 0))
    );
}
