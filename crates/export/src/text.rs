//! The characters the exports write: XML's, without the noncharacters XML 1.0 discourages.

use craft_html::standalone;

/// U+FDD0–U+FDEF and the last two code points of every plane. Text extracted from PDFs can hold
/// them (fonts without a usable `/ToUnicode`); they are never characters (plan A9-X1a).
fn noncharacter(c: char) -> bool {
    let n = u32::from(c);
    (0xFDD0..=0xFDEF).contains(&n) || n & 0xFFFE == 0xFFFE
}

/// Whether a character may appear in the output: what XML 1.0 allows (Word refuses a whole
/// document over one it does not, #72), without the noncharacters it discourages.
pub(crate) fn allowed(c: char) -> bool {
    standalone::allowed(c) && !noncharacter(c)
}

/// `s` without noncharacters; the writers drop the other characters XML refuses.
pub(crate) fn clean(s: &str) -> String {
    s.chars().filter(|c| !noncharacter(*c)).collect()
}

/// `s` escaped for XML and HTML text and quoted attributes, without what [`allowed`] refuses.
pub(crate) fn esc(s: &str) -> String {
    standalone::esc(&clean(s))
}
