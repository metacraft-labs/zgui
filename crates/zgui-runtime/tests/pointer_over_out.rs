//! `pointer_over` and `pointer_out` bubble, so one listener on a container hears the pointer move
//! between its children.
//!
//! The non-bubbling pair cannot tell a container that: `pointer_enter` on a row fires once, when
//! the pointer arrives anywhere inside it, and never again while it moves from one child to the
//! next. A menu that opens whichever item the pointer is on, with one listener for every item, is
//! written against the bubbling pair, as a browser's `mouseover` / `mouseout`.

mod support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use zgui_geom::{CssPx, Point};
use zgui_platform::SurfaceEvent;
use zgui_view::{BuildCx, IntoView, NodeId, View};
use zgui_vocab::{Modifiers, PointerAction, PointerEvent, Timestamp};

// `flex-direction: row` because `column()` is a column flexbox: without it the two items stack
// and shrink into the row's 40px, and the pointer at y 20 sits on the second item.
const CSS: &str = "root { display: block; width: 400px; height: 300px }
                   .row { display: flex; flex-direction: row; width: 400px; height: 40px }
                   .item { display: block; width: 100px; height: 40px }";

fn move_to(app: &mut zgui_platform_headless::Harness<zgui_runtime::Runtime>, x: f32, y: f32) {
    app.deliver_to_first(SurfaceEvent::Pointer {
        action: PointerAction::Moved,
        event: PointerEvent::mouse(Point::new(CssPx(x), CssPx(y))),
        modifiers: Modifiers::NONE,
        timestamp: Timestamp::ORIGIN,
    });
    app.settle(4);
}

#[test]
fn one_listener_on_a_row_hears_the_pointer_move_between_its_children() {
    zgui_reactive::install().ok();
    let overs: Rc<RefCell<Vec<NodeId>>> = Rc::default();
    let outs: Rc<RefCell<Vec<NodeId>>> = Rc::default();
    let a: Rc<Cell<Option<NodeId>>> = Rc::default();
    let b: Rc<Cell<Option<NodeId>>> = Rc::default();
    let (seen_over, seen_out, seen_a, seen_b) = (
        Rc::clone(&overs),
        Rc::clone(&outs),
        Rc::clone(&a),
        Rc::clone(&b),
    );
    let mut app = support::app(CSS, move |cx: &mut BuildCx<'_>| {
        let (over, out, a, b) = (
            Rc::clone(&seen_over),
            Rc::clone(&seen_out),
            Rc::clone(&seen_a),
            Rc::clone(&seen_b),
        );
        Box::new(
            zgui_elements::column()
                .class("row")
                .on(zgui_view::events::POINTER_OVER, move |ev| {
                    over.borrow_mut().push(ev.target)
                })
                .on(zgui_view::events::POINTER_OUT, move |ev| {
                    out.borrow_mut().push(ev.target)
                })
                // Each child says who it is when the pointer first reaches it.
                .child(
                    zgui_elements::column()
                        .class("item")
                        .on(zgui_view::events::POINTER_ENTER, move |ev| {
                            a.set(Some(ev.current))
                        }),
                )
                .child(
                    zgui_elements::column()
                        .class("item")
                        .on(zgui_view::events::POINTER_ENTER, move |ev| {
                            b.set(Some(ev.current))
                        }),
                )
                .into_view()
                .build(cx),
        )
    });
    app.settle(4);

    move_to(&mut app, 50.0, 20.0); // onto `a`
    move_to(&mut app, 55.0, 20.0); // still on `a`: nothing changed under the pointer
    move_to(&mut app, 150.0, 20.0); // onto `b`
    move_to(&mut app, 50.0, 20.0); // back onto `a`
    move_to(&mut app, 50.0, 200.0); // below the row, out of it

    let (a, b) = (
        a.get().expect("the pointer reached `a`"),
        b.get().expect("the pointer reached `b`"),
    );
    assert_eq!(
        *overs.borrow(),
        vec![a, b, a],
        "the row heard every arrival on a child"
    );
    assert_eq!(
        *outs.borrow(),
        vec![a, b, a],
        "and every departure from one"
    );
    app.shut_down();
}
