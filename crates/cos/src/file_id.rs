//! Saves whose new `/ID` comes from the whole document.
//!
//! `craft-pdf` makes the identifier of a file that has none from a sample of the bytes it was
//! read from. A document made from nothing (extract, split, combine) has no such bytes, so every
//! one of them got the same constant (`9BA0D5AA…`), and readers and stores keyed by `/ID[0]` took
//! different books for one. The saves here seed that identifier with a digest of every byte the
//! document was read from or, made from nothing, of every object it has. The edits of a file that
//! was read are left out: they are the same file, edited. A file that has an identifier keeps it.

use std::io::Write;

use craft_pdf::cos::{self, CosError, Document, Object, SaveOptions, serialize};

/// `craft_pdf::cos::write_incremental`, a missing `/ID` made from the whole document.
pub fn write_incremental(doc: &Document, opts: &SaveOptions) -> Result<Vec<u8>, CosError> {
    cos::write_incremental(doc, &seeded(doc, opts))
}

/// `craft_pdf::cos::write_full`, a missing `/ID` made from the whole document.
pub fn write_full(doc: &Document, opts: &SaveOptions) -> Result<Vec<u8>, CosError> {
    cos::write_full(doc, &seeded(doc, opts))
}

/// `craft_pdf::cos::write_full_to`, a missing `/ID` made from the whole document.
pub fn write_full_to<W: Write>(doc: &Document, opts: &SaveOptions, sink: W) -> Result<u64, CosError> {
    cos::write_full_to(doc, &seeded(doc, opts), sink)
}

/// `craft_pdf::cos::write_linearized`, a missing `/ID` made from the whole document.
pub fn write_linearized(doc: &Document, opts: &SaveOptions) -> Result<Vec<u8>, CosError> {
    cos::write_linearized(doc, &seeded(doc, opts))
}

/// `opts` with the document's digest in its seed, when the save has an identifier to make.
fn seeded(doc: &Document, opts: &SaveOptions) -> SaveOptions {
    let mut opts = opts.clone();
    if !matches!(doc.trailer().get(b"ID"), Some(Object::Array(a)) if a.len() == 2) {
        opts.id_seed = digest(doc, &opts);
    }
    opts
}

/// A 64-bit digest of the bytes `doc` was read from (its objects when it was made from nothing) and
/// the date the save stamps, with the seed: the same document gives the same digest, and one that
/// differs anywhere gives another in practice. Not cryptographic (§14.4 asks for an identifier unique in practice,
/// not a secret one).
fn digest(doc: &Document, opts: &SaveOptions) -> u64 {
    let mut h = Digest::new(opts.id_seed);
    h.eat(doc.bytes());
    h.eat(opts.mod_date.as_deref().unwrap_or_default().as_bytes());
    let mut written = Vec::new();
    let made_here = if doc.bytes().is_empty() { doc.modified_objects() } else { Vec::new() };
    for num in made_here {
        written.clear();
        if let Ok(object) = doc.try_get(num) {
            serialize(&object, &mut written);
        }
        h.word(u64::from(num) << 16 | u64::from(doc.generation(num)));
        h.eat(&written);
    }
    h.finish()
}

/// Two multiply–rotate lanes over 8-byte words, then a final mix (Murmur3's finaliser).
struct Digest {
    a: u64,
    b: u64,
}

impl Digest {
    fn new(seed: u64) -> Self {
        Self { a: 0xcbf2_9ce4_8422_2325 ^ seed, b: 0x6c62_272e_07bb_0142 ^ seed.rotate_left(32) }
    }

    fn word(&mut self, w: u64) {
        self.a = (self.a ^ w).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29);
        self.b = (self.b ^ w.rotate_left(17)).wrapping_mul(0xC2B2_AE3D_27D4_EB4F).rotate_left(31);
    }

    /// One part, its length last, so that where a part ends counts too.
    fn eat(&mut self, part: &[u8]) {
        let (words, tail) = part.as_chunks::<8>();
        for word in words {
            self.word(u64::from_le_bytes(*word));
        }
        if !tail.is_empty() {
            self.word(tail.iter().rev().fold(1u64, |w, byte| (w << 8) | u64::from(*byte)));
        }
        self.word(u64::try_from(part.len()).unwrap_or(u64::MAX));
    }

    fn finish(self) -> u64 {
        let mut h = self.a ^ self.b.rotate_left(13);
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        h ^ (h >> 33)
    }
}
