//! The page's link areas, written as hyperlinks in Word, RTF and HTML: a run of text whose box has
//! its centre inside a link area links to its address, when [`link_target`] accepts it.

use std::sync::Arc;

use super::layout::{Block, Page, Run};

/// A link area of a page: clicking there goes to `uri`.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    /// [x0, y0, x1, y1] on the displayed page in points (y up), as [`Block::rect`].
    pub rect: [f64; 4],
    pub uri: String,
}

/// Most links of a page that are looked at: bounds the blocks × links test on a hostile page.
const MAX_PAGE_LINKS: usize = 500;
/// Longest address written as a link.
pub(crate) const MAX_URI: usize = 2048;

/// The address a link is written with: an `http`, `https` or `mailto` URI, trimmed, with every
/// byte outside printable ASCII and every character that may not stand bare in a URI or inside an
/// RTF field instruction (space `"` `\` `{` `}` `<` `>` `^` `` ` `` `|`) percent-encoded, so the
/// result needs no escaping beyond XML's. Anything else (`javascript:`, `file:`, a relative or
/// empty address, one longer than 2,048 bytes or holding control characters) is `None`, and the
/// text is written plain.
pub fn link_target(uri: &str) -> Option<String> {
    let uri = uri.trim();
    if uri.len() > MAX_URI || uri.chars().any(char::is_control) {
        return None;
    }
    let (scheme, rest) = uri.split_once(':')?;
    let ok = match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" => rest.strip_prefix("//").is_some_and(|host| !host.is_empty()),
        "mailto" => !rest.is_empty(),
        _ => false,
    };
    if !ok {
        return None;
    }
    let mut out = String::with_capacity(uri.len());
    for b in uri.bytes() {
        if (0x21..=0x7e).contains(&b) && !b"\"\\{}<>^`|".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    Some(out)
}

/// The acceptable links of a page (of its first [`MAX_PAGE_LINKS`]): their areas and addresses.
pub(crate) struct LinkAreas(Vec<([f64; 4], Arc<str>)>);

impl LinkAreas {
    pub(crate) fn of(page: &Page) -> Self {
        LinkAreas(page.links.iter().take(MAX_PAGE_LINKS).filter_map(|l| Some((l.rect, link_target(&l.uri)?.into()))).collect())
    }

    /// The address `block` links to: the first link whose area holds the centre of its box.
    pub(crate) fn at(&self, block: &Block) -> Option<Arc<str>> {
        let (x, y) = ((block.rect[0] + block.rect[2]) / 2.0, (block.rect[1] + block.rect[3]) / 2.0);
        let inside = |r: &[f64; 4]| r[0].min(r[2]) <= x && x <= r[0].max(r[2]) && r[1].min(r[3]) <= y && y <= r[1].max(r[3]);
        self.0.iter().find(|(r, _)| inside(r)).map(|(_, target)| Arc::clone(target))
    }

    /// Sets the address each run of `runs` links to.
    pub(crate) fn link(&self, runs: &mut [Run]) {
        if self.0.is_empty() {
            return;
        }
        for run in runs {
            run.link = self.at(run.block);
        }
    }
}
