//! The `::placeholder` of a field or an editor, styled and placed where its value text would be.
//!
//! There is no placeholder node in the document. A field that shows its placeholder (see
//! [`zgui_dom::Node::shows_placeholder`]) generates one box, carried in the slot of its `::before`,
//! so that box building, paint keys and text colours treat it as the generated content they already
//! handle. A browser generates no `::before` for an `input` or a `textarea`, so the slot is free.
//!
//! The box takes its style from two places:
//!
//! - The `::placeholder` rules. The engine resolves `::placeholder` lazily, against the element's
//!   own style, and accepts only the properties that apply to it: font, colour, text and opacity.
//! - This module, for its place. The box covers the element's padding box and has the element's
//!   padding, so its content box is the element's content box. A `field` centres its one line
//!   vertically and clips it, as a browser centres the text of an `input`. An `editor` starts its
//!   text at the top, as a `textarea` does. The box is out of flow, so it does not move the caret
//!   of the empty element, and it takes no pointer events.
//!
//! The style is resolved before the element's restyle is finished, so damage compares one
//! placeholder style with the next. The caches the traversal keeps hold the engine's own result,
//! so this runs for every element the traversal styles, and it drops a placeholder style that an
//! element got from another element's result.

use servo_arc::Arc as ServoArc;
use style::Zero;
use style::computed_values::display::T as Display;
use style::computed_values::overflow_x::T as Overflow;
use style::computed_values::pointer_events::T as PointerEvents;
use style::computed_values::position::T as Position;
use style::context::StyleContext;
use style::data::EagerPseudoStyles;
use style::properties::ComputedValues;
use style::selector_parser::PseudoElement;
use style::style_resolver::ResolvedElementStyles;
use style::stylist::RuleInclusion;
use style::values::computed::{Inset, LengthPercentage};
use style::values::generics::counters::{Content, GenericContentItem, GenericContentItems};
use style::values::specified::align::AlignFlags;
use zgui_dom::Node;

/// Resolves the placeholder of `element` into the `::before` slot of `styles`, or drops one that
/// does not belong there.
pub(super) fn apply(
    context: &StyleContext<Node<'_>>,
    element: Node<'_>,
    styles: &mut ResolvedElementStyles,
) {
    let text = element
        .element_state()
        .contains(stylo_dom::ElementState::PLACEHOLDER_SHOWN)
        .then(|| element.placeholder_text())
        .flatten();
    let Some(text) = text else {
        drop_placeholder(&mut styles.pseudos);
        return;
    };
    let primary = styles.primary.style.0.clone();
    let shared = context.shared;
    let Some(placeholder) = shared.stylist.lazily_compute_pseudo_element_style(
        &shared.guards,
        element,
        &PseudoElement::Placeholder,
        RuleInclusion::All,
        &primary,
        false,
        None,
    ) else {
        drop_placeholder(&mut styles.pseudos);
        return;
    };
    let single_line = element.record().local_name().as_str() == "field";
    let placed = place(&placeholder, &primary, &text, single_line);
    styles.pseudos.set(&PseudoElement::Before, placed);
}

/// The placeholder style with the place this module gives the box, and the text it shows.
fn place(
    placeholder: &ComputedValues,
    element: &ComputedValues,
    text: &str,
    single_line: bool,
) -> ServoArc<ComputedValues> {
    let mut values = placeholder.clone();
    let zero = || Inset::LengthPercentage(LengthPercentage::zero());
    {
        let position = values.mutate_position();
        position.set_top(zero());
        position.set_left(zero());
        position.set_right(zero());
        position.set_bottom(if single_line { zero() } else { Inset::Auto });
        if single_line {
            position.set_align_items(style::values::computed::ItemPlacement(AlignFlags::CENTER));
        }
    }
    {
        let display = values.mutate_box();
        display.set_position(Position::Absolute);
        display.set_display(if single_line {
            Display::Flex
        } else {
            Display::Block
        });
        if single_line {
            display.set_overflow_x(Overflow::Hidden);
            display.set_overflow_y(Overflow::Hidden);
        }
    }
    *values.mutate_padding() = element.get_padding().clone();
    values
        .mutate_inherited_ui()
        .set_pointer_events(PointerEvents::None);
    values
        .mutate_counters()
        .set_content(Content::Items(GenericContentItems {
            items: vec![GenericContentItem::String(text.to_owned().into())].into(),
            alt_start: 1,
        }));
    ServoArc::new(values)
}

/// Removes a placeholder style from the `::before` slot, and keeps a real `::before`.
fn drop_placeholder(pseudos: &mut EagerPseudoStyles) {
    let before = PseudoElement::Before;
    let held = pseudos
        .get(&before)
        .is_some_and(|style| style.pseudo() == Some(PseudoElement::Placeholder));
    if !held {
        return;
    }
    let mut kept = EagerPseudoStyles::default();
    for (index, style) in pseudos.as_array().iter().enumerate() {
        let pseudo = PseudoElement::from_eager_index(index);
        if pseudo != before
            && let Some(style) = style
        {
            kept.set(&pseudo, style.clone());
        }
    }
    *pseudos = kept;
}
