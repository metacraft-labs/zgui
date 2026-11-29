//! The boxes a host answers for an element, which a foreign caller reads to measure the document.

mod support;

use zgui_view::{BuildCx, IntoView, NodeRef, View, ViewHost};

/// The content box a host answers is the border box less the border and the padding, in the border
/// box's space: the width a cell's text is cut in.
#[test]
fn the_content_box_is_the_border_box_less_its_border_and_padding() {
    let held: std::rc::Rc<std::cell::Cell<Option<NodeRef>>> = std::rc::Rc::default();
    let recorded = std::rc::Rc::clone(&held);
    let mut harness = support::app(
        "root { display: block; width: 400px; height: 300px }
         .cell { display: block; box-sizing: content-box; width: 200px; height: 20px;
                 padding: 3px 10px 3px 16px; border: 2px solid black }",
        move |cx: &mut BuildCx<'_>| {
            let handle = NodeRef::new();
            recorded.set(Some(handle));
            let view = zgui_elements::r#box()
                .class("cell")
                .node_ref(handle)
                .into_view();
            Box::new(view.build(cx)) as Box<dyn zgui_view::Anchor>
        },
    );
    harness.settle(8);

    let cell = held
        .get()
        .expect("the view was built")
        .get_untracked()
        .expect("the cell is in the document");
    let host = harness.app().windows()[0].host();
    let border = host.border_box(cell).expect("the cell was laid out");
    let content = host
        .content_box(cell)
        .expect("the host knows the cell's insets");
    assert_eq!(border.size.width.0, 200.0 + 16.0 + 10.0 + 4.0);
    assert_eq!(content.size.width.0, 200.0);
    assert_eq!(content.size.height.0, 20.0);
    assert_eq!(content.origin.x.0 - border.origin.x.0, 2.0 + 16.0);
    assert_eq!(content.origin.y.0 - border.origin.y.0, 2.0 + 3.0);
}
