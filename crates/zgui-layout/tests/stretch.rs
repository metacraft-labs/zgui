//! `width: stretch` (and its prefixed spelling `-webkit-fill-available`) on an atomic inline.
//!
//! CSS Sizing 4 § 3.1 (<https://drafts.csswg.org/css-sizing-4/#stretch-fit-sizing>): `stretch`
//! sizes the box so that its *margin* box fills the available space of its containing block, and
//! a min/max constraint still applies to the result. It is not limited to block-level boxes: an
//! `inline-block`, and a form control such as an `<input>`, fill their line's containing block in
//! exactly the same way, which is how a sheet written for a browser makes a search field span the
//! panel it sits in.
//!
//! The numbers below are Chromium 141's (headless shell, `getBoundingClientRect()` relative to the
//! parent), measured on a 400px wide parent with an empty `inline-block` 20px tall:
//!
//! | case                                                  | x  | width |
//! |-------------------------------------------------------|----|-------|
//! | `width: stretch` in a block parent                     | 0  | 400   |
//! | `width: -webkit-fill-available` in a block parent      | 0  | 400   |
//! | `-moz-available; -webkit-fill-available; stretch`      | 0  | 400   |
//! | no width (shrink-to-fit, empty)                        | 0  | 0     |
//! | `width: stretch` in a flex row                         | 0  | 400   |
//! | sequence, `margin: 0 10px; border: 3px; padding: 0 5px` | 10 | 380   |
//! | the same, `box-sizing: border-box`                     | 10 | 380   |
//! | the same in a flex row                                 | 10 | 380   |
//! | sequence, `max-width: 200px`                           | 0  | 200   |
//! | sequence, `max-width: 200px` and the frame above       | 10 | 216   |
//! | sequence, `max-width: 200px` in a flex row             | 0  | 200   |
//!
//! An `<input>` given the same rules measures the same widths (380, 216).
//!
//! zgui's user-agent sheet makes every box `border-box`, where a browser's initial value is
//! `content-box`; the fixture writes `content-box` so that the numbers are a browser's. The `x` is
//! the border edge: the line holds the margin box, and the box sits inside its margins.

mod support;

use support::find::rect;
use support::{Element, Fixture, lay_out};

/// The `(x, width)` of `.it` inside a 400px wide `.frame` laid out under `css`.
fn placed(css: &str) -> (f32, f32) {
    let fixture = Fixture::new(
        Element::new("root").children(vec![
            Element::new("box")
                .classes(&["frame"])
                .children(vec![Element::new("box").classes(&["it"])]),
        ]),
        &format!(
            "root {{ display: block }}
             .frame {{ display: block; width: 400px }}
             .it {{ display: inline-block; height: 20px; box-sizing: content-box }}
             {css}"
        ),
    );
    let mut store = fixture.box_tree();
    let mut content = support::measurer();
    lay_out(&mut store, &mut content, 800.0, 600.0);
    let (x, _, width, _) = rect(&store, &fixture, "it");
    (x, width)
}

/// The three declarations CodeTracer's panel fields carry, in the order they are written: a
/// browser keeps the last one it understands.
const SEQUENCE: &str = "width: -moz-available; width: -webkit-fill-available; width: stretch;";

#[test]
fn stretch_fills_a_block_parent() {
    assert_eq!(placed(".it { width: stretch }"), (0.0, 400.0));
}

#[test]
fn the_webkit_spelling_fills_a_block_parent() {
    assert_eq!(placed(".it { width: -webkit-fill-available }"), (0.0, 400.0));
}

#[test]
fn the_three_spellings_in_sequence_fill_a_block_parent() {
    assert_eq!(placed(&format!(".it {{ {SEQUENCE} }}")), (0.0, 400.0));
}

#[test]
fn without_a_width_an_empty_inline_block_shrinks_to_nothing() {
    // The control: what the box is when nothing asks it to stretch.
    assert_eq!(placed(""), (0.0, 0.0));
}

#[test]
fn stretch_fills_a_flex_row() {
    assert_eq!(
        placed(".frame { display: flex } .it { width: stretch }"),
        (0.0, 400.0)
    );
}

#[test]
fn stretch_fills_with_the_margin_box() {
    let frame = "margin: 0 10px; border: 3px solid black; padding: 0 5px;";
    assert_eq!(
        placed(&format!(".it {{ {SEQUENCE} {frame} }}")),
        (10.0, 380.0)
    );
    assert_eq!(
        placed(&format!(".it {{ {SEQUENCE} {frame} box-sizing: border-box }}")),
        (10.0, 380.0)
    );
    assert_eq!(
        placed(&format!(
            ".frame {{ display: flex }} .it {{ {SEQUENCE} {frame} }}"
        )),
        (10.0, 380.0)
    );
}

#[test]
fn max_width_caps_a_stretched_box() {
    assert_eq!(
        placed(&format!(".it {{ {SEQUENCE} max-width: 200px }}")),
        (0.0, 200.0)
    );
    assert_eq!(
        placed(&format!(
            ".it {{ {SEQUENCE} max-width: 200px; margin: 0 10px; border: 3px solid black; \
             padding: 0 5px }}"
        )),
        (10.0, 216.0)
    );
    assert_eq!(
        placed(&format!(
            ".frame {{ display: flex }} .it {{ {SEQUENCE} max-width: 200px }}"
        )),
        (0.0, 200.0)
    );
}

#[test]
fn an_atomic_inline_sits_inside_its_margins_on_the_line() {
    // Not a stretch case, but the edge the stretch cases above measure from. Chromium 141, two
    // empty `inline-block`s 50px wide and 20px tall with `margin: 6px 10px`, written with no space
    // between them in a 400px block: the first border box at (10, 6), the second at (80, 6).
    let fixture = Fixture::new(
        Element::new("root").children(vec![Element::new("box").classes(&["frame"]).children(
            vec![
                Element::new("box").classes(&["first"]),
                Element::new("box").classes(&["second"]),
            ],
        )]),
        "root { display: block }
         .frame { display: block; width: 400px }
         .first, .second { display: inline-block; width: 50px; height: 20px; margin: 6px 10px;
                           box-sizing: content-box }",
    );
    let mut store = fixture.box_tree();
    let mut content = support::measurer();
    lay_out(&mut store, &mut content, 800.0, 600.0);
    let (x, y, width, _) = rect(&store, &fixture, "first");
    assert_eq!((x, y, width), (10.0, 6.0, 50.0));
    let (x, y, width, _) = rect(&store, &fixture, "second");
    assert_eq!((x, y, width), (80.0, 6.0, 50.0));
}
