//! The placeholder text a field or an editor shows while it holds no text.
//!
//! An element called `field` or `editor` with a `placeholder` attribute shows the text of that
//! attribute while it is empty, as a browser's `input` and `textarea` do. The element is empty when
//! [`Node::matches_empty`] says so: the editing model writes an empty text node into a field that a
//! person cleared, and that node does not count.
//!
//! A `field` holds one line, so line breaks in its placeholder are removed, and a placeholder that
//! holds nothing else shows nothing. An `editor` keeps its line breaks.
//!
//! Two things read the answer. The document folds it into the `:placeholder-shown` state bit when a
//! batch of changes closes (see [`crate::Edit`]), and the style engine resolves the `::placeholder`
//! style of each element that has the bit.

use std::borrow::Cow;

use crate::node::handle::Node;
use crate::node::kind::NodeKind;

/// The attribute that holds the placeholder text.
pub const PLACEHOLDER_ATTR: &str = "placeholder";

impl<'doc> Node<'doc> {
    /// Whether this node is an element that can show a placeholder: a `field` or an `editor`.
    pub fn takes_placeholder(self) -> bool {
        self.kind() == NodeKind::Element
            && matches!(self.record().local_name().as_str(), "field" | "editor")
    }

    /// The text this element shows as its placeholder while it is empty.
    ///
    /// [`None`] when the element cannot show a placeholder, has no `placeholder` attribute, or
    /// has one with no text to show.
    pub fn placeholder_text(self) -> Option<Cow<'doc, str>> {
        if !self.takes_placeholder() {
            return None;
        }
        let text = self.attr(PLACEHOLDER_ATTR)?.as_str();
        let single_line = self.record().local_name().as_str() == "field";
        let text = if single_line && text.contains(['\n', '\r']) {
            Cow::Owned(text.replace(['\n', '\r'], ""))
        } else {
            Cow::Borrowed(text)
        };
        (!text.is_empty()).then_some(text)
    }

    /// Whether this element shows its placeholder now: it has one, and it holds no text.
    pub fn shows_placeholder(self) -> bool {
        self.placeholder_text().is_some() && self.matches_empty()
    }
}

#[cfg(test)]
mod tests {
    use zgui_interned::{AttrName, ElementName};
    use zgui_vocab::SharedString;

    use crate::arena::document::Document;
    use crate::mutate::filter::EverythingMatters;

    /// A document holding one element called `name`, with `placeholder` set when given.
    fn holder(name: &str, placeholder: Option<&str>) -> (Document, crate::NodeIndex) {
        let mut document = Document::new();
        let root = document.append(
            document.document_index(),
            crate::NodeKind::Element,
            ElementName::new("root"),
        );
        let node = document
            .edit(&EverythingMatters, |edit| {
                let node = edit.create_element(ElementName::new(name));
                edit.set_attribute(
                    node,
                    AttrName::new("placeholder"),
                    placeholder.map(SharedString::from),
                );
                edit.insert_before(root, node, None);
                node
            })
            .expect("not poisoned");
        (document, node)
    }

    #[test]
    fn a_field_and_an_editor_show_their_placeholder_and_other_elements_do_not() {
        for name in ["field", "editor"] {
            let (document, node) = holder(name, Some("Find event"));
            assert_eq!(
                document.node(node).placeholder_text().as_deref(),
                Some("Find event")
            );
            assert!(document.node(node).shows_placeholder());
        }
        let (document, node) = holder("box", Some("Find event"));
        assert_eq!(document.node(node).placeholder_text(), None);
        assert!(!document.node(node).shows_placeholder());
    }

    #[test]
    fn a_field_drops_line_breaks_and_an_editor_keeps_them() {
        let (document, node) = holder("field", Some("a\nb\r"));
        assert_eq!(
            document.node(node).placeholder_text().as_deref(),
            Some("ab")
        );
        let (document, node) = holder("field", Some("\n"));
        assert_eq!(document.node(node).placeholder_text(), None);
        let (document, node) = holder("editor", Some("a\nb"));
        assert_eq!(
            document.node(node).placeholder_text().as_deref(),
            Some("a\nb")
        );
    }

    #[test]
    fn no_attribute_or_an_empty_one_shows_nothing() {
        let (document, node) = holder("field", None);
        assert!(!document.node(node).shows_placeholder());
        let (document, node) = holder("field", Some(""));
        assert!(!document.node(node).shows_placeholder());
    }
}
