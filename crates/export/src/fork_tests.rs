//! Tests of links, and of the text the writers let through.

use super::*;
use crate::as_word::positioned;
use crate::links::MAX_URI;
use crate::reading_flow::rtf_text;
use crate::tests::{docx, page, part};

/// What [`esc`] wrote, read back as XML reads it.
fn xml_unescape(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let (c, len) =
            [("&amp;", '&'), ("&lt;", '<'), ("&gt;", '>'), ("&quot;", '"')].iter().find(|(e, _)| tail.starts_with(e)).map(|(e, c)| (*c, e.len()))?;
        out.push(c);
        rest = &tail[len..];
    }
    out.push_str(rest);
    Some(out)
}

/// What [`rtf_text`] wrote, read back as RTF reads it: `\{`, `\}`, `\\` and `\uN?` (UTF-16
/// units as signed numbers, the `?` the fallback a reader skips).
fn rtf_unescape(s: &str) -> Option<String> {
    let mut units: Vec<u16> = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next()? {
                c @ ('\\' | '{' | '}') => units.push(c as u16),
                'u' => {
                    let mut n = String::new();
                    while let Some(d) = chars.peek().copied().filter(|d| *d == '-' || d.is_ascii_digit()) {
                        n.push(d);
                        chars.next();
                    }
                    units.push(n.parse::<i16>().ok()? as u16);
                    (chars.next()? == '?').then_some(())?;
                }
                _ => return None,
            },
            '{' | '}' => return None,
            c => units.push(u16::try_from(u32::from(c)).ok()?),
        }
    }
    String::from_utf16(&units).ok()
}

proptest::proptest! {
    /// Plan A9-Q3b (A7-08): any text, as a Word part writes it, is XML text that reads back
    /// to the text without what XML refuses ([`allowed`]): no `<`, `>` or `"` of its own and
    /// every `&` an entity.
    #[test]
    fn docx_text_reads_back(text in "\\PC{0,64}|[\\x00-\\x20&<>\"'\\u{fdd0}\\u{fffe}\\u{ffff}\\u{1fffe}a-z]{0,64}") {
        let written = esc(&text);
        proptest::prop_assert!(!written.contains(['<', '>', '"']), "{:?}", written);
        proptest::prop_assert!(written.chars().all(allowed));
        let kept: String = text.chars().filter(|c| allowed(*c)).collect();
        proptest::prop_assert_eq!(xml_unescape(&written), Some(kept));
    }

    /// Any text, as RTF writes it, is 7-bit text whose braces and backslashes are escaped,
    /// and reads back to the text without what Word refuses.
    #[test]
    fn rtf_text_reads_back(text in "\\PC{0,64}|[\\x00-\\x20{}\\\\\\u{e9}\\u{1f600}\\u{fffe}a-z]{0,64}") {
        let written = rtf_text(&text);
        proptest::prop_assert!(written.is_ascii(), "{:?}", written);
        let kept: String = text.chars().filter(|c| allowed(*c)).collect();
        proptest::prop_assert_eq!(rtf_unescape(&written), Some(kept), "{:?}", written);
    }
}

#[test]
fn link_target_accepts_only_web_and_mail_addresses() {
    assert_eq!(link_target(" https://lichess.org/analysis/8/8 ").as_deref(), Some("https://lichess.org/analysis/8/8"));
    assert_eq!(link_target("HTTP://a.example/x?q=1&r=2").as_deref(), Some("HTTP://a.example/x?q=1&r=2"));
    assert_eq!(link_target("mailto:someone@example.org").as_deref(), Some("mailto:someone@example.org"));
    // What RTF, a field's quotes or a URI cannot hold bare is percent-encoded.
    assert_eq!(link_target("https://e.example/a b\"{}\\é").as_deref(), Some("https://e.example/a%20b%22%7B%7D%5C%C3%A9"));
    for refused in [
        "javascript:alert(1)",
        "JavaScript:alert(1)",
        "file:///etc/passwd",
        "data:text/html,x",
        "/relative",
        "",
        "https:",
        "https://",
        "mailto:",
        "https://a\n.example",
    ] {
        assert_eq!(link_target(refused), None, "{refused:?}");
    }
    assert_eq!(link_target(&format!("https://e.example/{}", "a".repeat(MAX_URI))), None);
}

/// A page with a lichess address under a link, an address in a `javascript:` link and one
/// whose URI needs escaping in every format.
fn linked_page() -> Page {
    let b = |t: &str, y: f64| Block {
        text: t.into(),
        rect: [72.0, y, 500.0, y + 10.0],
        size: 10.0,
        bold: false,
        italic: false,
        color: [0.0; 3],
        rotation: 0.0,
        space_around: [false; 2],
    };
    Page {
        width: 612.0,
        height: 792.0,
        blocks: vec![
            b("Analyze on lichess: https://lichess.org/analysis/8/8/8/8/8/8/8/8_w_-_-_0_1", 700.0),
            b("Click me for a surprise", 650.0),
            b("Quoted <address> & more", 600.0),
            b("Plain text under no link", 550.0),
        ],
        images: Vec::new(),
        background: None,
        rules: Vec::new(),
        links: vec![
            Link { rect: [70.0, 695.0, 510.0, 715.0], uri: "https://lichess.org/analysis/8/8/8/8/8/8/8/8_w_-_-_0_1".into() },
            Link { rect: [70.0, 645.0, 510.0, 665.0], uri: "javascript:alert(1)".into() },
            Link { rect: [510.0, 615.0, 70.0, 595.0], uri: "https://e.example/?a=1&b=\"<q>\"".into() },
        ],
    }
}

/// The `Target` of every hyperlink of a Word package's body, through its relationship, after
/// checking that both parts are well-formed and every relationship is external.
fn word_link_targets(zip: &[u8]) -> Vec<(String, String)> {
    let xml = part(zip, "word/document.xml");
    let rels = part(zip, "word/_rels/document.xml.rels");
    let doc = roxmltree::Document::parse(&xml).unwrap_or_else(|e| panic!("document.xml: {e}\n{xml}"));
    let rel_doc = roxmltree::Document::parse(&rels).unwrap_or_else(|e| panic!("rels: {e}\n{rels}"));
    const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    doc.descendants()
        .filter(|n| n.has_tag_name("hyperlink"))
        // A text box is written twice, the second time for readers without DrawingML shapes.
        .filter(|n| !n.ancestors().any(|a| a.has_tag_name("Fallback")))
        .map(|h| {
            let id = h.attribute((R, "id")).unwrap_or_else(|| panic!("a hyperlink without r:id in {xml}"));
            let rel = rel_doc.descendants().find(|n| n.attribute("Id") == Some(id)).unwrap_or_else(|| panic!("no relationship {id} in {rels}"));
            assert_eq!(rel.attribute("Type"), Some("http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink"));
            assert_eq!(rel.attribute("TargetMode"), Some("External"));
            let text: String = h.descendants().filter(|n| n.has_tag_name("t")).filter_map(|n| n.text()).collect();
            (rel.attribute("Target").unwrap_or_default().to_owned(), text)
        })
        .collect()
}

#[test]
fn word_writes_links_as_hyperlinks_with_external_relationships() {
    let zip = docx(&[linked_page()], "Links");
    let links = word_link_targets(&zip);
    assert_eq!(
        links,
        [
            (
                "https://lichess.org/analysis/8/8/8/8/8/8/8/8_w_-_-_0_1".to_owned(),
                "Analyze on lichess: https://lichess.org/analysis/8/8/8/8/8/8/8/8_w_-_-_0_1".to_owned()
            ),
            ("https://e.example/?a=1&b=%22%3Cq%3E%22".to_owned(), "Quoted <address> & more".to_owned()),
        ]
    );
    let xml = part(&zip, "word/document.xml");
    assert!(xml.contains("<w:rStyle w:val=\"Hyperlink\"/>"), "{xml}");
    assert!(part(&zip, "word/styles.xml").contains("w:styleId=\"Hyperlink\""));
    // The javascript: link is refused: its text stays, plain, and the address is nowhere.
    assert!(xml.contains("Click me for a surprise"));
    assert!(!zip.windows(10).any(|w| w.eq_ignore_ascii_case(b"javascript")));
    assert!(!part(&zip, "word/_rels/document.xml.rels").to_ascii_lowercase().contains("javascript"));
    // One relationship per address, however many paragraphs link to it.
    let twice = Page { blocks: [linked_page().blocks, linked_page().blocks].concat(), ..linked_page() };
    let rels = part(&docx(&[twice], "Links"), "word/_rels/document.xml.rels");
    assert_eq!(rels.matches("relationships/hyperlink\"").count(), 2, "{rels}");
}

#[test]
fn word_keeps_links_on_positioned_pages() {
    let mut p = linked_page();
    p.blocks.push(Block { rotation: 30.0, rect: [100.0, 100.0, 200.0, 150.0], ..p.blocks[3].clone() });
    assert!(positioned(&p));
    let zip = docx(&[p], "Links");
    assert!(part(&zip, "word/document.xml").contains("<v:textbox"));
    assert_eq!(word_link_targets(&zip).len(), 2);
}

#[test]
fn rtf_and_html_write_links_as_hyperlinks() {
    let r = rtf(&[linked_page()]);
    for (target, text) in [
        ("https://lichess.org/analysis/8/8/8/8/8/8/8/8_w_-_-_0_1", "Analyze on lichess: https://lichess.org/analysis/8/8/8/8/8/8/8/8_w_-_-_0_1"),
        ("https://e.example/?a=1&b=%22%3Cq%3E%22", "Quoted <address> & more"),
    ] {
        let field = r.split("{\\field").find(|f| f.contains(&format!("{{\\*\\fldinst{{HYPERLINK \"{target}\"}}}}"))).unwrap_or_else(|| panic!("{r}"));
        assert!(field.contains(&format!("{text}}}")), "{field}");
    }
    assert_eq!(r.matches("HYPERLINK").count(), 2, "{r}");
    assert!(r.contains("Click me for a surprise") && !r.to_ascii_lowercase().contains("javascript"), "{r}");
    assert_eq!(r.matches('{').count(), r.matches('}').count(), "{r}");
    let h = html(&[linked_page()], "Links");
    assert!(h.contains("<a href=\"https://e.example/?a=1&amp;b=%22%3Cq%3E%22\">Quoted &lt;address&gt; &amp; more</a>"), "{h}");
    assert!(!h.to_ascii_lowercase().contains("javascript"));
}

/// A link inside a sentence is only its own words' in every format, and HTML without the links is
/// the document the shared writer makes: head, styles, pictures and page breaks.
#[test]
fn a_link_inside_a_sentence_covers_its_own_words() {
    let mut p = page();
    let run =
        |text: &str, x0: f64, x1: f64| Block { text: text.into(), rect: [x0, 200.0, x1, 211.0], size: 11.0, bold: false, ..p.blocks[0].clone() };
    let link = Block { bold: true, color: [0.0, 0.0, 1.0], ..run("the site", 103.0, 150.0) };
    let sentence = [run("Visit", 72.0, 100.0), link, run("for more.", 153.0, 200.0)];
    p.blocks.extend(sentence);
    let plain = [p.clone(), p.clone()];
    p.links = vec![Link { rect: [102.0, 198.0, 151.0, 213.0], uri: "https://e.example/".into() }];
    let linked = [p.clone(), p];
    for write in [html, html_simple] {
        let h = write(&linked, "Links & more");
        assert_eq!(h.matches("<a href=\"https://e.example/\">").count(), 2, "{h}");
        assert!(h.contains("Visit <a href="), "{h}");
        assert_eq!(h.replace("<a href=\"https://e.example/\">", "").replace("</a>", ""), write(&plain, "Links & more"));
    }
    let word = word_link_targets(&docx(&linked, "Links"));
    assert_eq!(word.len(), 2);
    assert!(word.iter().all(|(target, text)| target == "https://e.example/" && text.trim() == "the site"), "{word:?}");
}

/// Noncharacters XML discourages reach no format (plan A9-X1a).
#[test]
fn noncharacters_are_left_out_of_every_format() {
    let mut p = page();
    p.blocks[0].text = "Annual\u{FDD0} Rep\u{1FFFE}ort".into();
    let pages = [p];
    let title = "Ti\u{FDEF}tle";
    let zip = docx(&pages, title);
    let slides = pptx(&pages, title).unwrap();
    for (format, s) in [
        ("docx", part(&zip, "word/document.xml") + &part(&zip, "docProps/core.xml")),
        ("pptx", part(&slides, "ppt/slides/slide1.xml") + &part(&slides, "docProps/core.xml")),
        ("html", html(&pages, title)),
        ("markdown", markdown(&pages) + title.replace('\u{FDEF}', "").as_str()),
    ] {
        assert!(s.contains("Annual Report") && s.contains("Title"), "{format}: {s}");
        assert!(s.chars().all(allowed), "{format}: {s:?}");
    }
    assert!(rtf(&pages).contains("Annual Report"));
}
