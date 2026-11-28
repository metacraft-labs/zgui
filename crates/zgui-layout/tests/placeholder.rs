//! Where a field's and an editor's placeholder is laid out.
//!
//! A browser shows a placeholder where the value text would be: inside the element's padding, in
//! its content box. An `input` centres its one line vertically in that box, and a `textarea` starts
//! its text at the top.

mod support;

use support::find::with_class;
use support::{Element, Fixture, lay_out, measurer};
use zgui_interned::AttrName;
use zgui_layout::{BoxKey, LayoutStore, PseudoKind};
use zgui_vocab::SharedString;

/// The border box `(x, y, width, height)` of `key`, relative to its parent box.
fn rect(store: &LayoutStore, key: BoxKey) -> (f32, f32, f32, f32) {
    let border = store.layout_of(key).expect("laid out").border_box();
    (
        border.origin.x.0,
        border.origin.y.0,
        border.size.width.0,
        border.size.height.0,
    )
}

/// The generated box the element with `class` shows its placeholder in, with the placeholder set.
fn placeholder_box(name: &'static str, css: &str) -> (LayoutStore, BoxKey, BoxKey) {
    let mut fixture = Fixture::new(
        Element::new("root").children(vec![Element::new(name).classes(&["f"])]),
        css,
    );
    let field = with_class(&fixture, "f");
    fixture.edit_and_restyle(|edit| {
        edit.set_attribute(
            field,
            AttrName::new("placeholder"),
            Some(SharedString::from("Find event")),
        );
    });
    let mut store = fixture.box_tree();
    lay_out(&mut store, &mut measurer(), 800.0, 600.0);
    let key = fixture.document.store().key_of(field);
    let field_box = store.boxes_of(key)[0];
    let generated = store
        .node(field_box)
        .paint_children
        .iter()
        .copied()
        .find(|child| store.node(*child).pseudo == Some(PseudoKind::Before))
        .expect("the field generated no placeholder box");
    (store, field_box, generated)
}

/// The text the placeholder box places, the box that resolves it to lines, and that box's
/// position relative to the placeholder box.
fn text_of(store: &LayoutStore, key: BoxKey) -> (String, BoxKey, (f32, f32)) {
    let mut text = None;
    let mut root = None;
    let mut stack = vec![(key, (0.0, 0.0))];
    while let Some((at, offset)) = stack.pop() {
        if let Some(run) = &store.node(at).text {
            text.get_or_insert_with(|| run.to_string());
        }
        if root.is_none() && store.inline_resolution(at).is_some() {
            root = Some((at, offset));
        }
        for child in store.node(at).children.iter().copied() {
            let (x, y, _, _) = store
                .layout_of(child)
                .map(|layout| {
                    let border = layout.border_box();
                    (border.origin.x.0, border.origin.y.0, 0.0, 0.0)
                })
                .unwrap_or_default();
            stack.push((child, (offset.0 + x, offset.1 + y)));
        }
    }
    let (root, offset) = root.expect("nothing below the placeholder box resolved to lines");
    (
        text.expect("the placeholder box places no text"),
        root,
        offset,
    )
}

/// Where the first line of `root` starts, relative to the placeholder box, and its height.
fn first_line(store: &LayoutStore, root: BoxKey, offset: (f32, f32)) -> (f32, f32, f32) {
    let resolution = store.inline_resolution(root).expect("laid out");
    let line = &resolution.lines[0];
    let layout = store.layout_of(root).expect("laid out");
    let (border, content) = (layout.border_box().origin, layout.content_box().origin);
    let inset = (content.x.0 - border.x.0, content.y.0 - border.y.0);
    (
        offset.0 + inset.0 + line.offset,
        offset.1 + inset.1 + line.top,
        line.extents.above + line.extents.below,
    )
}

const FIELD: &str = "root { display: block }
     .f { display: block; width: 200px; height: 40px; padding: 4px 10px;
          border: 1px solid black; font-size: 16px; line-height: 20px }";

#[test]
fn a_field_placeholder_fills_the_content_box_and_is_centred_vertically() {
    let (store, field, generated) = placeholder_box("field", FIELD);
    // The field is border-box sized: 200 by 40, with a border of 1 and padding of 4 by 10.
    assert_eq!(rect(&store, field).2, 200.0);
    let (x, y, width, height) = rect(&store, generated);
    assert_eq!(
        (x, y, width, height),
        (1.0, 1.0, 198.0, 38.0),
        "the placeholder box does not cover the field's padding box"
    );
    let (text, root, offset) = text_of(&store, generated);
    assert_eq!(text, "Find event");
    // One 20px line in a 30px content box, which starts 4px down: 4 + (30 - 20) / 2.
    let (line_x, line_y, line_height) = first_line(&store, root, offset);
    assert_eq!(line_height, 20.0);
    assert_eq!(
        (line_x, line_y),
        (10.0, 9.0),
        "the placeholder line is not where an input's value text is"
    );
}

#[test]
fn an_editor_placeholder_starts_at_the_top_of_the_content_box() {
    let (store, _, generated) = placeholder_box(
        "editor",
        "root { display: block }
         .f { display: block; width: 200px; height: 80px; padding: 4px 10px;
              border: 1px solid black; font-size: 16px; line-height: 20px }",
    );
    let (x, y, width, _) = rect(&store, generated);
    assert_eq!((x, y, width), (1.0, 1.0, 198.0));
    let (text, root, offset) = text_of(&store, generated);
    assert_eq!(text, "Find event");
    assert_eq!(
        store.inline_resolution(root).expect("laid out").lines.len(),
        1
    );
    // The content box starts 4px down and 10px in, and the first line starts at its top.
    let (line_x, line_y, _) = first_line(&store, root, offset);
    assert_eq!(
        (line_x, line_y),
        (10.0, 4.0),
        "the first line does not start at the top of the content box"
    );
}
