//! Keeping `:placeholder-shown` true exactly while a field or an editor shows its placeholder.
//!
//! The answer is held in the interaction-state word, because the style engine invalidates a state
//! pseudo-class only when that word changes (see [`crate::stylo::element::state`]). Three changes
//! can move it: the `placeholder` attribute, a text edit inside the element, and a child that
//! arrives or leaves. Each of them notes the element, and the batch folds the answer in when it
//! closes.
//!
//! The element is also restyled whenever it shows a placeholder after the change. Its
//! `::placeholder` style and the text it shows are resolved when it is styled, and a document whose
//! rules do not name `:placeholder-shown` would otherwise not restyle it at all: the placeholder
//! would stay on the screen after the first character is typed.

use zgui_bits::Dirty;
use zgui_vocab::UiState;

use crate::arena::store::DocumentStore;
use crate::id::node_key::NodeIndex;
use crate::mutate::ancestors;
use crate::mutate::edit::Edit;
use crate::mutate::edit::session::Batch;
use crate::node::element::state::to_engine;
use crate::node::handle::Node;

impl Edit<'_> {
    /// Notes that `node` may have started or stopped showing its placeholder.
    ///
    /// Does nothing for an element that cannot show one, so callers do not test first.
    pub(crate) fn note_placeholder(&mut self, node: NodeIndex) {
        let (store, batch) = self.parts();
        if store
            .try_core(node)
            .is_some_and(|record| Node::new(record).takes_placeholder())
            && !batch.placeholders.contains(&node)
        {
            batch.placeholders.push(node);
        }
    }
}

/// Folds the placeholder answer of every element the batch noted into its state word.
pub(crate) fn fold(store: &mut DocumentStore, batch: &mut Batch) {
    let bit = to_engine(UiState::PLACEHOLDER_SHOWN);
    for node in core::mem::take(&mut batch.placeholders) {
        let Some(record) = store.try_core(node) else {
            continue;
        };
        let shown = Node::new(record).shows_placeholder();
        let held = record.state();
        let changed = held.contains(bit) != shown;
        if changed {
            batch.snapshots.record_state(store, node);
            let record = store.core(node);
            record.set_state(if shown { held | bit } else { held - bit });
        }
        if changed || shown {
            ancestors::mark(store, node, Dirty::RESTYLE);
            batch.hints.restyle_self(store, node);
        }
    }
}

#[cfg(test)]
mod tests {
    use zgui_interned::{AttrName, ElementName};
    use zgui_vocab::{SharedString, UiState};

    use crate::arena::document::Document;
    use crate::mutate::filter::EverythingMatters;
    use crate::{NodeIndex, NodeKind};

    /// A document with a root and an empty field under it, and the field.
    fn field(placeholder: Option<&str>) -> (Document, NodeIndex) {
        let mut document = Document::new();
        let root = document.append(
            document.document_index(),
            NodeKind::Element,
            ElementName::new("root"),
        );
        let field = document
            .edit(&EverythingMatters, |edit| {
                let field = edit.create_element(ElementName::new("field"));
                edit.set_attribute(
                    field,
                    AttrName::new("placeholder"),
                    placeholder.map(SharedString::from),
                );
                edit.insert_before(root, field, None);
                field
            })
            .expect("not poisoned");
        (document, field)
    }

    fn shown(document: &Document, node: NodeIndex) -> bool {
        document
            .store()
            .core(node)
            .ui_state()
            .contains(UiState::PLACEHOLDER_SHOWN)
    }

    #[test]
    fn an_empty_field_with_a_placeholder_is_placeholder_shown() {
        let (document, node) = field(Some("Search"));
        assert!(shown(&document, node));
        let (document, node) = field(None);
        assert!(!shown(&document, node));
    }

    #[test]
    fn typing_clears_the_state_and_clearing_the_text_sets_it_again() {
        let (document, node) = field(Some("Search"));
        let text = document
            .edit(&EverythingMatters, |edit| {
                let text = edit.create_text("");
                edit.insert_before(node, text, None);
                text
            })
            .expect("not poisoned");
        assert!(
            shown(&document, node),
            "an empty text node is what a cleared field holds, and it shows the placeholder"
        );

        document
            .edit(&EverythingMatters, |edit| edit.set_text(text, "a"))
            .expect("not poisoned");
        assert!(
            !shown(&document, node),
            "typing did not hide the placeholder"
        );

        document
            .edit(&EverythingMatters, |edit| edit.set_text(text, ""))
            .expect("not poisoned");
        assert!(shown(&document, node), "clearing did not show it again");

        document
            .edit(&EverythingMatters, |edit| {
                edit.set_text(text, "b");
            })
            .expect("not poisoned");
        document
            .edit(&EverythingMatters, |edit| edit.remove(text))
            .expect("not poisoned");
        assert!(shown(&document, node), "removing the text did not show it");
    }

    #[test]
    fn the_attribute_sets_and_clears_the_state_and_restyles_the_field() {
        let (document, node) = field(None);
        assert!(!shown(&document, node));
        document
            .edit(&EverythingMatters, |edit| {
                edit.set_attribute(
                    node,
                    AttrName::new("placeholder"),
                    Some(SharedString::from("Find event")),
                );
            })
            .expect("not poisoned");
        assert!(shown(&document, node));
        document
            .edit(&EverythingMatters, |edit| {
                edit.set_attribute(node, AttrName::new("placeholder"), None);
            })
            .expect("not poisoned");
        assert!(!shown(&document, node));
    }
}
