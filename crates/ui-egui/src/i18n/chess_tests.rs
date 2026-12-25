//! The chess texts and the chess help in every language this fork translates.

use super::*;

/// The Brazilian texts of this fork, as `build.rs` adds them to the craft-i18n catalog.
const PT_BR: &str = include_str!("pt-br.tsv");

/// This fork's catalogues (`src/i18n/<locale>.tsv`): each one's code and text.
fn fork_catalogues() -> Vec<(String, String)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("i18n");
    let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
        .expect("the catalogues' folder")
        .map(|e| e.expect("a catalogue entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "tsv"))
        .map(|p| (p.file_stem().unwrap_or_default().to_string_lossy().into_owned(), std::fs::read_to_string(&p).expect("a catalogue")))
        .collect();
    out.sort();
    out
}

/// The languages this fork has its texts in, English left out. In the others PdfCraft has (Hebrew,
/// Persian…) the chess tools are in English.
pub(crate) fn fork_languages() -> impl Iterator<Item = Lang> {
    fork_catalogues().into_iter().filter_map(|(code, _)| Lang::from_code(&code))
}

/// Every `tl!` and `tl_ctx!` text of the chess source files, as the scan keys them.
fn chess_texts() -> std::collections::BTreeSet<super::chess_scan::Text> {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut texts = std::collections::BTreeSet::new();
    for entry in std::fs::read_dir(&src).expect("UI source directory") {
        let path = entry.expect("UI source entry").path();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if super::chess_scan::is_chess_source(&name) {
            texts.extend(super::chess_scan::tl_texts(&std::fs::read_to_string(&path).expect("chess source").replace("\r\n", "\n")));
        }
    }
    texts
}

/// Plan A9-Q1a: every chess text is in every catalogue, all 22 since plan A9-I14b, and a
/// `tl_ctx!` text under its own context since plan A9-I14c (the scan `chess_scan`, which
/// `cargo xtask chess-gate` runs too).
#[test]
fn every_catalogue_has_every_chess_text() {
    let texts = chess_texts();
    let has = |context: &str, source: &str| texts.contains(&(context.to_owned(), source.to_owned()));
    assert!(texts.len() > 500 && has("", "Detect diagrams") && has("chess side", "Black"), "the scan found the chess texts: {}", texts.len());
    let catalogues = fork_catalogues();
    assert_eq!(catalogues.len(), 22, "the languages this fork has its texts in");
    let missing = super::chess_scan::missing(&texts, &catalogues);
    let named: Vec<String> = missing
        .iter()
        .map(|(code, lacks)| format!("{code} lacks {}: {}", lacks.len(), lacks.iter().map(super::chess_scan::shown).collect::<Vec<_>>().join(", ")))
        .collect();
    assert!(missing.is_empty(), "chess texts missing from catalogues:\n{}", named.join("\n"));
}

/// Roots that say "search" in Portuguese: never the word for detecting diagrams (§2.1).
const SEARCHING_ROOTS: [&str; 4] = ["procur", "busca", "varre", "varri"];
/// A text that names one of these may say "glifo": the characters the OCR reads, not a sign.
const GLYPH_READING_ROOTS: [&str; 4] = ["modelo", "leitor", "fonte", "ocr"];
/// Labels §2.8.2 renamed, which no Portuguese text may bring back.
const RENAMED_PHRASES: [&str; 2] = ["ligar o livro", "encaixar"];
/// What else the help of 2026-10-31 called by an old name (plan A9-E1, finding R10-03): the
/// chess window's "Trazer de volta", the panel's "Diagramas de xadrez" and its command, and the
/// question the export dialog replaced (A9-X2).
const HELP_RENAMED_PHRASES: [&str; 4] = ["trazer de volta", "diagramas de xadrez", "procurar diagramas", "exportar assim mesmo"];

/// Why one Portuguese text breaks the glossary, if it does: `phrases` are the renamed labels
/// it is held to.
fn glossary_breach(text: &str, phrases: &[&str]) -> Option<&'static str> {
    let br = text.to_lowercase();
    if br.contains("diagrama") && SEARCHING_ROOTS.iter().any(|r| br.contains(r)) {
        return Some("diagrams are detected");
    }
    if br.contains("glif") && !GLYPH_READING_ROOTS.iter().any(|r| br.contains(r)) {
        return Some("a move's sign is \"sinal\"");
    }
    phrases.iter().any(|p| br.contains(p)).then_some("a label §2.8.2 renamed")
}

/// Words that say "search" or "scan" in English: never what detecting diagrams is (§2.1). A
/// "scanned" book stays: it is a kind of book, not the action.
const SEARCHING_WORDS: [&str; 7] = ["scan", "scans", "scanning", "search", "searches", "searched", "searching"];
/// An English sentence that names one of these may say "glyph": the characters the OCR reads.
const ENGLISH_GLYPH_READING_ROOTS: [&str; 4] = ["model", "reader", "font", "ocr"];
/// The English labels §2.8.2 and the help of 2026-10-31 retired (their Portuguese are
/// `RENAMED_PHRASES` and `HELP_RENAMED_PHRASES`); "Dock" is checked as a word of its own.
const ENGLISH_RENAMED_PHRASES: [&str; 4] = ["link the whole book", "bring it back", "chess diagrams", "export anyway"];

/// Why one sentence of the English help breaks the glossary, if it does: diagrams are detected,
/// never searched for or scanned; a move's symbol is a sign, and "glyph" is only the characters
/// the OCR reads; no label §2.8.2 retired.
fn english_glossary_breach(text: &str) -> Option<&'static str> {
    let en = text.to_lowercase();
    let words: Vec<&str> = en.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).collect();
    if words.iter().any(|w| w.starts_with("diagram")) && words.iter().any(|w| SEARCHING_WORDS.contains(w)) {
        return Some("diagrams are detected");
    }
    if en.contains("glyph") && !ENGLISH_GLYPH_READING_ROOTS.iter().any(|r| en.contains(r)) {
        return Some("a move's symbol is a \"sign\"");
    }
    (ENGLISH_RENAMED_PHRASES.iter().any(|p| en.contains(p)) || words.contains(&"dock")).then_some("a label §2.8.2 renamed")
}

/// The help's source (plan A9-E1): `docs/chess/ajuda/ajuda.html`, which the PDF is printed from.
fn help_source() -> String {
    help_file("ajuda.html")
}

/// The English help's source (plan A9-E1e): `docs/chess/ajuda/help-en.html`, which
/// "Help - Chess Tools.pdf" is printed from.
fn english_help_source() -> String {
    help_file("help-en.html")
}

/// A file of the help's folder, `docs/chess/ajuda`, with its line ends as LF.
fn help_file(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/chess/ajuda").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).replace("\r\n", "\n")
}

/// The help without its comments, so a tag a comment names (the bold tag of the rules) is never
/// taken for markup.
fn without_comments(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(open) = rest.find("<!--") {
        out.push_str(&rest[..open]);
        rest = match rest[open..].find("-->") {
            Some(close) => &rest[open + close + 3..],
            None => "",
        };
    }
    out.push_str(rest);
    out
}

/// The names the help quotes in bold (`<b>`), their markup out and their spaces joined.
fn bold_names(html: &str) -> Vec<String> {
    let source = without_comments(html);
    let mut named = Vec::new();
    let mut rest = source.as_str();
    while let Some(open) = rest.find("<b>") {
        rest = &rest[open + 3..];
        let Some(close) = rest.find("</b>") else { break };
        named.push(help_text(&rest[..close]).split_whitespace().collect::<Vec<_>>().join(" "));
        rest = &rest[close + 4..];
    }
    named
}

/// The English help's prose: no comment, and no control's name (`<b>`) or literal (`<code>`),
/// which say what the app and the files say ("Glyph palette", `chess-glyphs.onnx`).
fn english_help_prose(html: &str) -> String {
    let mut text = without_comments(html);
    for tag in ["b", "code"] {
        let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
        let mut out = String::with_capacity(text.len());
        let mut rest = text.as_str();
        while let Some(at) = rest.find(&open) {
            out.push_str(&rest[..at]);
            rest = &rest[at..];
            let Some(end) = rest.find(&close) else { break };
            out.push(' ');
            rest = &rest[end + close.len()..];
        }
        out.push_str(rest);
        text = out;
    }
    text
}

/// Every sentence of the English help's prose that breaks the glossary, with the reason.
fn english_help_breaches(source: &str) -> Vec<String> {
    help_sentences(&help_text(&english_help_prose(source)))
        .into_iter()
        .filter_map(|s| english_glossary_breach(&s).map(|why| format!("help-en ({why}): {s}")))
        .collect()
}

/// The help's text without its markup: comments, `<style>` and tags out (an inline tag joins its
/// words, any other ends a block), the entities the help uses decoded. Plain text passes through.
fn help_text(html: &str) -> String {
    const INLINE: [&str; 10] = ["b", "strong", "i", "em", "kbd", "code", "a", "span", "sup", "sub"];
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let (end, skip) = if rest.starts_with("<!--") {
            ("-->", true)
        } else if rest.starts_with("<style") {
            ("</style>", true)
        } else {
            (">", false)
        };
        let Some(close) = rest.find(end) else { break };
        let tag = &rest[1..close];
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        if skip || !INLINE.contains(&name.to_ascii_lowercase().as_str()) {
            out.push_str("\n\n");
        }
        rest = &rest[close + end.len()..];
    }
    out.push_str(rest);
    out.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&")
}

/// The help's sentences: its blocks (split at blank lines) with their lines joined, cut after
/// `.`, `!`, `?` and `;`.
fn help_sentences(text: &str) -> Vec<String> {
    let mut sentences = Vec::new();
    for block in text.split("\n\n") {
        let joined = block.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut start = 0;
        let chars: Vec<(usize, char)> = joined.char_indices().collect();
        for (k, (at, c)) in chars.iter().enumerate() {
            let next_is_space = chars.get(k + 1).is_some_and(|(_, n)| *n == ' ');
            if matches!(c, '.' | '!' | '?' | ';') && next_is_space {
                sentences.push(joined[start..at + c.len_utf8()].to_owned());
                start = at + c.len_utf8();
            }
        }
        sentences.push(joined[start..].to_owned());
    }
    sentences.into_iter().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect()
}

/// Every sentence of the help that breaks the glossary, with the reason.
fn help_breaches(source: &str) -> Vec<String> {
    let phrases: Vec<&str> = RENAMED_PHRASES.iter().chain(HELP_RENAMED_PHRASES.iter()).copied().collect();
    help_sentences(&help_text(source)).into_iter().filter_map(|s| glossary_breach(&s, &phrases).map(|why| format!("help ({why}): {s}"))).collect()
}

/// Plan A9-I14 (§2.1, §2.8.2; findings A6-21, R10-06): one word per concept, checked by root and
/// not by phrase, over the texts the chess surfaces show (the chess files' `tl!` literals and
/// the engine's chess commands) in English and in the Brazilian catalogue. Detecting diagrams
/// is never "scan" (English), nor "procurar", "busca" or "varredura" (Portuguese) in a text
/// about diagrams; a move's sign is "sinal", and "glifo" is only the characters the OCR reads
/// (with a model, a reader, a font or the OCR in the same text); the book is aligned to its
/// PGN, never "ligado" by the action; Back to the main window, never "Encaixar". Since plan
/// A9-E1 (finding R10-03) the help's source is held to the same rules, sentence by sentence,
/// and to the other old names the help of 2026-10-31 used; since plan A9-E1e the English help's
/// prose is too, in English words (no "search" or "scan" in a sentence about diagrams, "glyph"
/// only beside the OCR, its model, reader or font, none of the retired English labels). Its
/// bold names and code are left out of that: the English interface itself names a move's signs
/// glyphs ("Glyph palette"), and a file is `chess-glyphs.onnx`.
#[test]
fn the_chess_texts_keep_the_glossary() {
    let mut shown: std::collections::BTreeSet<String> = chess_texts().into_iter().map(|(_, source)| source).collect();
    shown.extend(pdfcraft_engine::commands::COMMANDS.iter().filter(|c| c.id.starts_with("chess.")).map(|c| c.label.to_owned()));
    let mut breaches = Vec::new();
    for text in &shown {
        let en = text.to_lowercase();
        if en.contains("diagram") && en.contains("scan") {
            breaches.push(format!("en: {text}"));
        }
    }
    let pt = PT_BR;
    for line in pt.lines().filter(|l| !l.starts_with('#')) {
        let mut parts = line.split('\t');
        let (Some(_), Some(source), Some(translation)) = (parts.next(), parts.next(), parts.next()) else { continue };
        if !shown.contains(source) {
            continue;
        }
        // The English source says a text is about diagrams even where the translation doesn't.
        let about_diagrams = if source.to_lowercase().contains("diagram") { format!("diagrama {translation}") } else { translation.to_owned() };
        if glossary_breach(&about_diagrams, &RENAMED_PHRASES).is_some() {
            breaches.push(format!("pt-br: {source} → {translation}"));
        }
    }
    breaches.extend(help_breaches(&help_source()));
    breaches.extend(english_help_breaches(&english_help_source()));
    assert!(breaches.is_empty(), "texts off the glossary ({}):\n{}", breaches.len(), breaches.join("\n"));
}

/// Whether `shown` is the catalogue text `label` with its `{placeholders}` filled in.
fn fills(label: &str, shown: &str) -> bool {
    let mut parts = Vec::new();
    let mut rest = label;
    while let (Some(open), Some(close)) = (rest.find('{'), rest.find('}')) {
        if close < open {
            break;
        }
        parts.push(&rest[..open]);
        rest = &rest[close + 1..];
    }
    parts.push(rest);
    let [first, middle @ .., last] = parts.as_slice() else { return label == shown };
    let Some(mut tail) = shown.strip_prefix(first) else { return false };
    for part in middle {
        // A placeholder stands for at least one character.
        let Some(skip) = tail.chars().next().map(char::len_utf8) else { return false };
        let Some(at) = tail[skip..].find(part) else { return false };
        tail = &tail[skip + at + part.len()..];
    }
    tail.len() > last.len() && tail.ends_with(last)
}

/// Whether a catalogue text has words of its own besides its `{placeholders}`: one made of
/// placeholders and punctuation alone ("{n} {kind}", "{0}: {1}") would take any name at all.
fn has_words(label: &str) -> bool {
    let mut literal = String::new();
    let mut rest = label;
    while let (Some(open), Some(close)) = (rest.find('{'), rest.find('}')) {
        if close < open {
            break;
        }
        literal.push_str(&rest[..open]);
        rest = &rest[close + 1..];
    }
    literal.push_str(rest);
    literal.chars().any(char::is_alphabetic)
}

/// Whether `name`, quoted in bold by a help, is one of the catalogue's `labels`: word for word,
/// or a label's `{placeholders}` filled with anything, so long as the label has words of its
/// own (plan A9-E1e: "{n} {kind}" used to take every name with a space in it).
fn is_a_label(labels: &[&str], name: &str) -> bool {
    labels.iter().any(|l| *l == name || (l.contains('{') && has_words(l) && fills(l, name)))
}

/// Plan A9-E1: every UI name the help quotes in bold (`<b>`) is a text of the Brazilian
/// catalogue, word for word (a `{placeholder}` filled with anything, in a text that has words
/// of its own besides them since plan A9-E1e), so a renamed control can't leave the help
/// naming one the app no longer has.
#[test]
fn the_help_names_only_what_the_app_shows() {
    if !needs_catalogs() {
        return;
    }
    let pt = Lang::from_code("pt-br").expect("pt-br registered").catalog_texts().collect::<Vec<_>>().join("\n");
    let labels: Vec<&str> = pt
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split('\t').nth(2))
        .flat_map(|t| t.split('|'))
        .filter(|t| !t.is_empty())
        .collect();
    let named = bold_names(&help_source());
    assert!(named.len() > 200, "the help quotes the app's controls in bold: {}", named.len());
    let unknown: std::collections::BTreeSet<&String> = named.iter().filter(|n| !is_a_label(&labels, n)).collect();
    assert!(
        unknown.is_empty(),
        "the help names {} controls the app doesn't show:\n{}",
        unknown.len(),
        unknown.into_iter().cloned().collect::<Vec<_>>().join("\n")
    );
}

/// Plan A9-E1e: every UI name the English help quotes in bold (`<b>`) is a text the interface
/// shows in English, the catalogue's source word for word (the second column of `pt-br.tsv`,
/// the text of the `tl!` calls; a command id's row, `@id`, is no text), a `{placeholder}` filled
/// with anything in a text that has words of its own, as the Portuguese check takes them.
#[test]
fn the_english_help_names_only_what_the_app_shows() {
    if !needs_catalogs() {
        return;
    }
    let pt = Lang::from_code("pt-br").expect("pt-br registered").catalog_texts().collect::<Vec<_>>().join("\n");
    let labels: Vec<&str> = pt
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut columns = l.split('\t');
            let (context, source, _) = (columns.next()?, columns.next()?, columns.next()?);
            (context != "@id").then_some(source)
        })
        .flat_map(|t| t.split('|'))
        .filter(|t| !t.is_empty())
        .collect();
    let named = bold_names(&english_help_source());
    assert!(named.len() > 200, "the English help quotes the app's controls in bold: {}", named.len());
    let unknown: std::collections::BTreeSet<&String> = named.iter().filter(|n| !is_a_label(&labels, n)).collect();
    assert!(
        unknown.is_empty(),
        "the English help names {} controls the app doesn't show:\n{}",
        unknown.len(),
        unknown.into_iter().cloned().collect::<Vec<_>>().join("\n")
    );
}

/// Plan A9-I14 (finding A6-26): counts in the language's groups of digits ("12.691 lances").
#[test]
fn counts_are_written_with_the_languages_digit_groups() {
    if !needs_catalogs() {
        return;
    }
    let lang = |code: &str| Lang::from_code(code).expect("registered");
    assert_eq!(number_in(Lang::EN, 12_691), "12,691");
    assert_eq!(number_in(Lang::EN, 999), "999");
    assert_eq!(number_in(Lang::EN, 1_234_567), "1,234,567");
    assert_eq!(number_in(lang("pt-br"), 12_691), "12.691");
    assert_eq!(number_in(lang("pt-br"), 1_234), "1.234");
    assert_eq!(number_in(lang("es"), 1_234), "1234");
    assert_eq!(number_in(lang("es"), 12_345), "12.345");
    assert_eq!(number_in(lang("fr"), 12_691), "12\u{202f}691");
    assert_eq!(number_in(lang("ru"), 12_691), "12\u{a0}691");
    assert_eq!(number_in(lang("te"), 1_234_567), "12,34,567");
    assert_eq!(number_in(lang("te"), 12_345), "12,345");
    assert_eq!(number_in(Lang::EN, u64::MAX), "18,446,744,073,709,551,615");
    assert_eq!(number_in(Lang::EN, 0), "0");
    assert_eq!(trn(lang("pt-br"), 12_691, "{n} move", "{n} moves"), "12.691 lances");
}

/// The In the book filter's pawns (plan A9-N16b) are in their own context: the plain "Passed"
/// is a check's result ("Aprovado" in Brazilian Portuguese), a passed pawn is "Passados"
/// (lane B, A9-E1). In every catalogue the pawn's word is another than the check's.
#[test]
fn a_passed_pawn_is_not_a_passed_check() {
    if !needs_catalogs() {
        return;
    }
    let pt = Lang::from_code("pt-br").expect("pt-br registered");
    assert_eq!(tr_ctx(pt, "pawn structure", "Passed"), "Passados");
    assert_eq!(tr(pt, "Passed"), "Aprovado");
    assert_eq!(tr_ctx(Lang::EN, "pawn structure", "Passed"), "Passed");
    for lang in fork_languages() {
        assert_ne!(tr_ctx(lang, "pawn structure", "Passed"), tr(lang, "Passed"), "{}", lang.code());
    }
}
