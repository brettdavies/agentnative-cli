//! Caps on what a row's evidence takes from the audited site, a mirror of
//! the site's `handlers/evidence-cap.ts`. A document within the read cap can
//! hold tens of thousands of list items, and the row's evidence is stored and
//! served on every surface.

/// How many items of a site-supplied list a row's evidence names.
pub const EVIDENCE_LIST_LIMIT: usize = 5;
/// The length, in UTF-16 units as JavaScript counts it, a site-supplied value
/// is cut at.
pub const EVIDENCE_VALUE_LENGTH: usize = 200;

/// The first few of `items`, then a count of the rest.
pub fn first_few(items: &[String]) -> Vec<String> {
    if items.len() <= EVIDENCE_LIST_LIMIT {
        return items.to_vec();
    }
    let mut named = items[..EVIDENCE_LIST_LIMIT].to_vec();
    named.push(format!("and {} more", items.len() - EVIDENCE_LIST_LIMIT));
    named
}

/// `text` cut at [`EVIDENCE_VALUE_LENGTH`] UTF-16 units, with `...` after a
/// cut. A character the cut would split is left out whole: the site cuts
/// one unit early there, because a strict JSON parser refuses half of a
/// surrogate pair.
pub fn cut_value(text: &str) -> String {
    let mut units = 0;
    for (at, c) in text.char_indices() {
        units += c.len_utf16();
        if units > EVIDENCE_VALUE_LENGTH {
            return format!("{}...", &text[..at]);
        }
    }
    text.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(n: usize) -> Vec<String> {
        (1..=n).map(|i| format!("i{i}")).collect()
    }

    #[test]
    fn a_list_of_five_is_named_whole_and_a_sixth_item_is_counted() {
        assert_eq!(first_few(&items(5)), items(5));
        let mut six = items(5);
        six.push("and 1 more".to_string());
        assert_eq!(first_few(&items(6)), six);
    }
}
