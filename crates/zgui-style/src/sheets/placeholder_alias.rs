//! `::-webkit-input-placeholder`, read as `::placeholder`.
//!
//! A browser built on WebKit or Blink accepts `::-webkit-input-placeholder` as another name for
//! `::placeholder`, and sheets written for one still use it. The engine parses only
//! `::placeholder` and drops a rule that names the other spelling. So the sheet text is rewritten
//! before it is parsed, and the rule styles the placeholder as it does in the browser.

use std::borrow::Cow;

/// The prefixed name, lower case.
const ALIAS: &str = "::-webkit-input-placeholder";

/// The standard name.
const STANDARD: &str = "::placeholder";

/// `css` with every `::-webkit-input-placeholder` written as `::placeholder`, ignoring ASCII case.
/// Borrows `css` unchanged when it names no such pseudo-element.
pub fn rewrite(css: &str) -> Cow<'_, str> {
    let lower = css.to_ascii_lowercase();
    if !lower.contains(ALIAS) {
        return Cow::Borrowed(css);
    }
    let mut out = String::with_capacity(css.len());
    let mut from = 0;
    while let Some(found) = lower[from..].find(ALIAS) {
        let at = from + found;
        out.push_str(&css[from..at]);
        out.push_str(STANDARD);
        from = at + ALIAS.len();
    }
    out.push_str(&css[from..]);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::rewrite;

    #[test]
    fn the_prefixed_name_becomes_the_standard_one() {
        assert_eq!(
            rewrite("input::-webkit-input-placeholder { color: red }"),
            "input::placeholder { color: red }"
        );
        assert_eq!(
            rewrite("a::-WebKit-Input-Placeholder, b::-webkit-input-placeholder {}"),
            "a::placeholder, b::placeholder {}"
        );
    }

    #[test]
    fn a_sheet_without_it_is_borrowed() {
        assert!(matches!(
            rewrite("input::placeholder { color: red }"),
            Cow::Borrowed(_)
        ));
    }
}
