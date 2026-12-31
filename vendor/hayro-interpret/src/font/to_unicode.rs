//! PdfCraft patch: `ToUnicode` `CMap`s whose entries overlap.
//!
//! Writers do overlap them: calibre gives a font used in several files a
//! `ToUnicode` with the ranges of each (`<0013> <001C> <0030>`, then `<0013>
//! <0017> <0030>`). `hayro-cmap` finds a code with a binary search, which looks
//! at one of the ranges around it only, so the digits that just the longer
//! range has came out as no text. [`without_overlaps`] writes such a map's
//! entries again as ranges apart from one another; where entries disagree, the
//! one declared last holds, as in `crates/fonts/src/pdf.rs`: keep both alike.

use std::borrow::Cow;
use std::collections::BinaryHeap;
use std::fmt::Write;
use std::ops::Range;

/// The longest text the entries are written again as. Every range cut in two
/// repeats its destination, so a hostile map could ask for far more than it holds.
const MAX_WRITTEN: usize = 1 << 24;

/// A `bfchar` or `bfrange` entry: the codes `start` to `end`, the first mapped
/// to `dst` and each one after it to `dst` with its last unit one higher.
struct Entry {
    start: u32,
    end: u32,
    /// How many bytes the codes were written with, 1 to 4.
    code_len: usize,
    dst: Vec<u16>,
}

/// `data`, with the entries of its `bfchar` and `bfrange` sections apart from
/// one another if any overlap. As it is if none do, or if a section holds
/// anything but such entries.
pub(crate) fn without_overlaps(data: Cow<'_, [u8]>) -> Cow<'_, [u8]> {
    match rewritten(&data) {
        Some(new) => Cow::Owned(new),
        None => data,
    }
}

fn rewritten(data: &[u8]) -> Option<Vec<u8>> {
    let (sections, entries) = read(data)?;
    let first = sections.first()?.start;
    let written = apart(&entries)?;

    let mut out = data.get(..first)?.to_vec();
    out.extend_from_slice(written.as_bytes());
    for (i, section) in sections.iter().enumerate() {
        let next = sections.get(i + 1).map_or(data.len(), |s| s.start);
        out.extend_from_slice(data.get(section.end..next)?);
    }
    Some(out)
}

/// The sections of `data`, each with its `begin` and `end` operators, and their
/// entries in declaration order.
fn read(data: &[u8]) -> Option<(Vec<Range<usize>>, Vec<Entry>)> {
    let (mut sections, mut entries) = (Vec::new(), Vec::new());
    let mut at = 0;
    while let Some(begin) = find(data, at, b"beginbf") {
        let rest = data.get(begin..)?;
        let is_range = rest.starts_with(b"beginbfrange");
        if !is_range && !rest.starts_with(b"beginbfchar") {
            return None;
        }
        let name = if is_range { 12 } else { 11 };
        let end = find(data, begin, b"endbf")?;
        read_section(data.get(begin + name..end)?, is_range, &mut entries)?;
        // `endbfrange` is as much shorter than `beginbfrange` as `endbfchar`
        // than `beginbfchar`.
        at = end + name - 2;
        sections.push(begin..at);
    }
    Some((sections, entries))
}

fn find(data: &[u8], from: usize, what: &[u8]) -> Option<usize> {
    let found = data
        .get(from..)?
        .windows(what.len())
        .position(|w| w == what)?;
    Some(from + found)
}

fn read_section(section: &[u8], is_range: bool, entries: &mut Vec<Entry>) -> Option<()> {
    let mut rest = section;
    while let Some(first) = token(&mut rest)? {
        let Token::Hex(first) = first else { return None };
        let (start, code_len) = code(&first)?;
        let end = if is_range {
            let Token::Hex(last) = token(&mut rest)?? else {
                return None;
            };
            code(&last)?.0
        } else {
            start
        };
        match token(&mut rest)?? {
            Token::Hex(dst) => entries.push(Entry {
                start,
                end,
                code_len,
                dst: units(&dst)?,
            }),
            // One destination for each code.
            Token::Open if is_range => {
                let mut next = Some(start);
                loop {
                    match token(&mut rest)?? {
                        Token::Close => break,
                        Token::Open => return None,
                        Token::Hex(dst) => {
                            if let Some(c) = next.filter(|c| *c <= end) {
                                entries.push(Entry {
                                    start: c,
                                    end: c,
                                    code_len,
                                    dst: units(&dst)?,
                                });
                                next = c.checked_add(1);
                            }
                        }
                    }
                }
            }
            _ => return None,
        }
    }
    Some(())
}

enum Token {
    Hex(Vec<u8>),
    Open,
    Close,
}

/// The next token of `rest`, which moves past it: `Some(None)` at the end,
/// `None` when it isn't a hexadecimal string or a bracket.
#[allow(clippy::option_option, reason = "the end and a token of another kind differ")]
fn token(rest: &mut &[u8]) -> Option<Option<Token>> {
    let blank = |b: &u8| matches!(b, b'\0' | b'\t' | b'\n' | 0x0C | b'\r' | b' ');
    let Some(from) = rest.iter().position(|b| !blank(b)) else {
        return Some(None);
    };
    let (&first, after) = rest.get(from..)?.split_first()?;
    *rest = after;
    match first {
        b'[' => Some(Some(Token::Open)),
        b']' => Some(Some(Token::Close)),
        b'<' => {
            let close = after.iter().position(|b| *b == b'>')?;
            *rest = after.get(close + 1..)?;
            let digits: Vec<u8> = after
                .get(..close)?
                .iter()
                .filter(|b| !blank(b))
                .map(|b| char::from(*b).to_digit(16).and_then(|d| u8::try_from(d).ok()))
                .collect::<Option<_>>()?;
            let bytes = digits.chunks(2).map(|pair| match *pair {
                [high, low] => high << 4 | low,
                [high] => high << 4,
                _ => 0,
            });
            Some(Some(Token::Hex(bytes.collect())))
        }
        _ => None,
    }
}

fn code(bytes: &[u8]) -> Option<(u32, usize)> {
    let value = |v: u32, b: &u8| v << 8 | u32::from(*b);
    matches!(bytes.len(), 1..=4).then(|| (bytes.iter().fold(0, value), bytes.len()))
}

/// UTF-16BE, or a single byte that stands for its code.
fn units(bytes: &[u8]) -> Option<Vec<u16>> {
    match bytes {
        [] => None,
        [one] => Some(vec![u16::from(*one)]),
        _ if bytes.len() % 2 == 1 => None,
        _ => Some(
            bytes
                .chunks_exact(2)
                .map(|p| p.iter().fold(0, |v, b| v << 8 | u16::from(*b)))
                .collect(),
        ),
    }
}

/// `entries` (in declaration order) written as one `bfrange` section of ranges
/// apart from one another; `None` if they already are, or it would be too long.
fn apart(entries: &[Entry]) -> Option<String> {
    let mut order: Vec<(usize, &Entry)> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.start <= e.end)
        .collect();
    order.sort_by_key(|(_, e)| e.start);
    if !order
        .windows(2)
        .any(|w| matches!(w, [(_, a), (_, b)] if b.start <= a.end))
    {
        return None;
    }

    let mut out = String::from("beginbfrange\n");
    // The entries begun, the one declared last on top.
    let mut open: BinaryHeap<usize> = BinaryHeap::new();
    let mut next = order.into_iter().peekable();
    let mut at = 0_u32;
    loop {
        // An entry that ended before `at` is done with once it surfaces.
        while open
            .peek()
            .and_then(|&i| entries.get(i))
            .is_some_and(|e| e.end < at)
        {
            open.pop();
        }
        if open.is_empty() {
            let Some((_, e)) = next.peek() else { break };
            at = e.start;
        }
        while let Some((i, _)) = next.next_if(|(_, e)| e.start <= at) {
            open.push(i);
        }
        let Some(entry) = open.peek().and_then(|&i| entries.get(i)) else {
            break;
        };
        // Up to its end, or to the start of the next entry, which is after `at`.
        let end = match next.peek() {
            Some((_, e)) => entry.end.min(e.start.saturating_sub(1)),
            None => entry.end,
        };
        write_piece(&mut out, entry, at, end);
        if out.len() > MAX_WRITTEN {
            return None;
        }
        let Some(after) = end.checked_add(1) else { break };
        at = after;
    }
    out.push_str("endbfrange");
    Some(out)
}

/// The codes `start` to `end` of `entry`; nothing where its destination runs
/// past the last unit there is.
fn write_piece(out: &mut String, entry: &Entry, start: u32, end: u32) {
    let Some((last, before)) = entry.dst.split_last() else {
        return;
    };
    let offset = start
        .checked_sub(entry.start)
        .and_then(|o| u16::try_from(o).ok());
    let Some(last) = offset.and_then(|o| last.checked_add(o)) else {
        return;
    };
    let width = entry.code_len * 2;
    // Writing to a `String` can't fail.
    let _ = write!(out, "<{start:0width$X}> <{end:0width$X}> <");
    for unit in before.iter().chain([&last]) {
        let _ = write!(out, "{unit:04X}");
    }
    out.push_str(">\n");
}
