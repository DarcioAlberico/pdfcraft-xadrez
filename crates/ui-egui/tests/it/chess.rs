//! Chess ▸ Diagrams in the real shell (egui_kittest): scanning a page, the boxes on it, the
//! Chess diagrams panel and what it does (blueprint S16a). The PDF is built here: a board set in
//! the Chess Merida diagram font, read exactly without a model, and a board drawn as filled
//! squares, which is found and, without the user's piece model, not read.

use std::sync::Arc;

use egui::Pos2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use pdfcraft_engine::{Edit, NewAnnotation, Shape, Style};
use pdfcraft_ui_egui::{PdfCraftApp, RightPanel};

use crate::gpu;
use crate::support;

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
/// The start position in the Chess Merida layout, top rank first: light squares lower case, dark
/// upper case; empty light ' ', empty dark '+'.
const MERIDA_START: [&str; 8] = ["tMvWlVmT", "OoOoOoOo", " + + + +", "+ + + + ", " + + + +", "+ + + + ", "pPpPpPpP", "RnBqKbNr"];

/// A 600 × 800 pt page with the start position in a diagram font, top left (x 60..220, y
/// 580..740 in user space), and a board of filled squares under it (x 60..220, y 240..400).
fn boards() -> Vec<u8> {
    boards_with("")
}

/// [`boards`] with a line of `moves` in Helvetica between the two boards (y 540).
fn boards_with(moves: &str) -> Vec<u8> {
    boards_catalog(moves, "<< /Type /Catalog /Pages 2 0 R >>")
}

/// [`boards_with`] whose document catalog is `catalog` (object 1, its pages object 2).
fn boards_catalog(moves: &str, catalog: &str) -> Vec<u8> {
    let mut content = if moves.is_empty() { String::new() } else { format!("BT /F2 11 Tf 60 540 Td ({moves}) Tj ET\n") };
    content.push_str(&font_board(&MERIDA_START.map(String::from)));
    content.push_str("0.45 g\n");
    for rank in 0..8 {
        for file in 0..8 {
            if (rank + file) % 2 == 0 {
                content.push_str(&format!("{} {} 20 20 re\n", 60 + file * 20, 240 + rank * 20));
            }
        }
    }
    content.push_str("f\n");
    pdf_of(&content, catalog)
}

/// The board `rows` (top rank first) set in the Chess Merida font, top left (x 60..220, y 580..740).
fn font_board(rows: &[String; 8]) -> String {
    let mut content = String::from("BT /F1 20 Tf 60 724 Td ");
    for (i, line) in rows.iter().enumerate() {
        if i > 0 {
            content.push_str("0 -20 Td ");
        }
        content.push_str(&format!("({line}) Tj "));
    }
    content.push_str("ET\n");
    content
}

/// `placement` (a FEN's first field) in the Chess Merida layout of [`MERIDA_START`]: a white piece
/// is its letter in lower case on a light square and upper case on a dark one, a black one `o m v
/// t w l` for `p n b r q k`, likewise; an empty square a space (light) or `+` (dark).
fn merida(placement: &str) -> [String; 8] {
    let mut rows: [String; 8] = Default::default();
    for (r, (row, out)) in placement.split('/').zip(rows.iter_mut()).enumerate() {
        for c in row.chars() {
            let n = c.to_digit(10).unwrap_or(0);
            for _ in 0..n.max(u32::from(n == 0)) {
                // a8 is light.
                let light = (out.chars().count() + r) % 2 == 0;
                let glyph = match "PNBRQKpnbrqk".find(c) {
                    Some(i) if n == 0 => ['p', 'n', 'b', 'r', 'q', 'k', 'o', 'm', 'v', 't', 'w', 'l'][i],
                    _ => ' ',
                };
                out.push(match (glyph, light) {
                    (' ', true) => ' ',
                    (' ', false) => '+',
                    (g, true) => g,
                    (g, false) => g.to_ascii_uppercase(),
                });
            }
        }
    }
    rows
}

/// A page with the position `placement` in a diagram font, top left, and `caption` under it.
fn captioned_board(placement: &str, caption: &str) -> Vec<u8> {
    let content = format!("{}BT /F2 10 Tf 60 566 Td ({caption}) Tj ET\n", font_board(&merida(placement)));
    pdf_of(&content, "<< /Type /Catalog /Pages 2 0 R >>")
}

/// A one-page PDF of 600 × 800 pt drawing `content`, with the Chess Merida font as F1 and
/// Helvetica as F2, whose document catalog is `catalog` (object 1, its pages object 2).
fn pdf_of(content: &str, catalog: &str) -> Vec<u8> {
    let widths = vec!["1000"; 95].join(" ");
    let objs = [
        catalog.to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 600 800] >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 5 0 R /F2 6 0 R >> >> >>".to_string(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        format!("<< /Type /Font /Subtype /Type1 /BaseFont /ChessMerida /FirstChar 32 /LastChar 126 /Widths [{widths}] >>"),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_string(),
    ];
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    out
}

fn harness() -> Harness<'static, PdfCraftApp> {
    harness_stepping(0.25)
}

#[test]
fn the_merida_layout_is_the_placement() {
    assert_eq!(merida("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR"), MERIDA_START.map(String::from));
}

/// The harness, with frames `step_dt` seconds apart (kittest's default is 0.25 s).
fn harness_stepping(step_dt: f32) -> Harness<'static, PdfCraftApp> {
    harness_on(boards(), step_dt)
}

/// Open the menu of the Diagrams list's row whose name starts with `row`, as its context menu.
#[track_caller]
fn row_menu(h: &mut Harness<'static, PdfCraftApp>, row: &str) {
    h.get_all_by_label_contains(row).next().expect("the row is listed").click_secondary();
    h.run_steps(2);
}

/// How long a test waits for work on another thread before it gives up: a net against a hang,
/// never a clock the test races. The waits are woken by the work (plan A9-Q4b, finding A7-15:
/// they slept and polled for 4–10 s, which a machine busy with other builds overran).
const NET: std::time::Duration = std::time::Duration::from_secs(60);

/// The harness on the PDF `bytes`.
fn harness_on(bytes: Vec<u8>, step_dt: f32) -> Harness<'static, PdfCraftApp> {
    harness_with(bytes, step_dt, egui::vec2(1400.0, 1000.0), None)
}

/// Pin "no piece model" for this test process, whatever `PDFCRAFT_MODELS` or a `models` folder
/// beside the executable hold: the drawn boards here then always go to review, so the tests that
/// walk the review queue test it instead of returning early when the user's model reads them
/// (plan A9-Q1a). Installed models are used wherever no folder is chosen, and none is here.
fn no_piece_model() {
    let (none, _) = pdfcraft_engine::chess::pdfcraft_chessvision::models::ChessModels::from_files(Vec::new());
    pdfcraft_engine::chess::install_models(Some(none));
}

/// The harness on the PDF `bytes` in a window of `size`.
fn harness_sized(bytes: Vec<u8>, size: egui::Vec2) -> Harness<'static, PdfCraftApp> {
    harness_with(bytes, 0.25, size, None)
}

/// The harness on `bytes`, its diagram corrections kept in `corrections` (a folder) when given.
fn harness_with(bytes: Vec<u8>, step_dt: f32, size: egui::Vec2, corrections: Option<std::path::PathBuf>) -> Harness<'static, PdfCraftApp> {
    no_piece_model();
    let mut h = Harness::builder().with_size(size).with_step_dt(step_dt).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::support::inline_chess_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        if let Some(dir) = corrections {
            app.chess.corrections.use_folder(dir);
        }
        app.open_bytes(&egui::Context::default(), "boards.pdf", None, bytes).unwrap();
        app
    });
    h.run_steps(4);
    h
}

/// A point of page 1 given in user space (y up), on screen.
fn on_page(h: &Harness<'static, PdfCraftApp>, x: f32, y: f32) -> Pos2 {
    let r = h.state().views[0].page_screen_rect(0).expect("page 1 on screen");
    let k = r.width() / 600.0;
    r.min + egui::vec2(x * k, (800.0 - y) * k)
}

fn diagrams(h: &Harness<'static, PdfCraftApp>) -> usize {
    h.state().chess.results().map_or(0, |r| r.count())
}

#[test]
fn scanning_lists_the_diagrams_with_their_positions_and_marks_them_on_the_page() {
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    assert!(h.state().chess.run.is_none(), "the scan ran inline and finished");
    assert_eq!(h.state().right(), Some(RightPanel::Chess), "scanning shows the panel");
    assert_eq!(diagrams(&h), 2);
    assert_eq!(h.state().said(), Some("2 diagrams · 1 to review"));
    // The font diagram is first in reading order (the left column, top to bottom), read exactly.
    h.get_by_label("Diagram 1 · Position read");
    // Its FEN is in the row's tooltip (and its menu), not on the row (plan A8, P2a1).
    assert!(h.query_by_label(START_FEN).is_none());
    h.get_by_label("Diagram 1 · Position read").hover();
    h.run_steps(4);
    h.get_by_label_contains(START_FEN);
    let second = h
        .get_all_by_label_contains("Diagram 2 · ")
        .next()
        .expect("the drawn board is listed")
        .accesskit_node()
        .label()
        .unwrap_or_default()
        .to_string();
    assert_eq!(h.state().chess.results().and_then(|r| r.diagram(0, 1)).map(|d| d.0), Some([60.0, 240.0, 220.0, 400.0]), "{second}");

    // Copy FEN, in the row's menu, puts the position on the clipboard.
    row_menu(&mut h, "Diagram 1 · ");
    h.get_by_label("Copy FEN").click();
    let mut copied = false;
    for _ in 0..3 {
        h.step();
        copied |= h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == START_FEN));
    }
    assert!(copied, "the FEN was copied");
    // Open in lichess opens the analysis board on that position.
    row_menu(&mut h, "Diagram 1 · ");
    h.get_by_label("Open in lichess").click();
    assert_eq!(
        crate::support::step_collecting_urls(&mut h, 3).last().map(String::as_str),
        Some("https://lichess.org/analysis/rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR%20w%20KQkq%20-%200%201")
    );

    // Picking a diagram in the panel goes to it and outlines it on the page.
    h.get_by_label(&second).click();
    h.run_steps(2);
    assert_eq!(h.state().chess.results().and_then(|r| r.selected), Some(pdfcraft_engine::chess::DiagramAt::new(0, 1)));
    assert_eq!(h.state().views[0].session.flash.map(|f| (f.0, f.1)), Some((0, [60.0, 240.0, 220.0, 400.0])));

    // Clicking a box on the page picks that diagram.
    let at = on_page(&h, 140.0, 660.0);
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
    }
    h.run_steps(3);
    assert_eq!(
        h.state().chess.results().and_then(|r| r.selected),
        Some(pdfcraft_engine::chess::DiagramAt::new(0, 0)),
        "the font diagram was clicked"
    );
}

/// After an edit the list is carried to the document's state now (plan A8, P3b4): the page the
/// edit changed is read again in the background, its boxes are drawn and picked as before, and
/// nothing says the document changed.
#[test]
fn an_edit_keeps_the_scan_and_reads_again_the_page_it_changed() {
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    assert_eq!(diagrams(&h), 2);
    let first = h.state().chess.results().unwrap().pages[0].clone();
    // A comment in a corner: the page changed, its diagrams did not.
    let shape = Shape::Rectangle { rect: [10.0, 10.0, 50.0, 50.0] };
    h.state_mut().apply_edit(
        &egui::Context::default(),
        Edit::AddAnnotation(NewAnnotation { page: 0, style: Style::default_for(&shape), shape, contents: String::new(), author: String::new() }),
    );
    h.run_steps(3);
    assert!(list_is_current(&h));
    assert!(!Arc::ptr_eq(&h.state().chess.results().unwrap().pages[0], &first), "the page changed is read again");
    assert_eq!(diagrams(&h), 2);
    assert!(h.query_by_label("The document changed since its diagrams were detected. Detect them again to update them.").is_none());
    // The boxes are there: clicking one picks it.
    let at = on_page(&h, 140.0, 660.0);
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
    }
    h.run_steps(3);
    assert_eq!(h.state().chess.results().and_then(|r| r.selected), Some(pdfcraft_engine::chess::DiagramAt::new(0, 0)));
}

/// A document that does not allow copying its content can't be scanned, and the user is told
/// why; the same document allowing it is scanned (plan A9-Q4b, finding A7-18: "nothing was
/// scanned" alone held for a scan that never starts, too).
#[test]
fn a_document_that_forbids_copying_is_not_scanned() {
    let scanned = |permissions: i32| {
        let mut doc = pdfcraft_cos::Document::open(std::sync::Arc::new(boards())).unwrap();
        doc.set_encryption(&pdfcraft_cos::NewEncryption {
            algorithm: pdfcraft_cos::Algorithm::Aes256,
            user_password: "",
            owner_password: "owner",
            permissions,
            encrypt_metadata: true,
            seed: [7; 32],
        })
        .unwrap();
        let locked = pdfcraft_cos::write_full(&doc, &Default::default()).unwrap();
        let mut h = harness_on(locked, 0.25);
        h.state_mut().start_chess_scan(true);
        h.run_steps(3);
        h
    };
    // Print only: no copying.
    let h = scanned(0b0100);
    let app = h.state();
    assert!(app.chess.run.is_none() && app.chess.results().is_none(), "nothing was scanned");
    let said = app.said();
    assert_eq!(said, Some("The document's security settings don't allow copying text and images"));
    // Print and copy: the same document is scanned.
    let h = scanned(0b1_0100);
    let app = h.state();
    let id = app.views[0].id;
    assert!(app.chess.results_of(id).is_some_and(|r| r.diagram(0, 0).is_some()), "scanned when copying is allowed");
    assert!(app.all_said().all(|t| !t.contains("security settings")), "{:?}", app.said());
}

/// The position the user set in the editor (blueprint S17), for the drawn board no model read.
const EDITED: &str = "4k3/8/8/8/8/8/8/R3K3 w Q - 0 1";

fn scan_and_edit_second(h: &mut Harness<'static, PdfCraftApp>) {
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    let second = h
        .get_all_by_label_contains("Diagram 2 · ")
        .next()
        .expect("the drawn board is listed")
        .accesskit_node()
        .label()
        .unwrap_or_default()
        .to_string();
    h.get_by_label(&second).click();
    h.run_steps(3);
    let ed = h.state_mut().chess.editor.as_mut().expect("picking a diagram opens the editor");
    assert_eq!((ed.page, ed.index), (0, 1));
    ed.position = pdfcraft_engine::chess::pdfcraft_chess::fen::parse(EDITED).unwrap();
    h.run_steps(2);
}

/// The editor shows the position, says whether it is legal, and a click on the board puts the
/// chosen piece on the square under it.
#[test]
fn the_editor_edits_the_selected_diagrams_position() {
    let mut h = harness();
    scan_and_edit_second(&mut h);
    h.get_by_label("Details").click();
    h.run_steps(2);
    h.get_by_label(EDITED);
    h.get_by_label("Legal position");
    // Click e4 on the board (from White's side: file e = column 4, rank 4 = row 4 from the top).
    let board = h.get_by_label_contains("Diagram board, ").rect();
    let at = board.min + egui::vec2(board.width() * 4.5 / 8.0, board.height() * 4.5 / 8.0);
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
    }
    h.run_steps(3);
    assert_eq!(
        h.state().chess.editor.as_ref().map(|e| e.fen()).as_deref(),
        Some("4k3/8/8/8/4Q3/8/8/R3K3 w Q - 0 1"),
        "the white queen (the default brush) is on e4"
    );
    // Two white kings is not a position, and the panel says which rule it breaks (plan A8, P3b1).
    let ed = h.state_mut().chess.editor.as_mut().unwrap();
    ed.position = pdfcraft_engine::chess::pdfcraft_chess::fen::parse("4K3/8/8/8/8/8/8/R3K3 w - - 0 1").unwrap();
    h.run_steps(2);
    h.get_by_label("Not a legal position: White has more than one king");
    // A castling right the pieces don't allow is taken off, as in the set-up: the rook left a1.
    let ed = h.state_mut().chess.editor.as_mut().unwrap();
    ed.position = pdfcraft_engine::chess::pdfcraft_chess::fen::parse("4k3/8/8/8/8/8/8/1R2K3 w Q - 0 1").unwrap();
    h.run_steps(2);
    assert_eq!(h.state().chess.editor.as_ref().map(|e| e.fen()).as_deref(), Some("4k3/8/8/8/8/8/8/1R2K3 w - - 0 1"));
    h.get_by_label("Legal position");
    // The board says why it can't play a position, too.
    h.state_mut().chess.board_mut().load_fen("4k3/8/8/8/8/8/8/8 w - - 0 1", false, None);
    assert_eq!(
        h.state().chess.board().message.as_deref(),
        Some("Not a legal position (White's king is missing): correct it in the diagram editor to play moves on it.")
    );
}

/// The palette shows the pieces as the board draws them, in two rows under the board, each
/// button named for its piece (not a letter such as `n`): Black knight puts a black knight on the square clicked, and the eraser
/// empties it again.
#[test]
fn the_editors_palette_is_the_pieces_pictures() {
    let mut h = harness();
    scan_and_edit_second(&mut h);
    // (K, Q, k and q are the castling boxes.)
    for letter in ["N", "n", "B", "b", "P", "p"] {
        assert!(h.query_by_label(letter).is_none(), "no {letter} in the palette");
    }
    let board = h.get_by_label_contains("Diagram board, ").rect();
    // The palette is under the board: White's pieces on a row, Black's and the eraser on the next.
    let (white, black, erase) = (h.get_by_label("White knight").rect(), h.get_by_label("Black knight").rect(), h.get_by_label("Erase").rect());
    assert!(white.top() > board.bottom(), "under the board: {white:?}, {board:?}");
    assert!(black.top() >= white.bottom() - 1.0 && (white.center().x - black.center().x).abs() < 4.0, "{white:?} {black:?}");
    let pawn = h.get_by_label("Black pawn").rect();
    assert!((erase.center().y - pawn.center().y).abs() < 1.0 && erase.left() > pawn.right(), "the eraser ends Black's row: {erase:?}");
    // d5 from White's side: column 3, row 3 from the top.
    let d5 = board.min + egui::vec2(board.width() * 3.5 / 8.0, board.height() * 3.5 / 8.0);
    let click_d5 = |h: &mut Harness<'static, PdfCraftApp>| {
        h.hover_at(d5);
        h.run_steps(1);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: d5, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        }
        h.run_steps(3);
    };
    let fen = |h: &Harness<'static, PdfCraftApp>| h.state().chess.editor.as_ref().map(|e| e.fen());
    h.get_by_label("Black knight").click();
    h.run_steps(2);
    click_d5(&mut h);
    assert_eq!(fen(&h).as_deref(), Some("4k3/8/8/3n4/8/8/8/R3K3 w Q - 0 1"), "a black knight on d5");
    h.get_by_label("Erase").click();
    h.run_steps(2);
    click_d5(&mut h);
    assert_eq!(fen(&h).as_deref(), Some("4k3/8/8/8/8/8/8/R3K3 w Q - 0 1"), "d5 is empty again");
}

/// The Diagram tab's labels stay whole, inside the tab, and its main button is in sight at
/// 1366 × 768 (plan A8, P3b2: every main action visible at that size).
#[test]
fn the_editors_labels_are_not_broken_into_letters() {
    let mut h = harness_sized(boards(), egui::vec2(1366.0, 768.0));
    scan_and_edit_second(&mut h);
    let (white, black) = (h.get_by_label("White").rect(), h.get_by_label("Black").rect());
    assert!(black.height() <= white.height() + 0.5, "Black is on one line: {black:?} against {white:?}");
    let board = h.get_by_label_contains("Diagram board, ").rect();
    let confirm = h.get_by_label("Confirm and next").rect();
    let tab = h.state().chess.diagram_tab_rect().expect("the editor was drawn");
    let (left, right) = (tab.left(), tab.right());
    for name in ["Move number:", "To move:", "White", "Black", "1 of 1 to review", "Details", "Legal position", "Confirm and next", "More actions"] {
        let r = h.get_by_label(name).rect();
        // The place in the walk shows as "1/1" (plan A9-I8): narrow, but on one line.
        if name == "1 of 1 to review" {
            assert!(r.height() <= white.height(), "{name} is on one line: {r:?}");
        } else {
            assert!(r.width() >= r.height(), "{name} is wider than tall: {r:?}");
        }
        assert!(r.left() >= left && r.right() <= right, "{name} is inside the tab: {r:?}, from {left} to {right}");
    }
    assert!(confirm.bottom() <= 768.0 && confirm.top() > board.bottom(), "the main button is on screen, under the board: {confirm:?}");
    // The side to move keeps its label: To move:, White and Black on one row.
    let (to_move, white) = (h.get_by_label("To move:").rect(), h.get_by_label("White").rect());
    assert!((to_move.center().y - black.center().y).abs() < 1.0 && (white.center().y - black.center().y).abs() < 1.0, "{to_move:?} {black:?}");
    shot(&mut h, "diagram-tab.png");
}

/// The move number is a field of its own: 35 with Black to move is `b … 35` in the FEN.
#[test]
fn the_editor_sets_the_move_number() {
    let mut h = harness();
    scan_and_edit_second(&mut h);
    h.get_by_label("Move number:");
    h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Move number:").click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Move number:").type_text("35");
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    h.get_by_label("Black").click();
    h.run_steps(2);
    assert_eq!(h.state().chess.editor.as_ref().map(|e| e.fen()).as_deref(), Some("4k3/8/8/8/8/8/8/R3K3 b Q - 0 35"));
}

/// Plan A8 §2.2 in the Diagram tab: castling written out, each box named in full, and a second
/// reading's button saying what it puts on the square.
#[test]
fn the_diagram_tab_says_castling_and_second_readings_in_words() {
    use pdfcraft_engine::chess::pdfcraft_chess::placement::{Color, Piece, PieceKind, Square};
    use pdfcraft_engine::chess::pdfcraft_chess::recognize::Uncertain;
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    h.state_mut().edit_chess_diagram(0, 0, true);
    h.run_steps(3);
    let bishop = Piece { color: Color::White, kind: PieceKind::Bishop };
    let ed = h.state_mut().chess.editor.as_mut().expect("the diagram is open");
    ed.uncertain = vec![
        Uncertain { square: Square::parse("e2").unwrap(), confidence: 0.6, alternative: Some(bishop), alternative_confidence: 0.3 },
        Uncertain { square: Square::parse("d7").unwrap(), confidence: 0.6, alternative: None, alternative_confidence: 0.3 },
    ];
    h.run_steps(2);
    h.get_by_label("Change to: White bishop").click();
    h.run_steps(2);
    h.get_by_label("Empty the square").click();
    h.run_steps(2);
    let fen = h.state().chess.editor.as_ref().map(|e| e.fen()).unwrap();
    assert_eq!(fen, "rnbqkbnr/ppp1pppp/8/8/8/8/PPPPBPPP/RNBQKBNR w KQkq - 0 1");
    h.get_by_label("Details").click();
    h.run_steps(2);
    h.get_by_label("Castling —");
    for name in ["White short castling", "White long castling", "Black short castling"] {
        h.get_by_label(name);
    }
    h.get_by_label("Black long castling").click();
    h.run_steps(2);
    let fen = h.state().chess.editor.as_ref().map(|e| e.fen()).unwrap();
    assert!(fen.ends_with(" w KQk - 0 1"), "{fen}");
    assert!(h.query_by_label("K").is_none(), "no bare castling letters");
}

/// The document's edit generation now.
fn generation(h: &Harness<'static, PdfCraftApp>) -> u64 {
    let id = h.state().active_ids().unwrap().1;
    h.state().session.get(id).unwrap().edit_generation()
}

/// The list is in the document's state now (not one before an edit).
fn list_is_current(h: &Harness<'static, PdfCraftApp>) -> bool {
    let id = h.state().active_ids().unwrap().1;
    h.state().chess.results().is_some_and(|r| Some(r.stamp) == h.state().session.chess_stamp(id))
}

/// Opens More actions, then Redraw in the PDF….
#[track_caller]
fn ask_redraw(h: &mut Harness<'static, PdfCraftApp>) {
    h.get_by_label("More actions").click();
    h.run_steps(2);
    h.get_by_label("Redraw in the PDF…").click();
    h.run_steps(2);
}

/// Redraw in the PDF (plan A8, P3b4): the first time a question says what it does, and Cancel
/// changes nothing. Redraw draws the position over the diagram as one undo step and keeps it as
/// the diagram's correction; only its page is read again, so the list keeps the other page as it
/// was. Don't show again puts the question away; undo brings the old page back and the list stays.
#[test]
fn redraw_in_the_pdf_asks_first_and_reads_only_its_page_again() {
    let dir = corrections_dir("redraw");
    let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), Some(dir.clone()));
    // A second page like the first, to tell the page redrawn from the others.
    assert!(h.state_mut().apply_edit(&egui::Context::default(), Edit::DuplicatePages { pages: vec![0], at: None }));
    h.run_steps(2);
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    // Page 1's drawn board (page 2's has the same name in the list).
    h.get_all_by_label_contains("Diagram 2 · ").next().expect("the drawn board is listed").click();
    h.run_steps(3);
    let ed = h.state_mut().chess.editor.as_mut().expect("picking a diagram opens the editor");
    assert_eq!((ed.page, ed.index), (0, 1));
    ed.position = pdfcraft_engine::chess::pdfcraft_chess::fen::parse(EDITED).unwrap();
    h.run_steps(2);
    assert_eq!(diagrams(&h), 4);
    let other = h.state().chess.results().unwrap().pages[1].clone();
    let before = generation(&h);

    ask_redraw(&mut h);
    assert!(h.state().chess.redraw_prompt.is_some(), "the first time asks");
    h.get_by_label_contains("This changes the file");
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert!(h.state().chess.redraw_prompt.is_none());
    assert_eq!(generation(&h), before, "Cancel changes nothing");

    ask_redraw(&mut h);
    h.get_by_label("Don't show again").click();
    h.get_by_label("Redraw").click();
    h.run_steps(4);
    assert!(generation(&h) > before, "drawn");
    assert_eq!(h.state().said(), Some("Diagram redrawn in the PDF"));
    assert!(h.state().chess.redraw_asked);
    assert!(list_is_current(&h), "the list is carried to the state now");
    assert_eq!(diagrams(&h), 4, "the new board is found where the old one was");
    let results = h.state().chess.results().unwrap();
    assert!(Arc::ptr_eq(&results.pages[1], &other), "the other page is not read again");
    assert_eq!(results.kind(0, 1), Some(pdfcraft_engine::chess::corrections::Kind::Corrected), "kept as the correction");
    // Kept before the drawing, it follows the page drawn over, not page 2, which still has the
    // page's content as it was (plan A9-G10).
    assert_eq!(results.kind(1, 1), None, "the copy of the page keeps its own diagram");
    let ed = h.state().chess.editor.as_ref().expect("the editor stays on the diagram");
    assert_eq!(((ed.page, ed.index), ed.fen(), ed.dirty()), ((0, 1), EDITED.to_string(), false), "nothing left to confirm");
    assert_eq!(correction_files(&dir).len(), 1, "kept on disk");

    // Undone: the old page is back, the list stays, and the correction too.
    assert!(h.state_mut().execute(&egui::Context::default(), "edit.undo"));
    h.run_steps(3);
    assert!(list_is_current(&h));
    assert_eq!(diagrams(&h), 4);
    let results = h.state().chess.results().unwrap();
    assert!(Arc::ptr_eq(&results.pages[1], &other));
    assert_eq!(results.kind(0, 1), Some(pdfcraft_engine::chess::corrections::Kind::Corrected));

    // Asked no more.
    let before = generation(&h);
    ask_redraw(&mut h);
    assert!(h.state().chess.redraw_prompt.is_none());
    assert!(generation(&h) > before);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An edit to the document keeps the list (plan A8, P3b4): a page inserted before the diagrams
/// moves them, and the diagram picked and the one in the editor, with its changes, follow; undo
/// moves them back. Nothing says the document changed.
#[test]
fn the_list_follows_its_pages_across_an_edit() {
    let mut h = harness();
    scan_and_edit_second(&mut h);
    let box_before = h.state().chess.results().unwrap().diagram(0, 1).map(|d| d.0);
    assert!(h.state_mut().apply_edit(&egui::Context::default(), Edit::InsertBlankPage { at: 0, width: 600.0, height: 800.0 }));
    h.run_steps(3);
    assert!(list_is_current(&h));
    let results = h.state().chess.results().unwrap();
    assert_eq!(results.count(), 2);
    assert_eq!(results.diagram(1, 1).map(|d| d.0), box_before, "the diagrams are on page 2 now");
    assert_eq!(results.selected, Some(pdfcraft_engine::chess::DiagramAt::new(1, 1)), "the diagram picked follows");
    let ed = h.state().chess.editor.as_ref().unwrap();
    assert_eq!(((ed.page, ed.index), ed.fen()), ((1, 1), EDITED.to_string()), "the editor follows, its changes kept");
    assert!(h.state().all_said().all(|t| !t.contains("changed")), "{:?}", h.state().said());

    assert!(h.state_mut().execute(&egui::Context::default(), "edit.undo"));
    h.run_steps(3);
    assert!(list_is_current(&h));
    assert_eq!(h.state().chess.results().unwrap().selected, Some(pdfcraft_engine::chess::DiagramAt::new(0, 1)));
    assert_eq!(h.state().chess.editor.as_ref().map(|e| (e.page, e.index)), Some((0, 1)));
}

/// A page removed takes its diagrams out of the list, and the editor on one of them closes.
#[test]
fn a_page_removed_leaves_the_list() {
    let mut h = harness();
    assert!(h.state_mut().apply_edit(&egui::Context::default(), Edit::InsertBlankPage { at: 1, width: 600.0, height: 800.0 }));
    h.run_steps(2);
    scan_and_edit_second(&mut h);
    assert!(h.state_mut().apply_edit(&egui::Context::default(), Edit::DeletePages { pages: vec![0] }));
    h.run_steps(3);
    assert!(list_is_current(&h));
    assert_eq!(diagrams(&h), 0);
    assert!(h.state().chess.editor.is_none());
    assert_eq!(h.state().chess.results().unwrap().selected, None);
}

/// Add lichess link puts a link to the corrected position under the diagram.
#[test]
fn the_editor_links_the_corrected_position() {
    let mut h = harness();
    scan_and_edit_second(&mut h);
    h.get_by_label("More actions").click();
    h.run_steps(2);
    h.get_by_label("Add lichess link").click();
    h.run_steps(3);
    assert_eq!(h.state().said(), Some("Lichess link added"));
    let id = h.state().active_ids().unwrap().1;
    let links = h.state().session.get(id).unwrap().links().to_vec();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].action, pdfcraft_engine::LinkAction::Uri("https://lichess.org/analysis/4k3/8/8/8/8/8/8/R3K3%20w%20Q%20-%200%201".into()));
    // Its notice's Undo takes the link away (plan A9-I17).
    h.get_by_label("Undo: Lichess link added").click();
    h.run_steps(3);
    assert!(h.state().session.get(id).unwrap().links().is_empty(), "undone");
}

/// Plan A9-G9 (R3-02): a diagram printed from Black's side opens on lichess from Black's side
/// (`?color=black`) from the list, the Diagram tab and the board alike, whichever way each view is
/// turned, and Add lichess link writes the same address into the PDF: all four through the one
/// rule (`pdfcraft_chess::lichess::link`), from the side the reading says it is printed from.
#[test]
fn a_diagram_printed_from_blacks_side_opens_on_lichess_from_blacks_side_everywhere() {
    // The start position as printed from Black's side: the board turned, its pieces with it.
    let black: [String; 8] = std::array::from_fn(|i| MERIDA_START[7 - i].chars().rev().collect());
    let mut h = harness_on(pdf_of(&font_board(&black), "<< /Type /Catalog /Pages 2 0 R >>"), 0.25);
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    let url = "https://lichess.org/analysis/rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR%20w%20KQkq%20-%200%201?color=black";
    let opened = |h: &mut Harness<'static, PdfCraftApp>, label: &str| {
        h.get_by_label(label).click();
        crate::support::step_collecting_urls(h, 3).pop()
    };
    // The list's row menu.
    row_menu(&mut h, "Diagram 1 · ");
    assert_eq!(opened(&mut h, "Open in lichess").as_deref(), Some(url), "the list's");
    // The Diagram tab's, its view turned to White's side.
    let row = h.get_all_by_label_contains("Diagram 1 · ").next().expect("listed").accesskit_node().label().unwrap_or_default().to_string();
    h.get_by_label(&row).click();
    h.run_steps(3);
    let ed = h.state_mut().chess.editor.as_mut().expect("picking a diagram opens the editor");
    assert!(ed.flipped, "the editor opens as the diagram is printed");
    ed.flipped = false;
    h.run_steps(2);
    h.get_by_label("More actions").click();
    h.run_steps(2);
    assert_eq!(opened(&mut h, "Open in lichess").as_deref(), Some(url), "the Diagram tab's");
    // The PDF's: Add lichess link, in the same tab.
    h.get_by_label("More actions").click();
    h.run_steps(2);
    h.get_by_label("Add lichess link").click();
    h.run_steps(3);
    assert_eq!(h.state().said(), Some("Lichess link added"));
    let id = h.state().active_ids().unwrap().1;
    let links = h.state().session.get(id).unwrap().links().to_vec();
    assert_eq!(links.iter().map(|l| l.action.clone()).collect::<Vec<_>>(), [pdfcraft_engine::LinkAction::Uri(url.into())], "the PDF's");
    // The board's, shown from White's side: it opens as the editor shows the diagram (turned
    // above), as the list's Open on the board opens it.
    h.run_steps(3);
    h.state_mut().open_chess_board(0, 0);
    h.run_steps(3);
    assert!(!h.state().chess.board().flipped, "the board takes the editor's view");
    assert!(h.state().chess.board().source.is_some(), "from the diagram");
    h.get_by_label("FEN/PGN").click_accesskit();
    h.run_steps(2);
    assert_eq!(opened(&mut h, "Open in lichess").as_deref(), Some(url), "the board's");
}

/// The Diagrams panel's header (plan A8, P2a2): before any scan it says what detecting does;
/// Detect diagrams ▾ offers the whole book (with its page count) or this page; once the scan is
/// done the panel sums it up ("2 diagrams · 1 to review") and Review now opens the first diagram
/// to review in the Diagram tab.
#[test]
fn the_panel_header_detects_and_sums_up() {
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.panel"));
    h.run_steps(2);
    h.get_by_label_contains("No diagrams detected yet.");
    h.get_by_label("Where to detect").click();
    h.run_steps(2);
    h.get_by_label("In the whole book (1 page)");
    h.get_by_label("On this page").click();
    h.run_steps(3);
    assert_eq!(diagrams(&h), 2, "this page was scanned");
    assert!(!h.state().chess.results().unwrap().all, "this page, not the whole book");
    let queue = h.state().chess.results().unwrap().review_queue();
    assert!(!queue.is_empty(), "with no piece model the drawn board goes to review");
    // The panel's line, and the end of the scan's notice (plan A9-I17).
    assert_eq!(h.get_all_by_label("2 diagrams · 1 to review").count(), 2);
    h.get_by_label("Review now").click();
    h.run_steps(3);
    let ed = h.state().chess.editor.as_ref().expect("the first to review opens");
    assert_eq!((ed.page, ed.index), (0, 1));
    assert!(h.state().chess_diagram_shown(), "in the Chess column, in the list's place");
    // The main button detects in the whole book: the list again first.
    h.get_by_label("Back to Diagrams").click();
    h.run_steps(2);
    h.get_by_label("Detect diagrams").click();
    h.run_steps(3);
    assert!(h.state().chess.results().unwrap().all, "the whole book");
}

/// The marks on the page are picked with a click with the Hand too, as with Select; a drag
/// with the Hand pans and picks nothing (plan A8, P2b).
#[test]
fn a_click_with_the_hand_picks_a_diagram_and_a_drag_does_not() {
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    h.state_mut().quick_tool = pdfcraft_ui_egui::QuickTool::Hand;
    h.run_steps(1);
    // A drag from the drawn board's middle: the page moves, no diagram is picked.
    let at = on_page(&h, 140.0, 320.0);
    h.hover_at(at);
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    for k in 1..=6 {
        h.event(egui::Event::PointerMoved(at + egui::vec2(0.0, 12.0 * k as f32)));
        h.step();
    }
    let end = at + egui::vec2(0.0, 72.0);
    h.event(egui::Event::PointerButton { pos: end, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    h.run_steps(3);
    assert_eq!(h.state().chess.results().and_then(|r| r.selected), None, "a drag picks nothing");
    // A click: the diagram under it is picked.
    let at = on_page(&h, 140.0, 320.0);
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
    }
    h.run_steps(3);
    assert_eq!(h.state().chess.results().and_then(|r| r.selected), Some(pdfcraft_engine::chess::DiagramAt::new(0, 1)), "the Hand's click picks");
}

/// Mark the page as checked, in the page header's context menu: the diagram read with
/// confidence becomes Verified, the one to review is left, and the panel says so (plan A8, P2b).
#[test]
fn marking_the_page_as_checked_verifies_only_what_was_read_with_confidence() {
    let dir = corrections_dir("verify-page");
    let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), Some(dir.clone()));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    let to_review = h.state().chess.results().unwrap().review_queue().len();
    h.get_by_role_and_label(egui::accesskit::Role::Link, "Page 1").click_secondary();
    h.run_steps(2);
    h.get_by_label("Mark the page as checked").click();
    h.run_steps(3);
    assert_eq!(kind(&h, 0).as_deref(), Some("Verified"), "the font diagram");
    if to_review == 1 {
        assert_eq!(kind(&h, 1), None, "the drawn board is left to review");
        assert_eq!(h.state().said(), Some("Page 1: 1 diagram checked · 1 to review"));
    }
    // Again, from the command: nothing is left that was read with confidence.
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.verify_page"));
    h.run_steps(2);
    assert!(h.state().said().is_some_and(|t| t.starts_with("Nothing on page 1")), "{:?}", h.state().said());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A diagram read with a doubt (to review) is never checked by Mark the page as checked: the
/// person checks it in the Diagram tab (plan A8 rejects accepting them in bulk).
#[test]
fn marking_the_page_as_checked_leaves_a_doubted_reading() {
    let dir = corrections_dir("verify-review");
    let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), Some(dir.clone()));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    // The font diagram's reading, made doubtful.
    let results = h.state_mut().chess.results_mut().unwrap();
    let page = Arc::make_mut(results.pages.get_mut(0).unwrap());
    match page.readings.as_mut().and_then(|r| r.get_mut(0)).map(|r| &mut r.outcome) {
        Some(Ok(p)) => p.accepted = false,
        other => panic!("the font diagram is read: {other:?}"),
    }
    h.run_steps(1);
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.verify_page"));
    h.run_steps(2);
    assert_eq!(kind(&h, 0), None, "left to review");
    assert!(h.state().said().is_some_and(|t| t.starts_with("Nothing on page 1")), "{:?}", h.state().said());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The review queue: only the drawn board (no model read it) needs review; the list can show
/// only it, and Next goes to it.
#[test]
fn the_review_queue_lists_and_walks_the_diagrams_to_review() {
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    let queue = h.state().chess.results().unwrap().review_queue();
    assert!(!queue.is_empty(), "with no piece model the drawn board goes to review");
    assert_eq!(queue, vec![pdfcraft_engine::chess::DiagramAt::new(0, 1)]);
    // The chip of the drawn board's state: not read.
    h.get_by_label("Not read (1)").click();
    h.run_steps(2);
    assert!(h.query_by_label_contains("Diagram 1 · ").is_none(), "the font diagram is not to review");
    h.get_by_label_contains("Diagram 2 · ").click();
    h.run_steps(2);
    h.state_mut().chess.editor = None;
    h.state_mut().select_chess_diagram(0, 0, true);
    h.run_steps(2);
    // The chip still shows the ones not read: Next walks them (plan A8, P4).
    h.get_by_label("Next diagram (Page Down)").click();
    h.run_steps(2);
    assert_eq!(h.state().chess.results().and_then(|r| r.selected), Some(pdfcraft_engine::chess::DiagramAt::new(0, 1)));
}

/// A page with a heading and moves in Helvetica above a board in the Chess Merida font (top left
/// at 60, 200 from the page's top).
fn chapter() -> Vec<u8> {
    chapter_with("1.e4 e5 2.Nf3 Nc6 3.Bb5 a6")
}

/// [`chapter`] with `moves` as its line of moves.
fn chapter_with(moves: &str) -> Vec<u8> {
    chapter_in("", moves)
}

/// [`chapter_with`] whose catalogue holds `catalog` too (` /Lang (ja)`).
fn chapter_in(catalog: &str, moves: &str) -> Vec<u8> {
    // Lines the page is wide enough for: what runs off it is not the page's text.
    let mut lines = vec![String::new()];
    for word in moves.split(' ') {
        let line = lines.last_mut().unwrap();
        if !line.is_empty() && line.len() + word.len() > 80 {
            lines.push(word.to_owned());
        } else {
            *line = format!("{line} {word}").trim_start().to_owned();
        }
    }
    let moves = lines.join(") Tj T* (");
    let mut content = format!("BT /F2 24 Tf 60 760 Td (Chapter 1) Tj ET\nBT /F2 11 Tf 12 TL 60 730 Td ({moves}) Tj ET\n");
    content.push_str("BT /F1 20 Tf 60 584 Td ");
    for (i, line) in MERIDA_START.iter().enumerate() {
        if i > 0 {
            content.push_str("0 -20 Td ");
        }
        content.push_str(&format!("({line}) Tj "));
    }
    content.push_str("ET\n");
    let widths = vec!["1000"; 95].join(" ");
    let objs = [
        format!("<< /Type /Catalog /Pages 2 0 R{catalog} >>"),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 600 800] >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 5 0 R /F2 6 0 R >> >> >>".to_string(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        format!("<< /Type /Font /Subtype /Type1 /BaseFont /ChessMerida /FirstChar 32 /LastChar 126 /Widths [{widths}] >>"),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_string(),
    ];
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    out
}

fn chapter_harness() -> Harness<'static, PdfCraftApp> {
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 1000.0)).build_eframe(|cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::support::inline_chess_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.open_bytes(&egui::Context::default(), "chapter.pdf", None, chapter()).unwrap();
        app
    });
    h.run_steps(4);
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(2);
    h
}

/// Open (or, open, close) the Text tab's menu (⋯, plan A9-I9).
#[track_caller]
fn text_menu(h: &mut Harness<'static, PdfCraftApp>) {
    h.get_by_label("More Text tab actions").click();
    h.run_steps(2);
}

/// Whether the Text tab's menu has an item `label`: the menu opened, then closed again.
fn text_menu_has(h: &mut Harness<'static, PdfCraftApp>, label: &str) -> bool {
    text_menu(h);
    let has = h.query_by_label(label).is_some();
    text_menu(h);
    has
}

/// Click item `label` of the Text tab's menu.
#[track_caller]
fn text_menu_item(h: &mut Harness<'static, PdfCraftApp>, label: &str) {
    text_menu(h);
    h.get_by_label(label).click();
    h.run_steps(3);
}

/// The Text tab reads the page beside it: the heading, the moves (each outlining itself on the
/// page when clicked) and the diagram, which opens in the editor.
#[test]
fn the_text_tab_shows_the_page_read_as_chess_text_and_points_back_at_it() {
    let mut h = chapter_harness();
    h.get_by_label("Text").click();
    h.run_steps(4);
    h.get_by_label("Recognised text of page 1");
    h.get_by_label("Chapter 1");
    let text = h.state().chess.text().expect("the page was read");
    let moves: Vec<String> = text.chess.pages[0]
        .blocks
        .iter()
        .flat_map(|b| b.inlines())
        .filter_map(|i| if let pdfcraft_engine::chess::pdfcraft_chessvision::doc::Inline::Move(m) = i { Some(m.san.clone()) } else { None })
        .collect();
    assert_eq!(moves, ["e4", "e5", "Nf3", "Nc6", "Bb5", "a6"]);
    // A move is shown with its figurine when the fonts have it, else as printed; it is named in
    // words (plan A9-I9).
    h.get_by_label("1. e4").click();
    h.run_steps(2);
    let flash = h.state().views[0].session.flash.expect("the move is outlined on the page");
    assert_eq!(flash.0, 0);
    assert!(flash.1[1] > 700.0 && flash.1[3] < 760.0, "the moves' line, near the top: {:?}", flash.1);
    // The diagram opens in the editor, on the Diagrams tab.
    h.get_by_label("Diagram 1").click();
    h.run_steps(4);
    assert!(h.state().chess.editor.as_ref().is_some_and(|e| (e.page, e.index) == (0, 0)), "the editor is on the diagram");
}

/// Plan A9-I9 (A6-06, A6-07, R5-12, WCAG 2.4.3 and 4.1.2): a paragraph of the Text tab is one
/// galley whose prose is read but never a stop of the keyboard: the page's stops are its moves and
/// its diagrams, each move named in words; the top holds the page read, Read with OCR and the menu
/// with the rest.
#[test]
fn the_text_tab_stops_only_at_moves_and_diagrams() {
    use pdfcraft_engine::chess::pdfcraft_chessvision::doc::{Block, Inline};
    let mut h = chapter_harness();
    h.get_by_label("Text").click();
    h.run_steps(4);
    h.get_by_label("Recognised text of page 1");
    let (moves, diagrams) = {
        let text = h.state().chess.text().expect("the page was read");
        let blocks = &text.chess.pages[0].blocks;
        let moves = blocks.iter().flat_map(|b| b.inlines()).filter(|i| matches!(i, Inline::Move(_))).count();
        (moves, blocks.iter().filter(|b| matches!(b, Block::Diagram(_))).count())
    };
    assert!(moves >= 6 && diagrams >= 1, "{moves} moves, {diagrams} diagrams");
    // The page's content: under the top row, in the column.
    let top = h.get_by_label("Read with OCR").rect().max.y;
    let column = chess_column(&h);
    let stops: Vec<String> = h
        .query_all_by(|n| n.data().supports_action(egui::accesskit::Action::Focus))
        .filter(|n| n.rect().min.y > top && column.contains(n.rect().center()))
        .map(|n| n.accesskit_node().label().or_else(|| n.accesskit_node().value()).unwrap_or_default())
        .collect();
    assert!(stops.len() <= moves + diagrams, "{} stops for {moves} moves and {diagrams} diagrams: {stops:?}", stops.len());
    assert!(stops.len() >= moves, "every move takes the keyboard: {stops:?}");
    // A move is said in words, with its number.
    assert!(stops.iter().any(|s| s == "3. bishop b5"), "{stops:?}");
    // The book's origin and PGN, and the export, are in the menu.
    assert!(h.query_by_label("Load the book's PGN…").is_none(), "not on the top any more");
    text_menu(&mut h);
    h.get_by_label("Load the book's PGN…");
    h.get_by_label_contains("Book origin");
}

/// Plan A9-I9 (sketch c): at 1366 × 768, 1440 × 900 and 1920 × 1080 the Text tab's top row holds
/// the page read, Read with OCR and the menu on screen, the title not cut to nothing, and the
/// menu opens on screen with Remove the book's PGN last.
#[test]
fn the_text_tabs_top_and_menu_fit_the_reference_screens() {
    for (w, h_pt) in [(1366.0, 768.0), (1440.0, 900.0), (1920.0, 1080.0)] {
        let mut h = Harness::builder().with_size(egui::vec2(w, h_pt)).build_eframe(|cc| {
            crate::support::install_runtime(&cc.egui_ctx);
            let mut app = crate::support::inline_chess_app();
            app.set_option(&egui::Context::default(), "language", "en").unwrap();
            app.open_bytes(&egui::Context::default(), "chapter.pdf", None, chapter_with("1.e4 e5 2.Nf3 Nc6 5.Bb5 a6")).unwrap();
            app
        });
        h.run_steps(4);
        h.state_mut().choose_right_panel(Some(RightPanel::Chess));
        h.run_steps(2);
        h.get_by_label("Text").click();
        h.run_steps(4);
        let id = h.state().views[0].id;
        h.state_mut().set_book_pgn(id, "book.pgn", RUY_PGN.as_bytes());
        h.run_steps(4);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h_pt));
        let title = h.get_by_label("Recognised text of page 1").rect();
        let ocr = h.get_by_label("Read with OCR").rect();
        let menu = h.get_by_label("More Text tab actions").rect();
        for (name, r) in [("title", title), ("Read with OCR", ocr), ("menu", menu)] {
            assert!(screen.contains_rect(r) && r.width() > 0.0, "{w}: {name} at {r:?}");
        }
        assert!(title.width() > 60.0 && title.max.x <= ocr.min.x && ocr.max.x <= menu.min.x, "{w}: {title:?} {ocr:?} {menu:?}");
        assert!((title.center().y - menu.center().y).abs() < 4.0, "{w}: one row");
        shot(&mut h, &format!("i9-text-tab-{w}.png"));
        text_menu(&mut h);
        let remove = h.get_by_label("Remove the book's PGN").rect();
        let align = h.get_by_label("Align the book to the PGN").rect();
        assert!(screen.contains_rect(remove) && remove.min.y > align.max.y, "{w}: {remove:?} under {align:?}");
        shot(&mut h, &format!("i9-text-menu-{w}.png"));
    }
}

/// Plan A9-I9b (A6-06, WCAG 1.4.1): an illegal move is marked by its shape in the drawn tab, not
/// by colour alone: "×" before it in the paragraph's text, and "illegal" in its name.
#[test]
fn an_illegal_move_is_marked_by_its_shape_in_the_tab() {
    use pdfcraft_engine::chess::pdfcraft_chessvision::doc::{Inline, MoveStatus};
    let mut h = harness_on(chapter_with("1.e4 e5 2.Ke3 Nc6"), 0.25);
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(2);
    h.get_by_label("Text").click();
    h.run_steps(4);
    let illegal: Vec<String> = h.state().chess.text().expect("the page was read").chess.pages[0]
        .blocks
        .iter()
        .flat_map(|b| b.inlines())
        .filter_map(|i| if let Inline::Move(m) = i { (m.status == MoveStatus::Illegal).then(|| m.read_san().to_owned()) } else { None })
        .collect();
    assert_eq!(illegal, ["Ke3"], "the king's move is the illegal one");
    let paragraph = h
        .get_all_by_role(egui::accesskit::Role::Paragraph)
        .find_map(|n| n.accesskit_node().label().or_else(|| n.accesskit_node().value()).filter(|t| t.contains("Ke3") || t.contains("e3")))
        .unwrap_or_default();
    assert!(paragraph.contains("×\u{2009}2."), "the shape before the move, in the text drawn: {paragraph:?}");
    assert!(h.query_by_label_contains("e3, illegal").is_some(), "and in its name");
}

/// Plan A9-I9b: the Text tab's frame on a paragraph of 300 moves, before and after the layout is
/// kept from frame to frame (run by hand: `cargo test --test chess measure_the_text_tab -- --ignored
/// --nocapture`).
#[test]
#[ignore]
fn measure_the_text_tab_on_a_300_move_page() {
    use pdfcraft_engine::chess::pdfcraft_chessvision::doc::Inline;
    let moves: Vec<String> = (1..=150).map(|n| if n % 2 == 1 { format!("{n}.Nf3 Nf6") } else { format!("{n}.Ng1 Ng8") }).collect();
    let mut h = harness_on(chapter_with(&moves.join(" ")), 0.25);
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(2);
    h.get_by_label("Text").click();
    h.run_steps(6);
    let count = h
        .state()
        .chess
        .text()
        .map_or(0, |t| t.chess.pages[0].blocks.iter().flat_map(|b| b.inlines()).filter(|i| matches!(i, Inline::Move(_))).count());
    assert!(count >= 300, "{count} moves");
    let mut best = std::time::Duration::MAX;
    for _ in 0..3 {
        let start = std::time::Instant::now();
        for _ in 0..30 {
            h.run_steps(1);
        }
        best = best.min(start.elapsed() / 30);
    }
    println!("TEXT TAB FRAME, {count} moves: {best:?}");
}

/// The galley the Text tab drew [`chapter`]'s paragraph of moves with on the last pass: the one
/// text shape holding its first and last moves.
#[track_caller]
fn drawn_paragraph(h: &Harness<'static, PdfCraftApp>) -> Arc<egui::Galley> {
    fn find(shape: &egui::Shape, out: &mut Vec<Arc<egui::Galley>>) {
        match shape {
            egui::Shape::Text(t) if t.galley.text().contains("e4") && t.galley.text().contains("a6") => out.push(Arc::clone(&t.galley)),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| find(s, out)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for clipped in &h.output().shapes {
        find(&clipped.shape, &mut found);
    }
    assert_eq!(found.len(), 1, "one paragraph of moves drawn");
    found.remove(0)
}

/// Each glyph of `galley` (its character, its place and its spot in the font atlas) is where the
/// fonts egui has now put it: the galley was laid out with the fonts it is drawn with.
#[track_caller]
fn assert_laid_out_with_the_fonts_drawn(h: &Harness<'static, PdfCraftApp>, galley: &egui::Galley, when: &str) {
    let fresh = h.ctx.fonts_mut(|f| f.layout_job((*galley.job).clone()));
    // The glyph's spot in the atlas: its corners in texels.
    let glyphs = |g: &egui::Galley| -> Vec<(char, Pos2, [[u16; 2]; 2])> {
        g.rows.iter().flat_map(|r| r.row.glyphs.iter().map(move |gl| (gl.chr, r.pos + gl.pos.to_vec2(), [gl.uv_rect.min, gl.uv_rect.max]))).collect()
    };
    let (drawn, now) = (glyphs(galley), glyphs(&fresh));
    assert!(!drawn.is_empty() && drawn.len() == now.len(), "{when}: {} glyphs drawn, {} laid out now", drawn.len(), now.len());
    let wrong = drawn.iter().zip(&now).filter(|(a, b)| a != b).count();
    assert_eq!(wrong, 0, "{when}: {wrong} of the {} glyphs drawn are not where the fonts in use have them", drawn.len());
}

/// Plan A9-I9c: the Text tab keeps each paragraph's layout from pass to pass (A9-I9b) and lays it
/// out again when the fonts egui draws with change. A change of language installs other fonts
/// (Chinese puts its faces first), which egui uses from the next pass: the paragraph laid out on
/// the pass of the change, with the old fonts, was kept, and drawn with glyphs from an atlas that
/// no longer existed (the moves came out scrambled). The theme's text options make egui build its
/// fonts anew as well.
#[test]
fn the_text_tab_lays_its_paragraphs_out_again_when_the_fonts_change() {
    let mut h = harness_sized(chapter(), egui::vec2(1366.0, 768.0));
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(2);
    h.get_by_label("Text").click();
    h.run_steps(4);
    assert_laid_out_with_the_fonts_drawn(&h, &drawn_paragraph(&h), "in English");
    h.state_mut().set_option(&egui::Context::default(), "language", "zh-hant").unwrap();
    h.run_steps(4);
    shot(&mut h, "i9c-text-tab-zh-hant.png");
    assert_laid_out_with_the_fonts_drawn(&h, &drawn_paragraph(&h), "after the switch to Chinese");
    h.state_mut().set_option(&egui::Context::default(), "theme", "dark").unwrap();
    h.run_steps(4);
    shot(&mut h, "i9c-text-tab-zh-hant-dark.png");
    assert_laid_out_with_the_fonts_drawn(&h, &drawn_paragraph(&h), "after the switch to the dark theme");
}

/// Plan A9-I9c: fonts changed and changed back while the Text tab is hidden (the dark theme and
/// the light one again: egui builds its fonts anew each time) still lay its paragraph out again
/// when it shows, though the theme, the language and the faces are the ones it was laid out with.
#[test]
fn fonts_changed_and_changed_back_behind_the_text_tab_still_count() {
    let mut h = harness_on(chapter(), 0.25);
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(2);
    h.get_by_label("Text").click();
    h.run_steps(4);
    assert_laid_out_with_the_fonts_drawn(&h, &drawn_paragraph(&h), "in the light theme");
    h.get_by_label("Diagrams").click();
    h.run_steps(2);
    h.state_mut().set_option(&egui::Context::default(), "theme", "dark").unwrap();
    h.run_steps(3);
    h.state_mut().set_option(&egui::Context::default(), "theme", "light").unwrap();
    h.run_steps(3);
    h.get_by_label("Text").click();
    h.run_steps(2);
    assert_laid_out_with_the_fonts_drawn(&h, &drawn_paragraph(&h), "back in the light theme");
}

/// The book's PGN of [`chapter`]'s line, the Ruy Lopez to 3...a6.
const RUY_PGN: &str = "[Event \"Chapter 1\"]\n[White \"Ruy\"]\n\n1.e4 e5 2.Nf3 Nc6 3.Bb5 a6 *\n";

/// The moves of the page the Text tab read, and how each is linked to the book's PGN.
fn linked_moves(h: &Harness<'static, PdfCraftApp>) -> Vec<(String, Option<String>)> {
    let text = h.state().chess.text().expect("the page was read");
    text.chess.pages[0]
        .blocks
        .iter()
        .flat_map(|b| b.inlines())
        .filter_map(|i| if let pdfcraft_engine::chess::pdfcraft_chessvision::doc::Inline::Move(m) = i { Some(m) } else { None })
        .map(|m| (m.san.clone(), m.reference.as_ref().map(|r| format!("{:?}", r.kind))))
        .collect()
}

/// A harness with `pdf` open as `name` (at `path`, when it has one), the books' PGNs kept in
/// `store`, on the Chess panel's Text tab.
fn book_pgn_harness(name: &str, path: Option<String>, pdf: Vec<u8>, store: std::path::PathBuf) -> Harness<'static, PdfCraftApp> {
    let name = name.to_owned();
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 1000.0)).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::support::inline_chess_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.chess.book_pgns.use_folder(store);
        app.open_bytes(&egui::Context::default(), &name, path, pdf).unwrap();
        app
    });
    h.run_steps(4);
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(2);
    h.get_by_label("Text").click();
    h.run_steps(4);
    h
}

/// Plan "Carregar PGN do livro", R6a: the book's PGN kept for the document links the page the
/// Text tab reads. The two moves after a misprinted number, which the reader stopped at, are
/// read from the PGN, and the page says how many moves are linked. The PGN is kept in the
/// store, follows the document through Save As, and once removed the page reads without it.
#[test]
fn the_books_pgn_links_the_text_tab_and_follows_the_document() {
    let dir = corrections_dir("book-pgn");
    std::fs::create_dir_all(&dir).unwrap();
    let (store, out) = (dir.join("reference"), dir.join("saved copy.pdf"));
    {
        let mut h = book_pgn_harness("chapter.pdf", None, chapter_with("1.e4 e5 2.Nf3 Nc6 5.Bb5 a6"), store.clone());
        assert!(text_menu_has(&mut h, "Load the book's PGN…"));
        assert!(linked_moves(&h).iter().all(|(_, r)| r.is_none()), "no PGN, no link");
        let id = h.state().views[0].id;
        h.state_mut().set_book_pgn(id, "book.pgn", RUY_PGN.as_bytes());
        h.run_steps(4);
        h.get_by_label("Book's PGN: book.pgn (1 games)");
        h.get_by_label("Book's PGN on this page: 4 confirmed, 2 read from the PGN, 0 in conflict (0 to review).");
        let moves = linked_moves(&h);
        assert_eq!(moves[4], ("Bb5".to_owned(), Some("Recovered".to_owned())), "{moves:?}");
        assert_eq!(moves[0].1.as_deref(), Some("Confirmed"), "{moves:?}");
        assert_eq!(correction_files(&store).len(), 1, "kept in the store");
        shot(&mut h, "book-pgn-text-tab.png");
        // A PGN with no game is refused, and the one kept stays.
        h.state_mut().set_book_pgn(id, "empty.pgn", b"[Event \"x\"]\n\n*\n");
        h.run_steps(2);
        h.get_by_label("Book's PGN: book.pgn (1 games)");
        crate::support::answer_saves(Some(out.to_string_lossy().into_owned()));
        save_as(&mut h);
    }
    // The saved file, opened again, finds its PGN.
    let bytes = std::fs::read(&out).unwrap();
    let mut h = book_pgn_harness("saved copy.pdf", Some(out.to_string_lossy().into_owned()), bytes, store.clone());
    h.get_by_label("Book's PGN: book.pgn (1 games)");
    assert_eq!(linked_moves(&h)[5].1.as_deref(), Some("Recovered"));
    // Removed: the page is read again without it, and the store keeps no PGN. Its file stays,
    // saying when the PGN was removed, so an earlier build's copy does not bring it back (plan
    // A9-G3a).
    text_menu_item(&mut h, "Remove the book's PGN");
    h.run_steps(1);
    assert!(text_menu_has(&mut h, "Load the book's PGN…"));
    assert!(linked_moves(&h).iter().all(|(_, r)| r.is_none()), "{:?}", linked_moves(&h));
    let files = correction_files(&store);
    assert!(files.len() == 1 && files[0].ends_with(".reference.json"), "{files:?}");
    let kept: serde_json::Value = serde_json::from_slice(&std::fs::read(store.join(&files[0])).unwrap()).unwrap();
    assert!(kept.get("pgn").is_none() && kept["removed"].is_u64(), "{kept}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Plan "Carregar PGN do livro", R6b: with the book's PGN kept, a diagram whose reading the PGN
/// has is Confirmed by the PGN (its own chip, out of the review queue), and the PGN export writes
/// the book's PGN with the book's text unless the export dialog says the text read.
#[test]
fn the_books_pgn_confirms_diagrams_and_is_what_the_pgn_export_writes() {
    let dir = corrections_dir("book-pgn-chip");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = book_pgn_harness("chapter.pdf", None, chapter(), dir.join("reference"));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(4);
    let state = |h: &Harness<'static, PdfCraftApp>| {
        let r = h.state().chess.results().expect("scanned");
        (r.confirmed(0, 0), r.review_queue().len())
    };
    assert!(!state(&h).0, "no PGN, nothing confirmed by it");
    let id = h.state().views[0].id;
    h.state_mut().set_book_pgn(id, "book.pgn", RUY_PGN.as_bytes());
    h.run_steps(4);
    assert_eq!(state(&h), (true, 0), "the PGN has the diagram's position");
    h.get_by_label("Diagrams").click();
    h.run_steps(3);
    assert!(h.get_all_by_label_contains("Confirmed by the PGN").next().is_some(), "its chip and its row say so");
    // The PGN export: the book's PGN, then the text read.
    let (book, text) = (dir.join("book.pgn"), dir.join("text.pgn"));
    h.state_mut().export_chess_to(id, pdfcraft_engine::chess::export::ChessFormat::Pgn, &book);
    h.run_steps(4);
    let written = std::fs::read_to_string(&book).unwrap();
    assert!(written.contains("[White \"Ruy\"]") && written.contains("[SourceTitle "), "{written}");
    // The export dialog's choice (plan A9-X2), from the Text tab.
    h.get_by_label("Text").click();
    h.run_steps(3);
    h.get_all_by_label("Export book…").last().expect("an Export book… that opens the dialog").click();
    h.run_steps(2);
    h.get_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.label().as_deref() == Some("PGN games from")).click();
    h.run_steps(2);
    h.get_by_label("The text read from the PDF").click();
    h.run_steps(2);
    crate::support::answer_saves(Some(text.to_string_lossy().into_owned()));
    h.get_by_label("Export…").click();
    h.run_steps(4);
    let written = std::fs::read_to_string(&text).unwrap();
    assert!(!written.contains("[White \"Ruy\"]") && written.contains("Bb5"), "{written}");
    // Removed: the diagram is read again as before.
    h.state_mut().clear_book_pgn();
    h.run_steps(2);
    assert!(!state(&h).0, "removed: nothing confirmed by it");
    let _ = std::fs::remove_dir_all(dir);
}

/// R6b: a diagram two squares from a position of the book's PGN linked on its page gets the
/// PGN's suggestion in the Diagram tab; Use the PGN's position puts it on the board as an
/// unconfirmed change, and nothing is kept until the user confirms it.
#[test]
fn the_books_pgn_suggests_a_diagrams_position_in_the_diagram_tab() {
    let dir = corrections_dir("book-pgn-suggest");
    std::fs::create_dir_all(&dir).unwrap();
    // The PGN starts after 1.e4; the diagram, printed before it, is the initial position.
    let pgn = "[Event \"After 1.e4\"]\n[SetUp \"1\"]\n[FEN \"rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1\"]\n\n1...e5 2.Nf3 Nc6 3.Bb5 a6 *\n";
    let mut h = book_pgn_harness("chapter.pdf", None, chapter(), dir.join("reference"));
    // Off the Text tab, so the page is read for the suggestion by the Diagram tab's own doing.
    h.get_by_label("Diagrams").click();
    h.run_steps(3);
    let id = h.state().views[0].id;
    h.state_mut().set_book_pgn(id, "book.pgn", pgn.as_bytes());
    h.run_steps(4);
    assert!(h.state().chess.text().is_none(), "the Text tab did not read the page again");
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(4);
    h.get_by_label_contains("Diagram 1 · ").click();
    h.run_steps(6);
    h.get_by_label_contains("The book's PGN shows: ");
    let before = h.state().chess.editor.as_ref().map(|e| e.fen()).unwrap();
    h.get_by_label("Use the PGN's position").click();
    h.run_steps(2);
    let ed = h.state().chess.editor.as_ref().unwrap();
    assert_eq!(ed.fen().split(' ').next(), Some("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR"), "was {before}");
    assert!(ed.dirty(), "an unconfirmed change");
    assert!(h.state().chess.results().is_some_and(|r| r.kind(0, 0).is_none()), "nothing kept");
    shot(&mut h, "book-pgn-suggestion.png");
    let _ = std::fs::remove_dir_all(dir);
}

/// The position after 1.e4 e5 as printed, and with its white queen printed as a second king, which
/// no gate accepts; and moves only the first can play.
const QUEEN_RIGHT: &str = "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR";
const QUEEN_AS_KING: &str = "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBKKBNR";
const QUEEN_MOVES: &str = "1.Qh5 Nc6 2.Bc4 g6 3.Qf3 Nf6";
const MOVES_SAY: &str = "The moves after the diagram fit: d1: K → Q";

/// The harness on `book`, scanned, with its first diagram in the Diagram tab.
fn first_diagram_open(book: Vec<u8>, dir: &std::path::Path) -> Harness<'static, PdfCraftApp> {
    let mut h = harness_with(book, 0.25, egui::vec2(1400.0, 1000.0), Some(dir.to_owned()));
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(6);
    h.state_mut().edit_chess_diagram(0, 0, true);
    h.run_steps(4);
    h
}

/// The board the moves after a diagram fit is suggested in the Diagram tab, with the squares it
/// changes: found on the page, by the Text tab's reading of it; in the rest of the book, once the
/// whole book was read. It goes onto the board as an unconfirmed change, and is not suggested of a
/// diagram the user confirmed.
#[test]
fn the_moves_after_a_diagram_suggest_its_squares_in_the_diagram_tab() {
    let dir = corrections_dir("told-by-moves");
    // The diagram printed right on the next page only.
    let pages = [(None, Some(QUEEN_MOVES), None), (None, Some(QUEEN_MOVES), None)];
    let mut h = first_diagram_open(book_of_boards(&pages, |i| merida([QUEEN_AS_KING, QUEEN_RIGHT][i])), &dir);
    h.state_mut().read_chess_text(0, false);
    h.run_steps(4);
    assert!(h.query_by_label(MOVES_SAY).is_none(), "its page alone does not tell");
    h.state_mut().execute(&egui::Context::default(), "chess.errata");
    h.run_steps(6);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    h.get_by_label(MOVES_SAY);
    shot(&mut h, "told-by-moves.png");
    h.get_by_label("Use the moves' position").click();
    h.run_steps(3);
    let ed = h.state().chess.editor.as_ref().unwrap();
    assert_eq!(ed.fen().split(' ').next(), Some(QUEEN_RIGHT));
    assert!(ed.dirty(), "an unconfirmed change");
    assert_eq!(kind(&h, 0), None, "nothing kept");
    // Back to the reading and confirmed as read: the user has said what it shows.
    h.state_mut().chess.editor.as_mut().unwrap().show_reading();
    h.run_steps(2);
    h.get_by_label(MOVES_SAY);
    h.state_mut().chess.confirm_only = true;
    h.run_steps(2);
    h.get_by_label("Only confirm").click();
    h.run_steps(4);
    assert!(kind(&h, 0).is_some(), "confirmed");
    assert!(h.query_by_label(MOVES_SAY).is_none(), "not said of a diagram the user confirmed");
    let _ = std::fs::remove_dir_all(dir);

    // Both on one page.
    let dir = corrections_dir("told-by-moves-page");
    let board =
        |placement, down: i32| format!("q 1 0 0 1 0 -{down} cm\n{}BT /F2 11 Tf 60 540 Td ({QUEEN_MOVES}) Tj ET\nQ\n", font_board(&merida(placement)));
    let page = format!("{}{}", board(QUEEN_AS_KING, 0), board(QUEEN_RIGHT, 300));
    let mut h = first_diagram_open(pdf_of(&page, "<< /Type /Catalog /Pages 2 0 R >>"), &dir);
    assert!(h.query_by_label(MOVES_SAY).is_none(), "the page's text was not read");
    h.state_mut().read_chess_text(0, false);
    h.run_steps(4);
    h.get_by_label(MOVES_SAY);
    let _ = std::fs::remove_dir_all(dir);
}

/// A secondary click on the one widget whose label holds `part` (a move shown with its figurine).
fn right_click_contains(h: &mut Harness<'static, PdfCraftApp>, part: &str) {
    // The move's own node, not its paragraph's text (plan A9-I9).
    let at =
        h.get_by(|n| n.role() == egui::accesskit::Role::Label && n.label().or_else(|| n.value()).is_some_and(|l| l.contains(part))).rect().center();
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() });
    }
    h.run_steps(2);
}

/// A secondary click on the widget labelled `label`.
fn right_click(h: &mut Harness<'static, PdfCraftApp>, label: &str) {
    let at = h.get_by_label(label).rect().center();
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() });
    }
    h.run_steps(2);
}

/// Plan "Carregar PGN do livro", R6c: a PGN beside the PDF with its name is offered on the Text
/// tab; kept, a move of the text linked to it opens the PGN's game on the board at that move,
/// with the PGN's other lines.
#[test]
fn the_pgn_beside_the_pdf_is_offered_and_a_linked_move_opens_its_game() {
    let dir = corrections_dir("book-pgn-sibling");
    std::fs::create_dir_all(&dir).unwrap();
    let pdf = dir.join("book.pdf");
    let bytes = chapter_with("1.e4 e5 2.Nf3 Nc6 5.Bb5 a6");
    std::fs::write(&pdf, &bytes).unwrap();
    let pgn = "[Event \"Chapter 1\"]\n[White \"Ruy\"]\n\n1.e4 e5 2.Nf3 Nc6 3.Bb5 (3.Bc4 Bc5) 3...a6 *\n";
    std::fs::write(dir.join("book.pgn"), pgn).unwrap();
    let mut h = book_pgn_harness("book.pdf", Some(pdf.to_string_lossy().into_owned()), bytes, dir.join("reference"));
    // The Text tab's button (the Chess panel offers it too, R6f).
    text_menu(&mut h);
    h.get_all_by_label("Use book.pgn").last().expect("the Text tab's menu item").click();
    h.run_steps(4);
    h.get_by_label("Book's PGN: book.pgn (1 games)");
    for kept in ["Use book.pgn", "Use book.pgn as the book's PGN"] {
        assert!(h.query_by_label(kept).is_none(), "offered only while none is kept");
    }
    // A move in the middle: a game read from PGN already stands on its last move.
    right_click(&mut h, "e5");
    h.get_by_label("Open the book's PGN game here").click();
    h.run_steps(4);
    let game = h.state().chess.board().game();
    assert_eq!(game.tag("White"), Some("Ruy"), "{}", game.pgn());
    assert!(game.pgn().contains("Bc4"), "the PGN's other line comes too: {}", game.pgn());
    assert_eq!(game.fen(), "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq e6 0 2", "at the move clicked");
    let _ = std::fs::remove_dir_all(dir);
}

/// Plan "Carregar PGN do livro", R6d: Link the whole book reads every page and links it to the
/// book's PGN: the Text tab says how many moves it linked and lists the PGN's games, each with
/// the first page that discusses it; a game opens on the board from there.
#[test]
fn linking_the_whole_book_says_what_it_found_and_lists_the_pgns_games() {
    let dir = corrections_dir("book-pgn-link");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = book_pgn_harness("chapter.pdf", None, chapter_with("1.e4 e5 2.Nf3 Nc6 5.Bb5 a6"), dir.join("reference"));
    let id = h.state().views[0].id;
    let pgn = format!("{RUY_PGN}\n[Event \"Chapter 2\"]\n\n1.d4 d5 *\n");
    h.state_mut().set_book_pgn(id, "book.pgn", pgn.as_bytes());
    h.run_steps(4);
    text_menu_item(&mut h, "Align the book to the PGN");
    h.run_steps(1);
    h.get_by_label("Whole book: 6 of 6 moves linked (2 read from the PGN), 0 in conflict, on 1 of 1 pages.");
    assert!(text_menu_has(&mut h, "Align again"));
    h.get_by_label_contains("Games of the book's PGN (2)").click();
    h.run_steps(2);
    h.get_by_label("Chapter 2 (no page discusses it)");
    h.get_by_label("p. 1 · Chapter 1 · Ruy").click();
    h.run_steps(4);
    let game = h.state().chess.board().game();
    assert_eq!(game.tag("White"), Some("Ruy"), "{}", game.pgn());
    assert_eq!(game.current(), 0, "at its start");
    let _ = std::fs::remove_dir_all(dir);
}

/// Plan "Carregar PGN do livro", R6e: a move the PGN plays from another position is in conflict
/// and to review; its menu takes the user's choice, the PGN's move or the book's, which leaves the
/// review, is kept with the PGN and is found again when the document opens again.
#[test]
fn a_move_in_conflict_with_the_pgn_takes_the_users_choice() {
    let dir = corrections_dir("book-pgn-conflict");
    std::fs::create_dir_all(&dir).unwrap();
    // The book's 1...c5 is not in the PGN: the reader plays 2.Nf3 after it, the PGN after 1...e5.
    let pdf = chapter_with("1.e4 e5 1...c5 2.Nf3");
    {
        let mut h = book_pgn_harness("chapter.pdf", None, pdf.clone(), dir.join("reference"));
        let id = h.state().views[0].id;
        h.state_mut().set_book_pgn(id, "book.pgn", RUY_PGN.as_bytes());
        h.run_steps(4);
        assert_eq!(linked_moves(&h)[3], ("Nf3".to_owned(), Some("Conflict".to_owned())), "{:?}", linked_moves(&h));
        h.get_by_label_contains("1 in conflict (1 to review).");
        right_click_contains(&mut h, "f3");
        assert!(h.query_by_label("Keep the book's move").is_some());
        assert!(h.query_by_label("Undo the choice").is_none(), "none made yet");
        h.get_by_label("Use the PGN's move").click();
        h.run_steps(3);
        h.get_by_label_contains("1 in conflict (0 to review).");
        right_click_contains(&mut h, "f3");
        assert!(h.query_by_label("Use the PGN's move").is_none(), "the choice made is not offered again");
        h.get_by_label("Keep the book's move").click();
        h.run_steps(3);
        h.get_by_label_contains("1 in conflict (0 to review).");
    }
    // Opened again, the choice is found with the PGN; undone, it is to review, then and after.
    {
        let mut h = book_pgn_harness("chapter.pdf", None, pdf.clone(), dir.join("reference"));
        h.get_by_label_contains("1 in conflict (0 to review).");
        right_click_contains(&mut h, "f3");
        h.get_by_label("Undo the choice").click();
        h.run_steps(3);
        h.get_by_label_contains("1 in conflict (1 to review).");
    }
    let h = book_pgn_harness("chapter.pdf", None, pdf, dir.join("reference"));
    h.get_by_label_contains("1 in conflict (1 to review).");
    let _ = std::fs::remove_dir_all(dir);
}

/// Plan A9-N19 in the app: with the book's PGN, the errata have the move it plays from another
/// position, to check; once the user keeps the book's move the PGN is the one wrong, and the list
/// has it no more, without reading the book again. Another PGN reads it again.
#[test]
fn a_conflict_kept_as_the_book_prints_it_is_no_erratum() {
    let dir = corrections_dir("book-errata-conflict");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = book_pgn_harness("chapter.pdf", None, chapter_with("1.e4 e5 1...c5 2.Nf3"), dir.join("reference"));
    let id = h.state().views[0].id;
    let list = |h: &mut Harness<'static, PdfCraftApp>| {
        h.state_mut().chess.job_scanned = None;
        assert!(h.state_mut().execute(&egui::Context::default(), "chess.errata"));
        h.run_steps(3);
    };
    let close = |h: &mut Harness<'static, PdfCraftApp>| {
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        assert!(h.query_by_label("The book's errata").is_none());
    };
    h.state_mut().set_book_pgn(id, "book.pgn", RUY_PGN.as_bytes());
    h.run_steps(4);
    list(&mut h);
    h.get_by_label("Misprints: 0");
    h.get_by_label("To check: 1");
    h.get_by_label_contains("2.Nf3, the book's PGN plays 2.Nf3 from another position");
    close(&mut h);
    right_click_contains(&mut h, "f3");
    h.get_by_label("Keep the book's move").click();
    h.run_steps(3);
    list(&mut h);
    assert_eq!(h.state().chess.job_scanned, None, "the book is not read again");
    h.get_by_label("To check: 0");
    h.get_by_label("No misprint and nothing to check was found in the book.");
    close(&mut h);
    // The PGN taken away: what the reading was held to is gone.
    h.state_mut().clear_book_pgn();
    h.run_steps(3);
    list(&mut h);
    assert!(h.state().chess.job_scanned.is_some(), "read again without the PGN");
    h.get_by_label("To check: 0");
    let _ = std::fs::remove_dir_all(dir);
}

/// Plan A9-G4 (decision D25, R6-10): a choice on a move in conflict keeps the PGN's move it was
/// made against; loading another PGN keeps the choices (it used to drop them) and the notice says
/// how many name a move the new PGN doesn't have; loading the first PGN again, the choice applies.
#[test]
fn another_books_pgn_keeps_the_choices_and_says_which_no_longer_match() {
    let dir = corrections_dir("book-pgn-d25");
    std::fs::create_dir_all(&dir).unwrap();
    let store = dir.join("reference");
    let mut h = book_pgn_harness("chapter.pdf", None, chapter_with("1.e4 e5 1...c5 2.Nf3"), store.clone());
    let id = h.state().views[0].id;
    h.state_mut().set_book_pgn(id, "book.pgn", RUY_PGN.as_bytes());
    h.run_steps(4);
    right_click_contains(&mut h, "f3");
    h.get_by_label("Use the PGN's move").click();
    h.run_steps(3);
    h.get_by_label_contains("1 in conflict (0 to review).");
    let kept = |store: &std::path::Path| -> serde_json::Value {
        let files = correction_files(store);
        assert_eq!(files.len(), 1, "{files:?}");
        serde_json::from_slice(&std::fs::read(store.join(&files[0])).unwrap()).unwrap()
    };
    let file = kept(&store);
    assert_eq!((&file["decisions"][0]["pgn_san"], &file["decisions"][0]["choice"]), (&serde_json::json!("Nf3"), &serde_json::json!("pgn")), "{file}");
    // Another PGN, which never plays Nf3.
    h.state_mut().set_book_pgn(
        id,
        "other.pgn",
        b"[Event \"B\"]

1.d4 d5 *
",
    );
    h.run_steps(4);
    let said = h.state().said().unwrap_or_default().to_owned();
    assert!(said.contains("Choices on moves in conflict naming a move this PGN doesn't have: 1."), "{said}");
    assert_eq!(kept(&store)["decisions"].as_array().map(Vec::len), Some(1), "kept");
    // The first PGN again: nothing said, and the choice holds.
    h.state_mut().set_book_pgn(id, "book.pgn", RUY_PGN.as_bytes());
    h.run_steps(4);
    let said = h.state().said().unwrap_or_default().to_owned();
    assert!(!said.contains("Choices on moves"), "{said}");
    h.get_by_label_contains("1 in conflict (0 to review).");
    let _ = std::fs::remove_dir_all(dir);
}

/// Plan A9-I3b (R8-06): a book's PGN past what the index holds (here more games than its cap of
/// 4,096) is kept, and the app says it was cut and how many moves went in: when it is chosen,
/// and when the document is opened again and the PGN kept for it is indexed. The games past the
/// cap are not indexed, so 4,096 are said.
#[test]
fn a_books_pgn_past_the_index_cap_is_said_with_the_moves_that_went_in() {
    let dir = corrections_dir("book-pgn-cut");
    std::fs::create_dir_all(&dir).unwrap();
    let store = dir.join("reference");
    let pgn: String = (1..=4097).map(|n| format!("[Event \"Game {n}\"]\n\n1. e4 *\n\n")).collect();
    let cut = "The book's PGN is larger than PdfCraft indexes: only its first 4,096 moves are linked to the book.";
    {
        let mut h = book_pgn_harness("chapter.pdf", None, chapter(), store.clone());
        let id = h.state().views[0].id;
        h.state_mut().set_book_pgn(id, "big.pgn", pgn.as_bytes());
        h.run_steps(2);
        let said = h.state().said().unwrap_or_default().to_owned();
        assert!(said.starts_with("Book's PGN big.pgn: 4,096 games, 4,096 moves."), "{said}");
        assert!(said.contains(cut), "{said}");
        h.get_by_label("Book's PGN: big.pgn (4,096 games)");
    }
    // Opened again (the Chess panel not shown, whose opening may put up a notice of its own).
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 1000.0)).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::support::inline_chess_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.chess.book_pgns.use_folder(store);
        app.open_bytes(&egui::Context::default(), "chapter.pdf", None, chapter()).unwrap();
        app
    });
    h.run_steps(2);
    let said = h.state().said().unwrap_or_default().to_owned();
    assert_eq!(said, cut, "said again when the kept PGN is indexed");
    let id = h.state().views[0].id;
    assert_eq!(h.state_mut().book_pgn_summary(id).map(|s| (s.games, s.moves)), Some((4096, 4096)));
    let _ = std::fs::remove_dir_all(dir);
}

/// Plan A9-I7b (findings A6-02, A6-03): the PGN beside the PDF is looked for in a job, from the
/// folder's listing alone. "📚Livro.pdf" beside "Livro.pgn" is offered it; a PDF whose folder
/// holds one PGN of another name is offered that one; a folder named `x.pgn` is not a PGN; and a
/// folder of more entries than the 4,096 read offers nothing as the only one (it may hold another
/// PGN past them) and does not hang. In the same crowded folder, a PGN of the PDF's name among
/// the entries read is offered (plan A9-I7b2: the search did run there). That control is on
/// Windows only, where NTFS lists by name (`book.pgn` comes among the first); elsewhere the order
/// is the file system's.
#[test]
fn the_only_pgn_of_the_folder_is_offered_and_a_crowded_folder_offers_nothing() {
    let bytes = chapter_with("1.e4 e5 2.Nf3 Nc6 5.Bb5 a6");
    let offer = |name: &str| format!("{name} sits beside this PDF. Use it as the book's PGN?");
    // (case, the PDF's name, the PGNs beside it, how many other files, the PGN offered)
    type Case = (&'static str, &'static str, &'static [&'static str], usize, Option<&'static str>);
    let mut cases: Vec<Case> = vec![
        ("emoji", "📚Livro.pdf", &["Livro.pgn"], 0, Some("Livro.pgn")),
        ("only", "book.pdf", &["games.pgn"], 0, Some("games.pgn")),
        ("folder", "book.pdf", &[], 0, None),
        ("crowded", "book.pdf", &["games.pgn"], 4_100, None),
    ];
    if cfg!(windows) {
        cases.push(("crowded-named", "book.pdf", &["games.pgn", "book.pgn"], 4_100, Some("book.pgn")));
    }
    for (case, pdf_name, pgns, crowd, offered) in cases {
        let dir = corrections_dir(&format!("pgn-beside-{case}"));
        std::fs::create_dir_all(&dir).unwrap();
        let pdf = dir.join(pdf_name);
        std::fs::write(&pdf, &bytes).unwrap();
        for pgn in pgns {
            std::fs::write(dir.join(pgn), RUY_PGN).unwrap();
        }
        if case == "folder" {
            std::fs::create_dir_all(dir.join("x.pgn")).unwrap();
        }
        for i in 0..crowd {
            std::fs::write(dir.join(format!("note-{i:05}.txt")), b"").unwrap();
        }
        let started = std::time::Instant::now();
        let mut h = book_pgn_harness(pdf_name, Some(pdf.to_string_lossy().into_owned()), bytes.clone(), dir.join("reference"));
        h.run_steps(2);
        // A label's text is its node's value.
        let shown: Vec<String> = h
            .query_all_by(|n| {
                n.role() == egui::accesskit::Role::Label && n.value().is_some_and(|l| l.ends_with("sits beside this PDF. Use it as the book's PGN?"))
            })
            .filter_map(|n| n.accesskit_node().value())
            .collect();
        assert_eq!(shown, offered.map(offer).into_iter().collect::<Vec<_>>(), "{case}");
        assert!(started.elapsed() < std::time::Duration::from_secs(30), "{case}: {:?}", started.elapsed());
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Plan A9-I7b2: a document that keeps a book's PGN never has its folder looked through — the
/// rail's chess hint started a search for it, which the offer then hid — while one that keeps
/// none does.
#[test]
fn a_document_keeping_a_books_pgn_has_its_folder_not_looked_through() {
    let dir = corrections_dir("pgn-beside-kept");
    std::fs::create_dir_all(&dir).unwrap();
    let pdf = dir.join("book.pdf");
    let bytes = chapter_with("1.e4 e5 2.Nf3 Nc6 5.Bb5 a6");
    std::fs::write(&pdf, &bytes).unwrap();
    std::fs::write(dir.join("games.pgn"), RUY_PGN).unwrap();
    let path = pdf.to_string_lossy().into_owned();
    {
        let mut h = book_pgn_harness("book.pdf", Some(path.clone()), bytes.clone(), dir.join("reference"));
        let id = h.state().views[0].id;
        assert!(h.state().sibling_pgn_looked_for(id), "no PGN kept yet: looked through");
        h.state_mut().set_book_pgn(id, "kept.pgn", RUY_PGN.as_bytes());
        h.run_steps(4);
        h.get_by_label("Book's PGN: kept.pgn (1 games)");
    }
    let h = book_pgn_harness("book.pdf", Some(path), bytes, dir.join("reference"));
    let id = h.state().views[0].id;
    assert!(!h.state().sibling_pgn_looked_for(id), "it keeps one: not looked through");
    let _ = std::fs::remove_dir_all(dir);
}

/// Plan A9-I7b: with the jobs on workers, as in the app, the folder beside the PDF is looked
/// through on one, and its offer comes in a frame after the search ends — it is waited for, not
/// the clock (plan A9-Q4b) — with nothing more done by the user.
#[test]
fn the_pgn_beside_the_pdf_is_looked_for_on_a_worker_and_offered_when_found() {
    let dir = corrections_dir("pgn-beside-worker");
    std::fs::create_dir_all(&dir).unwrap();
    let pdf = dir.join("book.pdf");
    let bytes = chapter_with("1.e4 e5 2.Nf3 Nc6 5.Bb5 a6");
    std::fs::write(&pdf, &bytes).unwrap();
    std::fs::write(dir.join("games.pgn"), RUY_PGN).unwrap();
    for i in 0..1_000 {
        std::fs::write(dir.join(format!("note-{i:04}.txt")), b"").unwrap();
    }
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 1000.0)).build_eframe({
        let (path, store) = (pdf.to_string_lossy().into_owned(), dir.join("reference"));
        move |cc| {
            crate::support::install_runtime(&cc.egui_ctx);
            let mut app = crate::support::chess_app();
            app.set_option(&egui::Context::default(), "language", "en").unwrap();
            app.chess.book_pgns.use_folder(store);
            app.open_bytes(&egui::Context::default(), "book.pdf", Some(path), bytes).unwrap();
            app.run_inline = false;
            app
        }
    });
    h.run_steps(2);
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(2);
    let id = h.state().views[0].id;
    assert!(h.state().wait_sibling_pgn_looks(NET), "the search ended");
    h.run_steps(2);
    assert!(!h.state().sibling_pgn_looking(id), "taken by a frame");
    h.get_by_label("games.pgn sits beside this PDF. Use it as the book's PGN?");
    h.get_by_label("Not now: don't use games.pgn as the book's PGN");
    let _ = std::fs::remove_dir_all(dir);
}

/// Plan "Carregar PGN do livro", R6f: a PDF opened with a PGN of its name beside it gets the
/// offer in the Chess panel. Not now is remembered with the settings, so the document opened
/// again is not asked (the Text tab still offers it); Use keeps it as the book's PGN.
#[test]
fn the_pgn_beside_a_pdf_opened_is_offered_once() {
    let dir = corrections_dir("book-pgn-offer");
    std::fs::create_dir_all(&dir).unwrap();
    let pdf = dir.join("book.pdf");
    let bytes = chapter_with("1.e4 e5 2.Nf3 Nc6 5.Bb5 a6");
    std::fs::write(&pdf, &bytes).unwrap();
    std::fs::write(dir.join("book.pgn"), RUY_PGN).unwrap();
    let path = pdf.to_string_lossy().into_owned();
    let offered = "book.pgn sits beside this PDF. Use it as the book's PGN?";
    let settings = {
        let mut h = book_pgn_harness("book.pdf", Some(path.clone()), bytes.clone(), dir.join("reference"));
        h.get_by_label(offered);
        h.get_by_label("Not now: don't use book.pgn as the book's PGN").click();
        h.run_steps(3);
        assert!(h.query_by_label(offered).is_none(), "answered");
        assert!(text_menu_has(&mut h, "Use book.pgn"));
        h.state().persist()
    };
    // Opened again with the settings: not asked again; the Text tab still offers it.
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 1000.0)).build_eframe({
        let (path, bytes, store) = (path.clone(), bytes.clone(), dir.join("reference"));
        move |cc| {
            crate::support::install_runtime(&cc.egui_ctx);
            let mut app = crate::support::inline_chess_app();
            app.restore(&settings);
            app.set_option(&egui::Context::default(), "language", "en").unwrap();
            app.chess.book_pgns.use_folder(store);
            app.open_bytes(&egui::Context::default(), "book.pdf", Some(path), bytes).unwrap();
            app
        }
    });
    h.run_steps(4);
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(2);
    h.get_by_label("Text").click();
    h.run_steps(4);
    assert!(h.query_by_label(offered).is_none(), "Not now is remembered");
    assert!(text_menu_has(&mut h, "Use book.pgn"));
    // Without that answer, Use in the offer keeps it.
    let mut h = book_pgn_harness("book.pdf", Some(path), bytes, dir.join("reference"));
    h.get_by_label(offered);
    h.get_all_by_label("Use book.pgn as the book's PGN").next().expect("the offer's button").click();
    h.run_steps(4);
    h.get_by_label("Book's PGN: book.pgn (1 games)");
    assert!(h.query_by_label(offered).is_none(), "kept: no offer");
    let _ = std::fs::remove_dir_all(dir);
}

/// Plan A9-I7a (findings A6-02 and A6-03): the PGN beside a PDF whose name starts with an emoji
/// is offered, and the offer's buttons are short words, so an 80-character file name, said in
/// full in the offer's text and to screen readers, never pushes Not now, nor the Text tab's
/// Use, off the panel at 1366 × 768 (1360 × 705 inside), light and dark; Not now is then one
/// click.
#[test]
fn a_long_named_pgn_beside_the_pdf_is_offered_inside_the_panel() {
    let dir = corrections_dir("book-pgn-long-name");
    std::fs::create_dir_all(&dir).unwrap();
    let stem = "Harikrisna Pentala. Beat the French Defense with 3. Nc3, the annotated games";
    let name = format!("{stem}.pgn");
    assert_eq!(name.chars().count(), 80);
    let pdf = dir.join(format!("📚{stem}.pdf"));
    let bytes = chapter_with("1.e4 e5 2.Nf3 Nc6 5.Bb5 a6");
    std::fs::write(&pdf, &bytes).unwrap();
    std::fs::write(dir.join(&name), RUY_PGN).unwrap();
    let size = egui::vec2(1360.0, 705.0);
    for theme in ["light", "dark"] {
        let mut h = Harness::builder().with_size(size).build_eframe({
            let (path, store, bytes) = (pdf.to_string_lossy().into_owned(), dir.join("reference"), bytes.clone());
            move |cc| {
                crate::support::install_runtime(&cc.egui_ctx);
                let mut app = crate::support::inline_chess_app();
                app.set_option(&egui::Context::default(), "language", "en").unwrap();
                app.set_option(&egui::Context::default(), "theme", theme).unwrap();
                app.chess.book_pgns.use_folder(store);
                app.open_bytes(&egui::Context::default(), "book.pdf", Some(path), bytes).unwrap();
                app
            }
        });
        h.run_steps(4);
        h.state_mut().choose_right_panel(Some(RightPanel::Chess));
        h.run_steps(3);
        let offered = format!("{name} sits beside this PDF. Use it as the book's PGN?");
        h.get_by_label(&offered);
        // The panel ends where the rail beside the window's right edge begins, and opens 360 pt
        // wide (plans A9-I7b and I0a): the offer's buttons stay between its edges.
        let edge = size.x - 48.0;
        let start = chess_column(&h).min.x;
        assert!((edge - start - 360.0).abs() <= 4.0, "{theme}: the panel is {} pt wide", edge - start);
        let not_now = format!("Not now: don't use {name} as the book's PGN");
        let use_it = format!("Use {name} as the book's PGN");
        for label in [&not_now, &use_it] {
            let r = h.get_by_label(label).rect();
            assert!(r.min.x >= start && r.max.x <= edge, "{theme}: {label} at {r:?}, the panel is {start}..{edge}");
        }
        shot(&mut h, &format!("pgn-offer-1366-{theme}.png"));
        // The Text tab's own Use, in its menu (plan A9-I9), is on screen.
        h.get_by_label("Text").click();
        h.run_steps(4);
        text_menu(&mut h);
        let r = h.get_by_label(&format!("Use {name}")).rect();
        assert!(r.max.x <= size.x && r.min.x >= 0.0, "{theme}: the Text tab's Use at {r:?}");
        text_menu(&mut h);
        h.get_by_label(&not_now).click();
        h.run_steps(3);
        assert!(h.query_by_label(&offered).is_none(), "{theme}: Not now, by the mouse");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Plan "Carregar PGN do livro", R6g: at 1366 × 768, in the light and the dark theme, the book's
/// PGN's controls on the Text tab are on screen; the keyboard goes from Remove to Link the whole
/// book; and a move read from the PGN is named so for screen readers, not by its underline alone.
#[test]
fn the_books_pgn_controls_fit_1366x768_light_and_dark_and_are_named() {
    let dir = corrections_dir("book-pgn-1366");
    std::fs::create_dir_all(&dir).unwrap();
    for theme in ["light", "dark"] {
        let store = dir.join(theme);
        let mut h = Harness::builder().with_size(egui::vec2(1366.0, 768.0)).build_eframe(move |cc| {
            crate::support::install_runtime(&cc.egui_ctx);
            let mut app = crate::support::inline_chess_app();
            app.set_option(&egui::Context::default(), "language", "en").unwrap();
            app.set_option(&egui::Context::default(), "theme", theme).unwrap();
            app.chess.book_pgns.use_folder(store);
            app.open_bytes(&egui::Context::default(), "chapter.pdf", None, chapter_with("1.e4 e5 2.Nf3 Nc6 5.Bb5 a6")).unwrap();
            app
        });
        h.run_steps(4);
        h.state_mut().choose_right_panel(Some(RightPanel::Chess));
        h.run_steps(2);
        h.get_by_label("Text").click();
        h.run_steps(4);
        let id = h.state().views[0].id;
        h.state_mut().set_book_pgn(id, "book.pgn", RUY_PGN.as_bytes());
        h.run_steps(4);
        text_menu_item(&mut h, "Align the book to the PGN");
        h.run_steps(1);
        h.get_by_label_contains("Games of the book's PGN (1)").click();
        h.run_steps(3);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1366.0, 768.0));
        let r = h.get_by_label("p. 1 · Chapter 1 · Ruy").rect();
        assert!(screen.contains_rect(r) && r.width() > 0.0, "{theme}: the PGN's game is on screen: {r:?}");
        h.get_by_label_contains("Whole book: 6 of 6 moves linked");
        // Named in words: the two moves read from the PGN, and only they.
        assert_eq!(h.get_all_by_label_contains(", read from the book's PGN").count(), 2, "{theme}");
        // The menu (plan A9-I9): on screen, Align again before the export and Remove last; the
        // keyboard goes from Align again through the entries to Remove.
        text_menu(&mut h);
        for label in ["Remove the book's PGN", "Align again", "Export book…"] {
            let r = h.get_all_by_label_contains(label).last().expect(label).rect();
            assert!(screen.contains_rect(r) && r.width() > 0.0, "{theme}: {label} is on screen: {r:?}");
        }
        let y = |h: &Harness<'static, PdfCraftApp>, label: &str| h.get_all_by_label_contains(label).last().expect(label).rect().min.y;
        assert!(y(&h, "Align again") < y(&h, "Export book…") && y(&h, "Export book…") < y(&h, "Remove the book's PGN"), "{theme}");
        h.get_by_label("Align again").focus();
        h.run_steps(1);
        // The whole book's conflicts, under Align; then the export, the engine's check and its list
        // (plan A9-N17b), before Remove.
        for next in ["List conflicts with the book's PGN…", "Export book…", "Check with the engine…", "Divergences (0)", "Remove the book's PGN"]
        {
            h.key_press(egui::Key::Tab);
            h.run_steps(1);
            assert!(h.get_by_label(next).is_focused(), "{theme}: {next} next");
        }
        shot(&mut h, &format!("book-pgn-1366-{theme}.png"));
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Export book… opens the export dialog, which names each format by what it makes (plan A9-X2),
/// and Export… writes the document: PGN with the position's game, and Markdown with its image in
/// a folder beside it. Once written, a window says where, and Open folder shows the file (plan
/// A8, P9c).
#[test]
fn export_writes_pgn_and_markdown_with_images() {
    let dir = std::env::temp_dir().join(format!("pdfcraft-chess-export-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (format, name) in [("PGN — games", "book.pgn"), ("Markdown", "book.md")] {
        let mut h = chapter_harness();
        crate::support::answer_saves(Some(dir.join(name).to_string_lossy().into_owned()));
        h.get_by_label("Export book…").click();
        h.run_steps(2);
        h.get_by_role_and_label(egui::accesskit::Role::Dialog, "Export chess book");
        for other in ["PGN — exercises", "Anki — cards", "Exercise sheet (PDF)", "EPUB — e-book", "HTML — web page", "Word (.docx)", "RTF"] {
            h.get_by_role_and_label(egui::accesskit::Role::RadioButton, other);
        }
        h.get_by_label(format).click();
        h.run_steps(2);
        h.get_by_label("Export…").click();
        h.run_steps(4);
        let said = format!("Exported to {}", dir.join(name).display());
        assert_eq!(h.state().chess.export_done.as_ref().map(|d| d.said.as_str()), Some(said.as_str()), "{format}");
        h.get_by_label(&said);
        h.get_by_label("Open folder").click();
        h.run_steps(2);
        assert!(h.state().chess.export_done.is_none(), "{format}: the window closes");
        assert_eq!(h.state().chess.last_revealed.as_deref(), Some(dir.join(name).as_path()), "{format}: the file is shown");
    }
    let pgn = std::fs::read_to_string(dir.join("book.pgn")).unwrap();
    // The game from the initial position is written with no FEN, as every PGN PdfCraft writes
    // one (plan A9-F4: one writer).
    assert!(pgn.contains("[PdfDiagram \"1\"]") && !pgn.contains("[FEN ") && pgn.contains("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6"), "{pgn}");
    let md = std::fs::read_to_string(dir.join("book.md")).unwrap();
    assert!(md.contains("](book_diagrams/diagram-p0001-1.png \""), "{md}");
    assert!(dir.join("book_diagrams").join("diagram-p0001-1.png").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Off the interface thread: the Text tab says it is reading while a worker reads the page, and
/// shows the text when it is done. A reading of a state the document has left is never shown.
#[test]
fn the_page_is_read_off_the_interface_thread() {
    let mut h = chapter_harness();
    h.state_mut().run_inline = false;
    h.get_by_label("Text").click();
    h.run_steps(1);
    assert!(h.state().chess.reading.is_some() || h.state().chess.text().is_some(), "a read was started");
    assert!(h.state().chess.reading.as_ref().is_none_or(|job| job.wait(NET)), "the worker ended");
    h.run_steps(2);
    assert!(h.state().chess.reading.is_none(), "taken");
    h.get_by_label("Chapter 1");
    // An edit while a page is being read: the reading, of a state that is gone, is dropped.
    let app = h.state_mut();
    let id = app.active_ids().unwrap().1;
    app.chess.docs.get_mut(&id).unwrap().text = None;
    app.read_chess_text(0, false);
    assert!(app.chess.reading.is_some(), "reading on a worker");
    let shape = Shape::Rectangle { rect: [10.0, 10.0, 50.0, 50.0] };
    app.apply_edit(
        &egui::Context::default(),
        Edit::AddAnnotation(NewAnnotation { page: 0, style: Style::default_for(&shape), shape, contents: String::new(), author: String::new() }),
    );
    assert!(app.chess.reading.as_ref().is_none_or(|job| job.wait(NET)), "the worker finished");
    app.poll_chess_job();
    assert!(app.chess.reading.is_none(), "taken");
    assert!(app.chess.text().is_none(), "the stale reading was not shown");
}

/// Book origin: the user says where the document's pages came from. The choice is kept with the
/// document, and the page shown is read again under it (a scanned book with chess OCR).
#[test]
fn the_book_origin_is_kept_and_the_page_is_read_again_under_it() {
    use pdfcraft_engine::chess::document::BookOrigin;
    let mut h = chapter_harness();
    h.get_by_label("Text").click();
    h.run_steps(4);
    assert_eq!(h.state().chess.text().map(|t| t.origin), Some(BookOrigin::Auto));
    // The tab's menu ▸ Book origin (plan A9-I9) checks the origin chosen; each choice reads the
    // page again.
    for (shown, label, origin) in [
        ("Auto (page by page)", "Born digital (text layer only)", BookOrigin::Digital),
        ("Born digital (text layer only)", "Scanned (chess OCR on every page)", BookOrigin::Scanned),
    ] {
        text_menu(&mut h);
        h.get_by_label_contains("Book origin").hover();
        h.run_steps(2);
        h.get_by(|n| {
            n.role() == egui::accesskit::Role::MenuItemRadio
                && n.label().as_deref() == Some(shown)
                && n.data().toggled() == Some(egui::accesskit::Toggled::True)
        });
        h.get_all_by_label(label).last().expect("the choice is listed").click();
        h.run_steps(4);
        let app = h.state();
        assert_eq!(app.chess_origin(app.active_ids().unwrap().1), origin, "{label}");
        let text = app.chess.text().expect("the page was read again");
        assert_eq!(text.origin, origin, "{label}");
        // The page's own layer is good, so a born-digital read has nothing to note.
        if origin == BookOrigin::Digital {
            assert!(text.needs_ocr.is_none() && !text.ocr, "{:?}", text.needs_ocr);
        }
    }
}

/// Click the square `name` on the analysis board (from White's side).
fn click_square(h: &mut Harness<'static, PdfCraftApp>, name: &str) {
    let b = name.as_bytes();
    let (file, rank) = (f32::from(b[0] - b'a'), f32::from(b[1] - b'1'));
    // The analysis board, or the set-up board in its place (still named by its FEN).
    let board = h.query_by_label_contains("Board, ").or_else(|| h.query_by_label_contains("Board: ")).expect("a board").rect();
    let at = board.min + egui::vec2(board.width() * (file + 0.5) / 8.0, board.height() * (7.5 - rank) / 8.0);
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
    }
    h.run_steps(2);
}

/// A double-click on a diagram on the page puts it on the chess board, a tab beside the
/// Inspector, where moves are played by clicking and walked back and forth.
#[test]
fn double_clicking_a_diagram_puts_it_on_the_board_to_play() {
    // Short frames, so two clicks a frame apart are within the 0.3 s double-click delay.
    let mut h = harness_stepping(0.05);
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    assert!(!h.state().chess_board_shown(), "the board is not open until a diagram goes onto it");
    let at = on_page(&h, 140.0, 660.0);
    h.hover_at(at);
    h.run_steps(1);
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        }
        h.step();
    }
    h.run_steps(3);
    assert!(h.state().chess_board_shown(), "the double-click opened the board");
    assert_eq!(h.state().chess.board().game().fen(), START_FEN);
    assert_eq!(h.state().chess.board().source.map(|s| (s.page, s.index)), Some((0, 0)));
    h.get_by_label("Back to diagram 1 (page 1)");
    h.get_by_label("White to move");

    click_square(&mut h, "e2");
    click_square(&mut h, "e4");
    click_square(&mut h, "e7");
    click_square(&mut h, "e5");
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4 e5");
    h.get_by_label("e5");
    // Back one move with the button, then a different move starts a variation.
    h.get_by_label("Previous move (Left arrow)").click();
    h.run_steps(2);
    assert_eq!(h.state().chess.board().game().ply(), 1);
    click_square(&mut h, "c7");
    click_square(&mut h, "c5");
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4 e5 (1... c5)");
    assert!(h.state().chess.board().pgn_text.ends_with("1. e4 e5 (1... c5) *\n"), "{}", h.state().chess.board().pgn_text);
    // A glyph on the move shown, from the rail's Move glyphs group (named for the glyphs).
    h.get_by_label("Good move").click_secondary();
    h.run_steps(2);
    h.get_by_label("Interesting move").click();
    h.run_steps(2);
    let c5 = h.state().chess.board().game().current();
    assert_eq!(h.state().chess.board().game().nags(c5), &[5]);
    // The move's menu makes the variation the main line.
    h.get_by_label("c5!?").click_secondary();
    h.run_steps(2);
    h.get_by_label("Make this the main line").click();
    h.run_steps(2);
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4 c5 $5 (1... e5)");
    // Copy FEN, in the bar's FEN/PGN ▾ (plan A9-I0b), copies the position on the board.
    h.get_by_label("FEN/PGN").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Copy FEN").click_accesskit();
    let mut copied = false;
    for _ in 0..3 {
        h.step();
        copied |= h
            .output()
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == "rnbqkbnr/pp1ppppp/8/2p5/4P3/8/PPPP1PPP/RNBQKBNR w KQkq c6 0 2"));
    }
    assert!(copied, "the board's FEN was copied");
    // A comment typed in two goes keeps the space between them: the game trims what it stores,
    // and the field must not take that back while it is being typed in.
    open_comment(&mut h);
    let comment = h.get_by_label("Comment on this move");
    comment.focus();
    comment.type_text("good ");
    h.run_steps(2);
    h.get_all_by_role(egui::accesskit::Role::MultilineTextInput).find(|n| n.value().as_deref() == Some("good ")).unwrap().type_text("move");
    h.run_steps(2);
    let node = h.state().chess.board().game().current();
    assert_eq!(h.state().chess.board().game().comment(node), "good move");
}

/// Two clicks at `at`, a frame apart: a double-click (with frames under egui's 0.3 s delay).
fn double_click_at(h: &mut Harness<'static, PdfCraftApp>, at: Pos2) {
    h.hover_at(at);
    h.run_steps(1);
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        }
        h.step();
    }
    h.run_steps(3);
}

/// A double-click on a diagram of a page not scanned yet scans the page, then puts the diagram
/// on the board: there is no Chess tool to arm first. The scan is quiet (the board is what it
/// was for); a double-click beside the diagrams scans the page, opens nothing and says so, and
/// one that selected a word says nothing (selecting it may be all it was for), unless the word is
/// a printed move, whose game opens there (plan A9-N1).
#[test]
fn double_clicking_a_diagram_not_scanned_yet_scans_its_page_and_puts_it_on_the_board() {
    let mut h = harness_stepping(0.05);
    assert!(h.state().chess.results().is_none(), "nothing scanned yet");
    let at = on_page(&h, 140.0, 660.0);
    double_click_at(&mut h, at);
    assert!(h.state().chess.run.is_none(), "the scan ran inline and finished");
    assert_eq!(diagrams(&h), 2, "the page was scanned");
    assert!(h.state().chess_board_shown(), "the double-click opened the board");
    assert_eq!(h.state().chess.board().game().fen(), START_FEN);
    assert_eq!(h.state().chess.board().source.map(|s| (s.page, s.index)), Some((0, 0)));
    assert!(h.state().chess.board_at.is_none(), "the double-click was dealt with");
    assert!(h.state().all_said().all(|t| !t.contains("2 diagrams")), "a quiet scan");

    // Beside the diagrams (white space on the right): the page is scanned, nothing opens.
    let mut h = harness_stepping(0.05);
    let at = on_page(&h, 450.0, 500.0);
    double_click_at(&mut h, at);
    assert_eq!(diagrams(&h), 2, "the page was scanned");
    assert!(!h.state().chess_board_shown(), "no diagram there");
    assert!(h.state().chess.board_at.is_none());
    assert_eq!(h.state().said(), Some("No chess diagram was found here."));

    // On a word of the text: the word is selected, the page scanned, and nothing is said.
    let mut h = harness_on(boards_with("Black should answer at once."), 0.05);
    support::wait_until(&mut h, "the page's text layer", |app| app.views[0].glyph_screen_pos(0, 0).is_some());
    let at = on_page(&h, 66.0, 544.0);
    double_click_at(&mut h, at);
    assert_eq!(h.state().views[0].selected_text().as_deref(), Some("Black"), "the double-click selected a word");
    assert_eq!(diagrams(&h), 2, "the page was scanned");
    assert!(!h.state().chess_board_shown());
    assert_eq!(h.state().said(), None);

    // On a printed move: selected too, and, no diagram being there, the move's game opens at it
    // (plan A9-N1), the page read for it; still no word about a diagram.
    let mut h = harness_on(boards_with("12...e5 13.Nf3 Nc6"), 0.05);
    support::wait_until(&mut h, "the page's text layer", |app| app.views[0].glyph_screen_pos(0, 0).is_some());
    let at = on_page(&h, 66.0, 544.0);
    double_click_at(&mut h, at);
    assert_eq!(h.state().views[0].selected_text().as_deref(), Some("12...e5"), "the double-click selected a word");
    assert_eq!(diagrams(&h), 2, "the page was scanned");
    assert!(h.state().chess_board_shown(), "the move's game opened");
    let game = h.state().chess.board().game();
    assert_eq!(game.san(game.current()), "e5");
    assert!(h.state().all_said().all(|t| t != "No chess diagram was found here."));
}

/// A diagram opened on the board after its page was read in the Text tab starts at the move the
/// moves under it give it: the reading assumed White to move at 1, `12...e5` makes it Black at 12.
#[test]
fn a_diagram_on_the_board_takes_the_side_and_move_number_its_moves_give_it() {
    let mut h = harness_on(boards_with("12...e5 13.Nf3 Nc6"), 0.1);
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    let read = h.state().chess.results().and_then(|r| r.diagram(0, 0)).and_then(|d| d.1.map(str::to_owned));
    assert_eq!(read.as_deref(), Some(START_FEN), "the reading alone knows no better");
    h.get_by_label("Text").click();
    h.run_steps(4);
    h.get_by_label("Recognised text of page 1");
    h.get_by_label("Diagrams").click();
    h.run_steps(2);
    row_menu(&mut h, "Diagram 1 · ");
    h.get_by_label("Open on the board").click();
    h.run_steps(3);
    assert_eq!(h.state().chess.board().game().fen(), "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 12");
    assert_eq!(h.state().chess.board().game().first_move_number(), 12, "the Move number field shows it");
}

/// A double-click on a diagram whose page the Text tab has not read reads it (off the interface
/// thread, inline here), and the moves under the diagram give the game on the board its side to
/// move and move number, as no step of its own (opening the diagram is one step of the list,
/// which Undo takes back whole): on a page scanned already, and on one the double-click scans
/// first.
#[test]
fn a_double_clicked_diagram_reads_its_page_for_the_move_number() {
    const AT_12: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 12";
    for scanned in [true, false] {
        let mut h = harness_on(boards_with("12...e5 13.Nf3 Nc6"), 0.05);
        if scanned {
            assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
            h.run_steps(3);
        }
        assert!(h.state().chess.text().is_none(), "the Text tab has read nothing");
        let at = on_page(&h, 140.0, 660.0);
        double_click_at(&mut h, at);
        h.run_steps(3);
        assert_eq!(h.state().chess.board().source.map(|s| (s.page, s.index)), Some((0, 0)));
        assert_eq!(h.state().chess.board().game().fen(), AT_12, "scanned first: {scanned}");
        assert_eq!(h.state().chess.board().game().first_move_number(), 12);
        assert_eq!(h.state().chess.board().undo_label(), None, "the move number is not a step of the game");
        assert!(h.state().chess.board_text.is_none(), "dealt with");
        // Opening it is a step of the list: Undo takes the game out, Redo puts it back with the
        // start its page's moves gave it.
        assert!(h.state_mut().execute(&egui::Context::default(), "edit.undo"));
        h.run_steps(2);
        assert_eq!(h.state().said(), Some("Undid Load the diagram"));
        assert_eq!((h.state().chess.games.collection().len(), h.state().chess.board().source), (1, None), "a blank game is left");
        assert!(h.state_mut().execute(&egui::Context::default(), "edit.redo"));
        h.run_steps(2);
        assert_eq!(h.state().chess.board().game().fen(), AT_12);
        // Played on from there: Black's move.
        click_square(&mut h, "e7");
        click_square(&mut h, "e5");
        assert_eq!(h.state().chess.board().game().movetext(), "12... e5");
    }
}

/// Open on the board, in the Chess diagrams panel, puts that diagram on the Board panel and
/// brings it forward (T5c: the Board panel is the study board; the panel has no Study tab).
#[test]
fn open_on_the_board_from_the_panel() {
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    assert!(h.query_by_label("Study board").is_none(), "the Chess column's tabs are Diagrams, Text and Board");
    assert!(!h.state().chess_board_shown());
    row_menu(&mut h, "Diagram 1 · ");
    h.get_by_label("Open on the board").click();
    h.run_steps(3);
    assert!(h.state().chess_board_shown(), "the column's Board tab");
    assert_eq!(format!("{:?}", h.state().chess.tab), "Board");
    assert_eq!(h.state().chess.board().game().fen(), START_FEN);
    // In front: its board is drawn, the rail's set-up tool and Analyze with it.
    h.get_by_label("Board, White to move, move 1");
    h.get_by_label("Set up a position");
    h.get_by_label("Analyze");
    click_square(&mut h, "e2");
    click_square(&mut h, "e4");
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4");
}

/// The move number, in the Board tab's Game ▾ (plan A9-I0b; it was beside "To move:"), corrects a
/// game whose diagram was read without its number: every move is renumbered, in one undo step, and
/// moves can be played on.
#[test]
fn the_board_panel_corrects_the_move_number() {
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    row_menu(&mut h, "Diagram 1 · ");
    h.get_by_label("Open on the board").click();
    h.run_steps(3);
    click_square(&mut h, "e2");
    click_square(&mut h, "e4");
    click_square(&mut h, "e7");
    click_square(&mut h, "e5");
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4 e5");
    h.get_by_label("Game").click();
    h.run_steps(2);
    h.get_by_label("The game starts at move:");
    // Clicked where it is drawn: the field is in view, not under the panel's edge.
    h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "The game starts at move:").click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "The game starts at move:").type_text("35");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state().chess.board().game().movetext(), "35. e4 e5");
    assert_eq!(h.state().chess.board().game().start_fen(), START_FEN.replace(" 0 1", " 0 35"));
    click_square(&mut h, "g1");
    click_square(&mut h, "f3");
    assert_eq!(h.state().chess.board().game().movetext(), "35. e4 e5 36. Nf3");
    // Undo the move, then the number: typing it was one step.
    assert!(h.state_mut().chess.board_mut().undo());
    assert!(h.state_mut().chess.board_mut().undo());
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4 e5");
}

/// The same with the chess panel in its own window (narrow, on its Diagrams tab): Open on the
/// board shows the window's board, not a tab of the Inspector.
#[test]
fn open_on_the_board_shows_the_windows_board() {
    let settings = window_settings(serde_json::json!({"detached": true, "size": [560.0, 820.0], "tab": "diagrams"}));
    let mut h = harness_restoring(settings);
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    assert_eq!(h.state().chess_window_tab(), pdfcraft_ui_egui::ChessWindowTab::Diagrams);
    assert!(h.query_by_label_contains("Board, ").is_none());
    row_menu(&mut h, "Diagram 1 · ");
    h.get_by_label("Open on the board").click();
    h.run_steps(3);
    assert_eq!(h.state().chess_window_tab(), pdfcraft_ui_egui::ChessWindowTab::Board);
    assert!(!h.state().chess_board_shown(), "not in the column");
    assert_eq!(h.get_all_by_label("Board, White to move, move 1").count(), 1, "the window's board, once");
    h.get_by_label("Analyze");
    assert_eq!(format!("{:?}", h.state().chess.tab), "Diagrams");
}

/// Press `button` on square `from`, move to `to` and let go there, holding `modifiers` when
/// letting go.
fn drag_square(h: &mut Harness<'static, PdfCraftApp>, button: egui::PointerButton, from: &str, to: &str, modifiers: egui::Modifiers) {
    let at = |h: &Harness<'static, PdfCraftApp>, name: &str| {
        let b = name.as_bytes();
        let (file, rank) = (f32::from(b[0] - b'a'), f32::from(b[1] - b'1'));
        let board = h.get_by_label_contains("Board, ").rect();
        board.min + egui::vec2(board.width() * (file + 0.5) / 8.0, board.height() * (7.5 - rank) / 8.0)
    };
    let (a, b) = (at(h, from), at(h, to));
    h.hover_at(a);
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: a, button, pressed: true, modifiers: egui::Modifiers::NONE });
    h.run_steps(1);
    for k in 1..=4u8 {
        h.event(egui::Event::PointerMoved(a + (b - a) * (f32::from(k) / 4.0)));
        h.run_steps(1);
    }
    h.event(egui::Event::ModifiersChanged(modifiers));
    h.event(egui::Event::PointerButton { pos: b, button, pressed: false, modifiers });
    h.run_steps(1);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run_steps(2);
}

/// The drawings on the position shown, as `fromtoColour`.
fn marks(h: &Harness<'static, PdfCraftApp>) -> Vec<String> {
    h.state().chess.board().marks().iter().map(|m| format!("{}{}{:?}", m.from, m.to, m.color)).collect()
}

/// The Board panel as the study board (T5c): a position set up with the rail's Set up tool from
/// an empty board and played from (Done is one undo step), drawings made with the right button
/// and cleared in the board's menu.
#[test]
fn the_board_panel_sets_up_a_position_and_draws_on_it() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    click_square(&mut h, "d2");
    click_square(&mut h, "d4");
    assert_eq!(h.state().chess.board().game().movetext(), "1. d4");
    h.get_by_label("Set up a position").click();
    h.run_steps(2);
    assert_eq!(format!("{:?}", h.state().chess.tools.tool), "Setup");
    assert!(h.query_by_label("Analysis").is_none(), "the set-up view takes the board's place");
    h.get_by_label("Empty board").click();
    h.run_steps(2);
    // The set-up starts from the position shown, Black to move after 1. d4.
    h.get_by_label("White").click();
    h.run_steps(2);
    for (piece, square) in [("White king", "e1"), ("Black king", "e8"), ("White rook", "a1")] {
        h.get_by_label(piece).click();
        h.run_steps(1);
        click_square(&mut h, square);
    }
    h.get_by_label("Legal position");
    // With moves on the board, Done is a new game; replacing the game is said in so many words.
    assert!(h.query_by_label("Done").is_none());
    h.get_by_label("Replace this game").click();
    h.run_steps(2);
    assert!(h.state().chess.study.setup.is_none());
    // The move it took away is told, with Undo.
    assert_eq!(h.state().chess.tools.deleted.text(), Some("1 move deleted"));
    assert_eq!(format!("{:?}", h.state().chess.tools.tool), "Navigate", "back to Navigate");
    assert_eq!(h.state().chess.board().game().fen(), "4k3/8/8/8/8/8/8/R3K3 w - - 0 1");
    // One undo step, named for the set-up, takes the game back as it was.
    assert_eq!(h.state().chess.board().undo_label().as_deref(), Some("Position set-up"));
    assert!(h.state_mut().chess.board_mut().undo());
    assert_eq!(h.state().chess.board().game().movetext(), "1. d4");
    assert!(h.state_mut().chess.board_mut().redo());
    h.run_steps(2);
    click_square(&mut h, "a1");
    click_square(&mut h, "a8");
    assert_eq!(h.state().chess.board().game().movetext(), "1. Ra8+");

    // A right click circles a square; a right drag with Shift held draws a red arrow.
    drag_square(&mut h, egui::PointerButton::Secondary, "d4", "d4", egui::Modifiers::NONE);
    drag_square(&mut h, egui::PointerButton::Secondary, "e8", "d7", egui::Modifiers::SHIFT);
    assert_eq!(marks(&h), ["d4d4Green", "e8d7Red"]);
    // The drawings stay with their position.
    h.get_by_label("Previous move (Left arrow)").click();
    h.run_steps(2);
    assert!(marks(&h).is_empty());
    h.get_by_label("Next move (Right arrow)").click();
    h.run_steps(2);
    assert_eq!(marks(&h).len(), 2);
    // The board's menu (⋯) clears them and says how they are drawn (plan A9-I0b: it was the
    // Analysis section).
    assert!(h.query_by_label("Clear drawings").is_none());
    board_menu(&mut h);
    h.get_by_label_contains("Right-click a square to circle it");
    h.get_by_label("Clear drawings").click();
    h.run_steps(2);
    assert!(marks(&h).is_empty());
}

/// The engine switch says when its engine cannot be started, and the set-up ends with another game
/// or Esc.
#[test]
fn the_board_panel_says_the_engine_failed_and_ends_the_set_up() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    click_square(&mut h, "d2");
    click_square(&mut h, "d4");
    // Analysis with an engine that cannot be started says so; switched off, it says nothing.
    h.state_mut().chess.study.engine_path = Some("this-engine-does-not-exist-anywhere.exe".into());
    h.state_mut().chess.study.analysis = true;
    h.run_steps(3);
    assert!(h.get_all_by_label_contains("The engine couldn't be started").next().is_some());
    h.get_by_label("Stop the analysis").click();
    h.run_steps(3);
    assert!(!h.state().chess.study.analysis);
    assert!(h.query_by_label_contains("The engine couldn't be started").is_none());
    // Choose engine… takes the program picked and switches the analysis on with it.
    crate::support::answer_opens(Some(vec!["another-engine-that-does-not-exist.exe"]));
    board_menu(&mut h);
    h.get_by_label("Choose engine…").click();
    h.run_steps(3);
    assert_eq!(h.state().chess.study.engine_path.as_deref(), Some(std::path::Path::new("another-engine-that-does-not-exist.exe")));
    assert!(h.state().chess.study.analysis);
    assert!(h.get_all_by_label_contains("The engine couldn't be started").next().is_some());
    h.get_by_label("Stop the analysis").click();
    h.run_steps(3);
    assert!(!h.state().chess.study.analysis);

    // The set-up ends when another game takes the board, and Esc ends it too.
    h.get_by_label("Set up a position").click();
    h.run_steps(2);
    assert_eq!(format!("{:?}", h.state().chess.tools.tool), "Setup");
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.game.new"));
    h.run_steps(3);
    assert_eq!(format!("{:?}", h.state().chess.tools.tool), "Navigate");
    h.get_by_label("Analyze");
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.tool.setup"));
    h.run_steps(2);
    assert!(h.query_by_label("Empty board").is_some(), "the command arms the tool");
    // A click in the panel (a piece put on the set-up board) gives the chess keys to it.
    click_square(&mut h, "h5");
    host_key(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
    assert_eq!(format!("{:?}", h.state().chess.tools.tool), "Navigate");
    assert!(h.query_by_label("Empty board").is_none());
}

/// U7: the drawings belong to the move shown. Each one is an undo step, they go into the game's
/// PGN as `[%csl]`/`[%cal]` in the move's comment (the comment's text kept after them), a PGN
/// loaded with them shows them, moving a piece leaves them, and Clear drawings is an undo step.
#[test]
fn drawings_belong_to_the_move_and_go_into_the_pgn() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    click_square(&mut h, "e2");
    click_square(&mut h, "e4");
    drag_square(&mut h, egui::PointerButton::Secondary, "d5", "d5", egui::Modifiers::NONE);
    drag_square(&mut h, egui::PointerButton::Secondary, "g1", "f3", egui::Modifiers::SHIFT);
    assert_eq!(marks(&h), ["d5d5Green", "g1f3Red"]);
    let board = h.state().chess.board();
    let e4 = board.game().current();
    assert_eq!(board.game().drawings(e4).len(), 2, "on the move shown");
    assert!(board.game().drawings(0).is_empty());
    assert!(board.pgn_text.contains("1. e4 {[%csl Gd5][%cal Rg1f3]} *"), "{}", board.pgn_text);
    assert_eq!(board.undo_label().as_deref(), Some("Draw on the board"));
    // Moving a piece (left clicks on the board) leaves them on their move.
    click_square(&mut h, "e7");
    click_square(&mut h, "e5");
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4 {[%csl Gd5][%cal Rg1f3]} 1... e5");
    assert!(marks(&h).is_empty(), "the next move has its own");
    h.get_by_label("Previous move (Left arrow)").click();
    h.run_steps(2);
    assert_eq!(marks(&h).len(), 2);
    // Undo takes the move back, then the arrow; redo draws it again.
    assert!(h.state_mut().chess.board_mut().undo());
    assert_eq!(h.state().chess.board().undo_label().as_deref(), Some("Draw on the board"));
    assert!(h.state_mut().chess.board_mut().undo());
    h.run_steps(2);
    assert_eq!(marks(&h), ["d5d5Green"]);
    assert!(h.state_mut().chess.board_mut().redo());
    h.run_steps(2);
    assert_eq!(marks(&h), ["d5d5Green", "g1f3Red"]);
    // Clear drawings in the board's menu is a step too.
    board_menu(&mut h);
    h.get_by_label("Clear drawings").click();
    h.run_steps(2);
    assert!(marks(&h).is_empty());
    assert_eq!(h.state().chess.board().undo_label().as_deref(), Some("Clear drawings"));
    assert!(h.state_mut().chess.board_mut().undo());
    h.run_steps(2);
    assert_eq!(marks(&h).len(), 2);

    // A PGN with drawings, and other commands in the comment, puts them on their move.
    put_game(&mut h, "1. d4 {Center [%clk 0:10:00] [%csl Yd4][%cal Bc1g5]} 1... d5 *", &[0, 0]);
    let game = h.state().chess.board().game();
    let d4 = game.main_line()[1];
    assert_eq!(game.comment(d4), "Center [%clk 0:10:00]");
    assert_eq!(game.movetext(), "1. d4 {[%csl Yd4][%cal Bc1g5] Center [%clk 0:10:00]} 1... d5");
    assert!(marks(&h).is_empty(), "d5 has none");
    h.get_by_label("Previous move (Left arrow)").click();
    h.run_steps(2);
    assert_eq!(marks(&h), ["d4d4Yellow", "c1g5Blue"]);
}

/// U7: the engine picked and the lines shown come back in the next session, without starting
/// analysis; a bad saved value is ignored on its own (the engine is then looked for as when none
/// was picked), never a panic.
#[test]
fn the_chosen_engine_is_remembered_and_bad_settings_are_ignored() {
    // A file that exists (and is no program, so analysis switched on can't start it), to stand
    // for the engine.
    let exe = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let mut h = harness();
    h.state_mut().chess.study.engine_path = Some(exe.clone());
    h.state_mut().chess.study.lines = 2;
    let saved: serde_json::Value = serde_json::from_str(&h.state().persist()).unwrap();
    assert_eq!(saved["chess_engine"]["path"].as_str(), exe.to_str(), "{saved}");
    assert_eq!(saved["chess_engine"]["lines"], 2);
    let h = harness_restoring(saved.to_string());
    let study = &h.state().chess.study;
    assert_eq!((study.engine_path.as_deref(), study.lines), (Some(exe.as_path()), 2));
    assert!(!study.analysis, "the engine is not started by itself");
    // Analysis left on is on again in the next session (plan A8, P7); only `true` counts.
    let mut on = saved.clone();
    on["chess_engine"]["analysis"] = serde_json::json!(true);
    assert!(harness_restoring(on.to_string()).state().chess.study.analysis, "analysis is remembered");
    on["chess_engine"]["analysis"] = serde_json::json!("yes");
    assert!(!harness_restoring(on.to_string()).state().chess.study.analysis, "a value that is no boolean is ignored");
    // Choose engine… keeps the program picked for the next session.
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    crate::support::answer_opens(Some(vec![exe.display().to_string()]));
    board_menu(&mut h);
    h.get_by_label("Choose engine…").click();
    h.run_steps(3);
    let saved: serde_json::Value = serde_json::from_str(&h.state().persist()).unwrap();
    assert_eq!(saved["chess_engine"]["path"].as_str(), exe.to_str(), "{saved}");
    h.get_by_label("Stop the analysis").click();
    h.run_steps(2);
    // Bad values: each ignored, the rest used.
    let missing = exe.with_file_name("no-such-engine-anywhere.exe");
    let long = format!("{}{}", exe.display(), "x".repeat(5000));
    for bad in [
        serde_json::json!("yes"),
        serde_json::json!([1, 2]),
        serde_json::json!({"path": 3, "lines": 9}),
        serde_json::json!({"path": "engines/stockfish.exe", "lines": 0}),
        serde_json::json!({"path": missing, "lines": -1}),
        serde_json::json!({"path": format!("{}\u{0}", exe.display()), "lines": 2.5}),
        serde_json::json!({"path": long, "lines": "2"}),
        serde_json::json!({"path": "", "lines": 4_294_967_297u64}),
        serde_json::Value::Null,
    ] {
        let h = harness_restoring(serde_json::json!({ "chess_engine": bad }).to_string());
        let study = &h.state().chess.study;
        assert_eq!((study.engine_path.as_deref(), study.lines, study.analysis), (None, 3, false), "{bad}");
    }
    let h = harness_restoring(serde_json::json!({ "chess_engine": {"path": "relative.exe", "lines": 1} }).to_string());
    assert_eq!((h.state().chess.study.engine_path.as_deref(), h.state().chess.study.lines), (None, 1), "good lines kept beside a bad path");
}

/// What the pretend engine was told ([`fake_engine`]), and a signal each time it was told
/// something or the analyser had news for the app (its repaint callback): [`wait_for`] waits for
/// those, not for the clock.
struct EngineLog {
    told: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    news: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl std::ops::Deref for EngineLog {
    type Target = std::sync::Mutex<Vec<String>>;

    fn deref(&self) -> &Self::Target {
        &self.told
    }
}

/// A pretend UCI engine on the other end of two pipes: it reports depths 1–3 of a line from
/// e2e4 (e7e5 for Black) at +0.30 for the side to move, then waits for `stop`, as an engine
/// searching deeper does. Every command it is given goes into the log.
fn fake_engine() -> (pdfcraft_engine::chess::analysis::Analyser, EngineLog) {
    fake_engine_with(&[], 3)
}

/// [`fake_engine`] announcing the `options` lines beside `MultiPV`, and reporting depths 1 to
/// `depth`.
fn fake_engine_with(options: &'static [&'static str], depth: u32) -> (pdfcraft_engine::chess::analysis::Analyser, EngineLog) {
    fake_engine_playing(options, depth, ("e2e4", "e7e5"))
}

/// [`fake_engine_with`] whose line is `moves.0` for White to move and `moves.1` for Black.
fn fake_engine_playing(
    options: &'static [&'static str],
    depth: u32,
    moves: (&'static str, &'static str),
) -> (pdfcraft_engine::chess::analysis::Analyser, EngineLog) {
    use std::io::{BufRead, Write};
    let (engine_in, our_out) = std::io::pipe().unwrap();
    let (our_in, mut engine_out) = std::io::pipe().unwrap();
    let told = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let commands = std::sync::Arc::clone(&told);
    let (news_to, news) = std::sync::mpsc::channel::<()>();
    let heard = news_to.clone();
    std::thread::spawn(move || {
        let mut position = String::new();
        for line in std::io::BufReader::new(engine_in).lines() {
            let Ok(line) = line else { break };
            commands.lock().unwrap().push(line.clone());
            let _ = heard.send(());
            let mv = if position.contains(" b ") { moves.1 } else { moves.0 };
            let mut say = |text: &str| {
                let _ = writeln!(engine_out, "{text}");
            };
            match line.split_whitespace().next() {
                Some("uci") => {
                    say("id name Fake Engine 1");
                    say("option name MultiPV type spin default 1 min 1 max 5");
                    for option in options {
                        say(option);
                    }
                    say("uciok");
                }
                Some("position") => position = line.clone(),
                Some("go") => {
                    for d in 1..=depth {
                        say(&format!("info depth {d} multipv 1 score cp 30 nodes 100 nps 1000 pv {mv}"));
                    }
                }
                Some("stop") => say(&format!("bestmove {mv}")),
                Some("quit") => break,
                _ => {}
            }
        }
    });
    // The study board's own options, so that none changes when it takes the engine.
    let options = pdfcraft_engine::chess::analysis::AnalysisOptions::default();
    let repaint = std::sync::Arc::new(move || {
        let _ = news_to.send(());
    });
    let analyser = pdfcraft_engine::chess::analysis::Analyser::with_streams(our_in, our_out, options, repaint);
    (analyser, EngineLog { told, news: std::sync::Mutex::new(news) })
}

/// Run frames until `done` holds. Between two frames it waits for the engine's next event (a
/// command it was given, or news the analyser has for the app), a frame at least every 20 ms
/// for what the app does on its own; [`NET`] in all, a net against a hang (finding A7-15: five
/// seconds of 50 ms naps).
fn wait_for(h: &mut Harness<'static, PdfCraftApp>, log: &EngineLog, done: impl Fn(&Harness<'static, PdfCraftApp>) -> bool) -> bool {
    let deadline = std::time::Instant::now() + NET;
    let news = log.news.lock().unwrap();
    loop {
        h.run_steps(1);
        if done(h) {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        let _ = news.recv_timeout(std::time::Duration::from_millis(20));
    }
}

/// With an engine, the Analysis section's switch starts and closes the analysis: the lines in
/// the section, the evaluation bar beside the board and the best move on it.
#[test]
fn analyze_switches_the_engine() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    let (engine, log) = fake_engine();
    h.state_mut().chess.study.use_engine(engine);
    // The bar beside the board makes the board narrower, and what is under it moves up.
    h.run_steps(2);
    // The score twice: the line's, and the bar's name.
    let reported = wait_for(&mut h, &log, |h| h.query_by_label_contains("Fake Engine 1").is_some() && h.query_all_by_label("+0.30").count() == 2);
    assert!(reported, "the engine's line is shown");
    // The engine's state keeps the navigation row's end: the Move field waits behind its button,
    // which opens it (plan A9-N7a).
    use egui::accesskit::Role;
    assert!(h.query_by_role_and_label(Role::TextInput, "Move").is_none(), "behind its button");
    h.get_by_label("Type a move").click();
    h.run_steps(2);
    assert!(h.get_by_role_and_label(Role::TextInput, "Move").is_focused(), "the button opens the field");
    // Drawn frame after frame, the board keeps the one search going: it is not stopped and
    // started again each frame.
    h.run_steps(5);
    let searches = log.lock().unwrap().iter().filter(|c| c.starts_with("go ")).count();
    assert_eq!(searches, 1, "{:?}", log.lock().unwrap());
    assert!(!log.lock().unwrap().iter().any(|c| c == "stop"));
    assert!(log.lock().unwrap().iter().any(|c| c == &format!("position fen {START_FEN}")), "{:?}", log.lock().unwrap());
    // The bar, named by its score, is beside the board, as tall as it.
    let board = h.get_by_label("Board, White to move, move 1").rect();
    let bar = h.get_all_by_label("+0.30").map(|n| n.rect()).find(|r| r.max.x <= board.min.x).expect("the evaluation bar");
    assert!((bar.height() - board.height()).abs() < 1.0 && bar.width() < 20.0, "{bar:?} {board:?}");
    shot(&mut h, "study-board-analysis.png");
    // A click on the line's move plays it.
    h.get_by_label("e4").click();
    h.run_steps(3);
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4");
    // Switched off: the engine is closed and the bar goes.
    h.get_by_label("Stop the analysis").click();
    h.run_steps(3);
    assert!(!h.state().chess.study.analysis);
    assert!(h.query_by_label_contains("0.30").is_none(), "no bar, no lines");
    assert!(wait_for(&mut h, &log, |_| log.lock().unwrap().iter().any(|c| c == "quit")), "the engine was told to quit");
}

/// The engine rests while the Board panel is not drawn (T5c: the board is the study board, so
/// its being shown is what counts), and analyses again once it is back.
#[test]
fn analysis_pauses_while_the_board_panel_is_hidden() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    let (engine, log) = fake_engine();
    h.state_mut().chess.study.use_engine(engine);
    let searching = |log: &std::sync::Mutex<Vec<String>>| log.lock().unwrap().iter().filter(|c| c.starts_with("go ")).count();
    assert!(wait_for(&mut h, &log, |_| searching(&log) == 1), "the engine analyses the board shown");
    assert!(!log.lock().unwrap().iter().any(|c| c == "stop"));
    column_tab(&mut h, "Text");
    assert!(wait_for(&mut h, &log, |_| log.lock().unwrap().iter().any(|c| c == "stop")), "the engine stops: {:?}", log.lock().unwrap());
    assert!(h.state().chess.study.analysis, "analysis stays on, to go on when the board is back");
    // Back, on the position it was stopped on: it searches on.
    h.state_mut().show_chess_board();
    assert!(wait_for(&mut h, &log, |_| searching(&log) == 2), "the engine searches on: {:?}", log.lock().unwrap());
    // On a new position: analysed.
    click_square(&mut h, "e2");
    click_square(&mut h, "e4");
    assert!(wait_for(&mut h, &log, |_| searching(&log) == 3), "{:?}", log.lock().unwrap());
    let after_e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1";
    assert!(log.lock().unwrap().iter().any(|c| c == &format!("position fen {after_e4}")));
}

/// Plan A9-N8 (A8-11): the board keeps what its engine found in the document's evaluations
/// (`chess/evals` in the app's data folder, which `chess_evals` reads): the best line of each
/// position it is finished with, when deep enough, for the document whose game it is.
#[test]
fn the_board_keeps_its_engines_evaluations_for_the_document() {
    let dir = corrections_dir("chess-evals");
    let data = dir.join("data").join("chess");
    let mut h = harness();
    h.state_mut().use_chess_data(data.clone(), None);
    let id = h.state().views[0].id;
    let (keys, pages) = h.state().session.get(id).map(|d| (d.doc_keys(), d.info.pages.len())).unwrap();
    let kept = || pdfcraft_engine::chess::evals::DirStore::new(data.join("evals")).load(&keys, pages).unwrap().file;
    h.state_mut().show_chess_board();
    h.run_steps(3);
    let searching = |log: &std::sync::Mutex<Vec<String>>| log.lock().unwrap().iter().filter(|c| c.starts_with("go ")).count();
    // Too shallow (depth 3): nothing is kept of it.
    let (engine, log) = fake_engine();
    h.state_mut().chess.study.use_engine(engine);
    assert!(wait_for(&mut h, &log, |h| h.query_by_label_contains("depth 3").is_some()), "searched");
    click_square(&mut h, "e2");
    click_square(&mut h, "e4");
    assert!(wait_for(&mut h, &log, |_| searching(&log) == 2), "{:?}", log.lock().unwrap());
    h.state_mut().flush_chess_games();
    assert!(kept().evals.is_empty(), "{:?}", kept().evals);
    // Deep enough: the position left is kept, with its depth, the score for White, the line and
    // the engine's name; the one shown is not finished with yet.
    let (engine, log) = fake_engine_with(&[], 12);
    h.state_mut().chess.study.use_engine(engine);
    assert!(wait_for(&mut h, &log, |h| h.query_by_label_contains("depth 12").is_some()), "searched");
    click_square(&mut h, "e7");
    click_square(&mut h, "e5");
    assert!(wait_for(&mut h, &log, |_| searching(&log) == 2), "{:?}", log.lock().unwrap());
    h.state_mut().flush_chess_games();
    let after_e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1";
    let file = kept();
    let e = file.get(after_e4).expect("the position left is kept");
    // The engine says +0.30 for Black, the side to move: -0.30 for White.
    assert_eq!((e.depth, e.cp, e.pv.as_slice(), e.engine.as_deref()), (12, Some(-30), ["e7e5".to_owned()].as_slice(), Some("Fake Engine 1")));
    assert_eq!(file.evals.len(), 1, "{:?}", file.evals);
    let _ = std::fs::remove_dir_all(dir);
}

/// Plan A9-N8 (A8-11): Preferences ▸ Chess engine offers only the settings the engine announced,
/// within its bounds; what is chosen goes to the engine as it announced it, and into the
/// settings.
#[test]
fn preferences_offer_only_the_engine_settings_it_announced() {
    use egui::accesskit::Role;
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    let (engine, log) =
        fake_engine_with(&["option name Threads type spin default 1 min 1 max 2", "option name hash type spin default 16 min 1 max 64"], 3);
    h.state_mut().chess.study.use_engine(engine);
    assert!(wait_for(&mut h, &log, |h| h.state().chess.study.settable.is_some()), "the handshake is done");
    h.state_mut().open_preferences_at("chess");
    h.run_steps(3);
    h.get_by(|n| n.role() == Role::ComboBox && n.label().is_some_and(|l| l == "Hash table")).scroll_to_me();
    h.run_steps(8);
    assert!(h.query_by_label("Endgame tables (Syzygy)").is_none(), "not announced: not offered");
    assert!(h.query_by_label("This engine does not take: Endgame tables (Syzygy)").is_some(), "and said");
    assert_eq!(h.get_by(|n| n.role() == Role::ComboBox && n.label().is_some_and(|l| l == "Hash table")).value().as_deref(), Some("Engine's default"));
    h.get_by(|n| n.role() == Role::ComboBox && n.label().is_some_and(|l| l == "Hash table")).hover();
    h.run_steps(1);
    h.get_by(|n| n.role() == Role::ComboBox && n.label().is_some_and(|l| l == "Hash table")).click();
    h.run_steps(2);
    assert!(h.query_by_label("128 MB").is_none(), "past the engine's most: not offered");
    h.get_by_label("32 MB").click();
    h.run_steps(2);
    assert_eq!(h.state().chess.study.settings.hash_mb, Some(32));
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!h.state().preferences_open(), "Esc closes Preferences");
    h.state_mut().show_chess_board();
    assert!(
        wait_for(&mut h, &log, |_| log.lock().unwrap().iter().any(|c| c == "setoption name hash value 32")),
        "sent under the engine's own spelling: {:?}",
        log.lock().unwrap()
    );
    let saved: serde_json::Value = serde_json::from_str(&h.state().persist()).unwrap();
    assert_eq!(saved["chess_engine"]["hash_mb"], 32, "{saved}");
    assert_eq!(saved["chess_engine"]["threads"], serde_json::Value::Null);
    let h = harness_restoring(saved.to_string());
    assert_eq!(h.state().chess.study.settings.hash_mb, Some(32), "kept for the next session");
}

/// Plan A9-I10 (A6-09): with Letters in your language, every surface writes a move as the list
/// does, in the interface's letters: in Portuguese the trail says "1…Cf6" and the engine's line
/// "Cc6", never the English SAN.
#[test]
fn the_trail_and_the_engines_lines_write_the_lists_notation() {
    let mut h = harness();
    h.state_mut().set_option(&egui::Context::default(), "language", "pt-br").unwrap();
    h.state_mut().set_option(&egui::Context::default(), "move-pieces", "letters").unwrap();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, "1. e4 e5 (1... Nf6 2. Nc3) 2. Nf3 *", &[0, 1, 0]);
    h.run_steps(2);
    assert!(h.query_by_label("1…Cf6").is_some(), "the trail, in Portuguese letters");
    assert!(h.query_by_label("1…Nf6").is_none(), "not in English");
    let (engine, log) = fake_engine_playing(&[], 3, ("g1f3", "b8c6"));
    h.state_mut().chess.study.use_engine(engine);
    assert!(wait_for(&mut h, &log, |h| h.query_by_label("Cc6").is_some()), "the engine's line, in Portuguese letters");
    assert!(h.query_by_label("Nc6").is_none(), "not in English");
}

/// Plan A8, P7: the Diagram tab's Analyze puts the position as edited on the board, with the
/// engine analysing it and the Analysis section open, in one click.
#[test]
fn analyze_on_the_diagram_tab_analyses_the_edited_position() {
    use pdfcraft_engine::chess::pdfcraft_chess::placement::Square;
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    h.state_mut().edit_chess_diagram(0, 0, true);
    h.run_steps(3);
    let edited = {
        let ed = h.state_mut().chess.editor.as_mut().expect("the diagram is open");
        ed.put(Square::parse("e2").unwrap(), None);
        ed.fen()
    };
    assert_ne!(edited, START_FEN);
    // An engine ready, with analysis off: the board is not drawn, so it stays open meanwhile.
    let (engine, log) = fake_engine();
    h.state_mut().chess.study.use_engine(engine);
    h.state_mut().chess.study.analysis = false;
    h.run_steps(2);
    h.get_by_label("Analyze on the board").click();
    h.run_steps(3);
    assert_eq!(h.state().chess.board().game().fen(), edited, "the edited position is on the board");
    assert!(h.state().chess.study.analysis, "analysis is on");
    assert!(!h.state().chess.study.assistant, "an engine is there: no assistant");
    // Its rows show without a click: the board's Analyze is on.
    h.get_by_label("Stop the analysis");
    let sent = format!("position fen {edited}");
    assert!(wait_for(&mut h, &log, |_| log.lock().unwrap().iter().any(|c| c == &sent)), "{:?}", log.lock().unwrap());
    assert!(wait_for(&mut h, &log, |h| h.query_by_label_contains("Fake Engine 1").is_some()), "the engine's line is shown");
}

/// Plan A8, P7: Analyze in a Diagrams list row's menu opens the diagram on the board, analysed.
#[test]
fn analyze_in_the_list_opens_the_diagram_analysed() {
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    let (engine, log) = fake_engine();
    h.state_mut().chess.study.use_engine(engine);
    h.state_mut().chess.study.analysis = false;
    row_menu(&mut h, "Diagram 1 · ");
    h.get_by_label("Analyze").click();
    h.run_steps(3);
    assert!(h.state().chess_board_shown(), "the column's Board tab");
    assert_eq!(h.state().chess.board().game().fen(), START_FEN);
    assert!(h.state().chess.study.analysis);
    let sent = format!("position fen {START_FEN}");
    assert!(wait_for(&mut h, &log, |_| log.lock().unwrap().iter().any(|c| c == &sent)), "{:?}", log.lock().unwrap());
    // The board's own Analyze is on, and switches it off.
    h.get_by_label("Stop the analysis").click();
    h.run_steps(3);
    assert!(!h.state().chess.study.analysis);
    assert!(wait_for(&mut h, &log, |_| log.lock().unwrap().iter().any(|c| c == "quit")), "the engine was told to quit");
}

/// Put the Board tab's FEN and PGN fields in the moves' place (FEN/PGN ▾, plan A9-I0b: they
/// were sections under the list).
fn board_fields(h: &mut Harness<'static, PdfCraftApp>) {
    h.get_by_label("FEN/PGN").click();
    h.run_steps(2);
    h.get_by_label("Edit the FEN and the PGN").click();
    h.run_steps(3);
}

/// The document's games in the Board tab's moves' place, from its bar's Game ▾ (plan A9-I0b: the
/// list was a section under the moves).
fn games_view(h: &mut Harness<'static, PdfCraftApp>) {
    h.get_by_label("Game").click();
    h.run_steps(2);
    h.get_by_label_contains("Games in this document (").click();
    h.run_steps(3);
}

/// The comment fields of the move shown under the moves, from the bar's Comment (plan A9-I0b);
/// left as they are when they show.
fn open_comment(h: &mut Harness<'static, PdfCraftApp>) {
    if h.query_by_label("Comment on this move").is_none() {
        h.get_by_label("Comment").click();
        h.run_steps(2);
    }
}

/// Open the Board tab's menu (⋯): the engine's lines and program, Clear drawings (plan A9-I0b).
fn board_menu(h: &mut Harness<'static, PdfCraftApp>) {
    h.get_by_label("More board actions").click();
    h.run_steps(2);
}

/// The node labelled `label` inside the dialog card `id`.
#[track_caller]
fn in_card<'a>(h: &'a Harness<'static, PdfCraftApp>, id: &str, label: &'a str) -> egui_kittest::Node<'a> {
    let card: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::unique(id).with("card"))).unwrap_or_else(|| panic!("{id} is shown"));
    h.get_all_by_label(label).find(|n| card.contains_rect(n.rect())).unwrap_or_else(|| panic!("{label} in {id}"))
}

/// Plan A8, P7: with no engine anywhere, the board's Analyze shows the assistant. Open
/// stockfishchess.org leaves it up, Not now closes it with analysis off, and Choose engine… picks
/// the program, with analysis on.
#[test]
fn analyze_without_an_engine_shows_the_assistant() {
    if pdfcraft_engine::chess::analysis::find_engine(pdfcraft_platform::app_dirs::AppDirs::current().install()).is_some() {
        eprintln!("an engine is installed for this test run: skipped");
        return;
    }
    const CARD: &str = "chess-engine-assistant";
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    h.get_by_label("Analyze").click();
    h.run_steps(3);
    assert!(h.state().chess.study.assistant, "no engine: the assistant shows");
    in_card(&h, CARD, "No analysis engine installed");
    in_card(&h, CARD, "Open stockfishchess.org").click();
    assert_eq!(crate::support::step_collecting_urls(&mut h, 3).last().map(String::as_str), Some("https://stockfishchess.org/download/"));
    assert!(h.state().chess.study.assistant, "still up, to choose the program next");
    in_card(&h, CARD, "Not now").click();
    h.run_steps(2);
    assert!(!h.state().chess.study.assistant);
    assert!(!h.state().chess.study.analysis, "Not now leaves analysis off");
    assert!(h.query_by_label("Open stockfishchess.org").is_none(), "the assistant is gone");
    // Again, and Choose engine…: a file that exists stands for the program.
    let exe = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    h.get_by_label("Analyze").click();
    h.run_steps(3);
    crate::support::answer_opens(Some(vec![exe.display().to_string()]));
    in_card(&h, CARD, "Choose engine…").click();
    h.run_steps(3);
    let study = &h.state().chess.study;
    assert!(!study.assistant);
    assert_eq!(study.engine_path.as_deref(), Some(exe.as_path()));
    assert!(study.analysis, "analysis goes on with the program picked");
}

/// Plan A9-I13: the board's menu names the program the engine was started from, and its folder,
/// also when it would not start (here a file that is not a program).
#[test]
fn the_boards_menu_names_the_engines_program_and_its_folder() {
    let dir = std::env::temp_dir().join(format!("pdfcraft-ui-engine-named-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let program = dir.join("aux").join("x.exe");
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::write(&program, "not a program").unwrap();
    let mut h = harness();
    h.state_mut().chess.study.engine_path = Some(program.clone());
    h.state_mut().show_chess_board();
    h.run_steps(3);
    h.get_by_label("Analyze").click();
    h.run_steps(3);
    board_menu(&mut h);
    let named = format!("Engine: x.exe, in {}", program.parent().unwrap().display());
    assert!(h.query_by_label(&named).is_some(), "{named} in the board's menu");
    let _ = std::fs::remove_dir_all(&dir);
}

/// With a real UCI engine (`PDFCRAFT_CHESS_TEST_ENGINE`, e.g. Stockfish), the Board panel's
/// Analysis section shows its lines and plays one when its move is clicked. Skipped when the
/// variable is not set.
#[test]
fn the_board_panel_analyses_with_a_real_engine() {
    let Some(engine) = pdfcraft_engine::chess::analysis::test_engine().unwrap() else {
        eprintln!("PDFCRAFT_CHESS_TEST_ENGINE not set: skipped");
        return;
    };
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    h.state_mut().chess.study.engine_path = Some(engine);
    h.get_by_label("Analyze").click();
    // The app's own analyser has no hook here: frames until the line shows, NET at most.
    let deadline = std::time::Instant::now() + NET;
    let mut found = false;
    while std::time::Instant::now() < deadline {
        h.run_steps(1);
        if h.query_by_label_contains("depth ").is_some() && h.query_all_by_label("1.").next().is_some() {
            found = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(found, "the engine reported a line");
    // A click on the first move of the best line plays it.
    let first = h.get_all_by_label("1.").next().unwrap().rect();
    let mv = h
        .get_all_by_role(egui::accesskit::Role::Label)
        .find(|n| n.rect().min.x > first.max.x && (n.rect().center().y - first.center().y).abs() < 4.0)
        .expect("the move after the number");
    mv.click();
    h.run_steps(3);
    assert_eq!(h.state().chess.board().game().len(), 1, "{}", h.state().chess.board().game().movetext());
}

/// Open the Chess board panel on the standard start position, after a PDF edit (a rectangle in a
/// corner of page 1). Returns what the document's Undo would undo.
fn board_after_a_pdf_edit(h: &mut Harness<'static, PdfCraftApp>) -> String {
    let shape = Shape::Rectangle { rect: [10.0, 10.0, 50.0, 50.0] };
    let style = Style::default_for(&shape);
    assert!(h.state_mut().apply_edit(
        &egui::Context::default(),
        Edit::AddAnnotation(NewAnnotation { page: 0, style, shape, contents: String::new(), author: String::new() })
    ));
    h.state_mut().show_chess_board();
    h.run_steps(3);
    pdf_undo(h).expect("the rectangle can be undone")
}

/// What the document's Undo would undo.
fn pdf_undo(h: &Harness<'static, PdfCraftApp>) -> Option<String> {
    let app = h.state();
    app.session.get(app.views[0].id).unwrap().can_undo().map(str::to_owned)
}

/// Press `key` with Ctrl (Command on macOS), and Shift when `shift`.
fn shortcut(h: &mut Harness<'static, PdfCraftApp>, key: egui::Key, shift: bool) {
    let m = if shift { egui::Modifiers::COMMAND | egui::Modifiers::SHIFT } else { egui::Modifiers::COMMAND };
    h.key_press_modifiers(m, key);
    h.run_steps(2);
}

/// Click at `at` with the primary button, as a pointer would.
fn click_at(h: &mut Harness<'static, PdfCraftApp>, at: Pos2) {
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
    }
    h.run_steps(2);
}

/// Save As, with the picker answered: the file is written on a later pass.
fn save_as(h: &mut Harness<'static, PdfCraftApp>) {
    let ctx = h.ctx.clone();
    h.state_mut().save_active(&ctx, pdfcraft_ui_egui::SaveTarget::As);
    h.run_steps(4);
}

/// How many nodes are labelled `label` while the palette lists the Undo and Redo commands.
fn palette_labels(h: &mut Harness<'static, PdfCraftApp>, label: &str) -> usize {
    // The palette opens empty, as for a user, who types.
    h.state_mut().set_option(&egui::Context::default(), "palette", "undo").unwrap();
    h.run_steps(3);
    h.event(egui::Event::Text("undo".to_owned()));
    h.run_steps(3);
    let row = |n: &egui_kittest::kittest::AccessKitNode<'_>| {
        n.role() == egui::accesskit::Role::ListBoxOption && n.label().is_some_and(|l| l.starts_with(label))
    };
    let n = h.query_all_by(row).count();
    // Escape empties the search first, then closes it.
    for _ in 0..2 {
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
    }
    assert!(h.query_by(|n| n.role() == egui::accesskit::Role::ListBoxOption).is_none(), "the palette closed");
    n
}

/// Undo goes where the last action was (D12): after moves on the chess board, Edit ▸ Undo, Ctrl+Z
/// and the board's own button take the moves back and leave the document alone; after a click on
/// the page, Ctrl+Z undoes the document's edit and leaves the game alone. Undo is named after
/// what it would undo, in the palette too.
#[test]
fn undo_follows_the_scope_of_the_last_action() {
    let mut h = harness();
    let pdf = board_after_a_pdf_edit(&mut h);
    // A click in the board panel with nothing played: Undo is off, rather than reaching for the
    // document's history behind the user's back.
    click_square(&mut h, "a4");
    assert!(h.state().chess.in_scope());
    assert!(!h.state_mut().execute(&egui::Context::default(), "edit.undo"), "nothing to undo in the game");
    assert_eq!(pdf_undo(&h).as_deref(), Some(pdf.as_str()));

    for sq in ["e2", "e4", "e7", "e5", "g1", "f3"] {
        click_square(&mut h, sq);
    }
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4 e5 2. Nf3");
    click_square(&mut h, "a4");
    // The palette and the rail's button name the move (the button with its key too).
    assert_eq!(palette_labels(&mut h, "Undo Play Nf3"), 1, "the palette's Undo");
    assert_eq!(h.query_all_by_label_contains("Undo Play Nf3 (").count(), 1, "the rail's Undo");
    assert!(h.state_mut().execute(&egui::Context::default(), "edit.undo"));
    h.run_steps(2);
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4 e5");
    shortcut(&mut h, egui::Key::Z, false);
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4");
    assert_eq!(pdf_undo(&h).as_deref(), Some(pdf.as_str()), "the document is untouched");
    shortcut(&mut h, egui::Key::Z, true);
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4 e5");
    h.get_by_label_contains("Undo Play e5 (").click();
    h.run_steps(2);
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4");
    h.get_by_label_contains("Redo Play e5 (").click();
    h.run_steps(2);
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4 e5");

    // A click on the page: Undo goes back to the document.
    let page = on_page(&h, 400.0, 300.0);
    click_at(&mut h, page);
    assert!(!h.state().chess.in_scope());
    assert_eq!(palette_labels(&mut h, &format!("Undo {pdf}")), 1);
    shortcut(&mut h, egui::Key::Z, false);
    assert_eq!(pdf_undo(&h), None, "the rectangle was undone");
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4 e5", "the game is untouched");
    // And a move played on the board brings it back to the game.
    click_square(&mut h, "g1");
    click_square(&mut h, "f3");
    assert!(h.state().chess.in_scope());
    shortcut(&mut h, egui::Key::Z, false);
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4 e5");
}

/// A comment typed in several goes is one undo step, named after what it was.
#[test]
fn a_comment_typed_in_several_goes_is_one_undo_step() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    click_square(&mut h, "e2");
    click_square(&mut h, "e4");
    open_comment(&mut h);
    let comment = h.get_by_label("Comment on this move");
    comment.focus();
    comment.type_text("good ");
    h.run_steps(2);
    h.get_all_by_role(egui::accesskit::Role::MultilineTextInput).find(|n| n.value().as_deref() == Some("good ")).unwrap().type_text("move");
    h.run_steps(2);
    // Leave the field.
    click_square(&mut h, "a4");
    let node = h.state().chess.board().game().current();
    assert_eq!(h.state().chess.board().game().comment(node), "good move");
    assert_eq!(h.state().chess.board().undo_label().as_deref(), Some("Edit move comment"));
    assert!(h.state_mut().execute(&egui::Context::default(), "edit.undo"));
    h.run_steps(2);
    assert_eq!(h.state().chess.board().game().comment(node), "");
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4", "one step took the whole comment back, and only it");
    assert_eq!(h.state().chess.board().undo_label().as_deref(), Some("Play e4"));
    assert!(h.state_mut().execute(&egui::Context::default(), "edit.redo"));
    h.run_steps(2);
    assert_eq!(h.state().chess.board().game().comment(node), "good move");
}

/// The FEN and PGN fields show the game put back by Undo, even when another change follows it
/// before they are drawn again: the game put back gets a newer revision than any seen, so it is
/// never taken for the game the fields last showed.
#[test]
fn the_fields_follow_the_game_put_back() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    click_square(&mut h, "e2");
    click_square(&mut h, "e4");
    assert!(h.state().chess.board().pgn_text.contains("1. e4 *"), "{}", h.state().chess.board().pgn_text);
    {
        let app = h.state_mut();
        assert!(app.execute(&egui::Context::default(), "edit.undo"));
        app.chess.board_mut().play_uci_line(&["d2d4".into()]);
    }
    h.run_steps(2);
    let board = h.state().chess.board();
    assert_eq!(board.game().movetext(), "1. d4");
    assert!(board.pgn_text.contains("1. d4 *"), "the PGN field is stale: {}", board.pgn_text);
    assert_eq!(board.fen_text, "rnbqkbnr/pppppppp/8/8/3P4/8/PPP1PPPP/RNBQKBNR b KQkq d3 0 1");
}

// ─── Chess ▸ Game collections (T4b): a game per diagram, kept across sessions ───────────────────

/// Double-click diagram 1 on page 1 (the scan must have run, with short frames).
fn double_click_diagram(h: &mut Harness<'static, PdfCraftApp>) {
    let at = on_page(h, 140.0, 660.0);
    h.hover_at(at);
    h.run_steps(1);
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        }
        h.step();
    }
    h.run_steps(3);
}

/// The movetext of every game of the document shown, in list order, and which one is shown.
fn games(app: &PdfCraftApp) -> (Vec<String>, usize) {
    let c = app.chess.games.collection();
    (c.iter().map(|e| e.board.game().movetext()).collect(), c.active_index())
}

/// Opening a diagram on the board again, after moves were played on it, is a new game: the game
/// played stays as it was, and the list switches between them. The same diagram, opened again
/// while its game is untouched, shows that game rather than a copy.
#[test]
fn each_diagram_opened_is_a_new_game_and_the_first_is_kept() {
    let mut h = harness_stepping(0.05);
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    double_click_diagram(&mut h);
    assert_eq!(games(h.state()), (vec![String::new()], 0), "the blank game gave way to the diagram");
    click_square(&mut h, "e2");
    click_square(&mut h, "e4");
    double_click_diagram(&mut h);
    assert_eq!(games(h.state()), (vec!["1. e4".to_owned(), String::new()], 1), "a new game; the first is intact");
    assert_eq!(h.state().chess.board().game().fen(), START_FEN);
    games_view(&mut h);
    h.get_by_label("Games in this document (2)");
    // Back to the first game from the list: its moves are there, and a click there is not an undo step.
    h.get_all_by_label("Diagram 1, p. 1").next().expect("listed").click();
    h.run_steps(2);
    assert_eq!(games(h.state()).1, 0);
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4");
    assert_eq!(h.state().chess.board().undo_label().as_deref(), Some("Play e4"), "switching games is not a step");
    // The untouched second game is shown again, not copied.
    double_click_diagram(&mut h);
    assert_eq!(games(h.state()), (vec!["1. e4".to_owned(), String::new()], 1));
    // New game adds a blank one.
    h.get_by_label("New game").click_accesskit();
    h.run_steps(2);
    assert_eq!(games(h.state()).0.len(), 3);
    h.get_by_label("Game 3");
}

/// A temporary recovery folder for one test.
fn store(tag: &str) -> pdfcraft_ui_egui::ChessInstances {
    let dir = std::env::temp_dir().join(format!("pdfcraft-chess-games-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    pdfcraft_ui_egui::ChessInstances::new(dir)
}

/// The app with autosave into `store`, on `bytes` opened as `name` from `path`.
fn session(store: &pdfcraft_ui_egui::ChessInstances, name: &str, path: Option<&str>, bytes: Vec<u8>) -> Harness<'static, PdfCraftApp> {
    let (store, name, path) = (store.clone(), name.to_owned(), path.map(str::to_owned));
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 1000.0)).with_step_dt(0.05).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::support::inline_chess_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.enable_chess_autosave(store);
        app.open_bytes(&egui::Context::default(), &name, path, bytes).unwrap();
        app
    });
    h.run_steps(4);
    h
}

/// The games' files (and the files set aside) in the store's folder, by name: the recovery
/// folder's `chess/games`, the app being given no data folder here (plan A9-G3b).
fn chess_files(store: &pdfcraft_ui_egui::ChessInstances) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(store.dir().join("chess").join("games"))
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains(".games")).collect())
        .unwrap_or_default();
    names.sort();
    names
}

/// Everything about a move the autosave must bring back, by its path: its comments, glyphs and
/// where it was read on the page.
type Move = (Vec<u16>, String, String, Vec<u16>, Option<(u32, [f32; 4])>);

/// Every game of the document shown: its PGN, the move shown, its moves and the board's side.
fn game_state(app: &PdfCraftApp) -> Vec<(String, Vec<u16>, Vec<Move>, bool)> {
    use pdfcraft_engine::chess::pdfcraft_chess::game::Token;
    let c = app.chess.games.collection();
    c.iter()
        .map(|e| {
            let g = e.board.game();
            let nodes = std::iter::once(0).chain(g.tokens().into_iter().filter_map(|t| match t {
                Token::Move { node, .. } => Some(node),
                _ => None,
            }));
            let moves = nodes
                .map(|n| {
                    let path = g.path_of(n).unwrap().indices().to_vec();
                    (path, g.comment(n).to_owned(), g.comment_before(n).to_owned(), g.nags(n).to_vec(), g.source(n).map(|s| (s.page, s.rect_user)))
                })
                .collect();
            (g.pgn(), e.current_path().indices().to_vec(), moves, e.board.flipped)
        })
        .collect()
}

/// The games, with what PGN can't hold, come back as they were when the document is opened again
/// in a new session: the move shown, where each move was read, and a comment before a first
/// reply (which PGN writes into the comment of the move before it).
#[test]
fn the_games_come_back_exactly_in_the_next_session() {
    use pdfcraft_engine::chess::pdfcraft_chess::game::NodeSource;
    let s = store("round-trip");
    let path = s.dir().join("book.pdf").to_string_lossy().into_owned();
    let expected = {
        let mut h = session(&s, "book.pdf", Some(&path), boards());
        assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
        h.run_steps(3);
        h.state_mut().open_chess_board(0, 0);
        h.run_steps(2);
        {
            let b = h.state_mut().chess.board_mut();
            b.play_uci_line(&["e2e4".into(), "e7e5".into(), "g1f3".into()]);
            let g = b.game_mut().unwrap();
            let nf3 = g.current();
            g.go_to(2);
            let e5 = g.current();
            g.set_comment(e5, "after e5").unwrap();
            g.set_comment_before(nf3, "before Nf3").unwrap();
            g.toggle_nag(nf3, 1);
            assert!(g.set_source(nf3, Some(NodeSource { page: 0, rect_user: [60.0, 500.0, 90.0, 512.0] })));
            g.set_tag("White", "Werle").unwrap();
            g.set_tag("Black", "Jianu").unwrap();
            b.flipped = true;
            // The move shown: a variation, 1... c5.
            b.game_mut().unwrap().go_to(1);
        }
        h.state_mut().chess.board_mut().play_uci_line(&["c7c5".into()]);
        // A second game, shown, with a move.
        assert!(h.state_mut().execute(&egui::Context::default(), "chess.game.new"));
        h.state_mut().chess.board_mut().play_uci_line(&["d2d4".into()]);
        // Written two seconds after the last change (frames are 0.05 s apart).
        h.run_steps(10);
        assert!(chess_files(&s).is_empty(), "not before the changes have rested");
        h.run_steps(40);
        // The store's writer thread writes the file (plan A9-I3b): waited for, as Quit does.
        h.state_mut().settle_chess_games();
        assert_eq!(chess_files(&s).len(), 1, "written once they have");
        let state = game_state(h.state());
        assert_eq!(state.len(), 2);
        assert_eq!(state[0].1, vec![0, 1], "the move shown in the first game: the variation 1... c5");
        state
    };
    let mut h = session(&s, "book.pdf", Some(&path), boards());
    assert_eq!(game_state(h.state()), expected);
    assert_eq!(games(h.state()).1, 1, "the game shown too");
    assert_eq!(h.state().said(), Some("Chess games restored: 2"));
    // The diagram the first game came from is in this document.
    h.state_mut().show_chess_board();
    h.run_steps(3);
    // The list of games, in the moves' place (plan A9-I0b).
    games_view(&mut h);
    h.get_by_label("Werle–Jianu").click();
    h.run_steps(2);
    let source = h.state().chess.board().source.unwrap();
    assert_eq!((source.doc, source.page, source.index), (h.state().views[0].id, 0, 0));
}

/// A file without `/ID` gets one when it is saved, and a new size: the games take the new keys at
/// once, so a copy of the saved file (another name and folder, found by its `/ID` alone) brings
/// them back.
#[test]
fn saving_a_pdf_without_an_id_rekeys_its_games() {
    let s = store("rekey");
    std::fs::create_dir_all(s.dir()).unwrap();
    let path = s.dir().join("book.pdf");
    std::fs::write(&path, boards()).unwrap();
    {
        let mut h = session(&s, "book.pdf", Some(&path.to_string_lossy()), boards());
        h.state_mut().chess.board_mut().play_uci_line(&["e2e4".into()]);
        h.state_mut().flush_chess_games();
        h.state_mut().settle_chess_games();
        assert_eq!(chess_files(&s).len(), 1);
        let app = h.state_mut();
        assert!(app.apply_edit(&egui::Context::default(), Edit::RotatePages { pages: vec![0], degrees: 90 }));
        crate::support::answer_saves(Some(path.to_string_lossy().into_owned()));
        assert!(app.save_active(&egui::Context::default(), pdfcraft_ui_egui::SaveTarget::InPlace));
    }
    let copy = s.dir().join("copy of the book.pdf");
    std::fs::copy(&path, &copy).unwrap();
    let h = session(&s, "copy of the book.pdf", Some(&copy.to_string_lossy()), std::fs::read(&copy).unwrap());
    assert_eq!(games(h.state()).0, ["1. e4"], "found by the /ID the save created");
    assert_eq!(h.state().said(), Some("Chess game restored: Game 1, moves: 1"));
}

/// Plan A9-G3b: the games' files of the builds before (`<id>.games`, in the recovery folder's
/// `chess`) are only read, whatever they hold: random bytes, a file over the cap and a newer
/// PdfCraft's stay as they are. A file of the store that can't be read is set aside as `.bad` by
/// the next write (never deleted, never written over), and the user is told.
#[test]
fn unreadable_game_files_are_set_aside_and_said() {
    let s = store("corrupt");
    let dir = s.dir().join("chess");
    std::fs::create_dir_all(&dir).unwrap();
    let mut noise = vec![0u8; 4096];
    let mut x: u32 = 12345;
    for b in &mut noise {
        x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
        *b = (x >> 16) as u8;
    }
    std::fs::write(dir.join("aa-1.games"), &noise).unwrap();
    let big = std::fs::File::create(dir.join("bb-2.games")).unwrap();
    big.set_len((34 << 20) + (64 << 10)).unwrap();
    drop(big);
    let newer = "{\"format\":\"pdfcraft-chess-games\",\"version\":99,\"keys\":{\"name\":\"boards.pdf\"}}\n{}\n";
    std::fs::write(dir.join("cc-3.games"), newer).unwrap();
    let earlier = |d: &std::path::Path| {
        let mut n: Vec<String> =
            std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains(".games")).collect();
        n.sort();
        n
    };
    {
        let mut h = session(&s, "boards.pdf", None, boards());
        assert_eq!(games(h.state()).0, [""], "a blank game");
        h.state_mut().chess.board_mut().play_uci_line(&["e2e4".into()]);
        h.state_mut().flush_chess_games();
        h.state_mut().settle_chess_games();
    }
    assert_eq!(earlier(&dir), ["aa-1.games", "bb-2.games", "cc-3.games"], "the earlier files, never renamed");
    assert_eq!(std::fs::read_to_string(dir.join("cc-3.games")).unwrap(), newer, "the newer file is as it was");
    let written = chess_files(&s);
    assert_eq!(written.len(), 1);
    // The store's own file, damaged: set aside by the next write, and said.
    let file = dir.join("games").join(&written[0]);
    std::fs::write(&file, &noise).unwrap();
    let mut h = session(&s, "boards.pdf", None, boards());
    assert_eq!(games(h.state()).0, [""], "nothing read from it");
    h.state_mut().chess.board_mut().play_uci_line(&["d2d4".into()]);
    h.state_mut().flush_chess_games();
    h.state_mut().settle_chess_games();
    let bad = format!("{}.bad", written[0]);
    assert_eq!(chess_files(&s), [written[0].clone(), bad.clone()]);
    assert_eq!(std::fs::read(dir.join("games").join(&bad)).unwrap(), noise, "kept as it was");
    let toast = h.state().said().unwrap_or_default().to_owned();
    assert!(toast.contains(&format!("couldn't be read. It was kept as {bad}")), "{toast}");
}

/// Plan A9-G12, kept by G3b: this document's games, in a file a newer PdfCraft wrote, are shown
/// and only read. The user is told, the list says so, and changes made here never write over the
/// file (nor set it aside), in the session or when it ends.
#[test]
fn a_newer_games_file_of_this_document_is_only_read() {
    let s = store("newer");
    let dir = s.dir().join("chess").join("games");
    std::fs::create_dir_all(&dir).unwrap();
    let size = boards().len();
    let newer = format!(
        r#"{{"format":"pdfcraft-chess-games","version":3,"doc":{{"name":"boards.pdf","size":{size},"pages":1}},"games":[{{"uid":"n1","rev":3,"pgn":"1. d4 d5 *","later":true}}]}}"#
    );
    std::fs::write(dir.join("0123456789abcdef0123456789abcdef.games.json"), &newer).unwrap();
    let mut h = session(&s, "boards.pdf", None, boards());
    assert_eq!(games(h.state()).0, ["1. d4 d5"], "the games are read");
    let toast = h.state().said().unwrap_or_default().to_owned();
    assert!(toast.contains("saved by a newer PdfCraft (format 3)"), "{toast}");
    h.state_mut().chess.board_mut().play_uci_line(&["c2c4".into()]);
    h.state_mut().flush_chess_games();
    h.state_mut().settle_chess_games();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    games_view(&mut h);
    assert!(h.query_by_label_contains("Saved by a newer PdfCraft: these games are only read here.").is_some(), "the list says why");
    drop(h);
    assert_eq!(chess_files(&s), ["0123456789abcdef0123456789abcdef.games.json"]);
    assert_eq!(std::fs::read_to_string(dir.join("0123456789abcdef0123456789abcdef.games.json")).unwrap(), newer, "never written over");
}

/// Two windows on the same document: the second one finds the games the first autosaves, but
/// doesn't write over them while the first runs (and says so); once the first is gone, it does.
#[test]
fn a_second_instance_does_not_overwrite_the_games_of_the_first() {
    let s = store("instances");
    let mut first = session(&s, "boards.pdf", None, boards());
    first.state_mut().chess.board_mut().play_uci_line(&["e2e4".into()]);
    first.state_mut().flush_chess_games();
    first.state_mut().settle_chess_games();
    let files = chess_files(&s);
    assert_eq!(files.len(), 1);
    let file = s.dir().join("chess").join("games").join(&files[0]);
    let written = std::fs::read(&file).unwrap();
    // Another instance: the same folder, its own lock.
    let other = pdfcraft_ui_egui::ChessInstances::new(s.dir());
    let mut second = session(&other, "boards.pdf", None, boards());
    assert_eq!(games(second.state()).0, ["1. e4"]);
    second.state_mut().chess.board_mut().play_uci_line(&["e7e5".into()]);
    second.state_mut().flush_chess_games();
    second.state_mut().settle_chess_games();
    assert_eq!(std::fs::read(&file).unwrap(), written, "the first window's file is untouched");
    let toast = second.state().said().unwrap_or_default().to_owned();
    assert!(toast.contains("autosaved by another PdfCraft window"), "{toast}");
    // The first window quits: its lock goes with the last handle on its folder.
    drop(first);
    drop(s);
    second.state_mut().flush_chess_games();
    second.state_mut().settle_chess_games();
    assert!(String::from_utf8_lossy(&std::fs::read(&file).unwrap()).contains("1. e4 e5"), "written once the first window is gone");
}

/// A protected document's games follow the one rule for what is kept of it (plan A9-I1c): an
/// encrypted one's are written only once the user says so, asked once in a dialog; until then
/// nothing is written, and "Don't keep" writes nothing for the session. A document that doesn't
/// allow copying never has its games written, and nothing is asked.
#[test]
fn a_protected_document_asks_before_its_games_are_written() {
    const ASKED: &str = "Keep your chess work on this protected document?";
    let protect = |permissions: i32| {
        let mut doc = pdfcraft_cos::Document::open(std::sync::Arc::new(boards())).unwrap();
        doc.set_encryption(&pdfcraft_cos::NewEncryption {
            algorithm: pdfcraft_cos::Algorithm::Aes256,
            user_password: "",
            owner_password: "owner",
            permissions,
            encrypt_metadata: true,
            seed: [3; 32],
        })
        .unwrap();
        pdfcraft_cos::write_full(&doc, &Default::default()).unwrap()
    };
    // Print and copy; print only.
    let (encrypted, no_copy) = (protect(0b1_0100), protect(0b0100));
    for (tag, bytes, answer) in [("yes", &encrypted, Some(true)), ("no", &encrypted, Some(false)), ("no-copy", &no_copy, None)] {
        let s = store(&format!("protected-{tag}"));
        let mut h = session(&s, "restricted.pdf", None, bytes.clone());
        // Tall enough for the Games section under the board, its Analysis section and the moves.
        h.set_size(egui::vec2(1400.0, 1200.0));
        h.state_mut().show_chess_board();
        h.run_steps(3);
        click_square(&mut h, "e2");
        click_square(&mut h, "e4");
        h.state_mut().flush_chess_games();
        h.state_mut().settle_chess_games();
        h.run_steps(2);
        assert!(chess_files(&s).is_empty(), "{tag}: nothing before the user answers");
        match answer {
            Some(keep) => {
                h.get_by_label(ASKED);
                h.get_by_label(if keep { "Keep them" } else { "Don't keep" }).click();
                h.run_steps(2);
                assert!(h.query_by_label(ASKED).is_none(), "{tag}: the dialog closed");
            }
            None => assert!(h.query_by_label(ASKED).is_none(), "{tag}: nothing to ask"),
        }
        click_square(&mut h, "e7");
        click_square(&mut h, "e5");
        h.state_mut().flush_chess_games();
        h.state_mut().settle_chess_games();
        h.run_steps(2);
        assert!(h.query_by_label(ASKED).is_none(), "{tag}: asked once");
        assert_eq!(chess_files(&s).len(), usize::from(answer == Some(true)), "{tag}");
    }
}

/// Open PGN… adds every game of a file (games split at their tag lines); a game that can't be
/// read is left out and said.
#[test]
fn a_pgn_file_with_several_games_is_imported() {
    let mut h = harness();
    // Tall enough for the Games section under the board, its Analysis section and the moves.
    h.set_size(egui::vec2(1400.0, 1200.0));
    h.state_mut().show_chess_board();
    h.run_steps(3);
    let pgn = "[Event \"A\"]\n[White \"Werle\"]\n[Black \"Jianu\"]\n\n1. e4 e5 {open} 2. Nf3 *\n\n\
               [Event \"B\"]\n[FEN \"not a position\"]\n\n1. e4 *\n\n\
               [Event \"C\"]\n\n1. d4 d5 (1... Nf6 2. c4) 2. c4 *\n";
    assert_eq!(h.state_mut().import_chess_pgn("db.pgn", pgn.as_bytes()), 2);
    h.run_steps(2);
    assert_eq!(games(h.state()), (vec!["1. e4 e5 {open} 2. Nf3".to_owned(), "1. d4 d5 (1... Nf6 2. c4) 2. c4".to_owned()], 0));
    assert_eq!(h.state().said(), Some("Games read from db.pgn: 2 · Not read: 1"));
    games_view(&mut h);
    h.get_by_label("Werle–Jianu");
    // Named by its event (T14), without players.
    h.get_by_label("C").click();
    h.run_steps(2);
    assert_eq!(h.state().chess.board().game().movetext(), "1. d4 d5 (1... Nf6 2. c4) 2. c4");
}

// ---- T5a: the PGN tool rail and the chess key scope ----

/// Plan A9-F7 (R6-01): a game downloaded from lichess (synthetic: an evaluation and a clock in
/// every move's comment), on the board at 1366 × 768. No move of the list shows its comment's
/// commands, nor does the comment large under the board; the one comment with words shows its
/// words. With the preference on, the clock and the evaluation are badges after each move, named
/// for a screen reader. Shots in light and dark when `PDFCRAFT_CHESS_SHOTS` names a folder.
#[test]
fn a_lichess_game_shows_its_moves_without_their_commands() {
    const LICHESS: &str = "[Event \"Rated blitz game\"]\n[White \"White\"]\n[Black \"Black\"]\n\n\
        1. e4 { [%eval 0.17] [%clk 0:03:00] } 1... e5 { [%eval 0.19] [%clk 0:03:00] } \
        2. Nf3 { [%eval 0.15] [%clk 0:02:58] } 2... Nc6 { [%eval 0.2] [%clk 0:02:57] } \
        3. Bb5 { The Spanish. [%eval 0.25] [%clk 0:02:55] } 3... a6 { [%eval 0.3] [%clk 0:02:51] } *";
    for theme in ["light", "dark"] {
        let mut h = harness_sized(boards(), egui::vec2(1366.0, 768.0));
        h.state_mut().set_option(&egui::Context::default(), "theme", theme).unwrap();
        h.state_mut().set_option(&egui::Context::default(), "comment-focus", "on").unwrap();
        h.state_mut().show_chess_board();
        h.run_steps(3);
        put_game(&mut h, LICHESS, &[0, 0, 0]);
        h.run_steps(3);
        let commands: Vec<String> = h.query_all_by_label_contains("[%").map(|n| format!("{:?}", n.accesskit_node().label())).collect();
        assert!(commands.is_empty(), "{commands:?}");
        assert!(h.query_by_label("The Spanish.").is_some(), "a comment's words still show");
        assert!(h.query_by_label_contains("Clock: ").is_none(), "no badge until asked");
        shot(&mut h, &format!("f7-lichess-{theme}.png"));
        // Bb5's comment has words: the large comment shows them, and only them.
        put_game(&mut h, LICHESS, &[0, 0, 0, 0, 0]);
        h.run_steps(3);
        assert!(h.query_all_by_label_contains("[%").next().is_none());
        assert!(h.query_all_by_label("The Spanish.").count() >= 2, "in the list and large under the board");
        h.state_mut().set_option(&egui::Context::default(), "move-badges", "on").unwrap();
        h.run_steps(3);
        assert!(h.query_by_label("Clock: 2:58").is_some() && h.query_by_label("Evaluation: +0.15").is_some());
        assert!(h.query_by_label("Clock: 2:51").is_some() && h.query_by_label("Evaluation: +0.3").is_some());
        // Each badge wraps with the running text, inside the list (a framed badge was laid out
        // past the list's right edge, out of sight, before the row wrapped).
        let moves = h.query_all_by_label("Moves").next().expect("the notation's region").rect();
        for badge in ["Clock: 2:51", "Evaluation: +0.3", "Clock: 3:00"] {
            for node in h.query_all_by_label(badge) {
                let r = node.rect();
                assert!(r.min.x >= moves.min.x - 1.0 && r.max.x <= moves.max.x + 1.0, "{badge}: {r:?} outside {moves:?}");
                // On one line: never broken across two (its border would frame the whole row).
                assert!(r.height() < 30.0 && r.width() < 80.0, "{badge}: {r:?}");
            }
        }
        // Black's move after a comment that shows nothing reads on, as after no comment.
        assert!(h.query_by_label("1...").is_none() && h.query_by_label("3...").is_some(), "only after The Spanish.");
        shot(&mut h, &format!("f7-lichess-badges-{theme}.png"));
        // The game keeps the commands, for its PGN.
        assert!(h.state().chess.board().game().movetext().starts_with("1. e4 {[%eval 0.17] [%clk 0:03:00]} 1... e5"));
    }
}

/// A game with variations: 1.e4 e5 (1...c5 2.Nf3 (2.c3) d6) 2.Nf3.
const FORKS: &str = "1. e4 e5 (1... c5 2. Nf3 (2. c3) d6) 2. Nf3 *";

/// Its move text, as the game writes it.
const FORKS_TEXT: &str = "1. e4 e5 (1... c5 2. Nf3 (2. c3) 2... d6) 2. Nf3";

/// Put the game of `pgn` on the board, at the move reached by `path` (reply indices).
fn put_game(h: &mut Harness<'static, PdfCraftApp>, pgn: &str, path: &[u16]) {
    use pdfcraft_engine::chess::pdfcraft_chess::game::{Game, NodePath};
    let (mut game, stopped) = Game::from_pgn(pgn).unwrap();
    assert_eq!(stopped, None);
    game.go_to_node(game.node_at(&NodePath::new(path.to_vec())).unwrap());
    h.state_mut().chess.board_mut().set_game(game);
    h.run_steps(2);
}

fn movetext(h: &Harness<'static, PdfCraftApp>) -> String {
    h.state().chess.board().game().movetext()
}

/// The move shown, as its SAN.
fn shown(h: &Harness<'static, PdfCraftApp>) -> String {
    let game = h.state().chess.board().game();
    game.san(game.current()).to_owned()
}

/// A key as the rail writes it on this platform: "Ctrl+Shift+↑" (⇧⌘↑ on macOS).
fn key_text(command: bool, shift: bool, key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("{}{}{key}", if shift { "⇧" } else { "" }, if command { "⌘" } else { "" })
    } else {
        format!("{}{}{key}", if command { "Ctrl+" } else { "" }, if shift { "Shift+" } else { "" })
    }
}

/// Press `key` with `modifiers` as the desktop app gets it: the frame's raw input goes through
/// `raw_input_hook` first, where the chess scope takes its keys.
fn host_key(h: &mut Harness<'static, PdfCraftApp>, modifiers: egui::Modifiers, key: egui::Key) {
    for pressed in [true, false] {
        let mut raw = std::mem::take(h.input_mut());
        raw.events.push(egui::Event::ModifiersChanged(if pressed { modifiers } else { egui::Modifiers::NONE }));
        raw.events.push(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers });
        *h.input_mut() = raw;
        h.step();
    }
    h.run_steps(2);
}

/// A click on a label of the Board panel: the chess scope goes on, and nothing takes the focus.
fn click_board_title(h: &mut Harness<'static, PdfCraftApp>) {
    let title = h
        .get_all_by_label_contains(" to move")
        .find(|n| n.accesskit_node().role() == egui::accesskit::Role::Label)
        .expect("the Board tab's header: the move shown and whose move it is (plan A9-I0b)");
    let at = title.rect().center();
    click_at(h, at);
    assert!(h.state().chess.in_scope());
    assert!(!h.ctx.egui_wants_keyboard_input(), "nothing has the keyboard");
}

/// The rail's buttons are named by their tool and key, the mode armed says so, and each acts:
/// Promote one level promotes the variation nearest the move shown, Undo and Redo take it back
/// and forth, and Esc puts down the piece picked up.
#[test]
fn the_rail_names_its_tools_and_they_act() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, FORKS, &[0, 1, 0, 0]);
    assert_eq!(shown(&h), "d6");
    let navigate_name = format!("Navigate ({})", key_text(false, false, "Esc"));
    let navigate = h.get_by_label(&navigate_name);
    assert_eq!(navigate.accesskit_node().role(), egui::accesskit::Role::Button);
    assert_eq!(navigate.accesskit_node().toggled(), Some(egui::accesskit::Toggled::True), "Navigate is the mode armed");
    navigate.click();
    h.run_steps(2);
    assert_eq!(format!("{:?}", h.state().chess.tools.tool), "Navigate");
    // The Structure group shows its first tool; Undo and Redo name what they would do.
    h.get_by_label(&format!("Promote one level ({})", key_text(true, false, "↑"))).click();
    h.run_steps(2);
    assert_eq!(movetext(&h), "1. e4 c5 (1... e5 2. Nf3) 2. Nf3 (2. c3) 2... d6");
    assert_eq!(h.state().chess.board().message, None);
    h.get_by_label_contains("Undo Promote a variation (").click();
    h.run_steps(2);
    assert_eq!(movetext(&h), FORKS_TEXT);
    h.get_by_label_contains("Redo Promote a variation (").click();
    h.run_steps(2);
    assert_eq!(movetext(&h), "1. e4 c5 (1... e5 2. Nf3) 2. Nf3 (2. c3) 2... d6");
    // Nothing more to redo: Redo is off.
    assert!(h.get_by_label_contains("Redo (").accesskit_node().is_disabled());
    // Esc puts the piece picked up down.
    click_square(&mut h, "b1");
    assert!(h.state().chess.board().selected.is_some());
    host_key(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
    assert_eq!(h.state().chess.board().selected, None);
}

/// With the chess scope on, the keys of the chess keymap edit and walk the game: each structure
/// change is one undo step, a refusal says why in the panel, and the arrows, Home and End move
/// along the line of the move shown.
#[test]
fn the_chess_keys_edit_and_walk_the_game() {
    use egui::{Key, Modifiers};
    let (cmd, shift) = (Modifiers::COMMAND, Modifiers::SHIFT);
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, FORKS, &[0, 1, 0, 0]);
    click_board_title(&mut h);
    let undo = |h: &mut Harness<'static, PdfCraftApp>| {
        assert!(h.state_mut().execute(&egui::Context::default(), "edit.undo"));
        h.run_steps(2);
        assert_eq!(movetext(h), FORKS_TEXT);
    };
    // Mod+↓ demotes the nearest line that continues its move: 2.Nf3, so 2.c3 continues 1...c5.
    host_key(&mut h, cmd, Key::ArrowDown);
    assert_eq!(movetext(&h), "1. e4 e5 (1... c5 2. c3 (2. Nf3 d6)) 2. Nf3");
    assert_eq!(h.state().chess.board().undo_label().as_deref(), Some("Demote a line"));
    undo(&mut h);
    // Mod+↑ promotes the nearest variation: 1...c5.
    host_key(&mut h, cmd, Key::ArrowUp);
    assert_eq!(movetext(&h), "1. e4 c5 (1... e5 2. Nf3) 2. Nf3 (2. c3) 2... d6");
    undo(&mut h);
    // Mod+Shift+↑ makes the line of the move shown the main line.
    put_game(&mut h, FORKS, &[0, 1, 1]);
    host_key(&mut h, cmd | shift, Key::ArrowUp);
    assert_eq!(movetext(&h), "1. e4 c5 (1... e5 2. Nf3) 2. c3 (2. Nf3 d6)");
    assert_eq!(h.state().chess.board().undo_label().as_deref(), Some("Make main line"));
    put_game(&mut h, FORKS, &[0, 1, 0, 0]);
    // Delete deletes the nearest variation, and the move shown goes to its fork.
    host_key(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!(movetext(&h), "1. e4 e5 2. Nf3");
    assert_eq!(shown(&h), "e4");
    assert_eq!(h.state().chess.board().undo_label().as_deref(), Some("Delete a variation"));
    undo(&mut h);
    // Backspace goes back a move and deletes nothing (plan A8 §7, V2a).
    let before = movetext(&h);
    host_key(&mut h, Modifiers::NONE, Key::Backspace);
    assert_eq!(movetext(&h), before);
    assert_eq!(shown(&h), "Nf3", "back from 2... d6, in the variation");
    // Home, End and the arrows walk the line of the move shown; Down and Up switch the reply at
    // a fork.
    put_game(&mut h, FORKS, &[0, 1, 0, 0]);
    host_key(&mut h, Modifiers::NONE, Key::Home);
    assert_eq!(h.state().chess.board().game().current(), 0);
    host_key(&mut h, Modifiers::NONE, Key::End);
    assert_eq!(shown(&h), "Nf3", "Home went to the start: the line shown is the main line now");
    put_game(&mut h, FORKS, &[0, 1]);
    host_key(&mut h, Modifiers::NONE, Key::End);
    assert_eq!(shown(&h), "d6", "the end of the line shown, not of the main line");
    host_key(&mut h, Modifiers::NONE, Key::ArrowLeft);
    assert_eq!(shown(&h), "Nf3");
    host_key(&mut h, Modifiers::NONE, Key::ArrowDown);
    assert_eq!(shown(&h), "c3");
    host_key(&mut h, Modifiers::NONE, Key::ArrowUp);
    assert_eq!(shown(&h), "Nf3");
    host_key(&mut h, Modifiers::NONE, Key::ArrowRight);
    assert_eq!(shown(&h), "d6");
    // On the main line before any fork there is nothing to demote: the panel says so.
    put_game(&mut h, FORKS, &[0]);
    assert_eq!(shown(&h), "e4");
    host_key(&mut h, cmd, Key::ArrowDown);
    assert_eq!(movetext(&h), FORKS_TEXT, "refused: nothing changed");
    h.get_by_label("Not demoted: there is no variation to take its place.");
    // Shift+Delete cuts the moves after the move shown.
    host_key(&mut h, shift, Key::Delete);
    assert_eq!(movetext(&h), "1. e4");
    assert_eq!(h.state().chess.board().message, None, "done: the refusal's notice is gone");
    assert_eq!(h.state().chess.board().undo_label().as_deref(), Some("Delete moves"));
    undo(&mut h);
}

/// A move's context menu has the structure tools, acting on that move's nearest variation; one
/// that has nothing to act on there is off.
#[test]
fn a_moves_menu_deletes_its_variation() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, FORKS, &[0, 0, 0]);
    // The list scrolls to the move shown (the tree's header takes room above it): let it settle.
    h.run_steps(5);
    h.get_by_label("d6").click_secondary();
    h.run_steps(2);
    let item = h.get_by_label("Delete variation");
    assert!(!item.accesskit_node().is_disabled());
    item.click();
    h.run_steps(2);
    assert_eq!(movetext(&h), "1. e4 e5 2. Nf3");
    // On the main line there is no variation to delete; after the last move nothing to cut. (The
    // tree's header went with the last variation: the list settles first.)
    h.run_steps(5);
    h.get_by_label("knight f3").click_secondary();
    h.run_steps(2);
    assert!(h.get_by_label("Delete variation").accesskit_node().is_disabled());
    assert!(h.get_by_label("Cut after this move").accesskit_node().is_disabled());
}

/// A three-page document, for the page grid.
fn three_pages() -> Vec<u8> {
    let n = 3;
    let mut objs: Vec<String> = vec!["<< /Type /Catalog /Pages 2 0 R >>".into()];
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 4 + 2 * i)).collect();
    objs.push(format!("<< /Type /Pages /Kids [{}] /Count {n} /MediaBox [0 0 600 800] >>", kids.join(" ")));
    objs.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into());
    for i in 0..n {
        objs.push(format!("<< /Type /Page /Parent 2 0 R /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> >>", 5 + 2 * i));
        let body = format!("BT /F1 24 Tf 60 400 Td (Page {}) Tj ET", i + 1);
        objs.push(format!("<< /Length {} >>\nstream\n{body}\nendstream", body.len()));
    }
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    out
}

/// Moves deleted go into the document's trash, which outlives Undo: Deleted moves… under the list
/// of games opens the game as it was as a new game (plan A8 §7, V5).
#[test]
fn deleted_moves_are_kept_and_open_again_as_a_new_game() {
    use egui::{Key, Modifiers};
    let mut h = harness();
    // Tall enough for the list of games under the board to be on screen.
    h.set_size(egui::vec2(1400.0, 1600.0));
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, "1. e4 e5 (1... c5 2. Nf3) 2. Nf3 *", &[0, 1]);
    click_board_title(&mut h);
    assert!(h.query_by_label_contains("Deleted moves").is_none(), "nothing kept yet");
    host_key(&mut h, Modifiers::NONE, Key::Delete);
    h.run_steps(2);
    assert_eq!(movetext(&h), "1. e4 e5 2. Nf3");
    assert_eq!(h.state().chess.games.collection().trash().len(), 1);
    games_view(&mut h);
    h.get_by_label("Deleted moves (1)…").click();
    h.run_steps(2);
    h.get_by_label_contains("5 moves · 2 moves deleted");
    h.get_by_label("Open as a new game").click();
    h.run_steps(2);
    let games = h.state().chess.games.collection();
    assert_eq!((games.len(), games.active_index()), (2, 1));
    assert_eq!(movetext(&h), "1. e4 e5 (1... c5 2. Nf3) 2. Nf3", "the game as it was");
    assert_eq!(games.get(0).unwrap().board.game().movetext(), "1. e4 e5 2. Nf3");
    assert!(games.trash().is_empty(), "taken out of the trash");
}

/// A position set up over a game with moves is a new game after it: the game keeps its moves.
#[test]
fn a_position_set_up_over_a_game_with_moves_is_a_new_game() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    click_square(&mut h, "d2");
    click_square(&mut h, "d4");
    h.get_by_label("Set up a position").click();
    h.run_steps(2);
    h.get_by_label("Empty board").click();
    h.run_steps(2);
    for (piece, square) in [("White king", "e1"), ("Black king", "e8")] {
        h.get_by_label(piece).click();
        h.run_steps(1);
        click_square(&mut h, square);
    }
    h.get_by_label("New game from this position").click();
    h.run_steps(2);
    let games = h.state().chess.games.collection();
    assert_eq!((games.len(), games.active_index()), (2, 1));
    assert_eq!(h.state().chess.board().game().fen(), "4k3/8/8/8/8/8/8/4K3 b - - 0 1");
    assert_eq!(games.get(0).unwrap().board.game().movetext(), "1. d4", "the game keeps its moves");
    assert_eq!(h.state().chess.tools.deleted.text(), None, "nothing was deleted");
    assert_eq!(format!("{:?}", h.state().chess.tools.tool), "Navigate");
}

/// Plan A8 §7, V2b: nothing beside the notation deletes moves (W1); Enter in the FEN field with the
/// FEN as shown does nothing, and a FEN typed over a game with moves asks first, New game being
/// the choice Enter takes, so the game keeps its moves (W3).
#[test]
fn the_fen_field_never_takes_the_games_moves() {
    use egui::{Key, Modifiers};
    const KINGS: &str = "4k3/8/8/8/8/8/8/4K3 w - - 0 1";
    let mut h = tall_window(1600.0);
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, FORKS, &[0]);
    assert!(h.query_by_label("Delete the moves after this one").is_none(), "no delete button beside the notation");
    board_fields(&mut h);
    let fen = h.state().chess.board().fen_text.clone();
    // The field, not the position's FEN shown elsewhere.
    let field = || egui_kittest::kittest::By::new().role(egui::accesskit::Role::TextInput).value(&fen);
    h.get(field()).focus();
    h.run_steps(1);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(movetext(&h), FORKS_TEXT, "the FEN as shown reloads nothing");
    assert!(h.query_by_label("New game with this position").is_none(), "nor asks");
    h.get(field()).focus();
    h.run_steps(1);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get(field()).type_text(KINGS);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(movetext(&h), FORKS_TEXT, "asked first");
    h.get_by_label("Replace this game");
    shot(&mut h, "board-fen-choice.png");
    // New game has the keyboard: Enter takes it.
    h.key_press(Key::Enter);
    h.run_steps(3);
    let games = h.state().chess.games.collection();
    assert_eq!((games.len(), games.active_index()), (2, 1));
    assert_eq!(h.state().chess.board().game().fen(), KINGS);
    assert_eq!(games.get(0).unwrap().board.game().movetext(), FORKS_TEXT, "the game keeps its moves");
    assert!(h.query_by_label("New game with this position").is_none(), "answered");
}

/// Plan A8 §7, V2b (W4): the standard start position over a game with moves is a new game; on a
/// game without moves it starts that game again.
#[test]
fn the_standard_start_over_moves_is_a_new_game() {
    let mut h = tall_window(1600.0);
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, FORKS, &[0]);
    h.get_by_label("FEN/PGN").click();
    h.run_steps(2);
    h.get_by_label("Standard start position").click();
    h.run_steps(3);
    let games = h.state().chess.games.collection();
    assert_eq!((games.len(), games.active_index()), (2, 1));
    assert_eq!(games.get(0).unwrap().board.game().movetext(), FORKS_TEXT, "the game keeps its moves");
    assert_eq!(movetext(&h), "", "a new game from the start");
    h.get_by_label("FEN/PGN").click();
    h.run_steps(2);
    h.get_by_label("Standard start position").click();
    h.run_steps(3);
    assert_eq!(h.state().chess.games.collection().len(), 2, "no moves: no other game");
}

/// Plan A8 §7, V2b (W6): text typed in the PGN field outlives a step on the board and says it is
/// edited; Load reads it keeping the move shown.
#[test]
fn typed_pgn_outlives_a_step_and_loads_in_place() {
    use egui::{Key, Modifiers};
    const COMMENTED: &str = "1. e4 {King's pawn} e5 2. Nf3 *";
    let mut h = tall_window(1600.0);
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, "1. e4 e5 2. Nf3 *", &[0, 0]);
    board_fields(&mut h);
    assert!(h.query_by_label("PGN edited").is_none());
    let pgn = h.state().chess.board().pgn_text.clone();
    h.get_by_value(&pgn).click();
    h.run_steps(1);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_value(&pgn).type_text(COMMENTED);
    h.run_steps(2);
    h.get_by_label("PGN edited");
    // A step back on the board (1. e4 shown) leaves the field as typed.
    h.state_mut().chess.board_mut().game_mut().unwrap().go_to(1);
    h.run_steps(2);
    assert_eq!(h.state().chess.board().pgn_text, COMMENTED);
    h.get_by_label("Load").click();
    h.run_steps(2);
    assert_eq!(movetext(&h), "1. e4 {King's pawn} 1... e5 2. Nf3");
    assert_eq!(shown(&h), "e4", "the move shown is kept");
    assert!(h.query_by_label("PGN edited").is_none(), "loaded");
}

/// Delete and Backspace with the chess scope on act on the game only: not on the pages selected
/// in the page grid, nor on the annotation selected on the page (§4.2). Delete takes a variation
/// and says so with Undo; Backspace only goes back a move (plan A8 §7, V2a). The keys leave the input
/// in `raw_input_hook`, before the page grid and the annotation layer can see them.
#[test]
fn delete_and_backspace_in_the_chess_scope_touch_only_the_game() {
    use egui::{Key, Modifiers};
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 1000.0)).build_eframe(|cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::support::chess_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.open_bytes(&egui::Context::default(), "pages.pdf", None, three_pages()).unwrap();
        app
    });
    h.run_steps(4);
    let shape = Shape::Rectangle { rect: [100.0, 100.0, 300.0, 200.0] };
    let style = Style::default_for(&shape);
    assert!(h.state_mut().apply_edit(
        &egui::Context::default(),
        Edit::AddAnnotation(NewAnnotation { page: 0, style, shape, contents: String::new(), author: String::new() })
    ));
    let pages = |h: &Harness<'static, PdfCraftApp>| h.state().session.get(h.state().views[0].id).unwrap().info.pages.len();
    let annotations = |h: &Harness<'static, PdfCraftApp>| h.state().session.get(h.state().views[0].id).unwrap().info.annotations.len();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, "1. e4 e5 (1... c5) (1... e6) (1... d5) 2. Nf3 *", &[0, 3]);

    // The page grid, page 2 selected.
    h.state_mut().set_option(&egui::Context::default(), "organize", "on").unwrap();
    h.run_steps(3);
    h.state_mut().views[0].select_pages(&[1]);
    h.run_steps(2);
    click_board_title(&mut h);
    host_key(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!(pages(&h), 3, "Delete removed no page");
    assert_eq!(movetext(&h), "1. e4 e5 (1... c5) (1... e6) 2. Nf3", "the game's variation went");
    // The deletion is told, with Undo.
    assert_eq!(h.state().chess.tools.deleted.text(), Some("1 move deleted (1 variation)"));
    put_game(&mut h, "1. e4 e5 (1... c5) (1... e6) 2. Nf3 *", &[0, 2]);
    // Backspace goes back a move and deletes nothing (A8-W2).
    host_key(&mut h, Modifiers::NONE, Key::Backspace);
    assert_eq!(pages(&h), 3, "Backspace removed no page");
    assert_eq!(movetext(&h), "1. e4 e5 (1... c5) (1... e6) 2. Nf3");
    assert_eq!(h.state().chess.board().game().ply(), 1, "back to 1. e4");
    assert_eq!(h.state().views[0].target_pages(), [1], "the page selection is untouched");

    // The page, with the rectangle selected.
    h.state_mut().set_option(&egui::Context::default(), "organize", "off").unwrap();
    h.run_steps(3);
    h.state_mut().views[0].session.comments.select_keys(&[(0, 0)]);
    h.run_steps(2);
    click_board_title(&mut h);
    assert_eq!(h.state().views[0].session.comments.selection(), [(0, 0)], "a click in the chess panel leaves the selection");
    put_game(&mut h, "1. e4 e5 (1... c5) (1... e6) 2. Nf3 *", &[0, 2]);
    host_key(&mut h, Modifiers::NONE, Key::Delete);
    put_game(&mut h, "1. e4 e5 (1... c5) 2. Nf3 *", &[0, 1]);
    host_key(&mut h, Modifiers::NONE, Key::Backspace);
    assert_eq!(annotations(&h), 1, "the selected rectangle is still there");
    assert_eq!(movetext(&h), "1. e4 e5 (1... c5) 2. Nf3", "Backspace deleted nothing");
    put_game(&mut h, "1. e4 e5 (1... c5) 2. Nf3 *", &[0, 1]);
    host_key(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!(movetext(&h), "1. e4 e5 2. Nf3", "Delete took the variation");
    assert_eq!(annotations(&h), 1, "the selected rectangle is still there");
    assert_eq!(pages(&h), 3);
}

/// A key typed in a comment is the comment's: Shift+S is a capital S there, not the Structure
/// group's next tool, and Backspace takes back a letter, not a variation.
#[test]
fn keys_typed_in_a_comment_stay_in_the_comment() {
    use egui::{Key, Modifiers};
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, FORKS, &[0, 1, 0, 0]);
    click_board_title(&mut h);
    let promote = format!("Promote one level ({})", key_text(true, false, "↑"));
    h.get_by_label(&promote);
    open_comment(&mut h);
    let comment = h.get_by_label("Comment on this move");
    comment.focus();
    comment.type_text("good");
    h.run_steps(2);
    host_key(&mut h, Modifiers::SHIFT, Key::S);
    host_key(&mut h, Modifiers::NONE, Key::Backspace);
    let node = h.state().chess.board().game().current();
    assert_eq!(h.state().chess.board().game().comment(node), "goo", "Backspace took back a letter");
    assert_eq!(movetext(&h), "1. e4 e5 (1... c5 2. Nf3 (2. c3) 2... d6 {goo}) 2. Nf3", "and no variation");
    h.get_by_label(&promote);
}

/// The Structure group: Shift+S switches the tool it shows; Enter on it (or a right-click, or a
/// long press) opens its tools, with the lines a tool could act on when there are several, the
/// nearest first; Esc closes it.
#[test]
fn the_structure_group_opens_and_switches_from_the_keyboard() {
    use egui::{Key, Modifiers};
    let mut h = harness();
    // The moves named as SAN stores them (plan A9-I10: every name follows the list's notation).
    h.state_mut().set_option(&egui::Context::default(), "move-pieces", "english").unwrap();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, "1. e4 e5 (1... c5) 2. Nf3 Nc6 (2... d6) 3. Bb5 *", &[0, 0, 0, 0, 0]);
    let start = "1. e4 e5 (1... c5) 2. Nf3 Nc6 (2... d6) 3. Bb5";
    click_board_title(&mut h);
    host_key(&mut h, Modifiers::SHIFT, Key::S);
    h.get_by_label(&format!("Make this the main line ({})", key_text(true, true, "↑")));
    host_key(&mut h, Modifiers::SHIFT, Key::S);
    let demote = format!("Demote ({})", key_text(true, false, "↓"));
    h.get_by_label(&demote).focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(movetext(&h), start, "Enter opened the group: nothing was demoted");
    h.get_by_label("Promote one level");
    h.get_by_label("Demote: 2…Nc6");
    // Esc closes it: the scope leaves Esc alone while a popup is open.
    host_key(&mut h, Modifiers::NONE, Key::Escape);
    assert!(h.query_by_label("Demote: 2…Nc6").is_none());
    // Down arrow on the focused group opens it too (the scope takes the arrow for the rail).
    h.get_by_label(&demote).focus();
    h.run_steps(2);
    host_key(&mut h, Modifiers::NONE, Key::ArrowDown);
    h.get_by_label("Demote: 2…Nc6");
    assert_eq!(shown(&h), "Bb5", "Down opened the group rather than switching the reply");
    host_key(&mut h, Modifiers::NONE, Key::Escape);
    // A right-click opens it; the farther line is chosen there.
    h.get_by_label(&demote).click_secondary();
    h.run_steps(2);
    h.get_by_label("Demote: 1…e5").click();
    h.run_steps(2);
    let demoted = "1. e4 c5 (1... e5 2. Nf3 Nc6 (2... d6) 3. Bb5)";
    assert_eq!(movetext(&h), demoted);
    assert!(h.query_by_label("Demote: 1…e5").is_none(), "the choice closed the tools");
    // A long press opens it and does not act when let go.
    let at = h.get_by_label(&demote).rect().center();
    h.hover_at(at);
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(3);
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert_eq!(movetext(&h), demoted, "no demote on letting go");
    h.get_by_label("Promote one level");
}

/// The harness of [`harness`], with `settings` (as `persist` writes them) restored first, as
/// the desktop app does at start.
fn harness_restoring(settings: String) -> Harness<'static, PdfCraftApp> {
    harness_restoring_stepping(settings, 0.25)
}

/// [`harness_restoring`], with frames `step_dt` seconds apart.
fn harness_restoring_stepping(settings: String, step_dt: f32) -> Harness<'static, PdfCraftApp> {
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 1000.0)).with_step_dt(step_dt).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::support::inline_chess_app();
        app.restore(&settings);
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.open_bytes(&egui::Context::default(), "boards.pdf", None, boards()).unwrap();
        app
    });
    h.run_steps(4);
    h
}

/// Settings with the chess board window as given (`docking_detached`).
fn window_settings(window: serde_json::Value) -> String {
    serde_json::json!({ "docking_detached": window }).to_string()
}

/// T13a: the board moves into its own window and back. kittest draws windows inside the main
/// one, as the web does, so neither the command nor the rail offers it there; the app's own
/// window (not egui's fallback) holds the board, with a Dock button. Out, the Chess column only
/// says where its tabs are; docked again, the column shows the board as it did (plan A9-I0a).
/// Opening a diagram on the board while it is out does not dock it, and closing the window docks
/// it.
#[test]
fn the_board_moves_to_its_own_window_and_docks_back_where_it_was() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    assert!(h.state().chess_board_shown(), "in the column");
    assert!(!h.state_mut().execute(&egui::Context::default(), "chess.window.detach"), "off where windows are drawn inside the main one");
    assert!(h.query_by_label("Chess in its own window").is_none(), "nor on the rail, nor in the Board tab's menu");
    assert!(!h.state().chess_window_detached());

    h.state_mut().set_chess_window_detached(true);
    h.run_steps(6);
    assert!(h.state().chess_window_detached());
    assert!(!h.state().chess_board_shown(), "out of the column");
    h.get_by_label("The chess panel is in its own window.");
    assert_eq!(h.get_all_by_label_contains("Board, ").count(), 1, "one board, in the window");
    window_back(&h);
    // The board in the window plays.
    click_square(&mut h, "e2");
    click_square(&mut h, "e4");
    assert_eq!(movetext(&h), "1. e4");

    window_back(&h).click();
    h.run_steps(3);
    assert!(!h.state().chess_window_detached());
    assert!(h.state().chess_board_shown(), "back where it was");
    assert!(h.query_by_label(BACK).is_none());
    assert_eq!(movetext(&h), "1. e4", "the same game");

    // Out again: a diagram opened on the board leaves it out; the command, on while it is out,
    // docks it; and so does closing the window.
    h.state_mut().set_chess_window_detached(true);
    h.run_steps(6);
    h.state_mut().show_chess_board();
    h.run_steps(3);
    assert!(h.state().chess_window_detached());
    assert!(!h.state().chess_board_shown());
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.window.detach"));
    h.run_steps(3);
    assert!(!h.state().chess_window_detached());
    assert!(h.state().chess_board_shown());
    h.state_mut().set_chess_window_detached(true);
    h.run_steps(6);
    h.get_by_label("Close window").click();
    h.run_steps(3);
    assert!(!h.state().chess_window_detached(), "closing the window docks the board");
    assert!(h.state().chess_board_shown());
}

/// T13a: in Read mode, which draws the board beside the page instead of the workspace, a board
/// in its own window is not drawn there too.
#[test]
fn read_mode_shows_the_board_only_in_its_window() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    assert!(h.state_mut().execute(&egui::Context::default(), "view.read_mode"));
    h.run_steps(3);
    assert_eq!(h.get_all_by_label_contains("Board, ").count(), 1, "beside the page");
    h.state_mut().set_chess_window_detached(true);
    h.run_steps(6);
    assert_eq!(h.get_all_by_label_contains("Board, ").count(), 1, "in the window only");
    window_back(&h);
}

/// T13a: whether the board is out, and the window's size, come back in the next session; a bad
/// saved value is ignored on its own, never a panic.
#[test]
fn the_window_and_its_size_come_back_and_bad_values_are_ignored() {
    let mut h = harness();
    h.state_mut().set_chess_window_detached(true);
    h.run_steps(6);
    let saved: serde_json::Value = serde_json::from_str(&h.state().persist()).unwrap();
    let window = &saved["docking_detached"];
    assert_eq!(window["detached"], true, "{window}");
    assert_eq!(window["size"].as_array().map(Vec::len), Some(2), "{window}");
    // The next session, with the window made larger meanwhile.
    let mut next = saved.clone();
    next["docking_detached"]["size"] = serde_json::json!([900.0, 640.0]);
    let h = harness_restoring(next.to_string());
    assert!(h.state().chess_window_detached());
    assert!(!h.state().chess_board_shown());
    window_back(&h);
    let [w, ht] = h.state().chess_window_size();
    assert!((w - 900.0).abs() < 1.0 && (ht - 640.0).abs() < 1.0, "the window kept its size: {w} × {ht}");
    let again: serde_json::Value = serde_json::from_str(&h.state().persist()).unwrap();
    assert_eq!(again["docking_detached"]["detached"], true);
    // Bad values: each ignored, the rest used.
    let h = harness_restoring(window_settings(serde_json::json!({"detached": true, "size": [-1.0, 1e40], "position": "here"})));
    assert!(h.state().chess_window_detached());
    assert_eq!(h.state().chess_window_size(), [960.0, 760.0], "the default size");
    for bad in [serde_json::json!("yes"), serde_json::json!({"detached": 3}), serde_json::json!([true]), serde_json::Value::Null] {
        let h = harness_restoring(window_settings(bad.clone()));
        assert!(!h.state().chess_window_detached(), "{bad}");
        assert!(h.query_by_label(BACK).is_none());
    }
}

/// T13a, T13b, plan A9-I0c (§2.8.0 sketch (f)): the window's board is as large as its height
/// allows. A window 760 pt wide or more has a column beside the board with the tabs Moves ·
/// Diagrams · Text, the moves and their bar under the first; a narrow one shows Board · Diagrams
/// · Text one at a time.
#[test]
fn a_wide_window_has_a_larger_board_beside_its_column() {
    let mut h = harness_restoring(window_settings(serde_json::json!({"detached": true, "size": [1000.0, 820.0]})));
    assert!(h.state().chess_window_wide());
    let board = h.get_by_label_contains("Board, ").rect();
    assert!(board.width() > 480.0, "{board:?}");
    let moves = moves_region(&h).rect();
    assert!(moves.min.x > board.max.x && moves.min.y < board.center().y, "the moves beside the board: {moves:?} {board:?}");
    assert!(moves.height() > 300.0, "the moves fill the column: {moves:?}");
    // The bar at the foot of the moves.
    let bar = h.get_by_label("FEN/PGN").rect();
    assert!(bar.min.x > board.max.x && bar.min.y >= moves.max.y - 0.5, "the bar under the moves: {bar:?} {moves:?}");
    // The column's Diagrams tab, in the moves' place.
    in_window(&h, "Diagrams").click();
    h.run_steps(3);
    let scan = h.get_by_label("Detect diagrams").rect();
    assert!(scan.min.x > board.max.x && scan.min.y < board.max.y, "the Diagrams tab beside the board: {scan:?} {board:?}");
    assert!(h.query_by(|n| n.label().is_some_and(|l| l == "Moves") && n.role() != egui::accesskit::Role::Tab).is_none(), "one tab at a time");
    // The set-up view takes the board's place in its own column.
    in_window(&h, "Moves").click();
    h.run_steps(2);
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.tool.setup"));
    h.run_steps(2);
    assert_eq!(h.get_all_by_label("Empty board").count(), 1);
    assert_eq!(h.get_all_by_label_contains("Board: ").count(), 1, "the set-up board alone");
    assert!(h.query_by_label_contains("Board, ").is_none(), "the analysis board gives it its place");
    moves_region(&h);
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert_eq!(format!("{:?}", h.state().chess.tools.tool), "Navigate");
    h.get_by_label_contains("Board, ");
    let h = harness_restoring(window_settings(serde_json::json!({"detached": true, "size": [560.0, 820.0]})));
    assert!(!h.state().chess_window_wide());
    let board = h.get_by_label_contains("Board, ").rect();
    assert!(board.width() <= 520.0, "{board:?}");
    assert!(h.query_by_label("Detect diagrams").is_none(), "one tab at a time");
}

/// The notation's region, named Moves (the chess window's column has a tab of that name too).
fn moves_region<'a>(h: &'a Harness<'static, PdfCraftApp>) -> egui_kittest::Node<'a> {
    h.get_by(|n| n.label().is_some_and(|l| l == "Moves") && n.role() != egui::accesskit::Role::Tab)
}

/// The node labelled `label` in the chess window (the Inspector's Chess panel has some of the
/// same labels).
fn in_window<'a>(h: &'a Harness<'static, PdfCraftApp>, label: &'a str) -> egui_kittest::Node<'a> {
    let window = h.get_by_role_and_label(egui::accesskit::Role::Window, "Chess");
    window.get_by_label(label)
}

/// The chess window's button that docks it, and the Inspector's Chess panel's while the window is
/// out: one name for both (plan A9-I15; they were Dock and Bring it back).
const BACK: &str = "Back to the main window";

/// The chess window's Back to the main window.
fn window_back<'a>(h: &'a Harness<'static, PdfCraftApp>) -> egui_kittest::Node<'a> {
    in_window(h, BACK)
}

/// The Inspector's Chess panel's Back to the main window, while the window is out.
fn inspector_back<'a>(h: &'a Harness<'static, PdfCraftApp>) -> egui_kittest::Node<'a> {
    let theirs = window_back(h).accesskit_node().id();
    h.get_all_by_label(BACK).find(|n| n.accesskit_node().id() != theirs).expect("the Inspector's Back to the main window")
}

/// T13b: the whole chess panel in its own window. Out, the Diagrams list is drawn once, in the
/// window beside the board; the Inspector's Chess panel only says where it is, and its button
/// docks the window, after which the list is back in the Inspector.
#[test]
fn the_chess_panel_moves_to_the_window_and_the_inspector_says_so() {
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    assert_eq!(h.state().right(), Some(RightPanel::Chess));
    assert_eq!(h.get_all_by_label("Diagram 1 · Position read").count(), 1, "in the Inspector");
    h.state_mut().set_chess_window_detached(true);
    h.run_steps(6);
    h.run_steps(3);
    assert!(h.state().chess_window_wide(), "the window opens wide");
    let board = h.get_by_label_contains("Board, ").rect();
    let item = h.get_by_label("Diagram 1 · Position read").rect();
    assert!(item.min.x > board.max.x, "the list beside the board, once: {item:?} {board:?}");
    h.get_by_label("The chess panel is in its own window.");
    assert_eq!(h.get_all_by_label("Detect diagrams").count(), 1, "the Diagrams tab is drawn once");
    // The Text tab beside the board, chosen in the window.
    in_window(&h, "Text").click();
    h.run_steps(4);
    assert_eq!(h.state().chess_window_tab(), pdfcraft_ui_egui::ChessWindowTab::Text);
    h.get_by_label("Recognised text of page 1");
    h.get_by_label_contains("Board, ");
    assert!(h.query_by_label("Detect diagrams").is_none());
    // The Inspector brings it back. (Its button is under the window here, which kittest draws
    // inside the main one: pressed the way a screen reader would.)
    inspector_back(&h).click_accesskit();
    h.run_steps(3);
    assert!(!h.state().chess_window_detached());
    assert!(h.query_by_label(BACK).is_none(), "the window is gone");
    // The Chess column has the list again (U5: the user is looking at it), the board a tab away.
    assert!(!h.state().chess_board_shown());
    assert!(h.query_by_label("The chess panel is in its own window.").is_none());
    assert_eq!(h.get_all_by_label("Diagram 1 · Position read").count(), 1, "back in the Inspector");
    column_tab(&mut h, "Board");
    assert_eq!(h.get_all_by_label_contains("Board, ").count(), 1);
}

/// Choose the Chess column's tab `name` (Diagrams, Text or Board), as a click on it does.
fn column_tab(h: &mut Harness<'static, PdfCraftApp>, name: &str) {
    h.get_by(|n| n.role() == egui::accesskit::Role::Tab && n.label().is_some_and(|l| l == name)).click();
    h.run_steps(2);
}

/// Wave 10 U5, in the Chess column (plan A9-I0a): docking the board back shows the column's
/// Board tab only when the board was the tab shown as it left; Bring it back, pressed in the
/// column where the user is looking, leaves the list there; a board that left from another tab
/// comes back with that tab in front.
#[test]
fn docking_back_returns_the_board_to_its_group_without_covering_the_inspector() {
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    h.state_mut().show_chess_board();
    h.run_steps(3);
    assert!(h.state().chess_board_shown());
    let out = |h: &mut Harness<'static, PdfCraftApp>| {
        h.state_mut().set_chess_window_detached(true);
        h.run_steps(6);
        assert!(h.state().chess_window_detached());
        assert!(!h.state().chess_board_shown());
    };

    // Bring it back, from the column the user is looking at: the list.
    out(&mut h);
    inspector_back(&h).click_accesskit();
    h.run_steps(3);
    assert!(!h.state().chess_window_detached());
    assert!(!h.state().chess_board_shown(), "the list, not the board");
    assert_eq!(h.get_all_by_label("Diagram 1 · Position read").count(), 1, "the column shows the list again");
    assert!(h.query_by_label_contains("Board, ").is_none());

    // The board in front, out, the window's Dock: in front again, as it left.
    column_tab(&mut h, "Board");
    out(&mut h);
    window_back(&h).click();
    h.run_steps(3);
    assert!(h.state().chess_board_shown());

    // Out from the Text tab: back with the Text tab in front.
    column_tab(&mut h, "Text");
    out(&mut h);
    window_back(&h).click();
    h.run_steps(3);
    assert!(!h.state().chess_board_shown());
    assert_eq!(format!("{:?}", h.state().chess.tab), "Text");
}

/// Wave 10 U5: the embedded window keeps the size its contents get, as the native one does
/// (its frame and title bar are added around it), so going from one to the other keeps it.
#[test]
fn the_embedded_window_keeps_the_inner_size_as_the_native_one_does() {
    let mut h = harness_restoring(window_settings(serde_json::json!({"detached": true, "size": [900.0, 640.0]})));
    h.run_steps(4);
    let [w, ht] = h.state().chess_window_size();
    assert!((w - 900.0).abs() < 1.0 && (ht - 640.0).abs() < 1.0, "the size kept: {w} × {ht}");
    let dock = window_back(&h).rect().center();
    let window = h.get_all_by_label("Chess").map(|n| n.rect()).find(|r| r.contains(dock)).expect("the chess window");
    assert!(window.width() > 904.0 && window.height() > 660.0, "the frame and title bar around the 900 × 640 contents: {window:?}");
    // Saved and opened again: the same.
    let saved = h.state().persist();
    let h = harness_restoring(saved);
    let [w2, h2] = h.state().chess_window_size();
    assert!((w2 - w).abs() < 0.5 && (h2 - ht).abs() < 0.5, "{w2} × {h2} after {w} × {ht}");
}

/// T13b: a narrow chess window shows the board, the Diagrams or the Text, chosen on a strip. A
/// scan while it is out shows its Diagrams instead of opening the Inspector; a diagram clicked on
/// the page is selected in the window's list, which shows; a double-click puts it on the board,
/// which the window then shows.
#[test]
fn a_narrow_window_switches_tabs_and_follows_the_diagrams_picked_on_the_page() {
    use pdfcraft_ui_egui::ChessWindowTab;
    // Short frames, so two clicks a frame apart are within the 0.3 s double-click delay.
    let mut h = harness_restoring_stepping(window_settings(serde_json::json!({"detached": true, "size": [560.0, 900.0]})), 0.05);
    assert!(!h.state().chess_window_wide());
    assert_eq!(h.state().chess_window_tab(), ChessWindowTab::Board);
    h.get_by_label_contains("Board, ");
    assert!(h.query_by_label("Detect diagrams").is_none(), "one tab at a time");
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    assert_ne!(h.state().right(), Some(RightPanel::Chess), "the diagrams are in the window, not the Inspector");
    assert_eq!(h.state().chess_window_tab(), ChessWindowTab::Diagrams);
    h.get_by_label("Diagram 1 · Position read");
    assert!(h.query_by_label_contains("Board, ").is_none());
    h.get_by_label("Text").click();
    h.run_steps(4);
    assert_eq!(h.state().chess_window_tab(), ChessWindowTab::Text);
    h.get_by_label("Recognised text of page 1");
    assert!(h.query_by_label("Diagram 1 · Position read").is_none());
    h.get_by_label("Board").click();
    h.run_steps(2);
    assert_eq!(h.state().chess_window_tab(), ChessWindowTab::Board);
    h.get_by_label_contains("Board, ");

    // A diagram clicked on the page: selected, and shown selected in the window's list.
    let at = on_page(&h, 140.0, 660.0);
    let dock = window_back(&h).rect().center();
    let window = h.get_all_by_label("Chess").map(|n| n.rect()).find(|r| r.contains(dock)).expect("the chess window");
    assert!(!window.contains(at), "the page's diagram is not under the window: {window:?} {at:?}");
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
    }
    h.step();
    h.run_steps(8);
    assert_eq!(h.state().chess.results().and_then(|r| r.selected), Some(pdfcraft_engine::chess::DiagramAt::new(0, 0)));
    assert_eq!(h.state().chess_window_tab(), ChessWindowTab::Diagrams, "the list shows");
    assert_eq!(h.get_by_label("Diagram 1 · Position read").accesskit_node().toggled(), Some(egui::accesskit::Toggled::True), "selected in the list");
    assert_ne!(h.state().right(), Some(RightPanel::Chess));
    // A double-click puts it on the board, and the window shows the board.
    h.hover_at(at);
    h.run_steps(1);
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        }
        h.step();
    }
    h.run_steps(3);
    assert_eq!(h.state().chess.board().source.map(|s| (s.page, s.index)), Some((0, 0)));
    assert_eq!(h.state().chess_window_tab(), ChessWindowTab::Board);
    h.get_by_label("Back to diagram 1 (page 1)");
    assert!(h.state().chess_window_detached(), "the board stays in the window");
}

/// T13b: the window's tab comes back in the next session; settings saved before it had one
/// (T13a) and a bad value open on the board.
#[test]
fn the_windows_tab_comes_back_and_old_or_bad_values_open_on_the_board() {
    use pdfcraft_ui_egui::ChessWindowTab;
    let mut h = harness_restoring(window_settings(serde_json::json!({"detached": true, "size": [560.0, 900.0]})));
    h.get_by_label("Text").click();
    h.run_steps(3);
    let saved: serde_json::Value = serde_json::from_str(&h.state().persist()).unwrap();
    assert_eq!(saved["docking_detached"]["tab"], "text", "{saved}");
    let h = harness_restoring(saved.to_string());
    assert_eq!(h.state().chess_window_tab(), ChessWindowTab::Text);
    h.get_by_label("Recognised text of page 1");
    assert!(h.query_by_label_contains("Board, ").is_none());
    for tab in [serde_json::json!("diagrams"), serde_json::json!("moves"), serde_json::json!(2), serde_json::Value::Null] {
        let mut window = serde_json::json!({"detached": true, "size": [560.0, 900.0]});
        if !tab.is_null() {
            window["tab"] = tab.clone();
        }
        let h = harness_restoring(window_settings(window));
        assert!(h.state().chess_window_detached(), "{tab}");
        let want = if tab == "diagrams" { ChessWindowTab::Diagrams } else { ChessWindowTab::Board };
        assert_eq!(h.state().chess_window_tab(), want, "{tab}");
    }
}

// ---- T5b: the board panel's layout and the rail's commands ----

/// The rail's registered commands (Ctrl+K, menus, automation) run the rail's own actions: each
/// changes the game as its button does, as one undo step, and the PGN field shows the result.
/// With no moves on the board they are off, and say why.
#[test]
fn the_rails_commands_run_the_rails_actions() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    assert!(!h.state_mut().execute(&egui::Context::default(), "chess.variation.promote_one"), "no moves: off");
    let cases: [(&str, &[u16], &str, &str); 5] = [
        ("chess.variation.promote_one", &[0, 1, 0, 0], "1. e4 c5 (1... e5 2. Nf3) 2. Nf3 (2. c3) 2... d6", "Promote a variation"),
        ("chess.variation.make_main", &[0, 1, 1], "1. e4 c5 (1... e5 2. Nf3) 2. c3 (2. Nf3 d6)", "Make main line"),
        ("chess.variation.demote", &[0, 1, 0, 0], "1. e4 e5 (1... c5 2. c3 (2. Nf3 d6)) 2. Nf3", "Demote a line"),
        ("chess.variation.delete", &[0, 1, 0, 0], "1. e4 e5 2. Nf3", "Delete a variation"),
        ("chess.moves.cut", &[0], "1. e4", "Delete moves"),
    ];
    for (id, path, after, step) in cases {
        put_game(&mut h, FORKS, path);
        assert!(h.state_mut().execute(&egui::Context::default(), id), "{id}");
        h.run_steps(2);
        assert_eq!(movetext(&h), after, "{id}");
        let pgn = h.state().chess.board().pgn_text.clone();
        assert!(pgn.ends_with(&format!("{after} *\n")), "{id}: the PGN field shows {pgn}");
        assert_eq!(h.state().chess.board().undo_label().as_deref(), Some(step), "{id}");
        assert!(h.state_mut().execute(&egui::Context::default(), "edit.undo"));
        h.run_steps(2);
        assert_eq!(movetext(&h), FORKS_TEXT, "{id}: one undo step took it back");
    }
    // Navigate is the mode armed after it.
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.tool.navigate"));
    assert_eq!(format!("{:?}", h.state().chess.tools.tool), "Navigate");
    // The Structure group shows the tool its command ran last.
    put_game(&mut h, FORKS, &[0, 1, 0, 0]);
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.variation.demote"));
    h.run_steps(2);
    h.get_by_label(&format!("Demote ({})", key_text(true, false, "↓")));
}

/// The harness in a window `height` points tall.
fn tall_window(height: f32) -> Harness<'static, PdfCraftApp> {
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, height)).build_eframe(|cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::support::chess_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.open_bytes(&egui::Context::default(), "boards.pdf", None, boards()).unwrap();
        app
    });
    h.run_steps(4);
    h
}

// ---- T6: glyphs, comments and the glyph palette ----

/// Type `text` as the desktop app gets it: through `raw_input_hook`, where the chess scope takes
/// the signs of typed glyphs. One frame.
fn host_text(h: &mut Harness<'static, PdfCraftApp>, text: &str) {
    let mut raw = std::mem::take(h.input_mut());
    raw.events.push(egui::Event::Text(text.to_owned()));
    *h.input_mut() = raw;
    h.step();
}

/// The glyphs of the move shown.
fn glyph_codes(h: &Harness<'static, PdfCraftApp>) -> Vec<u16> {
    let game = h.state().chess.board().game();
    game.nags(game.current()).to_vec()
}

fn undo_label(h: &Harness<'static, PdfCraftApp>) -> Option<String> {
    h.state().chess.board().undo_label()
}

/// The rail's glyph groups put a glyph on the move shown with the code of the side that made it
/// (↑ on Black's move is $37), a move-quality glyph replaces the other, a click on a glyph the
/// move has takes it off, and each is one undo step. Their buttons are named for the glyphs.
#[test]
fn the_glyph_groups_put_the_sides_code_and_replace_within_their_group() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, "1. e4 e5 *", &[0, 0]);
    // Other glyphs shows Development advantage; its tools open on a right-click.
    h.get_by_label("Development advantage").click_secondary();
    h.run_steps(2);
    h.get_by_label("With the initiative").click();
    h.run_steps(2);
    assert_eq!(glyph_codes(&h), [37], "Black made the move: Black's code");
    assert_eq!(undo_label(&h).as_deref(), Some("Glyph ↑"));
    // The group shows it now, on; a click takes it off.
    let shown = h.get_by_label("With the initiative");
    assert_eq!(shown.accesskit_node().toggled(), Some(egui::accesskit::Toggled::True));
    shown.click();
    h.run_steps(2);
    assert_eq!(glyph_codes(&h), [] as [u16; 0]);
    // ! then ?: only ? stays (one quality glyph a move).
    h.get_by_label("Good move").click();
    h.run_steps(2);
    assert_eq!(glyph_codes(&h), [1]);
    h.get_by_label("Good move").click_secondary();
    h.run_steps(2);
    h.get_by_label("Poor move").click();
    h.run_steps(2);
    assert_eq!(glyph_codes(&h), [2]);
    assert!(h.state_mut().execute(&egui::Context::default(), "edit.undo"));
    h.run_steps(2);
    assert_eq!(glyph_codes(&h), [1], "one undo step took ? back to !");
    // The commands do as the buttons: ?? replaces !.
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.nag.4"));
    h.run_steps(2);
    assert_eq!(glyph_codes(&h), [4]);
    // White's move: White's code. The group shows the glyph used last.
    put_game(&mut h, "1. e4 e5 *", &[0]);
    h.get_by_label("With the initiative").click();
    h.run_steps(2);
    assert_eq!(glyph_codes(&h), [36]);
}

/// With the chess scope on, the signs typed go on the move shown: two characters within 600 ms
/// make one sign, one alone waits that long, `0` takes the glyphs off; each is one undo step.
/// Typed in a text field they are the field's.
#[test]
fn glyphs_typed_in_the_chess_scope_go_on_the_move_and_not_into_a_text_field() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, "1. e4 e5 *", &[0, 0]);
    click_board_title(&mut h);
    host_text(&mut h, "!");
    host_text(&mut h, "?");
    h.run_steps(1);
    assert_eq!(glyph_codes(&h), [5], "!? typed within the wait");
    assert_eq!(undo_label(&h).as_deref(), Some("Glyph !?"));
    host_text(&mut h, "!");
    assert_eq!(glyph_codes(&h), [5], "! waits for a second sign");
    h.run_steps(3);
    assert_eq!(glyph_codes(&h), [1], "the wait is over: ! replaces !?");
    host_text(&mut h, "+=");
    h.run_steps(1);
    assert_eq!(glyph_codes(&h), [1, 14]);
    host_text(&mut h, "0");
    h.run_steps(1);
    assert_eq!(glyph_codes(&h), [] as [u16; 0]);
    assert_eq!(undo_label(&h).as_deref(), Some("Clear glyphs"));
    assert!(h.state_mut().execute(&egui::Context::default(), "edit.undo"));
    h.run_steps(2);
    assert_eq!(glyph_codes(&h), [1, 14], "one step put both back");
    // In the comment field, ! is text.
    open_comment(&mut h);
    let comment = h.get_by_label("Comment on this move");
    comment.focus();
    h.run_steps(2);
    host_text(&mut h, "!");
    h.run_steps(3);
    let node = h.state().chess.board().game().current();
    assert_eq!(h.state().chess.board().game().comment(node), "!", "the field took it");
    assert_eq!(glyph_codes(&h), [1, 14], "and no glyph changed");
}

/// The comment before a move (the comment editor: Enter with the chess scope on) is written
/// after the `(` of the variation the move starts; before a move that continues its line, PGN
/// has no place for it and the editor says where it goes.
#[test]
fn the_comment_before_a_move_goes_where_pgn_has_room_and_says_where_it_has_none() {
    let mut h = harness();
    // The moves named as SAN stores them (plan A9-I10: every name follows the list's notation).
    h.state_mut().set_option(&egui::Context::default(), "move-pieces", "english").unwrap();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, FORKS, &[0, 1]);
    click_board_title(&mut h);
    assert_eq!(h.query_all_by_role(egui::accesskit::Role::MultilineTextInput).count(), 0, "no comment field until it is asked for (plan A9-I0b)");
    host_key(&mut h, egui::Modifiers::NONE, egui::Key::Enter);
    assert!(h.state().chess.board().comment_editor_open(), "Enter opened the comment editor");
    assert_eq!(h.query_all_by_role(egui::accesskit::Role::MultilineTextInput).count(), 2, "before and after the move");
    let before = h.get_by_label("Comment before 1…c5");
    before.focus();
    before.type_text("Sicilian");
    h.run_steps(2);
    assert!(h.query_by_label_contains("In PGN this comment").is_none(), "a variation's first move has its place");
    click_board_title(&mut h);
    let c5 = h.state().chess.board().game().current();
    assert_eq!(h.state().chess.board().game().comment_before(c5), "Sicilian");
    assert!(h.state().chess.board().pgn_text.contains("({Sicilian} 1... c5"), "{}", h.state().chess.board().pgn_text);
    assert_eq!(undo_label(&h).as_deref(), Some("Edit the comment before a move"));
    assert!(h.state_mut().execute(&egui::Context::default(), "edit.undo"));
    h.run_steps(2);
    assert_eq!(h.state().chess.board().game().comment_before(c5), "", "one step");
    // 2.Nf3 continues 1...c5's line: PGN writes its comment after 1...c5.
    put_game(&mut h, FORKS, &[0, 1, 0]);
    let before = h.get_by_label("Comment before 2.Nf3");
    before.focus();
    before.type_text("Main idea");
    h.run_steps(2);
    h.get_by_label_contains("In PGN this comment is written after the previous move.");
    // Esc (the field gave the keyboard back) closes the editor.
    click_board_title(&mut h);
    host_key(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
    assert!(!h.state().chess.board().comment_editor_open());
}

/// The glyph palette (G) types into the field that had the keyboard, at its cursor; with no field
/// it adds to the move's comment. Each insertion is one undo step.
#[test]
fn the_glyph_palette_types_at_the_cursor_of_the_field_that_had_the_keyboard() {
    // Tall enough for the open palette to show whole.
    let mut h = tall_window(1400.0);
    // The figurine comes from a face of the system, found on demand; a test has the bundled ones.
    h.ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, "1. e4 e5 *", &[0]);
    click_board_title(&mut h);
    host_key(&mut h, egui::Modifiers::NONE, egui::Key::G);
    h.get_by_label("White knight");
    open_comment(&mut h);
    let comment = h.get_by_label("Comment on this move");
    comment.focus();
    comment.type_text("a b");
    h.run_steps(2);
    for _ in 0..2 {
        h.key_press(egui::Key::ArrowLeft);
        h.run_steps(1);
    }
    click_board_title(&mut h);
    let e4 = h.state().chess.board().game().current();
    assert_eq!(h.state().chess.board().game().comment(e4), "a b");
    // The field lost the keyboard to the title: the knight goes to the comment's end.
    h.get_by_label("White knight").click();
    h.run_steps(3);
    assert_eq!(h.state().chess.board().game().comment(e4), "a b ♘");
    assert!(h.state_mut().execute(&egui::Context::default(), "edit.undo"));
    h.run_steps(2);
    assert_eq!(h.state().chess.board().game().comment(e4), "a b", "one step");
    // In the field, at its cursor: after "a".
    let comment = h.get_all_by_role(egui::accesskit::Role::MultilineTextInput).find(|n| n.value().as_deref() == Some("a b")).unwrap();
    comment.focus();
    h.run_steps(1);
    h.key_press(egui::Key::Home);
    h.run_steps(1);
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(1);
    h.get_by_label("Black knight").click();
    h.run_steps(3);
    assert_eq!(h.state().chess.board().game().comment(e4), "a♞ b");
    assert!(h.ctx.egui_wants_keyboard_input(), "the field has the keyboard back");
    h.get_by_label("Capture sign").click();
    h.run_steps(3);
    assert_eq!(h.state().chess.board().game().comment(e4), "a♞× b", "after the knight: the cursor moved past it");
}

/// The Move list beside the page: the board's toggle opens it against the page's right edge and
/// the notation is drawn there alone, the board keeping its sections; its own buttons put it
/// against the left edge, where it opens again; a move clicked in it is shown on the board.
/// Closed, the notation is back under the board. Read mode draws it on the same side.
#[test]
fn the_move_list_stands_beside_the_page_on_either_side() {
    let mut h = tall_window(1000.0);
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, FORKS, &[0, 1, 0, 0]);
    let under_board = |h: &Harness<'static, PdfCraftApp>| {
        let (moves, board) = (h.get_by_label("Moves").rect(), h.get_by_label_contains("Board, ").rect());
        moves.min.y > board.max.y && moves.min.x < board.max.x
    };
    assert!(under_board(&h));
    h.get_by_label("Move list beside the page").click();
    h.run_steps(3);
    assert!(h.state().chess_moves_docked());
    assert_eq!(h.get_all_by_label("Moves").count(), 1, "the notation in one place");
    let page = h.state().views[0].page_screen_rect(0).expect("page 1 on screen");
    let (moves, board) = (h.get_by_label("Moves").rect(), h.get_by_label_contains("Board, ").rect());
    assert!(moves.min.x >= page.max.x && moves.max.x <= board.min.x, "between the page and the board: {moves:?} {page:?} {board:?}");
    assert!(moves.height() > 400.0, "the list's height: {moves:?}");
    // The board's moves region holds the document's games then, and the bar stays (plan A9-I0b).
    h.get_by_label("FEN/PGN");
    h.get_by_label("Games in this document (1)");
    h.get_by_label("Left").click();
    h.run_steps(4);
    assert!(h.state().chess_moves_on_left());
    let page = h.state().views[0].page_screen_rect(0).expect("page 1 on screen");
    let moves = h.get_by_label("Moves").rect();
    assert!(moves.max.x <= page.min.x, "against the page's left edge: {moves:?} {page:?}");
    // 1. e4 from 2. Nf3 in the variation: the board follows the list.
    h.get_by_label("e4").click();
    h.run_steps(2);
    let game = h.state().chess.board().game();
    assert_eq!(game.san(game.current()), "e4");
    h.get_by_label("Move list beside the page").click();
    h.run_steps(3);
    assert!(!h.state().chess_moves_docked());
    assert_eq!(h.get_all_by_label("Moves").count(), 1);
    assert!(under_board(&h), "back under the board");
    // The command opens it again where it was; Read mode keeps the side.
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.move_list"));
    h.run_steps(3);
    let page = h.state().views[0].page_screen_rect(0).expect("page 1 on screen");
    assert!(h.get_by_label("Moves").rect().max.x <= page.min.x);
    h.state_mut().mode = pdfcraft_ui_egui::Mode::Read;
    h.run_steps(4);
    let page = h.state().views[0].page_screen_rect(0).expect("page 1 on screen");
    assert_eq!(h.get_all_by_label("Moves").count(), 1);
    assert!(h.get_by_label("Moves").rect().max.x <= page.min.x, "Read mode: on the left too");
}

/// Plan HC11: Page Down and Page Up, and the buttons beside the move arrows, go from variation
/// to variation in reading order; at either end the button is off and the key does nothing.
#[test]
fn page_keys_and_buttons_walk_the_variations() {
    use egui::{Key, Modifiers};
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, FORKS, &[]);
    click_board_title(&mut h);
    // FORKS: 1. e4 e5 (1... c5 2. Nf3 (2. c3) d6) 2. Nf3
    host_key(&mut h, Modifiers::NONE, Key::PageDown);
    assert_eq!(shown(&h), "c5");
    host_key(&mut h, Modifiers::NONE, Key::PageDown);
    assert_eq!(shown(&h), "c3");
    host_key(&mut h, Modifiers::NONE, Key::PageDown);
    assert_eq!(shown(&h), "c3", "the last variation: nowhere further");
    assert!(h.get_by_label("Next variation (Page Down)").accesskit_node().is_disabled());
    h.get_by_label("Previous variation (Page Up)").click();
    h.run_steps(2);
    assert_eq!(shown(&h), "c5");
    host_key(&mut h, Modifiers::NONE, Key::PageUp);
    assert_eq!(shown(&h), "c5", "the first variation");
    assert!(h.get_by_label("Previous variation (Page Up)").accesskit_node().is_disabled());
}

/// Plan A8 P1b: every button of the chess panels has a name the interface fonts can draw (no
/// loose ⏮ ◀ ▶ ✕ characters that show as boxes), with a game on the board and the editor open.
#[test]
fn no_chess_button_has_a_name_the_fonts_cannot_draw() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, FORKS, &[0, 1, 0]);
    h.run_steps(3);
    let font = egui::FontId::proportional(13.0);
    let names: Vec<String> = h.get_all_by_role(egui::accesskit::Role::Button).filter_map(|n| n.accesskit_node().label()).collect();
    assert!(names.iter().any(|n| n == "Previous move (Left arrow)"), "{names:?}");
    let missing: Vec<&String> = names.iter().filter(|n| !h.ctx.fonts_mut(|f| f.has_glyphs(&font, n))).collect();
    assert!(missing.is_empty(), "buttons the fonts cannot draw: {missing:?}");
}

// ─── The Diagram tab and its corrections (plan A8, P3b2) ──────────────────────────────────────

/// An empty folder for one test's diagram corrections.
fn corrections_dir(test: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pdfcraft-ui-corrections-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// The corrections files kept in `dir`.
fn correction_files(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .map(|d| d.flatten().filter_map(|e| e.file_name().to_str().map(str::to_owned)).filter(|n| n.ends_with(".json")).collect())
        .unwrap_or_default()
}

/// What the user did with diagram `index` of page 1, as the list and the page marks show it.
fn kind(h: &Harness<'static, PdfCraftApp>, index: usize) -> Option<String> {
    h.state().chess.results().and_then(|r| r.kind(0, index)).map(|k| format!("{k:?}"))
}

/// Plan A9-I4 (finding A5-05): a diagram's row, its menu and the board take the position it
/// shows from the engine's one rule for corrections, never a rule of their own. The drawn board no
/// model read, once corrected, can go on the board (its menu's Open on the board was off: no
/// reading), and Open in lichess links to the correction, not to the reading.
#[test]
fn a_corrected_diagram_opens_and_links_with_its_correction() {
    let dir = corrections_dir("effective");
    let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), Some(dir.clone()));
    scan_and_edit_second(&mut h);
    h.get_by_label("Confirm and next").click();
    h.run_steps(3);
    assert_eq!(kind(&h, 1).as_deref(), Some("Corrected"));
    // Another diagram in the editor, so the board takes the row's position, not the editor's.
    to_list(&mut h);
    h.get_all_by_label_contains("Diagram 1 · ").next().unwrap().click();
    h.run_steps(3);
    to_list(&mut h);
    row_menu(&mut h, "Diagram 2 · ");
    let lichess = h.get_by_label("Open in lichess");
    assert!(!lichess.accesskit_node().is_disabled(), "the corrected diagram links");
    lichess.click();
    let url = crate::support::step_collecting_urls(&mut h, 3).pop().unwrap_or_default();
    assert!(url.contains("4k3/8/8/8/8/8/8/R3K3"), "the correction's position: {url}");
    row_menu(&mut h, "Diagram 2 · ");
    let open = h.get_by_label("Open on the board");
    assert!(!open.accesskit_node().is_disabled(), "a diagram not read but corrected opens on the board");
    open.click();
    h.run_steps(3);
    assert!(h.state().chess.board().game().start_fen().starts_with("4k3/8/8/8/8/8/8/R3K3"), "{}", h.state().chess.board().game().start_fen());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A9-I4 (finding A5-04): "Diagram N" in the Text tab waits for its page's scan when the list
/// doesn't hold it: with the scan on a worker, as in the app, the first click opens the editor on
/// it (it used to pick the diagram before the scan was in, which did nothing). The text's page,
/// not the view's, is a unit test (`chess_ui::pick_tests`).
#[test]
fn a_diagram_of_the_text_tab_opens_once_its_page_is_scanned() {
    // Four blank pages, the boards (page 5), five blank pages.
    let mut s = pdfcraft_engine::Session::new();
    let id = s.open("boards.pdf", None, std::sync::Arc::new(boards()), None).unwrap();
    for at in [0, 0, 0, 0, 5, 5, 5, 5, 5] {
        s.apply(id, pdfcraft_engine::Edit::InsertBlankPage { at, width: 600.0, height: 800.0 }).unwrap();
    }
    let bytes = s.save_bytes(id).unwrap().to_vec();
    let mut h = harness_on(bytes, 0.25);
    h.state_mut().views[0].go_to_page(4);
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(3);
    h.get_by_label("Text").click();
    h.run_steps(4);
    assert!(h.state().chess.results().is_none(), "nothing scanned yet");
    h.state_mut().run_inline = false;
    h.get_by_label("Diagram 1").click();
    h.run_steps(1);
    assert!(h.state().chess.run.as_ref().is_some_and(|run| run.wait(NET)), "the text's page is scanned on a worker, which ended");
    h.run_steps(3);
    let ed = h.state().chess.editor.as_ref().expect("the first click opened the editor");
    assert_eq!((ed.page, ed.index), (4, 0));
}

/// Plan A9-I4 (finding A5-17): Review now puts the list's chip back on All, so the Diagram tab
/// walks the diagrams to review, not the chip's.
#[test]
fn review_now_walks_the_diagrams_to_review() {
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    h.get_by_label_contains("Read (1)").click();
    h.run_steps(2);
    h.get_by_label("Review now").click();
    h.run_steps(3);
    let ed = h.state().chess.editor.as_ref().expect("the first to review opened");
    assert_eq!((ed.page, ed.index), (0, 1));
    assert!(h.get_all_by_label_contains("1 of 1 to review").next().is_some(), "the tab walks the diagrams to review");
}

/// Plan A9-N4 (the Diagram tab's line): a diagram whose caption asks a mate says what the solver
/// found under its board, while the board shows the position solved.
#[test]
fn the_diagram_tab_says_the_mate_the_caption_asks() {
    let mut h = harness_on(captioned_board("6k1/5ppp/8/8/8/8/8/3R2K1", "Mate in 1"), 0.25);
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    h.get_all_by_label_contains("Diagram 1 · ").next().expect("listed").click();
    h.run_steps(3);
    h.get_by_label("Mate in 1: 1.Rd8#! (unique)");
    // Another position on the board: the line is not about it.
    h.state_mut().chess.editor.as_mut().unwrap().position = pdfcraft_engine::chess::pdfcraft_chess::fen::parse(EDITED).unwrap();
    h.run_steps(2);
    assert!(h.query_by_label("Mate in 1: 1.Rd8#! (unique)").is_none());
}

/// Picking a diagram opens the Diagram tab beside the Inspector, the list still in sight;
/// Confirm keeps the edited position as a correction on disk, the diagram is Corrected in the list
/// and off the review queue, and the readings the session gives (the Text tab, exports, links)
/// take it. Opened again, the document finds it and the tab shows the kept position.
#[test]
fn confirming_keeps_the_correction_and_it_comes_back_when_reopened() {
    let dir = corrections_dir("confirm");
    {
        let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), Some(dir.clone()));
        scan_and_edit_second(&mut h);
        assert!(h.state().chess_diagram_shown(), "the Diagram tab opened");
        let queue = h.state().chess.results().unwrap().review_queue();
        assert!(!queue.is_empty(), "with no piece model the drawn board goes to review");
        h.get_by_label("Confirm and next").click();
        h.run_steps(3);
        assert_eq!(kind(&h, 1).as_deref(), Some("Corrected"));
        // It was the only one to review: the review is done (plan A8, P4).
        assert_eq!(h.state().said(), Some("Review done: 1 of 1 checked · Diagram 2, page 1: Corrected"));
        assert!(h.state().chess.results().unwrap().review_queue().is_empty(), "off the review queue");
        to_list(&mut h);
        h.get_by_label("Diagram 2 · Corrected");
        assert_eq!(correction_files(&dir).len(), 1, "kept on disk");
        let id = h.state().active_ids().unwrap().1;
        let settings = pdfcraft_engine::chess::ChessScanSettings::default();
        let corrected = h.state_mut().session.chess_scan_corrected(id, &[0], &settings).unwrap();
        assert_eq!(corrected.applied.iter().map(|a| (a.index, a.fen.as_str())).collect::<Vec<_>>(), vec![(1, EDITED)], "the session reads it");
    }
    let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), Some(dir.clone()));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    assert_eq!(kind(&h, 1).as_deref(), Some("Corrected"), "found again");
    h.get_by_label_contains("Diagram 2 · ").click();
    h.run_steps(3);
    assert_eq!(h.state().chess.editor.as_ref().map(|e| e.fen()).as_deref(), Some(EDITED), "the tab shows the kept position");
    // Forgotten: the reading is back, and so is the diagram in the review queue.
    h.get_by_label("More actions").click();
    h.run_steps(2);
    h.get_by_label("Forget the correction").click();
    h.run_steps(3);
    assert_eq!(kind(&h, 1), None);
    assert_eq!(h.state().chess.results().unwrap().review_queue(), vec![pdfcraft_engine::chess::DiagramAt::new(0, 1)]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The boards, encrypted, their permissions allowing printing and copying (plan A9-I1c).
fn encrypted_boards() -> Vec<u8> {
    let mut doc = pdfcraft_cos::Document::open(std::sync::Arc::new(boards())).unwrap();
    doc.set_encryption(&pdfcraft_cos::NewEncryption {
        algorithm: pdfcraft_cos::Algorithm::Aes256,
        user_password: "",
        owner_password: "owner",
        // Print and copy.
        permissions: 0b1_0100,
        encrypt_metadata: true,
        seed: [5; 32],
    })
    .unwrap();
    pdfcraft_cos::write_full(&doc, &Default::default()).unwrap()
}

/// Plan A9-I1c (§2.3, `persist_policy` = Ask): an encrypted document's chess is written only once
/// the user says so. A correction confirmed is Corrected for the session, and nothing is on disk;
/// the app asks once, in a dialog. Keep them writes what waited; Don't keep writes nothing, then
/// or after another correction, while the session keeps working with them in memory. The book's
/// PGN follows the same answer without asking again.
#[test]
fn an_encrypted_documents_correction_is_written_only_once_the_user_says_so() {
    const ASKED: &str = "Keep your chess work on this protected document?";
    for keep in [true, false] {
        let dir = corrections_dir(if keep { "encrypted-yes" } else { "encrypted-no" });
        let (fixes, pgns) = (dir.join("corrections"), dir.join("reference"));
        let mut h = harness_with(encrypted_boards(), 0.25, egui::vec2(1400.0, 1000.0), Some(fixes.clone()));
        h.state_mut().chess.book_pgns.use_folder(pgns.clone());
        scan_and_edit_second(&mut h);
        h.get_by_label("Confirm and next").click();
        h.run_steps(3);
        assert_eq!(kind(&h, 1).as_deref(), Some("Corrected"), "the session keeps it");
        assert!(correction_files(&fixes).is_empty(), "nothing written before the answer");
        h.get_by_label(ASKED);
        h.get_by_label(if keep { "Keep them" } else { "Don't keep" }).click();
        h.run_steps(3);
        assert!(h.query_by_label(ASKED).is_none(), "the dialog closed");
        assert_eq!(correction_files(&fixes).len(), usize::from(keep), "written once the user says so");
        // Another correction (the page checked: diagram 1, read with confidence) and the book's PGN:
        // the same answer, never asked again.
        assert_eq!(h.state_mut().verify_chess_page(0), 1);
        let id = h.state().active_ids().unwrap().1;
        h.state_mut().set_book_pgn(id, "book.pgn", b"[Event \"A\"]\n\n1. e4 e5 2. Nf3 *\n");
        h.run_steps(3);
        assert!(h.query_by_label(ASKED).is_none(), "asked once");
        assert_eq!(kind(&h, 0).as_deref(), Some("Verified"));
        assert_eq!(kind(&h, 1).as_deref(), Some("Corrected"));
        assert!(h.state_mut().book_pgn_summary(id).is_some(), "the session holds the PGN");
        assert_eq!(correction_files(&fixes).len(), usize::from(keep));
        assert_eq!(correction_files(&pgns).len(), usize::from(keep));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Plan A9-I1a (findings A6-01, A5-10): each open document keeps its own chess view. Detecting
/// in book B never empties book A's list: back in A, the panel lists A's diagrams, the export asks
/// about A's diagrams to review, and the book cipher A's reading taught is still A's after B's.
#[test]
fn each_document_keeps_its_own_diagrams_and_cipher() {
    let dir = corrections_dir("two-books");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness_with(boards(), 0.25, egui::vec2(1366.0, 768.0), Some(dir.join("store")));
    h.state_mut().open_bytes(&egui::Context::default(), "b.pdf", None, boards_with("1.e4 e5 2.Nf3")).unwrap();
    h.run_steps(3);
    let (a, b) = (h.state().views[0].id, h.state().views[1].id);
    let count = |h: &Harness<'static, PdfCraftApp>, id| h.state().chess.results_of(id).map(|r| r.count());
    for (i, id) in [(0, a), (1, b)] {
        h.state_mut().active = Some(i);
        h.run_steps(2);
        assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
        h.run_steps(3);
        h.state_mut().read_chess_text(0, false);
        h.run_steps(3);
        assert_eq!(count(&h, id), Some(2), "document {i} detected");
        assert!(h.state().session.chess_cipher(id).is_some(), "document {i} read");
    }
    h.state_mut().active = Some(0);
    h.run_steps(3);
    assert_eq!(count(&h, a), Some(2), "A's list stays after detecting in B");
    h.get_by_label_contains("Diagram 2 · ");
    assert!(h.state().session.chess_cipher(a).is_some(), "A's book cipher stays after reading B");
    // With PDFCRAFT_CHESS_SHOTS set, a picture of the window back on A, at 1366 x 768.
    shot(&mut h, "i1a-back-to-a.png");
    let to_review = h.state().chess.results_of(a).map_or(0, |r| r.review_queue().len());
    assert!(to_review > 0, "the drawn board is to review");
    crate::support::answer_saves(Some(dir.join("a.pgn").to_string_lossy().into_owned()));
    h.state_mut().open_chess_export();
    h.run_steps(2);
    h.get_by_label(&format!("Diagrams not checked yet: {to_review}"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A9-I1b (§2.7): each open document's book PGN lives in the engine's session, with its
/// decisions: keeping B's never takes A's, the Text tab of A still reads A's, and closing B
/// forgets B's. The app keeps no PGN of its own.
#[test]
fn each_documents_book_pgn_lives_in_the_session() {
    let dir = corrections_dir("pgn-session");
    let mut h = book_pgn_harness("a.pdf", None, chapter(), dir.clone());
    let a = h.state().views[0].id;
    h.state_mut().set_book_pgn(a, "a.pgn", RUY_PGN.as_bytes());
    h.state_mut().open_bytes(&egui::Context::default(), "b.pdf", None, chapter_with("1.d4 d5 2.c4")).unwrap();
    h.run_steps(3);
    let b = h.state().views[1].id;
    h.state_mut().set_book_pgn(b, "b.pgn", b"[Event \"B\"]\n\n1. d4 d5 2. c4 *\n");
    let name = |h: &Harness<'static, PdfCraftApp>, id| h.state().session.chess_book_pgn(id).and_then(|p| p.name.clone());
    assert_eq!(name(&h, a).as_deref(), Some("a.pgn"), "A's PGN stays after B's was kept");
    assert_eq!(name(&h, b).as_deref(), Some("b.pgn"));
    h.state_mut().active = Some(0);
    h.run_steps(2);
    h.state_mut().read_chess_text(0, false);
    h.run_steps(4);
    assert!(!linked_moves(&h).is_empty(), "A's page reads linked to A's PGN");
    h.state_mut().request_close_tab(&egui::Context::default(), 1);
    h.run_steps(3);
    assert_eq!(h.state().views.len(), 1);
    assert_eq!(name(&h, b), None, "closing B forgets its PGN");
    assert_eq!(name(&h, a).as_deref(), Some("a.pgn"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A9-I1b (finding A4-15): the web's stored corrections that can't be read are never written
/// over. Until they are kept aside, at the next save, a confirmation is refused and said; the save
/// keeps the value under `…-v1.bad`; from then on the corrections are kept.
#[test]
fn unreadable_stored_corrections_are_kept_aside_never_written_over() {
    const KEY: &str = "pdfcraft-chess-corrections-v1";
    let mut h = harness();
    h.state_mut().chess.corrections.use_storage(Some("{trunc"));
    scan_and_edit_second(&mut h);
    assert!(!h.state_mut().confirm_chess_diagram(false), "not kept while the value is not kept aside");
    h.run_steps(2);
    assert_eq!(kind(&h, 1), None);
    let said = h.state().said().unwrap_or_default().to_owned();
    assert!(said.contains("couldn't be saved"), "{said}");
    let saved = h.state_mut().chess.corrections.storage_values(Some("{trunc"), |_| false);
    assert_eq!(saved.first(), Some(&(format!("{KEY}.bad"), "{trunc".to_owned())), "kept aside first: {saved:?}");
    assert!(saved.iter().all(|(k, v)| k != KEY || v != "{trunc"), "{saved:?}");
    assert!(h.state_mut().confirm_chess_diagram(false), "kept once the value is kept aside");
    h.run_steps(2);
    assert_eq!(kind(&h, 1).as_deref(), Some("Corrected"));
    let saved = h.state_mut().chess.corrections.storage_values(None, |_| false);
    assert!(saved.iter().any(|(k, v)| k == KEY && v.contains("pdfcraft-chess-corrections")), "{saved:?}");
}

/// Plan A9-T2b (finding R3-08): in a book whose page labels number its page 25, every place of
/// the chess panels says 25 for it, by the one rule the exports follow: the Diagrams list, the
/// Diagram tab, the Text tab, the classic editor and the name of a game opened from a diagram
/// (before, the last three said the page's index from 1).
#[test]
fn every_chess_place_says_the_page_as_the_book_numbers_it() {
    let pdf = boards_catalog("1.e4 e5 2.Nf3", "<< /Type /Catalog /Pages 2 0 R /PageLabels << /Nums [0 << /S /D /St 25 >>] >> >>");
    let mut h = harness_on(pdf, 0.25);
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    h.get_all_by_label_contains("Page 25").next().expect("the list's page");
    h.state_mut().edit_chess_diagram(0, 0, true);
    h.run_steps(3);
    h.get_all_by_label_contains("Page 25 · diagram 1 of 2").next().expect("the Diagram tab");
    h.state_mut().read_chess_text(0, false);
    h.run_steps(4);
    assert_eq!(h.state().chess.text().map(|t| t.label.as_str()), Some("25"), "the Text tab");
    h.state_mut().chess.classic_editor = true;
    h.run_steps(3);
    h.get_by_label_contains("Edit Diagram 1, page 25");
    h.state_mut().open_chess_board(0, 0);
    h.run_steps(3);
    let c = h.state().chess.games.collection();
    let names: Vec<String> = (0..c.len()).filter_map(|i| c.name_of(i)).collect();
    assert!(names.iter().any(|n| n == "Diagram 1, p. 25"), "the game's name: {names:?}");
}

/// Plan A9-I11a (A6-10, §2.8.1, WCAG 4.1.2 and 2.4.3): a chess dialog is a modal dialog named
/// by its title. It opens with the keyboard on its first control that changes nothing (the export
/// dialog's chosen format, not Export…), Esc closes it, and the keyboard goes back to the control
/// that had it.
#[test]
fn a_chess_dialog_is_named_takes_the_keyboard_and_gives_it_back() {
    use egui::accesskit::Role;
    let dir = corrections_dir("dialog-focus");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), Some(dir.join("store")));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    let to_review = h.state().chess.results().map_or(0, |r| r.review_queue().len());
    assert!(to_review > 0, "the drawn board is to review");
    h.get_by_label("Export book…").focus();
    h.run_steps(2);
    assert!(h.get_by_label("Export book…").is_focused());
    crate::support::answer_saves(Some(dir.join("book.pgn").to_string_lossy().into_owned()));
    h.state_mut().open_chess_export();
    h.run_steps(3);
    let dialog = h.get_by(|n| n.role() == Role::Dialog);
    assert_eq!(dialog.accesskit_node().label().as_deref(), Some("Export chess book"), "named by its title");
    assert!(dialog.accesskit_node().data().is_modal());
    assert!(h.get_by_label("PGN — games").is_focused(), "the keyboard on the first control that writes nothing");
    // With PDFCRAFT_CHESS_SHOTS set, a picture of the window with the question, at 1400 x 1000.
    shot(&mut h, "i11a-dialog.png");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.query_by(|n| n.role() == Role::Dialog).is_none(), "Esc closes it");
    assert!(!dir.join("book.pgn").exists(), "nothing written");
    assert!(h.get_by_label("Export book…").is_focused(), "the keyboard is back where it was");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A9-I11a (R5-08): the panel's menus are menus to assistive technology and their entries
/// menu items. (The export's choices of one among several, radio menu items before plan A9-X2,
/// are the export dialog's radio buttons and lists now.)
#[test]
fn the_chess_menus_are_menus_of_menu_items() {
    use egui::accesskit::Role;
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    h.get_by_label("Where to detect").click();
    h.run_steps(2);
    assert!(h.query_by(|n| n.role() == Role::Menu).is_some(), "the popup is a menu");
    for item in ["On this page", "In the whole book (1 page)"] {
        h.get_by_role_and_label(Role::MenuItem, item);
    }
    h.get_by_role_and_label(Role::MenuItem, "On this page").click();
    h.run_steps(2);
    assert!(h.query_by(|n| n.role() == Role::Menu).is_none(), "an item closes its menu");
    h.get_by_label("More chess actions").click();
    h.run_steps(2);
    assert!(h.query_by(|n| n.role() == Role::Menu).is_some(), "the popup is a menu");
    h.get_by_role_and_label(Role::MenuItem, "Chess models…");
}

/// Plan A9-I11a (A6-11, WCAG 4.1.2): every control that takes the keyboard in the window, with
/// the Chess panel open on the Diagrams tab and then on the Text tab, has a name, the page box of
/// the document bar among them; the editor's move number field has its label's.
#[test]
fn every_focusable_control_has_a_name() {
    let mut h = chapter_harness();
    // The Chess panel, from its header's left edge to the rail with the page box: the rest
    // of the window is not the chess panel's.
    let panel_left = h.get_by_label("Detect diagrams").rect().min.x - 16.0;
    let bar = h.get_by(|n| n.role() == egui::accesskit::Role::TextInput && n.label().as_deref() == Some("Current page")).rect();
    let nameless = |h: &Harness<'static, PdfCraftApp>| -> Vec<String> {
        // A label's text is its name (a move of the Text tab).
        let named = |n: &egui_kittest::kittest::AccessKitNode<'_>| {
            n.label().is_some_and(|l| !l.trim().is_empty())
                || (n.role() == egui::accesskit::Role::Label && n.value().is_some_and(|v| !v.trim().is_empty()))
        };
        h.query_all_by(move |n| n.data().supports_action(egui::accesskit::Action::Focus) && !named(n))
            .filter(|n| {
                let r = n.rect();
                r.min.x >= panel_left && r.max.x <= bar.min.x
            })
            .map(|n| format!("{:?} {:?} {:?}", n.accesskit_node().role(), n.accesskit_node().value(), n.rect()))
            .collect()
    };
    assert_eq!(nameless(&h), Vec::<String>::new(), "the Diagrams tab");
    h.get_by_label("Text").click();
    h.run_steps(4);
    assert_eq!(nameless(&h), Vec::<String>::new(), "the Text tab");
    // Its menu (plan A9-I9): the book's origin is there (a submenu: its name ends in its arrow).
    text_menu(&mut h);
    h.get_by_label_contains("Book origin");
}

// ─── Plan A9-I11b: the Chess column's tabs, master-detail and focus ─────────────────────────

/// The focus rings the last frame painted (plan A9-I11b): each rectangle stroked 2 pt or more in
/// the accent colour (whose contrast `theme`'s tests hold at 3:1 on every surface), with the clip
/// it was painted in.
fn focus_rings(h: &Harness<'static, PdfCraftApp>) -> Vec<(egui::Rect, egui::Rect)> {
    fn walk(shape: &egui::Shape, clip: egui::Rect, accent: egui::Color32, out: &mut Vec<(egui::Rect, egui::Rect)>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, clip, accent, out)),
            egui::Shape::Rect(r) if r.stroke.width >= 2.0 && r.stroke.color == accent => out.push((r.rect, clip)),
            _ => {}
        }
    }
    let accent = pdfcraft_ui_egui::theme::Tokens::get(&h.ctx).accent;
    let mut out = Vec::new();
    for c in &h.output().shapes {
        walk(&c.shape, c.clip_rect, accent, &mut out);
    }
    out
}

/// Plan A9-I11b: Tab from the first control of the Chess column through every control in it
/// (above its foot or below it, scrolled out of sight), until the keyboard leaves it or comes back
/// to a control it reached. What is wrong at a stop (no name, WCAG 4.1.2; no ring of 2 pt in the
/// accent colour around it, 2.4.7; not wholly in sight, in the column and inside the ring's clip,
/// 2.4.11), and the names of the stops, in order. On a grid the keyboard is on its cursor's square
/// (its active descendant), and the ring is that square's.
fn tab_through(h: &mut Harness<'static, PdfCraftApp>, what: &str) -> (Vec<String>, Vec<String>) {
    use egui::accesskit::Action;
    // The column, its tabs at its top.
    let region = chess_column(h);
    // And what scrolls under its foot.
    let band = egui::Rect::from_x_y_ranges(region.x_range(), egui::Rangef::new(region.min.y, f32::INFINITY));
    let first = h
        .query_all_by(|n| n.data().supports_action(Action::Focus))
        // The grip at the column's edge is the workspace's.
        .filter(|n| region.contains(n.rect().center()) && n.accesskit_node().role() != egui::accesskit::Role::Splitter)
        .min_by(|a, b| (a.rect().min.y, a.rect().min.x).partial_cmp(&(b.rect().min.y, b.rect().min.x)).unwrap_or(std::cmp::Ordering::Equal))
        .unwrap_or_else(|| panic!("{what}: a control in {region:?}"));
    first.focus();
    h.run_steps(2);
    let (mut seen, mut names, mut wrong) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..400 {
        let Some(node) = h.query_by(|n| n.is_focused()) else {
            wrong.push(format!("{what}: the keyboard went nowhere after {:?}", names.last()));
            break;
        };
        let (id, rect, role) = (node.accesskit_node().id(), node.rect(), node.accesskit_node().role());
        if !band.contains(rect.center()) || seen.contains(&id) {
            break;
        }
        seen.push(id);
        let name = node
            .accesskit_node()
            .label()
            .filter(|l| !l.trim().is_empty())
            .or_else(|| node.accesskit_node().value().filter(|v| !v.trim().is_empty()))
            .unwrap_or_default();
        if name.is_empty() {
            wrong.push(format!("{what}: a {role:?} at {rect:?} has no name"));
        }
        let around = |ring: &egui::Rect| ring.expand(1.0).contains_rect(rect.shrink(1.0)) && rect.expand(8.0).contains_rect(*ring);
        let rings = focus_rings(h);
        if !rings.iter().any(|(ring, _)| around(ring)) {
            wrong.push(format!("{what}: {name:?} ({role:?} at {rect:?}) has no focus ring"));
        } else if !region.contains_rect(rect.shrink(1.0)) || !rings.iter().any(|(ring, clip)| around(ring) && clip.contains_rect(rect.shrink(1.0))) {
            wrong.push(format!("{what}: {name:?} ({role:?} at {rect:?}) is not wholly in sight"));
        }
        names.push(name);
        h.key_press(egui::Key::Tab);
        h.run_steps(2);
    }
    (names, wrong)
}

/// The harness on [`chapter_with`]`(moves)` at `size`, its Chess column open (plan A9-I11b).
fn chapter_column(moves: &str, size: egui::Vec2) -> Harness<'static, PdfCraftApp> {
    no_piece_model();
    let bytes = chapter_with(moves);
    let mut h = Harness::builder().with_size(size).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::support::inline_chess_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.open_bytes(&egui::Context::default(), "chapter.pdf", None, bytes).unwrap();
        app
    });
    h.run_steps(4);
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(3);
    h
}

/// Plan A9-I11b (§2.8.1, WCAG 2.4.3, 2.4.7, 4.1.2; finding A6-20): at 1366 × 768, with the window
/// in use, Tab goes through every control of the Chess column on each of its tabs and through a
/// diagram's editor in the list's place: each has a name and a ring of 2 pt in the accent colour,
/// in sight. Before, a stock button, field or list took the keyboard with egui's 1 pt outline only.
#[test]
fn tab_goes_through_the_chess_column_with_a_ring_on_every_control() {
    let mut h = chapter_column("1.e4 e5 2.Nf3 Nc6 3.Bb5 a6", egui::vec2(1366.0, 768.0));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(4);
    to_list(&mut h);
    let mut wrong = Vec::new();
    let (diagrams, w) = tab_through(&mut h, "Diagrams");
    wrong.extend(w);
    for name in ["Diagrams", "Text", "Board", "Detect diagrams"] {
        if !diagrams.iter().any(|n| n == name) {
            wrong.push(format!("Tab reaches {name}: {diagrams:?}"));
        }
    }
    assert!(diagrams.iter().any(|n| n.starts_with("Diagram 1 · ")), "and the list's row: {diagrams:?}");
    // A diagram's editor in the list's place.
    h.get_by_label_contains("Diagram 1 · ").click();
    h.run_steps(4);
    assert!(h.state().chess_diagram_shown());
    let (editor, w) = tab_through(&mut h, "the diagram's editor");
    wrong.extend(w);
    // The board takes the keyboard on its cursor's square (the grid's active descendant).
    assert!(editor.iter().any(|n| n == "Back to Diagrams") && editor.iter().any(|n| n.starts_with("a8, ")), "{editor:?}");
    // With PDFCRAFT_CHESS_SHOTS set, a picture of the ring on a stock button, at 1366 × 768.
    h.get_by_label("Details").focus();
    h.run_steps(2);
    shot(&mut h, "i11b-editor-ring.png");
    h.get_by_label("Back to Diagrams").click();
    h.run_steps(3);
    for tab in ["Text", "Board"] {
        column_tab(&mut h, tab);
        h.run_steps(4);
        let (names, w) = tab_through(&mut h, tab);
        wrong.extend(w);
        assert!(names.len() > 3, "{tab}: {names:?}");
    }
    assert_eq!(wrong, Vec::<String>::new());
}

/// Plan A9-I11b (WCAG 2.4.11, focus not obscured): a move of the Text tab below the fold, reached
/// with Tab, scrolls into sight. Before, egui moved the keyboard there and left the tab where it
/// was, the move and its ring out of sight under the column's foot.
#[test]
fn tab_brings_a_move_below_the_fold_into_sight() {
    let moves: Vec<String> = (1..=150).map(|n| if n % 2 == 1 { format!("{n}.Nf3 Nf6") } else { format!("{n}.Ng1 Ng8") }).collect();
    let mut h = chapter_column(&moves.join(" "), egui::vec2(1366.0, 768.0));
    column_tab(&mut h, "Text");
    h.run_steps(4);
    let column = chess_column(&h);
    let below = h.query_all_by(|n| n.data().supports_action(egui::accesskit::Action::Focus)).filter(|n| n.rect().min.y > column.max.y).count();
    let ys: Vec<(String, f32)> = h
        .query_all_by(|n| n.data().supports_action(egui::accesskit::Action::Focus))
        .filter(|n| column.x_range().contains(n.rect().center().x))
        .map(|n| (n.accesskit_node().label().unwrap_or_default(), n.rect().max.y))
        .collect();
    assert!(below > 10, "the text runs past the column's foot: {below} moves below it; {column:?} {ys:?}");
    let (names, wrong) = tab_through(&mut h, "Text");
    assert!(names.len() >= 300, "every move: {}", names.len());
    assert_eq!(wrong, Vec::<String>::new());
}

/// Plan A9-I11b (§2.8.1, WCAG 1.3.1 and 4.1.2): the Chess column's tabs are a tab list named
/// Chess, each tab with its place among the three and the chosen one selected, over the panel of
/// the tab shown, which they name. Before, the three tabs had no list and the panel no role.
#[test]
fn the_chess_columns_tabs_are_a_tab_list_over_their_panel() {
    /// The panel of the column's tabs: the one inside the dock's own, which is the Chess tab's.
    fn column_panel<'a>(h: &'a Harness<'static, PdfCraftApp>) -> egui_kittest::Node<'a> {
        h.get_by(|n| n.role() == egui::accesskit::Role::TabPanel && n.label().is_none_or(|l| l != "Chess"))
    }
    use egui::accesskit::Role;
    let mut h = harness_sized(boards(), egui::vec2(1366.0, 768.0));
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(3);
    let names = ["Diagrams", "Text", "Board"];
    for (i, name) in names.iter().enumerate() {
        let tab = h.get_by(|n| n.role() == Role::Tab && n.label().is_some_and(|l| l == *name));
        let node = tab.accesskit_node();
        let list = node.parent().expect("the tab has a parent");
        assert_eq!((list.role(), list.label().as_deref()), (Role::TabList, Some("Chess")), "{name}'s parent");
        assert_eq!((node.data().position_in_set(), node.data().size_of_set()), (Some(i + 1), Some(3)), "{name}");
        assert_eq!(node.is_selected(), Some(i == 0), "{name}");
    }
    let panel = column_panel(&h);
    assert_eq!(panel.accesskit_node().label().as_deref(), Some("Diagrams"), "named by the tab shown");
    panel.get_by_label("Detect diagrams");
    column_tab(&mut h, "Text");
    h.run_steps(3);
    let panel = column_panel(&h);
    assert_eq!(panel.accesskit_node().label().as_deref(), Some("Text"));
    panel.get_by_label("Read with OCR");
    column_tab(&mut h, "Board");
    h.run_steps(3);
    assert_eq!(column_panel(&h).accesskit_node().label().as_deref(), Some("Board"));
}

/// Plan A9-I11b (§2.8.1, master-detail): with the keyboard only, Enter on a row of the list opens
/// the diagram's editor with the keyboard on its board; Esc goes back to the list, the keyboard on
/// the row it came from.
#[test]
fn the_keyboard_opens_a_diagram_on_its_board_and_comes_back_to_its_row() {
    let mut h = harness_sized(boards(), egui::vec2(1366.0, 768.0));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(4);
    h.get_by_label_contains("Diagram 2 · ").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!(h.state().chess_diagram_shown(), "Enter opens the editor in the list's place");
    // On the board's cursor square, the grid's active descendant: the grid is above it.
    let focused = h.query_by(|n| n.is_focused()).expect("the keyboard is somewhere");
    let grid = std::iter::successors(focused.accesskit_node().parent(), |n| n.parent()).take(4).find(|n| n.role() == egui::accesskit::Role::Grid);
    let on = grid.and_then(|g| g.label());
    assert!(on.as_deref().is_some_and(|l| l.starts_with("Diagram board, page 1, diagram 2")), "the keyboard on its board: {on:?}");
    host_key(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
    assert!(!h.state().chess_diagram_shown(), "Esc: the list again");
    assert!(h.get_by_label_contains("Diagram 2 · ").is_focused(), "the keyboard on the row it came from");
}

/// Plan A9-I11b (§2.8.1): the Tools panel collapsed for the Chess column, at 1366 × 768, never
/// leaves the keyboard on a control that is gone: from the Tools it goes to the column's tab
/// shown. Before, egui dropped it, and Tab started again from the window's top.
#[test]
fn collapsing_the_tools_takes_the_keyboard_to_the_chess_column() {
    let mut h = harness_sized(boards(), egui::vec2(1366.0, 768.0));
    assert!(h.state().left_open(), "the Tools panel shows");
    // Left of the page, under the window's top bar: the lowest control there is in the panel's
    // body (its docking tab is at its top).
    let page = h.state().views[0].viewport_rect();
    let tools = egui::Rect::from_min_max(egui::pos2(0.0, page.min.y), egui::pos2(page.min.x, page.max.y));
    h.query_all_by(|n| n.data().supports_action(egui::accesskit::Action::Focus))
        .filter(|n| tools.contains_rect(n.rect()))
        .max_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("a control in the Tools panel")
        .focus();
    h.run_steps(2);
    assert!(h.query_by(|n| n.is_focused()).is_some_and(|n| tools.contains_rect(n.rect())), "the keyboard in the Tools");
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(4);
    assert!(!h.state().left_open(), "the Tools panel collapsed");
    let focused = h.query_by(|n| n.is_focused()).map(|n| (n.accesskit_node().role(), n.accesskit_node().label()));
    assert_eq!(focused, Some((egui::accesskit::Role::Tab, Some("Diagrams".to_owned()))), "the keyboard on the column's tab shown");
}

/// Plan A9-G2b (R3-06, R8-04): the marks are the engine's one rule, the rule the exports apply,
/// taken from the session's copy of the corrections. Here the first diagram's box is laid over the
/// second's, as two detectors' boxes of one board would be if they were not merged: a correction
/// of the second overlaps both. The exports give it the second diagram only, and only that one is
/// marked Corrected. Before, the app asked `find` of each diagram, and both were.
#[test]
fn a_correction_marks_the_one_diagram_the_exports_give_it() {
    use pdfcraft_engine::chess::pdfcraft_chessvision::coords::PageRect;
    let dir = corrections_dir("one-rule");
    let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), Some(dir.clone()));
    scan_and_edit_second(&mut h);
    {
        let results = h.state_mut().chess.results_mut().unwrap();
        let mut page = (*results.pages[0]).clone();
        let second = page.diagrams[1].candidate.bbox_user;
        let over = PageRect::new(second.x0 + 8.0, second.y0, second.x1 + 8.0, second.y1);
        page.diagrams[0].candidate.bbox_user = over;
        if let Some(first) = page.readings.as_mut().and_then(|r| r.get_mut(0)) {
            first.bbox_user = over;
        }
        results.pages[0] = Arc::new(page);
    }
    h.get_by_label("Confirm and next").click();
    h.run_steps(3);
    let id = h.state().active_ids().unwrap().1;
    let fingerprints = h.state_mut().session.chess_fingerprints(id).unwrap();
    let file = h.state().session.chess_corrections(id).expect("the session holds the correction");
    let pages = h.state().chess.results().unwrap().pages.clone();
    let applied = pdfcraft_engine::chess::corrections::apply(&pages, &file, fingerprints.as_ref()).applied;
    assert_eq!(applied.iter().map(|a| (a.page, a.index)).collect::<Vec<_>>(), vec![(0, 1)], "the exports correct the second diagram");
    assert_eq!(kind(&h, 1).as_deref(), Some("Corrected"));
    assert_eq!(kind(&h, 0), None, "the first diagram keeps its reading: the correction is not its own");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A8, P6: docked, the board panel is named by its workspace tab alone; the chess panel's
/// tabs switch as before. Who moves is said in the board's header; choosing it is the set-up's
/// (plan A9-I0b, §2.8.1, finding A6-24: it showed, disabled, over a game with moves).
#[test]
fn the_panel_board_is_named_once_and_says_who_moves() {
    use egui::accesskit::Role;
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    // The chess panel's tabs, in the workspace's style, switch as before.
    h.get_by_label("Text").click();
    h.run_steps(3);
    h.get_by_label("Diagrams").click();
    h.run_steps(3);
    h.get_by_label_contains("Diagram 1 · ");
    h.state_mut().show_chess_board();
    h.run_steps(4);
    assert_eq!(h.query_all_by_label("Chess board").count(), 0, "the column's Board tab names it (plan A9-I0a)");
    assert_eq!(h.query_all_by_role_and_label(Role::RadioButton, "Black").count(), 0, "no choice of who moves in Navigate");
    assert_eq!(h.get_by_label("White to move").accesskit_node().role(), Role::Label, "the header says it");
    // The set-up chooses it.
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.tool.setup"));
    h.run_steps(2);
    assert_eq!(h.query_all_by_role_and_label(Role::RadioButton, "Black").count(), 1, "the set-up's who moves");
}

/// Plan A8, P5 (finding X4), as plan A9-I0a has it: no offer to collapse the tools panel any
/// more; a chess surface opening in a window under 1,920 pt collapses it, once a session, with a
/// notice whose Undo brings it back, and a wide window leaves it.
#[test]
fn the_tools_panel_collapses_once_for_the_chess_column() {
    let mut h = harness_with(boards(), 0.25, egui::vec2(1366.0, 900.0), None);
    assert!(h.state().left_open());
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.panel"));
    h.run_steps(3);
    assert!(!h.state().left_open(), "the tools panel is collapsed");
    assert!(h.query_by_label("More room for the page: collapse the tools panel?").is_none(), "no offer");
    h.get_by_label("Tools panel collapsed");
    let mut h = harness_with(boards(), 0.25, egui::vec2(1960.0, 900.0), None);
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    assert!(h.state().left_open(), "a wide window keeps the tools");
}

/// Plan A8, P4: the Diagram tab walks what the Diagrams list's chip shows ("1 of 1 · Read"), its
/// arrows named for it, says so when it goes round from the end, and tells screen readers which
/// diagram opened by its page, as everywhere.
#[test]
fn the_diagram_tab_walks_what_the_lists_chip_shows() {
    let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), None);
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    assert_eq!(
        h.state().chess.results().unwrap().review_queue(),
        vec![pdfcraft_engine::chess::DiagramAt::new(0, 1)],
        "with no piece model the drawn board goes to review"
    );
    h.state_mut().edit_chess_diagram(0, 1, true);
    h.run_steps(3);
    h.get_by_label("1 of 1 to review");
    h.get_by_label("Page 1 · diagram 2 of 2, 1 of 1 to review");
    // The chip of the font diagram's state: the drawn board is not among them.
    to_list(&mut h);
    h.get_by_label("Read (1)").click();
    h.run_steps(2);
    // The editor again, on the drawn board the chip leaves out (plan A9-I0a: master-detail).
    h.state_mut().chess.diagram_open = true;
    h.run_steps(2);
    h.get_by_label("1 · Read");
    h.get_by_label("Next diagram (Page Down)").click();
    h.run_steps(3);
    assert_eq!(h.state().chess.editor.as_ref().map(|e| (e.page, e.index)), Some((0, 0)));
    h.get_by_label("1 of 1 · Read");
    assert_eq!(h.state().said(), Some("Back to the first diagram"), "past the end, round to the start, said");
    h.get_by_label("Page 1 · diagram 1 of 2, 1 of 1 · Read");
}

/// Plan A8, P4: opening a diagram on the board puts its page on the view's history, and the
/// board's link goes back to the diagram, with the Diagram tab.
#[test]
fn the_board_goes_back_to_its_diagram() {
    let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), None);
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    h.state_mut().edit_chess_diagram(0, 1, true);
    h.run_steps(3);
    assert!(!h.state_mut().views[0].view_history(false), "no history yet");
    h.get_by_label("Analyze on the board").click();
    h.run_steps(3);
    // Without an engine, Analyze asks how to get one (plan A8, P7): not now.
    if h.state().chess.study.assistant {
        in_card(&h, "chess-engine-assistant", "Not now").click();
        h.run_steps(2);
    }
    assert!(h.state_mut().views[0].view_history(false), "the diagram's page is a place to come back to");
    // The diagram closed, and its tab too.
    h.state_mut().chess.editor = None;
    if let Some(r) = h.state_mut().chess.results_mut() {
        r.selected = None;
    }
    h.state_mut().chess.diagram_open = false;
    h.run_steps(2);
    assert!(!h.state().chess_diagram_shown());
    // No button of the title covers the link (the panel is narrow: it goes under the title).
    let link = h.get_by_label("Back to diagram 2 (page 1)").rect();
    for name in ["Board theme", "Move list beside the page", "Analyze", "Stop the analysis"] {
        if let Some(button) = h.query_by_label(name) {
            assert!(!button.rect().intersects(link), "{name} {:?} over the link {link:?}", button.rect());
        }
    }
    h.get_by_label("Back to diagram 2 (page 1)").click();
    h.run_steps(3);
    assert_eq!(h.state().chess.editor.as_ref().map(|e| (e.page, e.index)), Some((0, 1)), "the diagram is open again");
    assert!(h.state().chess_diagram_shown(), "in the Chess column");
}

/// The font diagram confirmed as read is Verified; Ctrl+Enter over the tab confirms too; the
/// last way of confirming is the one in front next time.
#[test]
fn a_reading_confirmed_as_it_is_is_verified() {
    let dir = corrections_dir("verified");
    let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), Some(dir.clone()));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    h.get_by_label_contains("Diagram 1 · ").click();
    h.run_steps(3);
    assert_eq!(h.state().chess.editor.as_ref().map(|e| e.fen()).as_deref(), Some(START_FEN));
    h.get_by_label("More ways to confirm").click();
    h.run_steps(2);
    h.get_by_label("Only confirm").click();
    h.run_steps(3);
    assert_eq!(kind(&h, 0).as_deref(), Some("Verified"));
    assert!(h.state().chess.confirm_only, "remembered");
    // Kept as shown: Confirmed, greyed out until the position changes (plan A9-I15, R4-08).
    assert!(h.get_by_label("Confirmed").accesskit_node().is_disabled(), "nothing left to confirm");
    assert!(h.query_by_label("Only confirm").is_none());
    // Ctrl+Enter with the pointer over the tab: the drawn board, set and confirmed.
    to_list(&mut h);
    h.get_by_label_contains("Diagram 2 · ").click();
    h.run_steps(3);
    h.state_mut().chess.editor.as_mut().unwrap().position = pdfcraft_engine::chess::pdfcraft_chess::fen::parse(EDITED).unwrap();
    h.hover_at(h.get_by_label_contains("Diagram board, ").rect().center());
    h.run_steps(1);
    host_key(&mut h, egui::Modifiers::COMMAND, egui::Key::Enter);
    assert_eq!(kind(&h, 1).as_deref(), Some("Corrected"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Whether the Diagram tab's board has the keyboard: screen readers are on the square under its
/// cursor then (the board's active descendant).
#[track_caller]
fn board_focused(h: &Harness<'static, PdfCraftApp>) -> bool {
    let square = cursor_says(h);
    h.get_all_by_role(egui::accesskit::Role::GridCell).any(|n| n.accesskit_node().label().as_deref() == Some(square.as_str()) && n.is_focused())
}

/// The square under the board's cursor, as the board tells screen readers.
#[track_caller]
fn cursor_says(h: &Harness<'static, PdfCraftApp>) -> String {
    h.get_by_label_contains("Diagram board, ").value().unwrap_or_default()
}

/// The gestures a journey takes: each click and key the user makes, counted as it is made.
#[derive(Default)]
struct Gestures(usize);

impl Gestures {
    /// Click the node labelled `label`.
    #[track_caller]
    fn click(&mut self, h: &mut Harness<'static, PdfCraftApp>, label: &str) {
        h.get_by_label(label).click();
        h.run_steps(3);
        self.0 += 1;
    }

    /// Press `key` with `modifiers`, as the desktop app gets it.
    fn key(&mut self, h: &mut Harness<'static, PdfCraftApp>, modifiers: egui::Modifiers, key: egui::Key) {
        host_key(h, modifiers, key);
        self.0 += 1;
    }

    /// What was counted since the last call.
    fn take(&mut self) -> usize {
        std::mem::take(&mut self.0)
    }
}

/// Plan A8, P10 (§5, "medição das jornadas"): the review journeys a)–g), gesture by gesture, in
/// a 1366 × 768 window. A gesture is a click or a key the user makes, counted as the test makes
/// it; the edits of a correction are not counted, only what it takes around them. The table is
/// printed (`cargo test -p pdfcraft-ui-egui --test chess -- journeys --nocapture`) and each count
/// is held to the plan's target.
#[test]
fn the_review_journeys_take_the_gestures_the_plan_set() {
    use egui::{Key, Modifiers};
    let dir = corrections_dir("journeys");
    let mut h = harness_with(boards(), 0.25, egui::vec2(1366.0, 768.0), Some(dir.join("store")));
    let mut g = Gestures::default();
    let mut table = Vec::new();
    let mut journey = |name: &str, gestures: usize, target: usize| {
        table.push(format!("| {name} | {gestures} | {target} |"));
        assert!(gestures <= target, "{name}: {gestures} gestures, the plan's target is {target}");
    };
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.panel"));
    h.run_steps(2);

    // a) Detect, and see what to review: Detect diagrams, the summary, Review now.
    g.click(&mut h, "Detect diagrams");
    assert_eq!(
        h.state().chess.results().unwrap().review_queue(),
        vec![pdfcraft_engine::chess::DiagramAt::new(0, 1)],
        "with no piece model the drawn board goes to review"
    );
    assert_eq!(h.get_all_by_label("2 diagrams · 1 to review").count(), 2, "the panel's line and the notice");
    g.click(&mut h, "Review now");
    assert_eq!(h.state().chess.editor.as_ref().map(|e| (e.page, e.index)), Some((0, 1)));
    journey("a) Detect and see what to review", g.take(), 2);

    // b) and c) Correct and keep, in the review's sequence: the kings by the keyboard (the edits,
    // not counted), then one key confirms, which is all a right reading needs.
    for _ in 0..4 {
        host_key(&mut h, Modifiers::NONE, Key::ArrowRight);
    }
    host_key(&mut h, Modifiers::SHIFT, Key::K);
    for _ in 0..7 {
        host_key(&mut h, Modifiers::NONE, Key::ArrowDown);
    }
    host_key(&mut h, Modifiers::NONE, Key::K);
    g.key(&mut h, Modifiers::COMMAND, Key::Enter);
    assert_eq!(kind(&h, 1).as_deref(), Some("Corrected"));
    // In the tab and in a notice.
    assert!(h.get_all_by_label_contains("Review done: 1 of 1 checked").next().is_some());
    let confirm = g.take();
    // Opening the diagram (Review now, in a) and confirming it.
    journey("b) Correct and keep (besides the edits)", 1 + confirm, 2);
    journey("c) Review in sequence (per diagram, besides the edits)", confirm, 1);

    // d) Analyse with an engine: the Diagram tab's Analyze.
    let (engine, log) = fake_engine();
    h.state_mut().chess.study.use_engine(engine);
    h.state_mut().chess.study.analysis = false;
    g.click(&mut h, "Analyze on the board");
    let sent = format!("position fen {}", h.state().chess.board().game().fen());
    assert!(wait_for(&mut h, &log, |_| log.lock().unwrap().iter().any(|c| c == &sent)), "{:?}", log.lock().unwrap());
    journey("d) Analyse with an engine", g.take(), 1);

    // e) Back to the diagram from the board: its link.
    h.state_mut().chess.editor = None;
    h.run_steps(2);
    g.click(&mut h, "Back to diagram 2 (page 1)");
    assert_eq!(h.state().chess.editor.as_ref().map(|e| (e.page, e.index)), Some((0, 1)));
    journey("e) Back to the diagram", g.take(), 1);

    // f) Export with the origin: Export book…, Export… in its dialog (the PGN of games is the
    // format it opens on), and the file's name in the save dialog (given here, counted as one);
    // the window that says where has Open folder. The journey starts at the Diagrams panel, in
    // front again (the board came forward in d).
    let out = dir.join("book.pgn");
    crate::support::answer_saves(Some(out.to_string_lossy().into_owned()));
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(2);
    column_tab(&mut h, "Diagrams");
    to_list(&mut h);
    g.click(&mut h, "Export book…");
    g.click(&mut h, "Export…");
    h.run_steps(3);
    assert!(out.exists(), "written");
    let pgn = std::fs::read_to_string(&out).unwrap();
    assert!(pgn.contains("[PdfPage \"1\"]"), "{pgn}");
    h.get_by_label("Open folder");
    journey("f) Export with the origin (the file's name counted as one)", g.take() + 1, 3);
    h.state_mut().chess.export_done = None;
    h.run_steps(2);

    // g) The zoom and the printed page: in the rail, and the page one key away.
    let zoom = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Zoom").rect();
    let rail = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Current page").rect();
    assert!((zoom.center().x - rail.center().x).abs() < 4.0, "the zoom is in the rail, with the page: {zoom:?} {rail:?}");
    g.key(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::N);
    let focused = h.get_all_by_role(egui::accesskit::Role::TextInput).find(|n| n.is_focused()).map(|n| n.rect());
    assert!(focused.is_some_and(|r| rail.expand(2.0).contains_rect(r)), "Ctrl+Shift+N takes the keyboard to the page field: {focused:?}");
    journey("g) Find the zoom and go to a printed page", g.take(), 1);

    eprintln!("| Journey | Gestures | Target |\n|---|---|---|\n{}", table.join("\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Diagram tab by the keyboard alone (plan A8, P3c): the board has the keyboard when the
/// diagram opens and the tab says which one it is; the arrows move the cursor, the interface's
/// letters put the pieces (Shift: Black's) and Delete empties a square, each square named for
/// screen readers; the letters are no tool's shortcut there. Ctrl+Z and Ctrl+Shift+Z undo and
/// redo in the editor, Ctrl+Enter confirms and gives the keyboard back to the board, Esc gives it
/// to the diagram's row in the list, and Tab goes ⋯ → Confirm → ▾ in the footer.
#[test]
fn the_diagram_tab_corrects_and_confirms_by_the_keyboard_alone() {
    use egui::{Key, Modifiers};
    let dir = corrections_dir("keyboard");
    let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), Some(dir.clone()));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    assert_eq!(
        h.state().chess.results().unwrap().review_queue(),
        vec![pdfcraft_engine::chess::DiagramAt::new(0, 1)],
        "with no piece model the drawn board goes to review"
    );
    h.get_by_label_contains("Diagram 2 · ").click();
    h.run_steps(3);
    assert!(board_focused(&h), "the board has the keyboard when the diagram opens");
    h.get_by_label("Page 1 · diagram 2 of 2, 1 of 1 to review");
    assert_eq!(h.state().chess.editor.as_ref().map(|e| e.fen()).as_deref(), Some("8/8/8/8/8/8/8/8 w - - 0 1"), "not read: empty");
    assert_eq!(cursor_says(&h), "a8, empty", "the cursor starts at the top left");
    let tool = format!("{:?}", h.state().quick_tool);

    // e8: a black king; e1: a white king; a1: a white rook.
    for _ in 0..4 {
        host_key(&mut h, Modifiers::NONE, Key::ArrowRight);
    }
    host_key(&mut h, Modifiers::SHIFT, Key::K);
    assert_eq!(cursor_says(&h), "e8, Black king");
    for _ in 0..7 {
        host_key(&mut h, Modifiers::NONE, Key::ArrowDown);
    }
    host_key(&mut h, Modifiers::NONE, Key::K);
    for _ in 0..5 {
        host_key(&mut h, Modifiers::NONE, Key::ArrowLeft);
    }
    host_key(&mut h, Modifiers::NONE, Key::R);
    assert_eq!(h.state().chess.editor.as_ref().map(|e| e.fen()).as_deref(), Some("4k3/8/8/8/8/8/8/R3K3 w - - 0 1"));
    assert_eq!(cursor_says(&h), "a1, White rook", "stopped at the edge");
    h.get_by_label("e8, Black king");
    h.get_by_label("b1, empty");
    // A letter no piece has and Space are the board's too: no tool, no Hand.
    host_key(&mut h, Modifiers::NONE, Key::V);
    host_key(&mut h, Modifiers::NONE, Key::H);
    assert_eq!(format!("{:?}", h.state().quick_tool), tool, "no tool's shortcut fired");
    assert!(board_focused(&h));

    // Delete empties the square; Ctrl+Z puts the rook back and Ctrl+Shift+Z takes it away again.
    host_key(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!(cursor_says(&h), "a1, empty");
    host_key(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(cursor_says(&h), "a1, White rook", "undone in the editor");
    host_key(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert_eq!(cursor_says(&h), "a1, empty", "redone");
    host_key(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(h.state().chess.editor.as_ref().map(|e| e.fen()).as_deref(), Some("4k3/8/8/8/8/8/8/R3K3 w - - 0 1"));

    // The footer in the keyboard's order: ⋯, the main button, its ▾.
    h.get_by_label("More actions").focus();
    h.run_steps(1);
    h.key_press(Key::Tab);
    h.run_steps(1);
    assert!(h.get_by_label("Confirm and next").is_focused(), "⋯ → Confirm");
    h.key_press(Key::Tab);
    h.run_steps(1);
    assert!(h.get_by_label("More ways to confirm").is_focused(), "Confirm → ▾");

    // Ctrl+Enter confirms: Corrected, and the keyboard is on the board again. The last one to
    // review: the main button says it is kept (plan A9-I15).
    host_key(&mut h, Modifiers::COMMAND, Key::Enter);
    assert_eq!(kind(&h, 1).as_deref(), Some("Corrected"));
    assert!(board_focused(&h), "back on the board after confirming");
    assert!(h.get_by_label("Confirmed").accesskit_node().is_disabled());

    // Esc: back to the diagram's row in the list, nothing discarded.
    h.get_by_label_contains("Diagram board, ").focus();
    h.run_steps(1);
    host_key(&mut h, Modifiers::NONE, Key::Escape);
    assert!(h.get_by_label("Diagram 2 · Corrected").is_focused(), "the list's row has the keyboard");
    assert_eq!(h.state().chess.editor.as_ref().map(|e| e.fen()).as_deref(), Some("4k3/8/8/8/8/8/8/R3K3 w - - 0 1"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Save As takes the corrections along: the saved file, opened again, finds them.
#[test]
fn saving_as_keeps_the_corrections_for_the_saved_file() {
    let dir = corrections_dir("save-as");
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("saved copy.pdf");
    {
        let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), Some(dir.join("store")));
        assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
        h.run_steps(3);
        h.get_by_label_contains("Diagram 1 · ").click();
        h.run_steps(3);
        h.state_mut().chess.confirm_only = true;
        h.run_steps(1);
        h.get_by_label("Only confirm").click();
        h.run_steps(3);
        assert_eq!(kind(&h, 0).as_deref(), Some("Verified"));
        crate::support::answer_saves(Some(out.to_string_lossy().into_owned()));
        save_as(&mut h);
    }
    let bytes = std::fs::read(&out).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 1000.0)).build_eframe({
        let (out, store) = (out.clone(), dir.join("store"));
        move |cc| {
            crate::support::install_runtime(&cc.egui_ctx);
            let mut app = crate::support::inline_chess_app();
            app.set_option(&egui::Context::default(), "language", "en").unwrap();
            app.chess.corrections.use_folder(store);
            app.open_bytes(&egui::Context::default(), "saved copy.pdf", Some(out.to_string_lossy().into_owned()), bytes).unwrap();
            app
        }
    });
    h.run_steps(4);
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    assert_eq!(kind(&h, 0).as_deref(), Some("Verified"), "the saved file finds them");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Preferences ▸ Classic diagram editor: the editor stays in the Diagrams panel, and no Diagram
/// tab opens.
#[test]
fn the_classic_editor_stays_in_the_diagrams_panel() {
    let mut h = harness();
    h.state_mut().chess.classic_editor = true;
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    h.get_by_label_contains("Diagram 1 · ").click();
    h.run_steps(3);
    assert!(!h.state().chess_diagram_shown());
    h.get_by_label("Edit Diagram 1, page 1");
    let saved = h.state().persist();
    let mut again = crate::support::chess_app();
    again.restore(&saved);
    assert!(again.chess.classic_editor, "kept with the preferences");
}

/// Read mode has the same Chess column (plan A9-I0a): picking a diagram there opens its editor in
/// the list's place, where it is confirmed, and leaving Read mode keeps the column as it is (plan
/// A9-I15, finding R4-01).
#[test]
fn read_mode_corrects_a_diagram_in_the_panel() {
    for theme in ["light", "dark"] {
        let mut h = harness_sized(boards(), egui::vec2(1360.0, 705.0));
        h.state_mut().set_option(&egui::Context::default(), "theme", theme).unwrap();
        assert!(h.state_mut().execute(&egui::Context::default(), "view.read_mode"));
        h.run_steps(2);
        assert_eq!(h.state().mode, pdfcraft_ui_egui::Mode::Read);
        assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
        h.run_steps(3);
        assert_eq!(h.state().right(), Some(RightPanel::Chess), "the panel shows in Read mode");
        h.get_by_label_contains("Diagram 1 · ").click();
        h.run_steps(3);
        assert!(h.state().chess_diagram_shown(), "{theme}: the editor in the list's place (plan A9-I0a)");
        h.state_mut().chess.confirm_only = true;
        h.run_steps(1);
        shot(&mut h, &format!("read-mode-editor-1366-{theme}.png"));
        // Confirm is in sight under the board at 1366 × 768, with no scrolling.
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 705.0));
        let confirm = h.get_by_label("Only confirm").rect();
        assert!(screen.contains_rect(confirm), "{theme}: Confirm at {confirm:?}");
        h.get_by_label("Only confirm").click();
        h.run_steps(3);
        assert_eq!(kind(&h, 0).as_deref(), Some("Verified"), "{theme}: confirmed in Read mode");
        assert!(h.state_mut().execute(&egui::Context::default(), "view.read_mode"));
        h.run_steps(3);
        assert_ne!(h.state().mode, pdfcraft_ui_egui::Mode::Read);
        assert!(h.state().chess_diagram_shown(), "{theme}: the same column out of Read mode, the editor still there");
    }
}

// ─── Drafts and the question before closing, exporting or detecting again (plan A8, P3b3) ─────

/// Change the drawn board's position in the Diagram tab (not confirmed).
fn draft_second(h: &mut Harness<'static, PdfCraftApp>) {
    scan_and_edit_second(h);
    assert!(h.state().chess.editor.as_ref().is_some_and(|e| e.dirty()), "changed, not confirmed");
}

/// Leaving a diagram with changes keeps them as its draft, marked in the list; opening it again
/// shows them, with the tab saying they are not confirmed.
#[test]
fn a_draft_is_kept_per_diagram_and_marked() {
    let mut h = harness();
    draft_second(&mut h);
    h.get_by_label("Unconfirmed changes");
    to_list(&mut h);
    h.get_by_label_contains("Diagram 1 · ").click();
    h.run_steps(3);
    assert_eq!(h.state().chess.drafts.len(), 1, "the drawn board's draft");
    assert!(h.query_by_label("Unconfirmed changes").is_none(), "diagram 1 has none");
    to_list(&mut h);
    h.get_by_label_contains("· Unconfirmed changes");
    h.get_by_label_contains("Diagram 2 · ").click();
    h.run_steps(3);
    assert_eq!(h.state().chess.editor.as_ref().map(|e| e.fen()).as_deref(), Some(EDITED), "the draft is back");
    h.get_by_label("Unconfirmed changes");
}

/// Closing the document with a draft asks first; Keep editing keeps it open on the diagram,
/// Discard changes drops the draft and the document closes.
#[test]
fn closing_with_a_draft_asks_first() {
    let mut h = harness();
    draft_second(&mut h);
    h.state_mut().request_close_tab(&egui::Context::default(), 0);
    h.run_steps(2);
    h.get_by_label("Keep the correction of diagram 2 (page 1)?");
    assert_eq!(h.state().views.len(), 1, "still open");
    h.get_by_label("Keep editing").click();
    h.run_steps(3);
    assert!(h.state().chess.draft_prompt.is_none() && h.state().views.len() == 1);
    assert_eq!(h.state().chess.editor.as_ref().map(|e| (e.page, e.index)), Some((0, 1)));
    h.state_mut().request_close_tab(&egui::Context::default(), 0);
    h.run_steps(2);
    h.get_by_label("Discard changes").click();
    h.run_steps(3);
    assert!(h.state().views.is_empty(), "closed once the draft was answered");
    assert!(h.state().chess.drafts.is_empty());
}

/// Exporting with a draft asks first; Confirm correction keeps it, and the export then writes
/// the corrected position.
#[test]
fn exporting_with_a_draft_confirms_it_first() {
    let dir = corrections_dir("draft-export");
    let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), Some(dir.join("store")));
    draft_second(&mut h);
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("book.pgn");
    crate::support::answer_saves(Some(out.to_string_lossy().into_owned()));
    h.state_mut().export_chess_dialog(pdfcraft_engine::chess::export::ChessFormat::Pgn);
    h.run_steps(2);
    assert!(!out.exists(), "nothing written before the answer");
    h.get_by_label("Confirm correction").click();
    h.run_steps(6);
    assert_eq!(kind(&h, 1).as_deref(), Some("Corrected"));
    let pgn = std::fs::read_to_string(&out).expect("exported once answered");
    assert!(pgn.contains(EDITED), "the corrected position: {pgn}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A9-X2 (P9c's question, now inside the dialog): with diagrams still to review the export
/// dialog says how many, and its Review first opens the first of them and writes nothing; Export…
/// writes the file, the window saying what the export noted; Esc writes nothing.
#[test]
fn the_export_dialog_says_the_diagrams_to_review_and_reviews_first() {
    let dir = corrections_dir("pending-export");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), Some(dir.join("store")));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    let queue = h.state().chess.results().map(|r| r.review_queue()).unwrap_or_default();
    assert!(!queue.is_empty(), "the fixture has a diagram to review");
    let out = dir.join("book.pgn");
    crate::support::answer_saves(Some(out.to_string_lossy().into_owned()));
    h.state_mut().open_chess_export();
    h.run_steps(2);
    h.get_by_label(&format!("Diagrams not checked yet: {}", queue.len()));
    h.get_by_label("Review first").click();
    h.run_steps(3);
    assert!(!out.exists(), "nothing written");
    assert!(h.state().chess.export_dialog.is_none(), "the dialog closed");
    assert_eq!(
        h.state().chess.editor.as_ref().map(|e| pdfcraft_engine::chess::DiagramAt::new(e.page, e.index)),
        queue.first().copied(),
        "the first to review is open"
    );
    h.state_mut().open_chess_export();
    h.run_steps(2);
    h.get_by_label("Export…").click();
    h.run_steps(6);
    assert!(out.exists(), "written once answered");
    assert!(h.state().chess.export_done.is_some(), "the window says where");
    // Esc asks nothing more and writes nothing.
    let _ = std::fs::remove_file(&out);
    h.state_mut().chess.export_done = None;
    h.state_mut().open_chess_export();
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().chess.export_dialog.is_none() && !out.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The export dialog holds which diagrams the PGN gives a game of their own (plan A8, P8b; plan
/// A9-X2): with All of them, the diagram the game starts from gets a game too; with None, only
/// the game.
#[test]
fn the_export_dialog_chooses_the_pgns_diagram_games() {
    let dir = std::env::temp_dir().join(format!("pdfcraft-chess-export-positions-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut games = Vec::new();
    for (choice, name) in [("All of them", "all.pgn"), ("None", "none.pgn")] {
        let mut h = chapter_harness();
        crate::support::answer_saves(Some(dir.join(name).to_string_lossy().into_owned()));
        h.get_by_label("Export book…").click();
        h.run_steps(2);
        h.get_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.label().as_deref() == Some("Diagrams as PGN games")).click();
        h.run_steps(2);
        h.get_by_label(choice).click();
        h.run_steps(2);
        h.get_by_label("Export…").click();
        h.run_steps(4);
        let pgn = std::fs::read_to_string(dir.join(name)).unwrap();
        games.push(pgn.matches("[Event ").count());
    }
    assert_eq!(games, [2, 1], "All of them: the position and the game; None: the game");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A9-X2 (R4-04, §5): the journey "book → saved EPUB" in the 1366 × 768 window, gesture by
/// gesture: Detect diagrams, Export book…, EPUB — e-book, Export…, and the file's name in the save
/// dialog (given here, counted as one). Before Export… the dialog says what will come out (the
/// pages, the diagrams and the one not checked yet, where the games come from, the language),
/// and the diagram to review is said inside it: no question comes between.
#[test]
fn the_book_to_a_saved_epub_takes_five_gestures_and_says_first_what_comes_out() {
    let dir = corrections_dir("x2-journey");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness_with(boards(), 0.25, egui::vec2(1366.0, 768.0), Some(dir.join("store")));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.panel"));
    h.run_steps(2);
    let out = dir.join("book.epub");
    crate::support::answer_saves(Some(out.to_string_lossy().into_owned()));
    let mut g = Gestures::default();
    g.click(&mut h, "Detect diagrams");
    g.click(&mut h, "Export book…");
    g.click(&mut h, "EPUB — e-book");
    h.get_by_label("Pages: 1 · Diagrams: 2 (not checked: 1) · Games: read from the text · Language: from the book's text");
    h.get_by_label("Diagrams not checked yet: 1");
    g.click(&mut h, "Export…");
    h.run_steps(4);
    assert!(out.exists(), "written");
    assert_eq!(&std::fs::read(&out).unwrap()[30..58], b"mimetypeapplication/epub+zip");
    h.get_by_label("Open folder");
    let gestures = g.take() + 1;
    eprintln!("| Book → saved EPUB (the file's name counted as one) | {gestures} | 5 |");
    assert!(gestures <= 5, "{gestures} gestures, the plan's target is 5");
    let _ = std::fs::remove_dir_all(&dir);
}

/// One entry of a zip archive (stored or deflated); a test's own reader.
fn zip_entry(zip: &[u8], name: &str) -> Option<Vec<u8>> {
    let at = |i: usize, n: usize| zip.get(i..i + n).map(|b| b.iter().rev().fold(0usize, |v, b| v << 8 | usize::from(*b)));
    let mut i = 0;
    while zip.get(i..)?.starts_with(b"PK\x03\x04") {
        let (method, size, name_len, extra) = (at(i + 8, 2)?, at(i + 18, 4)?, at(i + 26, 2)?, at(i + 28, 2)?);
        let data = i + 30 + name_len + extra;
        let raw = zip.get(data..data + size)?;
        if zip.get(i + 30..i + 30 + name_len)? == name.as_bytes() {
            if method == 0 {
                return Some(raw.to_vec());
            }
            let mut out = Vec::new();
            std::io::Read::read_to_end(&mut flate2::read::DeflateDecoder::new(raw), &mut out).ok()?;
            return Some(out);
        }
        i = data + size;
    }
    None
}

/// Plan A9-X2 (A2-08 made visible and correctable): the dialog says the book's language, and the
/// one the user picks is the EPUB's (`dc:language`, each page's `lang`), its diagrams said in it;
/// with Words a screen reader hears "rei e1", not "Re1".
#[test]
fn the_books_language_chosen_in_the_export_dialog_is_the_epubs() {
    let dir = corrections_dir("x2-lang");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = chapter_harness();
    let out = dir.join("book.epub");
    crate::support::answer_saves(Some(out.to_string_lossy().into_owned()));
    h.get_by_label("Export book…").click();
    h.run_steps(2);
    h.get_by_label("EPUB — e-book").click();
    h.run_steps(2);
    h.get_by_label_contains("Language: from the book's text");
    h.get_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.label().as_deref() == Some("Book's language")).click();
    h.run_steps(2);
    h.get_by_label("Português").click();
    h.run_steps(2);
    h.get_by_label_contains("Language: Português");
    h.get_by_label("Words (king g1)").click();
    h.run_steps(2);
    h.get_by_label("Export…").click();
    h.run_steps(4);
    let epub = std::fs::read(&out).expect("written");
    let opf = String::from_utf8(zip_entry(&epub, "OEBPS/content.opf").unwrap()).unwrap();
    assert!(opf.contains("<dc:language>pt</dc:language>"), "{opf}");
    let page = String::from_utf8(zip_entry(&epub, "OEBPS/page-00001.xhtml").unwrap()).unwrap();
    assert!(page.contains("lang=\"pt\"") && page.contains("Diagrama 1, pág. 1"), "{page}");
    assert!(page.contains("rei e1") && !page.contains("Re1"), "the pieces in words: {page}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A9-X2 (P9c's open item: the PGN's choice was for the session): once exported, the dialog
/// opens again on what was chosen — the document's language for the session, the format, the
/// descriptions and the PGN's choices in the settings, read back by another start of the app.
#[test]
fn the_export_dialogs_choices_are_remembered() {
    let dir = corrections_dir("x2-kept");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = chapter_harness();
    crate::support::answer_saves(Some(dir.join("book.epub").to_string_lossy().into_owned()));
    h.get_by_label("Export book…").click();
    h.run_steps(2);
    h.get_by_label("EPUB — e-book").click();
    h.run_steps(2);
    h.get_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.label().as_deref() == Some("Book's language")).click();
    h.run_steps(2);
    h.get_by_label("Português").click();
    h.run_steps(2);
    h.get_by_label("Words (king g1)").click();
    h.run_steps(2);
    h.get_by_label("Export…").click();
    h.run_steps(4);
    assert!(dir.join("book.epub").exists(), "written");
    h.state_mut().chess.export_done = None;
    h.run_steps(2);
    // Opened again: the document's language, and the format and descriptions chosen.
    h.state_mut().open_chess_export();
    h.run_steps(2);
    h.get_by_label_contains("Language: Português");
    let chosen =
        |h: &Harness<'static, PdfCraftApp>, label: &str| h.get_by_label(label).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True);
    assert!(chosen(&h, "EPUB — e-book") && chosen(&h, "Words (king g1)"));
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    let mut again = crate::support::chess_app();
    again.restore(&h.state().persist());
    assert_eq!(
        again.chess.export.to_json(),
        serde_json::json!({
            "format": "epub",
            "positions": "unused",
            "source": "book",
            "descriptions": "words",
            "per_page": 4,
            "solutions": true,
            "dialect": "standard"
        }),
        "the settings keep the dialog's choices"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The app on [`chapter_in`] with `catalog`, the Chess panel shown.
fn chapter_harness_in(catalog: &str) -> Harness<'static, PdfCraftApp> {
    let pdf = chapter_in(catalog, "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6");
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 1000.0)).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::support::inline_chess_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.open_bytes(&egui::Context::default(), "chapter.pdf", None, pdf).unwrap();
        app
    });
    h.run_steps(4);
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(2);
    h
}

/// Export `h`'s document as an EPUB through the dialog, as it is set, and give its package.
fn export_epub_package(h: &mut Harness<'static, PdfCraftApp>, dir: &std::path::Path) -> String {
    let out = dir.join("book.epub");
    let _ = std::fs::remove_file(&out);
    crate::support::answer_saves(Some(out.to_string_lossy().into_owned()));
    h.get_by_label("Export…").click();
    h.run_steps(4);
    let epub = std::fs::read(&out).expect("written");
    String::from_utf8(zip_entry(&epub, "OEBPS/content.opf").unwrap()).unwrap()
}

/// Plan A9-X2 (review of #387): a PDF whose `/Lang` names a language with no notation of its own
/// (`ja`) is exported in it, and the dialog says so: "As the book says (ja)", "Language: ja" — not
/// the text's language nor English.
#[test]
fn the_dialog_says_a_declared_language_the_export_writes() {
    let dir = corrections_dir("x2b-ja");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = chapter_harness_in(" /Lang (ja)");
    h.get_by_label("Export book…").click();
    h.run_steps(2);
    h.get_by_label("EPUB — e-book").click();
    h.run_steps(2);
    h.get_by_label_contains("Language: ja");
    h.get_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.label().as_deref() == Some("Book's language"))
        .value()
        .filter(|v| v == "As the book says (ja)")
        .expect("the list says the PDF's language");
    let opf = export_epub_package(&mut h, &dir);
    assert!(opf.contains("<dc:language>ja</dc:language>"), "{opf}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A9-X2 (review of #387): choosing the language the PDF's `/Lang` names keeps its region
/// (`pt-BR` chosen as Português stays `pt-BR`); another language is written as chosen.
#[test]
fn choosing_the_declared_language_keeps_its_region() {
    let dir = corrections_dir("x2b-region");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = chapter_harness_in(" /Lang (pt-BR)");
    for (choice, written) in [("Português", "pt-BR"), ("Español", "es")] {
        h.get_by_label("Export book…").click();
        h.run_steps(2);
        h.get_by_label("EPUB — e-book").click();
        h.run_steps(2);
        h.get_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.label().as_deref() == Some("Book's language")).click();
        h.run_steps(2);
        h.get_by_label(choice).click();
        h.run_steps(2);
        let opf = export_epub_package(&mut h, &dir);
        assert!(opf.contains(&format!("<dc:language>{written}</dc:language>")), "{choice}: {opf}");
        h.state_mut().chess.export_done = None;
        h.run_steps(2);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A9-X2 (its own accessibility acceptance, §2.8.1): the export dialog is a modal Dialog
/// named by its title; the formats, the pages and the descriptions are radio groups named by what
/// they choose, each list and number field is named by the label beside it (`labelled_by`), and
/// no control in it that takes the keyboard is without a name. Pictures at 1366 × 768, 1440 × 900
/// and 1920 × 1080 with `PDFCRAFT_CHESS_SHOTS` set.
#[test]
fn the_export_dialog_is_a_dialog_whose_fields_are_named() {
    use egui::accesskit::Role;
    for (w, height) in [(1366.0, 768.0), (1440.0, 900.0), (1920.0, 1080.0)] {
        let dir = corrections_dir(&format!("x2-a11y-{w}"));
        std::fs::create_dir_all(&dir).unwrap();
        let mut h = harness_with(boards(), 0.25, egui::vec2(w, height), Some(dir.join("store")));
        assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
        h.run_steps(3);
        h.get_by_label("Export book…").click();
        h.run_steps(2);
        h.get_by_label("EPUB — e-book").click();
        h.run_steps(2);
        let dialog = h.get_by(|n| n.role() == Role::Dialog);
        assert_eq!(dialog.accesskit_node().label().as_deref(), Some("Export chess book"));
        assert!(dialog.accesskit_node().data().is_modal());
        let card = dialog.rect();
        assert!(card.min.x >= 0.0 && card.min.y >= 0.0 && card.max.x <= w && card.max.y <= height, "the dialog fits the window: {card:?}");
        // Every format is a radio button of the group "Format".
        let group = h.get_by_role_and_label(Role::RadioGroup, "Format").accesskit_node().id();
        for format in [
            "PGN — games",
            "PGN — exercises",
            "Anki — cards",
            "Exercise sheet (PDF)",
            "EPUB — e-book",
            "HTML — web page",
            "Word (.docx)",
            "RTF",
            "Markdown",
        ] {
            let radio = h.get_by_role_and_label(Role::RadioButton, format);
            let mut up = radio.accesskit_node().parent();
            while up.as_ref().is_some_and(|p| p.id() != group) {
                up = up.and_then(|p| p.parent());
            }
            assert!(up.is_some(), "{format} is in the group Format");
        }
        h.get_by_role_and_label(Role::RadioGroup, "Pages");
        h.get_by_role_and_label(Role::RadioGroup, "Diagram descriptions");
        h.get_by(|n| n.role() == Role::ComboBox && n.label().as_deref() == Some("Book's language"));
        for field in ["Pages from", "to"] {
            h.get_by(|n| n.role() == Role::SpinButton && n.label().as_deref() == Some(field));
        }
        let nameless: Vec<String> = h
            .query_all_by(|n| n.data().supports_action(egui::accesskit::Action::Focus) && n.label().is_none_or(|l| l.trim().is_empty()))
            .filter(|n| card.contains_rect(n.rect()))
            .map(|n| format!("{:?} {:?}", n.accesskit_node().role(), n.rect()))
            .collect();
        assert!(nameless.is_empty(), "{nameless:?}");
        // The PGN's choices show for the PGN of games, the descriptions for the others.
        h.get_by_label("PGN — games").click();
        h.run_steps(2);
        h.get_by(|n| n.role() == Role::ComboBox && n.label().as_deref() == Some("Diagrams as PGN games"));
        assert!(h.query_by(|n| n.role() == Role::RadioGroup && n.label().as_deref() == Some("Diagram descriptions")).is_none());
        h.get_by_label("EPUB — e-book").click();
        h.run_steps(2);
        shot(&mut h, &format!("x2-export-dialog-{w}x{height}.png"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A PDF of a page per `(caption, solution)`: the caption in Helvetica above the start position in
/// the Chess Merida font, and the solution under the board — a book of numbered exercises.
fn exercise_book(pages: &[(&str, Option<&str>)]) -> Vec<u8> {
    let pages: Vec<(Option<&str>, Option<&str>, Option<&str>)> = pages.iter().map(|(c, s)| (Some(*c), *s, None)).collect();
    footed_book(&pages)
}

/// [`exercise_book`], a page per `(caption, solution, foot)`: the caption above the board when
/// there is one, and a caption at the page's foot, which numbers the next page's first diagram.
fn footed_book(pages: &[(Option<&str>, Option<&str>, Option<&str>)]) -> Vec<u8> {
    book_of_boards(pages, |_| MERIDA_START.map(String::from))
}

/// [`footed_book`] with page `i`'s board `board(i)` (its rows in the Chess Merida layout, [`merida`]).
fn book_of_boards(pages: &[(Option<&str>, Option<&str>, Option<&str>)], board: impl Fn(usize) -> [String; 8]) -> Vec<u8> {
    let widths = vec!["1000"; 95].join(" ");
    let n = pages.len();
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 5 + 2 * i)).collect();
    let mut objs: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        format!("<< /Type /Pages /Kids [{}] /Count {n} /MediaBox [0 0 600 800] >>", kids.join(" ")),
        format!("<< /Type /Font /Subtype /Type1 /BaseFont /ChessMerida /FirstChar 32 /LastChar 126 /Widths [{widths}] >>"),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
    ];
    for (i, (caption, solution, foot)) in pages.iter().enumerate() {
        let mut c = caption.map(|caption| format!("BT /F2 11 Tf 60 755 Td ({caption}) Tj ET\n")).unwrap_or_default();
        c.push_str(&font_board(&board(i)));
        if let Some(moves) = solution {
            c.push_str(&format!("BT /F2 11 Tf 60 540 Td ({moves}) Tj ET\n"));
        }
        if let Some(foot) = foot {
            c.push_str(&format!("BT /F2 11 Tf 60 60 Td ({foot}) Tj ET\n"));
        }
        objs.push(format!("<< /Type /Page /Parent 2 0 R /Contents {} 0 R /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> >>", 6 + 2 * i));
        objs.push(format!("<< /Length {} >>\nstream\n{c}\nendstream", c.len()));
    }
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    out
}

/// Five exercises, the fourth with no solution printed.
const FIVE_EXERCISES: [(&str, Option<&str>); 5] = [
    ("Exercise 1", Some("1.e4 e5 2.Nf3 Nc6")),
    ("Exercise 2", Some("1.d4 d5 2.c4")),
    ("Exercise 3", Some("1.c4 c5")),
    ("Exercise 4", None),
    ("Exercise 5", Some("1.Nf3 Nf6")),
];

/// The harness on [`FIVE_EXERCISES`], its corrections kept in `dir`.
fn exercises_harness(dir: &std::path::Path, size: egui::Vec2) -> Harness<'static, PdfCraftApp> {
    std::fs::create_dir_all(dir).unwrap();
    harness_with(exercise_book(&FIVE_EXERCISES), 0.25, size, Some(dir.join("store")))
}

/// Open the export dialog on the exercise sheet.
fn open_sheet_dialog(h: &mut Harness<'static, PdfCraftApp>) {
    h.state_mut().open_chess_export();
    h.run_steps(2);
    h.get_by_label("Exercise sheet (PDF)").click();
    h.run_steps(3);
}

/// Type `value` into the dialog's number field labelled `label`.
fn set_spin(h: &mut Harness<'static, PdfCraftApp>, label: &str, value: &str) {
    h.get_by(|n| n.role() == egui::accesskit::Role::SpinButton && n.label().as_deref() == Some(label)).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by(|n| n.role() == egui::accesskit::Role::SpinButton && n.label().as_deref() == Some(label)).type_text(value);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
}

/// The export dialog's summary ("Pages: 3 · …"; a label's text is its node's value).
fn export_summary(h: &Harness<'static, PdfCraftApp>) -> String {
    h.query_all_by(|n| n.role() == egui::accesskit::Role::Label && n.value().is_some_and(|v| v.starts_with("Pages: ") && v.contains(" · Language: ")))
        .find_map(|n| n.accesskit_node().value())
        .unwrap_or_default()
}

/// Export the sheet as the dialog is set to `out`, and give the file's pages' text.
fn export_sheet(h: &mut Harness<'static, PdfCraftApp>, out: &std::path::Path) -> Vec<String> {
    let _ = std::fs::remove_file(out);
    crate::support::answer_saves(Some(out.to_string_lossy().into_owned()));
    h.get_by_label("Export…").click();
    h.run_steps(4);
    let bytes = std::fs::read(out).expect("the sheet written");
    let mut s = pdfcraft_engine::Session::new();
    let id = s.open("sheet.pdf", None, Arc::new(bytes), None).expect("the sheet opens");
    let doc = s.get(id).unwrap();
    (0..doc.info.pages.len()).map(|p| doc.text_lines(p).iter().map(|l| l.text.clone()).collect::<Vec<_>>().join("\n")).collect()
}

/// Plan A9-N12b (A8-14): the exercise sheet in the export dialog. With the book read, the pages
/// 1–3 and 6 a page, the summary says "Exercises: 3" and the sheet written holds those three, on
/// one page of diagrams and the key's; the per page and the solutions chosen reach the file (5
/// exercises: 6 a page with the key, 2 pages; 4 a page, 3; without the solutions, 1), and the
/// dialog opens again on them.
#[test]
fn the_exercise_sheet_counts_the_pages_chosen_and_is_written_as_laid_out() {
    let dir = corrections_dir("n12b-sheet");
    let mut h = exercises_harness(&dir, egui::vec2(1400.0, 1000.0));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    open_sheet_dialog(&mut h);
    let summary = export_summary(&h);
    assert!(summary.contains("Exercises: 5 (solution not read: 1)"), "{summary}");
    h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "6").click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "Pages from").click();
    h.run_steps(2);
    set_spin(&mut h, "to", "3");
    let summary = export_summary(&h);
    assert!(
        summary.starts_with("Pages: 3 ·")
            && summary.contains("Exercises: 3")
            && !summary.contains("not read yet")
            && !summary.contains("solution not read"),
        "{summary}"
    );
    let pages = export_sheet(&mut h, &dir.join("one-to-three.pdf"));
    assert_eq!(pages.len(), 2, "a page of diagrams and the key's: {pages:?}");
    for k in 1..=3 {
        assert!(pages[0].contains(&format!("Nº {k} · p. {k}")), "{k}: {pages:?}");
    }
    assert!(!pages.concat().contains("Nº 4"), "only the pages chosen: {pages:?}");
    assert!(pages[1].contains("Nº 1 · p. 1: 1.e4 e5 2.Nf3 Nc6"), "{pages:?}");
    h.state_mut().chess.export_done = None;
    h.run_steps(2);
    // Every page: 6 a page with the key, 4 a page with the key, 6 a page without it.
    for (per_page, solutions, count) in [("6", true, 2), ("4", true, 3), ("6", false, 1)] {
        open_sheet_dialog(&mut h);
        h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "All pages").click();
        h.get_by_role_and_label(egui::accesskit::Role::RadioButton, per_page).click();
        h.run_steps(2);
        let with = h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "With the solutions");
        if (with.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)) != solutions {
            with.click();
        }
        h.run_steps(2);
        let pages = export_sheet(&mut h, &dir.join(format!("all-{per_page}-{solutions}.pdf")));
        assert_eq!(pages.len(), count, "{per_page} a page, solutions {solutions}: {pages:?}");
        assert_eq!(pages.last().is_some_and(|p| p.contains("solution not read")), solutions, "{pages:?}");
        h.state_mut().chess.export_done = None;
        h.run_steps(2);
    }
    // The dialog opens again on the last choices, which the settings keep.
    open_sheet_dialog(&mut h);
    let chosen = |h: &Harness<'static, PdfCraftApp>, role, label: &str| {
        h.get_by_role_and_label(role, label).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
    };
    assert!(chosen(&h, egui::accesskit::Role::RadioButton, "6") && !chosen(&h, egui::accesskit::Role::CheckBox, "With the solutions"));
    assert_eq!(h.state().chess.export.to_json()["per_page"], 6);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A9-N12b (the coordinator's rule, 2026-11-16): choosing the sheet never reads an unread
/// book. Nothing read, the summary counts nothing and says the pages are counted by the export;
/// with two pages read in the Text tab, it counts theirs and says the rest; the export reads the
/// rest, and the window it ends with says how many went on the sheet.
#[test]
fn the_sheets_count_reads_nothing_and_the_export_reads_the_rest() {
    let dir = corrections_dir("n12b-unread");
    let mut h = exercises_harness(&dir, egui::vec2(1400.0, 1000.0));
    open_sheet_dialog(&mut h);
    let summary = h.get_by_label_contains("Pages not read yet: 5 (counted when exported)").accesskit_node().label().unwrap_or_default();
    assert!(!summary.contains("Exercises:"), "nothing counted: {summary}");
    let id = h.state().active_ids().map(|(_, id)| id).unwrap();
    // What the count's session scanned would be given back to the app's.
    assert!(h.state_mut().session.chess_cached(id, &[]).is_empty(), "the count scanned no page");
    assert!(h.state().chess.results().is_none(), "nor did anything else");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    for page in [0, 1] {
        h.state_mut().read_chess_text(page, false);
        h.run_steps(3);
    }
    let cached = h.state_mut().session.chess_cached(id, &[]).pages();
    open_sheet_dialog(&mut h);
    let summary = export_summary(&h);
    assert!(summary.contains("Exercises: 2 · Pages not read yet: 3 (counted when exported)"), "{summary} {cached:?}");
    let out = dir.join("sheet.pdf");
    let pages = export_sheet(&mut h, &out);
    assert!(pages.concat().contains("Nº 5 · p. 5"), "the export read the rest: {pages:?}");
    let done = h.state().chess.export_done.clone().expect("the window says what was written");
    assert!(done.notes.iter().any(|n| n == "Exercises: 5 (solution not read: 1)"), "{:?}", done.notes);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A9-N10c: the export dialog's **PGN for: ChessBase** reaches the exercises. Their PGN opens
/// the first exercise's statement with ChessBase's training question, writes the second, whose
/// first move castles, without it, and the window it ends with counts that one.
#[test]
fn the_dialogs_chessbase_choice_writes_the_exercises_training_question() {
    use egui::accesskit::Role;
    let dir = corrections_dir("n10c-tqu");
    std::fs::create_dir_all(&dir).unwrap();
    let boards = [merida("6k1/5ppp/8/8/8/8/8/3R2K1"), merida("4k3/8/8/8/8/8/8/4K2R")];
    let pages = [(Some("Exercise 1"), Some("1.Rd8#"), None), (Some("Exercise 2"), Some("1.O-O"), None)];
    let pdf = book_of_boards(&pages, |i| boards[i].clone());
    let mut h = harness_with(pdf, 0.25, egui::vec2(1400.0, 1000.0), Some(dir.join("store")));
    let out = dir.join("exercises.pgn");
    crate::support::answer_saves(Some(out.to_string_lossy().into_owned()));
    h.state_mut().open_chess_export();
    h.run_steps(2);
    h.get_by_label("PGN — exercises").click();
    h.run_steps(2);
    h.get_by(|n| n.role() == Role::ComboBox && n.label().as_deref() == Some("PGN for")).click();
    h.run_steps(2);
    h.get_by_label("ChessBase").click();
    h.run_steps(2);
    h.get_by_label("Export…").click();
    h.run_steps(4);
    let pgn = std::fs::read_to_string(&out).expect("written");
    let games: Vec<&str> = pgn.split("\n\n[Event").collect();
    assert_eq!(games.len(), 2, "{pgn}");
    assert!(games[0].contains("\n{[%tqu \"En\",\"White to move (№ 1).\",\"\",\"\",\"d1d8\",\"\",10] Page 1"), "{pgn}");
    assert!(!games[1].contains("%tqu") && games[1].contains("{White to move (№ 2).") && games[1].contains("1. O-O"), "{pgn}");
    let done = h.state().chess.export_done.clone().expect("the window says what was written");
    assert!(done.notes.iter().any(|n| n == "Without ChessBase's training question: 1"), "{:?}", done.notes);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A9-N12b: a sheet with no exercise is refused, saying why. Every page chosen read and none
/// with a numbered diagram: the dialog says so and Export… is off. A page not read yet: the export
/// reads it, and the engine's refusal is said in the window it ends with; nothing is written.
#[test]
fn a_sheet_with_no_exercise_is_refused_saying_why() {
    let dir = corrections_dir("n12b-empty");
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("sheet.pdf");
    for read in [true, false] {
        let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), Some(dir.join("store")));
        if read {
            assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
            h.run_steps(3);
        }
        crate::support::answer_saves(Some(out.to_string_lossy().into_owned()));
        open_sheet_dialog(&mut h);
        let refused = h.query_by_label("No exercise to put on the sheet: the pages chosen have no numbered diagram.").is_some();
        let unread = h.query_by_label_contains("Pages not read yet: 1 (counted when exported)").is_some();
        let export = h.get_by_label("Export…");
        assert_eq!((refused, unread, export.accesskit_node().is_disabled()), (read, !read, read), "read {read}");
        export.click();
        h.run_steps(4);
        if read {
            assert!(h.state().chess.export_dialog.is_some(), "Export… is off: the dialog stays");
        } else {
            let done = h.state().chess.export_done.clone().expect("the refusal is said");
            assert_eq!(done.said, "No exercise sheet was written");
            assert!(done.notes.iter().any(|n| n.contains("no exercise to put on the sheet")), "{:?}", done.notes);
        }
        assert!(!out.exists(), "nothing written");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A9-N12b2 (the review of #406): the number of page 2's diagram is a caption at the foot of
/// page 1. Page 2 was detected in an earlier session, whose reading the data folder kept; opened
/// again, page 2 is read from there and page 1 is not looked at. With page 2 alone chosen,
/// the count finds no exercise, but the dialog does not refuse the sheet (it used to): the export
/// looks at page 1, and Nº 2 is on the sheet.
#[test]
fn a_number_at_the_foot_of_the_page_before_is_not_refused_in_the_dialog() {
    let dir = corrections_dir("n12b2-foot");
    std::fs::create_dir_all(&dir).unwrap();
    let data = dir.join("data").join("chess");
    let book = footed_book(&[(Some("Exercise 1"), Some("1.e4 e5 2.Nf3 Nc6"), Some("Exercise 2")), (None, Some("1.d4 d5 2.c4"), None)]);
    let open = || {
        let mut h = harness_with(book.clone(), 0.25, egui::vec2(1400.0, 1000.0), Some(dir.join("store")));
        h.state_mut().use_chess_data(data.clone(), None);
        h
    };
    // Page 2 alone detected (and read) in the earlier session: the data folder keeps it.
    {
        let mut h = open();
        h.state_mut().views[0].go_to_page(1);
        h.state_mut().start_chess_scan(false);
        h.run_steps(3);
        assert!(h.state().session.chess_disk().kept > 0, "page 2 kept");
    }
    let mut h = open();
    open_sheet_dialog(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "Pages from").click();
    h.run_steps(2);
    set_spin(&mut h, "Pages from", "2");
    set_spin(&mut h, "to", "2");
    let summary = export_summary(&h);
    assert!(summary.starts_with("Pages: 1 ·") && summary.contains("Exercises: 0") && !summary.contains("not read yet"), "{summary}");
    assert!(h.query_by_label("No exercise to put on the sheet: the pages chosen have no numbered diagram.").is_none(), "not refused");
    assert!(!h.get_by_label("Export…").accesskit_node().is_disabled(), "Export… is on");
    let pages = export_sheet(&mut h, &dir.join("sheet.pdf"));
    assert!(pages.first().is_some_and(|p| p.contains("Nº 2 · p. 2")), "{pages:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The harness on [`FIVE_EXERCISES`] opened from `pdf`, written there first, its corrections kept
/// beside it.
fn exercises_harness_at(pdf: &std::path::Path) -> Harness<'static, PdfCraftApp> {
    no_piece_model();
    let bytes = exercise_book(&FIVE_EXERCISES);
    std::fs::write(pdf, &bytes).unwrap();
    let (path, store) = (pdf.to_string_lossy().into_owned(), pdf.with_file_name("store"));
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 1000.0)).with_step_dt(0.25).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::support::inline_chess_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.chess.corrections.use_folder(store);
        app.open_bytes(&egui::Context::default(), "book.pdf", Some(path), bytes).unwrap();
        app
    });
    h.run_steps(4);
    h
}

/// What the export says of a sheet that would be written over a PDF that is open.
const SHEET_OVER_OPEN: &str = "The exercise sheet can't be written over a PDF that is open: choose another name.";

/// Plan A9-N12b2: the exercise sheet is never written over the PDF it is made from — named as it
/// is, and on Windows in another case or with `/` for `\`: the export says why and the book is as
/// it was.
#[test]
fn the_sheet_is_not_written_over_the_open_book() {
    let dir = corrections_dir("n12b2-own-path");
    std::fs::create_dir_all(&dir).unwrap();
    let pdf = dir.join("book.pdf");
    let mut h = exercises_harness_at(&pdf);
    let book = std::fs::read(&pdf).unwrap();
    let own = pdf.to_string_lossy().into_owned();
    let mut names = vec![own.clone()];
    if cfg!(windows) {
        names.push(own.to_uppercase());
        names.push(own.replace('\\', "/"));
    }
    for name in names {
        open_sheet_dialog(&mut h);
        crate::support::answer_saves(Some(name.clone()));
        h.get_by_label("Export…").click();
        h.run_steps(4);
        assert_eq!(h.state().said(), Some(SHEET_OVER_OPEN), "{name}");
        assert!(h.state().chess.long.is_none() && h.state().chess.export_done.is_none(), "{name}: nothing exported");
        assert_eq!(std::fs::read(&pdf).unwrap(), book, "{name}: the book is as it was");
        h.state_mut().take_said();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A9-N12b2: a PDF opened at the sheet's path while the sheet is being made is not written
/// over — the path is asked again just before the file is written (it was asked only when the
/// export started).
#[test]
fn a_pdf_opened_at_the_sheets_path_while_it_is_made_is_not_written_over() {
    let dir = corrections_dir("n12b2-opened-meanwhile");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = exercises_harness_at(&dir.join("book.pdf"));
    let out = dir.join("sheet.pdf");
    let other = exercise_book(&FIVE_EXERCISES[..1]);
    std::fs::write(&out, &other).unwrap();
    open_sheet_dialog(&mut h);
    h.state_mut().run_inline = false;
    crate::support::answer_saves(Some(out.to_string_lossy().into_owned()));
    h.get_by_label("Export…").click();
    h.run_steps(1);
    assert!(h.state().chess.long.is_some(), "the sheet is being made on a worker");
    h.state_mut().open_bytes(&egui::Context::default(), "sheet.pdf", Some(out.to_string_lossy().into_owned()), other.clone()).unwrap();
    assert!(h.state().chess.long.as_ref().is_none_or(|job| job.wait(NET)), "the sheet was made");
    h.run_steps(2);
    assert!(h.state().chess.long.is_none(), "taken by a frame");
    assert!(h.state().all_said().any(|s| s == SHEET_OVER_OPEN), "{:?}", h.state().all_said().collect::<Vec<_>>());
    assert!(h.state().chess.export_done.is_none(), "no window saying it was exported");
    assert_eq!(std::fs::read(&out).unwrap(), other, "the PDF opened there is as it was");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A9-N12b at the reference screen (1366 × 768): the journey "book → saved exercise sheet" in
/// five gestures with the file's name (Detect diagrams, Export book…, Exercise sheet (PDF),
/// Export…, the name), the summary seen before writing; the dialog fits the window, Per page is a
/// radio group, and no control in it is without a name. Pictures with `PDFCRAFT_CHESS_SHOTS`.
#[test]
fn the_book_to_a_saved_exercise_sheet_takes_five_gestures() {
    use egui::accesskit::Role;
    let dir = corrections_dir("n12b-journey");
    let mut h = exercises_harness(&dir, egui::vec2(1366.0, 768.0));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.panel"));
    h.run_steps(2);
    let out = dir.join("exercises.pdf");
    crate::support::answer_saves(Some(out.to_string_lossy().into_owned()));
    let mut g = Gestures::default();
    g.click(&mut h, "Detect diagrams");
    g.click(&mut h, "Export book…");
    g.click(&mut h, "Exercise sheet (PDF)");
    h.get_by_label_contains("Exercises: 5 (solution not read: 1)");
    let dialog = h.get_by(|n| n.role() == Role::Dialog);
    let card = dialog.rect();
    assert!(card.min.x >= 0.0 && card.min.y >= 0.0 && card.max.x <= 1366.0 && card.max.y <= 768.0, "the dialog fits the window: {card:?}");
    let group = h.get_by_role_and_label(Role::RadioGroup, "Per page").accesskit_node().id();
    for n in ["4", "6", "9"] {
        let mut up = h.get_by_role_and_label(Role::RadioButton, n).accesskit_node().parent();
        while up.as_ref().is_some_and(|p| p.id() != group) {
            up = up.and_then(|p| p.parent());
        }
        assert!(up.is_some(), "{n} is in the group Per page");
    }
    let nameless: Vec<String> = h
        .query_all_by(|n| n.data().supports_action(egui::accesskit::Action::Focus) && n.label().is_none_or(|l| l.trim().is_empty()))
        .filter(|n| card.contains_rect(n.rect()))
        .map(|n| format!("{:?} {:?}", n.accesskit_node().role(), n.rect()))
        .collect();
    assert!(nameless.is_empty(), "{nameless:?}");
    shot(&mut h, "n12b-sheet-dialog-1366x768.png");
    g.click(&mut h, "Export…");
    h.run_steps(4);
    assert!(std::fs::read(&out).is_ok_and(|b| b.starts_with(b"%PDF-")), "written");
    h.get_by_label("Open folder");
    let gestures = g.take() + 1;
    eprintln!("| Book → saved exercise sheet (the file's name counted as one) | {gestures} | 5 |");
    assert!(gestures <= 5, "{gestures} gestures");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Detecting again over a draft asks first; Discard changes drops it and the scan runs.
#[test]
fn detecting_again_asks_about_drafts() {
    let mut h = harness();
    draft_second(&mut h);
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(2);
    h.get_by_label("Keep the correction of diagram 2 (page 1)?");
    h.state_mut().take_said();
    h.get_by_label("Discard changes").click();
    h.run_steps(4);
    assert!(h.state().chess.drafts.is_empty());
    assert_eq!(h.state().said(), Some("2 diagrams · 1 to review"), "then the scan ran");
}

// ─── Corrections undone and redone (plan A9-G10) ──────────────────────────────────────────────

/// Write, in `dir`, the corrections file of a newer PdfCraft for the open document: this build
/// only reads it, so every change to its corrections is refused.
fn newer_corrections_file(h: &Harness<'static, PdfCraftApp>, dir: &std::path::Path) {
    let keys = h.state().session.get(h.state().views[0].id).unwrap().doc_keys();
    let name = pdfcraft_engine::chess::store::file_name(&keys, "corrections").unwrap();
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join(name), br#"{"format":"pdfcraft-chess-corrections","version":99,"doc":{"pages":1},"entries":[]}"#).unwrap();
}

/// Save what the window shows as `name` in the folder `PDFCRAFT_CHESS_SHOTS` names, when it names
/// one (to look at the result at 1366 × 768).
fn shot(h: &mut Harness<'static, PdfCraftApp>, name: &str) {
    if let Ok(dir) = std::env::var("PDFCRAFT_CHESS_SHOTS") {
        let _gpu = gpu::gpu();
        h.render().unwrap().save(std::path::Path::new(&dir).join(name)).unwrap();
    }
}

/// Plan A9-G10 (finding A6-04): Confirm is a step of the document's corrections. A notice says it
/// with Undo; Edit ▸ Undo is on and takes it back to what was read, the board keeping the position
/// as changes not confirmed, and Redo keeps it again. Forget with changes over it asks first; it
/// is a step too, whose notice's Undo brings the correction back. Put back as a new revision, the
/// correction stays through another instance's write (the store's `update`, under its lock), and
/// the document finds it when opened again.
#[test]
fn confirming_and_forgetting_are_steps_that_undo_takes_back() {
    let dir = corrections_dir("undo");
    let (keys, fingerprints) = {
        // The reference screen (plan A9 §0).
        let mut h = harness_with(boards(), 0.25, egui::vec2(1366.0, 768.0), Some(dir.clone()));
        scan_and_edit_second(&mut h);
        h.get_by_label("Confirm and next").click();
        h.run_steps(3);
        assert_eq!(kind(&h, 1).as_deref(), Some("Corrected"));
        h.get_by_label("Undo: Diagram 2, page 1: Corrected");
        shot(&mut h, "g10-corrected-undo.png");
        assert!(h.state_mut().execute(&egui::Context::default(), "edit.undo"), "Undo is on, for the correction");
        h.run_steps(2);
        assert_eq!(kind(&h, 1), None, "back to what was read");
        assert!(h.state().notice.as_ref().is_none_or(|n| n.action.is_none()), "the notice's Undo went with its step");
        let ed = h.state().chess.editor.as_ref().unwrap();
        assert_eq!((ed.fen().as_str(), ed.dirty()), (EDITED, true), "the position stays, not confirmed");
        assert!(h.state_mut().execute(&egui::Context::default(), "edit.redo"));
        h.run_steps(2);
        assert_eq!(kind(&h, 1).as_deref(), Some("Corrected"));
        assert!(!h.state().chess.editor.as_ref().unwrap().dirty(), "kept again");

        // Forget, with a change over the correction: asked first; Cancel keeps both.
        h.state_mut().chess.editor.as_mut().unwrap().position =
            pdfcraft_engine::chess::pdfcraft_chess::fen::parse("4k3/8/8/8/8/8/8/3QK3 w - - 0 1").unwrap();
        h.run_steps(2);
        let forget = |h: &mut Harness<'static, PdfCraftApp>| {
            h.get_by_label("More actions").click();
            h.run_steps(2);
            h.get_by_label("Forget the correction").click();
            h.run_steps(2);
        };
        forget(&mut h);
        h.get_by_label("Forget the correction?");
        shot(&mut h, "g10-forget-question.png");
        h.get_by_label("Cancel").click();
        h.run_steps(2);
        assert_eq!(kind(&h, 1).as_deref(), Some("Corrected"));
        assert!(h.state().chess.editor.as_ref().unwrap().dirty(), "the change is still there");
        forget(&mut h);
        h.get_all_by_label("Forget the correction").last().expect("the question's button").click();
        h.run_steps(3);
        assert_eq!(kind(&h, 1), None, "forgotten");
        h.get_by_label("Undo: Diagram 2, page 1: correction forgotten").click();
        h.run_steps(3);
        assert_eq!(kind(&h, 1).as_deref(), Some("Corrected"), "back");
        assert_eq!(h.state().chess.editor.as_ref().map(|e| e.fen()).as_deref(), Some(EDITED), "and on the board");
        let id = h.state().views[0].id;
        let keys = h.state().session.get(id).unwrap().doc_keys();
        (keys, h.state_mut().session.chess_fingerprints(id).unwrap().pages().to_vec())
    };
    // Another instance keeps a correction of diagram 1 through the store, under its lock.
    use pdfcraft_engine::chess::corrections::{DirStore, Kind, NewCorrection, normalize};
    let rect = normalize([60.0, 580.0, 220.0, 740.0], [0.0, 0.0, 600.0, 800.0]).unwrap();
    let new = NewCorrection { page: 0, rect, orig: None, fen: START_FEN.into(), kind: Kind::Verified };
    DirStore::new(&dir).update(&keys, 1, |f| f.set(new, 1, &fingerprints)).unwrap();
    let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), Some(dir.clone()));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    assert_eq!((kind(&h, 0).as_deref(), kind(&h, 1).as_deref()), (Some("Verified"), Some("Corrected")), "both kept");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A9-G10 (finding A5-06): Ctrl+Z over the Diagram tab decides there, and never takes back
/// the chess game, even in its scope: with nothing of the tab's to undo, the game keeps its move.
/// Over a confirmed change, the newer goes first: the confirmation, then the change.
#[test]
fn ctrl_z_over_the_diagram_tab_never_takes_back_the_chess_game() {
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    h.state_mut().show_chess_board();
    h.run_steps(3);
    click_square(&mut h, "e2");
    click_square(&mut h, "e4");
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4");
    // The read diagram opened, its board not taking the keyboard: the game's scope stays on.
    h.state_mut().edit_chess_diagram(0, 0, true);
    h.state_mut().chess.editor.as_mut().unwrap().focus = false;
    h.run_steps(3);
    assert!(h.state().chess.in_scope(), "the chess game's scope is on");
    let tab = h.state().chess.diagram_tab_rect().expect("the Diagram tab is drawn");
    h.hover_at(tab.center());
    h.run_steps(1);
    host_key(&mut h, egui::Modifiers::COMMAND, egui::Key::Z);
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4", "the game keeps its move");
    // A change, then a confirmation: Ctrl+Z takes back the confirmation, then the change.
    h.state_mut().chess.editor.as_mut().unwrap().position = pdfcraft_engine::chess::pdfcraft_chess::fen::parse(EDITED).unwrap();
    h.run_steps(2);
    assert!(h.state_mut().confirm_chess_diagram(false));
    h.run_steps(2);
    assert_eq!(kind(&h, 0).as_deref(), Some("Corrected"));
    h.hover_at(tab.center());
    host_key(&mut h, egui::Modifiers::COMMAND, egui::Key::Z);
    assert_eq!(kind(&h, 0), None, "the confirmation first");
    assert_eq!(h.state().chess.editor.as_ref().map(|e| e.fen()).as_deref(), Some(EDITED));
    host_key(&mut h, egui::Modifiers::COMMAND, egui::Key::Z);
    assert_eq!(h.state().chess.editor.as_ref().map(|e| e.fen()).as_deref(), Some(START_FEN), "then the change");
    host_key(&mut h, egui::Modifiers::COMMAND, egui::Key::Z);
    assert_eq!(h.state().chess.board().game().movetext(), "1. e4", "and never the game");
}

/// Plan A9-G10 (finding A5-09): Confirm correction, asked about a draft before quitting, with a
/// store that only reads it (a newer PdfCraft's file) leaves the question open saying why, and
/// says it every time it is tried; nothing quits in silence.
#[test]
fn a_correction_the_store_refuses_keeps_the_question_open_and_says_why() {
    let dir = corrections_dir("refused");
    let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), Some(dir.clone()));
    draft_second(&mut h);
    newer_corrections_file(&h, &dir);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Q);
    h.run_steps(2);
    for attempt in 0..2 {
        h.get_by_label("Keep the correction of diagram 2 (page 1)?");
        h.state_mut().take_said();
        h.get_by_label("Confirm correction").click();
        h.run_steps(3);
        let failed = h.state().chess.draft_prompt.as_ref().and_then(|p| p.failed.clone());
        assert!(failed.as_deref().is_some_and(|w| w.contains("newer PdfCraft")), "attempt {attempt}: the question stays, saying why: {failed:?}");
        assert!(h.state().said().is_some_and(|t| t.contains("couldn't be saved")), "attempt {attempt}: said each time");
        let said = "The diagram corrections couldn't be saved: the corrections file was written by a newer PdfCraft";
        // In the question, and in the error notice: its text and its Dismiss's name (plan A9-I17).
        assert_eq!(h.query_all_by_label_contains(said).count(), 3, "attempt {attempt}: in the question and in the notice");
    }
    assert_eq!(kind(&h, 1), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A9-G10: Redraw in the PDF keeps the correction before it draws. With a store that only
/// reads it, the PDF is left as it is and the notice says why.
#[test]
fn redraw_keeps_the_correction_first_and_draws_nothing_when_it_cannot() {
    let dir = corrections_dir("redraw-refused");
    let mut h = harness_with(boards(), 0.25, egui::vec2(1400.0, 1000.0), Some(dir.clone()));
    scan_and_edit_second(&mut h);
    newer_corrections_file(&h, &dir);
    h.state_mut().chess.redraw_asked = true;
    let before = generation(&h);
    assert!(!h.state_mut().redraw_chess_now(), "not drawn");
    h.run_steps(2);
    assert_eq!(generation(&h), before, "the PDF is as it was");
    let said = h.state().said().unwrap_or_default().to_owned();
    assert!(said.starts_with("Nothing was drawn in the PDF: the correction couldn't be kept"), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The tab's first-time hint shows until put away, and stays away (kept with the preferences).
#[test]
fn the_first_time_hint_goes_once_put_away() {
    let mut h = harness();
    scan_and_edit_second(&mut h);
    let hint = "Click a square to put the piece there. Confirm keeps the correction without changing the PDF.";
    h.get_by_label(hint);
    h.get_by_label("Dismiss").click();
    h.run_steps(2);
    assert!(h.query_by_label(hint).is_none());
    let mut again = crate::support::chess_app();
    again.restore(&h.state().persist());
    assert!(again.chess.diagram_hint_seen);
}

/// A game opened from a diagram says where in the book it came from, with the tags the book's
/// PGN export gives the diagram's game, in the same order (plan A8 P8a).
#[test]
fn a_game_opened_from_a_diagram_has_the_books_origin_tags() {
    let s = store("origin-tags");
    let mut h = session(&s, "book.pdf", None, boards());
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    h.state_mut().open_chess_board(0, 0);
    h.run_steps(2);
    let pgn = h.state().chess.board().game().pgn();
    let tags: Vec<&str> = pgn.lines().take_while(|l| l.starts_with('[')).skip(7).collect();
    // The document's first diagram is the standard start: no SetUp/FEN, which would come first.
    assert_eq!(tags, ["[PdfPage \"1\"]", "[PdfDiagram \"1\"]", "[SourceTitle \"book\"]"], "{pgn}");
}

/// Plan A8 V3: a variation folds and unfolds by its first move's chevron, saying how many moves it
/// hides; the trail names the variation the move shown is in; a fork shows its continuations, one
/// a click away; a move played beside a continuation says it made a variation, which Make main line
/// promotes; Shift+End goes to the main line's end.
#[test]
fn the_move_tree_folds_trails_forks_and_tells_of_new_variations() {
    use egui::{Key, Modifiers};
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    // FORKS: 1. e4 e5 (1... c5 2. Nf3 (2. c3) d6) 2. Nf3, shown at its end.
    put_game(&mut h, FORKS, &[0, 0, 0]);
    assert!(h.query_by_label("c3").is_some());
    // The upper chevron folds 1…c5 (the lower one, inside it, 2.c3), once the list has scrolled
    // to the move shown.
    h.run_steps(5);
    // The list is short and scrolled to the move shown: bring the chevron into view first.
    let upper = |h: &Harness<'static, PdfCraftApp>| {
        h.get_all_by_label("Collapse this variation").min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).map(|n| n.rect().center())
    };
    h.get_all_by_label("Collapse this variation").min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).unwrap().scroll_to_me();
    h.run_steps(3);
    let at = upper(&h).unwrap();
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run_steps(3);
    assert!(h.query_by_label("c3").is_none() && h.query_by_label("d6").is_none(), "folded: its inner moves are hidden");
    assert!(h.query_by_label_contains("3 more moves").is_some());
    shot(&mut h, "tree-folded.png");
    h.get_by_label("Expand this variation").click();
    h.run_steps(3);
    assert!(h.query_by_label("c3").is_some(), "unfolded again");
    // The trail, from inside the variation.
    put_game(&mut h, FORKS, &[0, 1, 1]);
    assert_eq!(shown(&h), "c3");
    assert!(h.query_by_label("Main line").is_some() && h.query_by_label("1…c5").is_some(), "the trail");
    shot(&mut h, "tree-trail.png");
    h.get_by_label("Main line").click();
    h.run_steps(2);
    assert_eq!(shown(&h), "e4", "the main line's move the variation forks from");
    // The fork after 1.e4: two continuations, a click on the second steps into it.
    assert!(h.query_by_label_contains("Continuations:").is_some());
    h.get_by_label("1…c5").click();
    h.run_steps(2);
    assert_eq!(shown(&h), "c5");
    // A move beside a continuation: 1.e4 d5 is a new variation.
    put_game(&mut h, FORKS, &[0]);
    click_board_title(&mut h);
    click_square(&mut h, "d7");
    click_square(&mut h, "d5");
    assert_eq!(shown(&h), "d5");
    assert!(h.query_by_label("Variation created: 1…d5").is_some());
    h.get_by_label("Make main line").click();
    h.run_steps(2);
    assert!(movetext(&h).starts_with("1. e4 d5"), "{}", movetext(&h));
    // Shift+End: the main line's end, from a variation.
    put_game(&mut h, FORKS, &[0, 1, 0, 0]);
    assert_eq!(shown(&h), "d6");
    click_board_title(&mut h);
    host_key(&mut h, Modifiers::SHIFT, Key::End);
    assert_eq!(shown(&h), "Nf3");
}

/// Plan A8 V3, "Stepping forward at a fork: Ask": → at a move with two replies stops and offers
/// them; ↓ picks the variation and → goes in; Esc takes the main line. The choice is kept with the
/// preferences.
#[test]
fn stepping_forward_at_a_fork_can_ask_which_reply() {
    use egui::{Key, Modifiers};
    let mut h = harness();
    h.state_mut().set_option(&egui::Context::default(), "variations-at-fork", "ask").unwrap();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, FORKS, &[0]);
    click_board_title(&mut h);
    host_key(&mut h, Modifiers::NONE, Key::ArrowRight);
    assert_eq!(shown(&h), "e4", "it asks instead of moving");
    h.get_by_label("↑ ↓ choose, → or Enter goes in, Esc takes the main line.");
    host_key(&mut h, Modifiers::NONE, Key::ArrowDown);
    host_key(&mut h, Modifiers::NONE, Key::ArrowRight);
    assert_eq!(shown(&h), "c5", "into the variation picked");
    put_game(&mut h, FORKS, &[0]);
    click_board_title(&mut h);
    host_key(&mut h, Modifiers::NONE, Key::ArrowRight);
    host_key(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!(shown(&h), "e5", "Esc: the main line");
    assert!(h.state().persist().contains("\"at_fork\":\"ask\""));
}

/// Plan A8 V3, "Playing a different move": Replace takes the continuation away (with the deletion
/// notice, and Undo brings it back as a variation); Ask offers New main line among its answers.
#[test]
fn a_different_move_can_replace_the_continuation_or_ask() {
    let mut h = harness();
    h.state_mut().set_option(&egui::Context::default(), "variations-new-move", "replace").unwrap();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, FORKS, &[0]);
    h.run_steps(5);
    click_board_title(&mut h);
    click_square(&mut h, "d7");
    click_square(&mut h, "d5");
    h.run_steps(3);
    assert_eq!(movetext(&h), "1. e4 d5");
    assert!(h.query_by_label_contains("moves deleted").is_some(), "the deletion is told, with Undo");
    assert!(h.state_mut().chess.board_mut().undo());
    h.run_steps(2);
    assert!(movetext(&h).starts_with("1. e4 e5 (1... d5)") || movetext(&h).contains("(1... d5)"), "{}", movetext(&h));
    // Ask: the notice asks; New main line promotes the move played.
    h.state_mut().set_option(&egui::Context::default(), "variations-new-move", "ask").unwrap();
    put_game(&mut h, FORKS, &[0]);
    h.run_steps(5);
    click_board_title(&mut h);
    click_square(&mut h, "d7");
    click_square(&mut h, "d5");
    h.run_steps(3);
    h.get_by_label("Replace the continuation");
    h.get_by_label("New variation");
    h.get_by_label("New main line").click();
    h.run_steps(3);
    assert!(movetext(&h).starts_with("1. e4 d5 ("), "{}", movetext(&h));
}

/// Plan A8 V3: from inside a variation, screen readers hear where it is in one line.
#[test]
fn the_trail_is_said_in_one_line() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, FORKS, &[0, 1, 1]);
    h.run_steps(3);
    assert_eq!(shown(&h), "c3");
    let node = h.get_by_label_contains("Variation 1 of 1 after ");
    // A label keeps its text as its value.
    assert_eq!(node.accesskit_node().value().as_deref(), Some("Variation 1 of 1 after 1…c5, move 2.c3"));
}

/// Plan A8 V3: a long game builds only the rows of the notation in view (and the one with the move
/// shown): of a 600-move main line, a few dozen moves are on screen, not all of them.
#[test]
fn a_long_game_builds_only_the_moves_in_view() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    let mut pgn = String::new();
    for i in 0..150 {
        let n = 2 * i + 1;
        pgn.push_str(&format!("{n}. Nf3 Nf6 {}. Ng1 Ng8 ", n + 1));
    }
    pgn.push('*');
    put_game(&mut h, &pgn, &[0]);
    h.run_steps(6);
    let built = h.query_all_by_label("knight f3").count();
    assert!(built > 0 && built < 60, "{built} of 150 knight-f3 moves built");
    // At the end, the move shown is built and in view.
    h.state_mut().chess.board_mut().game_mut().unwrap().go_to(usize::MAX);
    h.run_steps(6);
    assert!(h.query_all_by_label("knight g8").count() > 0);
}

/// Not a check: plan A8 V3's measure. A game of about 10,000 moves with variations nested 32 deep
/// on the board; the frame's time with the notation shown, and how many of its moves were built.
/// `cargo test -p pdfcraft-ui-egui --test chess -- --ignored ten_thousand --nocapture`
#[test]
#[ignore]
fn ten_thousand_moves_in_32_levels_cost_only_the_rows_in_view() {
    use pdfcraft_engine::chess::pdfcraft_chess::game::Game;
    let mut game = Game::standard();
    let dance = ["Nf3", "Nf6", "Ng1", "Ng8"];
    for i in 0..6000 {
        game.play_san(dance[i % 4]).unwrap();
    }
    // Every 240 plies of the main line, a chain of variations, each starting at the second move of
    // the one before, 32 levels deep, each level four moves long.
    let main: Vec<_> = {
        game.go_to(0);
        (0..6000)
            .map(|_| {
                let n = game.current();
                game.forward();
                n
            })
            .collect()
    };
    for start in main.iter().step_by(240) {
        game.go_to_node(*start);
        for _level in 0..32 {
            let taken: Vec<String> = game.replies(game.current()).iter().map(|&n| game.san(n).to_owned()).collect();
            let Some(alt) = game.legal_moves().into_iter().find(|m| !taken.contains(m)) else { break };
            if game.play_san(&alt).is_err() {
                break;
            }
            let first = game.current();
            for _ in 0..3 {
                let Some(m) = game.legal_moves().into_iter().next() else { break };
                if game.play_san(&m).is_err() {
                    break;
                }
            }
            game.go_to_node(first);
        }
    }
    let nodes = game.tokens().iter().filter(|t| matches!(t, pdfcraft_engine::chess::pdfcraft_chess::game::Token::Move { .. })).count();
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(10);
    let frames = 60;
    let time = |h: &mut Harness<'static, PdfCraftApp>| {
        let started = std::time::Instant::now();
        for _ in 0..frames {
            h.step();
        }
        started.elapsed().as_secs_f64() * 1000.0 / f64::from(frames)
    };
    let empty = time(&mut h);
    game.go_to(2000);
    h.state_mut().chess.board_mut().set_game(game);
    h.run_steps(10);
    let full = time(&mut h);
    let built = h.query_all_by_label_contains("knight").count();
    eprintln!(
        "{nodes} moves; {full:.2} ms a frame against {empty:.2} with no moves: the notation adds {:.2} ms; {built} knight moves built",
        full - empty
    );
}

/// The Diagram tab's board stays inside the tab, centred in the room the body leaves beside the
/// scroll bar. It used to be sized from `ui.available_width()`, which inside the scroll area
/// reports more than the body has, so the board ran over the tab's right edge and under the bar
/// (found while writing the help, 2026-10-31).
#[test]
fn the_diagram_tabs_board_stays_inside_the_tab() {
    // The tab as it opens, at the screens the plan checks and at a short window.
    for size in [egui::vec2(1440.0, 900.0), egui::vec2(1366.0, 768.0), egui::vec2(1280.0, 620.0)] {
        let mut h = harness_sized(boards(), size);
        scan_and_edit_second(&mut h);
        let board = h.get_by_label_contains("Diagram board, ").rect();
        let tab = h.state().chess.diagram_tab_rect().expect("the Diagram tab was drawn");
        let (margin, bar) = (8.0, 8.0);
        assert!(board.left() >= tab.left() + margin - 0.5, "inside the tab's left edge at {size:?}: {board:?} in {tab:?}");
        assert!(board.right() <= tab.right() - margin - bar + 0.5, "inside the tab's right edge and the bar at {size:?}: {board:?} in {tab:?}");
        assert!(board.width() >= 100.0, "a board worth showing at {size:?}: {board:?}");
        // Centred in what is left of the body beside the bar: the right gap is the left one plus the bar.
        let (left_gap, right_gap) = (board.left() - tab.left(), tab.right() - board.right());
        assert!((right_gap - left_gap - bar).abs() <= 1.0, "centred beside the bar at {size:?}: {left_gap} on the left, {right_gap} on the right");
    }
}

// ─── Plan A9-I15: menus, targets, the main button and quick accessibility ────────────────────

/// Plan A9-I15 (finding A6-18): an item clicked by assistive technology, which sends no pointer
/// click, closes its menu as the pointer's click does: Where to detect, a row's menu and the
/// Diagram tab's ⋯.
#[test]
fn chess_menus_close_when_assistive_technology_clicks_their_items() {
    let mut h = harness();
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(2);
    h.get_by_label("Where to detect").click();
    h.run_steps(2);
    h.get_by_label("In the whole book (1 page)").click_accesskit();
    h.run_steps(3);
    assert_eq!(diagrams(&h), 2, "it detected");
    assert!(h.query_by_label("In the whole book (1 page)").is_none(), "Where to detect closed");
    row_menu(&mut h, "Diagram 1 · ");
    h.get_by_label("Copy FEN").click_accesskit();
    h.run_steps(2);
    assert!(h.query_by_label("Open on the board").is_none(), "the row's menu closed");
    h.get_by_label_contains("Diagram 1 · ").click();
    h.run_steps(3);
    h.get_by_label("More actions").click();
    h.run_steps(2);
    h.get_by_label("Copy FEN").click_accesskit();
    h.run_steps(2);
    assert!(h.query_by_label("Redraw in the PDF…").is_none(), "the tab's ⋯ closed");
}

/// Plan A9-I15 (finding R4-06, WCAG 2.2 2.5.8): every control the pointer clicks in the Diagram
/// tab and the Chess diagrams panel beside it is at least 24 × 24 points; the first-time hint's
/// Dismiss was 20 (the header's Stop, 22, is `chess_panel_head`'s test's).
#[test]
fn the_diagram_tab_and_the_chess_panel_take_clicks_on_24_points_or_more() {
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    h.get_by_label_contains("Diagram 1 · ").click();
    h.run_steps(3);
    h.get_by_label("Dismiss");
    // From the Diagram tab's title to the rail at the window's right edge.
    let title = h.get_by_label("Page 1 · diagram 1 of 2").rect();
    let right = 1400.0 - 48.0;
    // Controls: what takes a click, less text that takes one only to be selected.
    let clickable = egui_kittest::kittest::By::new()
        .predicate(|n| n.data().supports_action(egui::accesskit::Action::Click) && n.role() != egui::accesskit::Role::Label);
    let small: Vec<String> = h
        .query_all(clickable)
        .filter(|n| {
            let r = n.rect();
            r.min.x >= title.min.x - 8.0 && r.max.x <= right && r.min.y >= title.min.y - 8.0
        })
        .filter(|n| n.rect().width() < 24.0 || n.rect().height() < 24.0)
        .map(|n| format!("{:?} {:?}", n.accesskit_node().label(), n.rect()))
        .collect();
    assert!(small.is_empty(), "under 24 points: {small:#?}");
}

/// Plan A9-I15 (finding R4-08, plan A9 §2.8.2): with nothing to review the main button is
/// Confirm, with no ▾ beside it; once the position is kept it is Confirmed, greyed out, until the
/// position changes.
#[test]
fn with_nothing_to_review_confirm_has_no_menu_and_then_says_confirmed() {
    let mut h = harness();
    scan_and_edit_second(&mut h);
    h.get_by_label("Confirm and next").click();
    h.run_steps(3);
    assert_eq!(kind(&h, 1).as_deref(), Some("Corrected"));
    to_list(&mut h);
    h.get_by_label_contains("Diagram 1 · ").click();
    h.run_steps(3);
    assert!(h.query_by_label("More ways to confirm").is_none(), "nothing to go on to");
    h.get_by_label("Confirm").click();
    h.run_steps(3);
    assert_eq!(kind(&h, 0).as_deref(), Some("Verified"));
    assert!(h.get_by_label("Confirmed").accesskit_node().is_disabled());
    shot(&mut h, "diagram-tab-confirmed.png");
    // A change: Confirm again.
    h.state_mut().chess.editor.as_mut().unwrap().position = pdfcraft_engine::chess::pdfcraft_chess::fen::parse(EDITED).unwrap();
    h.run_steps(2);
    assert!(!h.get_by_label("Confirm").accesskit_node().is_disabled());
}

/// Plan A9-I15 (task 7, finding R5-02; a bridge to step I17): the notice of what a scan found is
/// a polite status, which screen readers say when it appears.
#[test]
fn a_chess_notice_is_a_polite_status() {
    use egui::accesskit::{Live, Role};
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    let toast = h.get_all_by_role(Role::Status).find(|n| n.query_by_label("2 diagrams · 1 to review").is_some()).expect("the notice is a status");
    assert_eq!(toast.accesskit_node().live(), Live::Polite);
}

/// Plan A9-I17 (findings R4-09, R5-02; WCAG 2.2.1, 3.3.1, 4.1.3): what failed is an error notice
/// at the foot of the page area, an assertive alert to screen readers that stays until it is
/// dismissed, never gone in a few seconds; the same error twice is a node of its own each time,
/// so both are said. Before, a failed write was the toast: a polite status, gone in 3.5 s.
#[test]
fn a_failed_write_is_an_alert_that_stays_until_dismissed() {
    use egui::accesskit::{Live, Role};
    let mut h = harness();
    let id = h.state().views[0].id;
    let missing = std::env::temp_dir().join(format!("pdfcraft-i17-missing-{}", std::process::id())).join("no-folder").join("book.pgn");
    h.state_mut().export_chess_to(id, pdfcraft_engine::chess::export::ChessFormat::Pgn, &missing);
    h.run_steps(4);
    let alert = |h: &Harness<'static, PdfCraftApp>| {
        let node =
            h.get_all_by_role(Role::Alert).find(|n| n.query_all_by_label_contains("Couldn't write").next().is_some()).expect("the error is an alert");
        assert_eq!(node.accesskit_node().live(), Live::Assertive);
        node.accesskit_node().id()
    };
    let first = alert(&h);
    assert!(h.state().said().is_some_and(|s| s.starts_with("Couldn't write")), "{:?}", h.state().said());
    // 15 s later it is still there.
    h.run_steps(60);
    assert_eq!(alert(&h), first, "it stays");
    // The same error again: said again, a node of its own.
    h.state_mut().export_chess_to(id, pdfcraft_engine::chess::export::ChessFormat::Pgn, &missing);
    h.run_steps(4);
    assert_ne!(alert(&h), first, "a new node");
    // It stands in the page area, and Dismiss takes it away.
    let page = h.state().views[0].viewport_rect();
    let dismiss = h.get_by_label_contains("Dismiss: Couldn't write");
    assert!(page.contains_rect(dismiss.rect()), "{:?} in {page:?}", dismiss.rect());
    dismiss.click();
    h.run_steps(2);
    assert!(h.query_all_by_role(Role::Alert).all(|n| n.query_all_by_label_contains("Couldn't write").next().is_none()), "dismissed");
    assert_eq!(h.state().alert, None);
}

/// Plan A9-I17 (findings A6-26, R5-02): the notice of a confirmed correction is a polite status
/// whose text says what was done, its Undo beside it, at the foot of the page area: it never
/// covers the Diagram tab's footer (the toast did, in the window's middle).
#[test]
fn the_correction_notice_is_a_status_that_covers_no_footer() {
    use egui::accesskit::{Live, Role};
    let mut h = harness_with(boards(), 0.25, egui::vec2(1366.0, 768.0), None);
    scan_and_edit_second(&mut h);
    h.get_by_label("Confirm and next").click();
    h.run_steps(3);
    // The review is done too: said in the same notice, first (plan A9-I17).
    let said = "Review done: 1 of 1 checked · Diagram 2, page 1: Corrected";
    let status = h.get_all_by_role(Role::Status).find(|n| n.query_by_label(said).is_some()).expect("a status");
    assert_eq!(status.accesskit_node().live(), Live::Polite);
    // Where it is drawn: its words and its Undo.
    let words = status.get_by_label(said).rect();
    let notice = words.union(h.get_by_label("Undo: Diagram 2, page 1: Corrected").rect());
    let footer: Vec<egui::Rect> =
        ["More actions", "Confirm", "Confirm and next"].iter().flat_map(|l| h.query_all_by_label(l).map(|n| n.rect()).collect::<Vec<_>>()).collect();
    assert!(!footer.is_empty(), "the Diagram tab's footer is shown");
    for button in footer {
        assert!(!notice.intersects(button), "{button:?} under {notice:?}");
    }
    assert!(h.state().views[0].viewport_rect().contains_rect(notice), "in the page area");
}

/// Plan A9-I17 (finding R4-10, §2.8.1): the end of a scan is a notice of what the list holds,
/// "2 diagrams · 1 to review", with Review now, which opens the first diagram to review; it is a
/// polite status, a node of its own each time (a second scan saying the same is said again).
/// Before, it was "Diagrams found: 2" on the toast, with nothing to press.
#[test]
fn the_end_of_a_scan_says_what_to_review_with_review_now() {
    use egui::accesskit::{Live, Role};
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    let status = |h: &Harness<'static, PdfCraftApp>| {
        let node = h.get_all_by_role(Role::Status).find(|n| n.query_by_label("2 diagrams · 1 to review").is_some()).expect("a status");
        assert_eq!(node.accesskit_node().live(), Live::Polite);
        node.accesskit_node().id()
    };
    let first = status(&h);
    assert!(h.state().chess.editor.is_none());
    h.get_by_label("Review now: 2 diagrams · 1 to review").click();
    h.run_steps(3);
    let ed = h.state().chess.editor.as_ref().expect("Review now opens the editor");
    assert_eq!((ed.page, ed.index), (0, 1), "on the diagram to review");
    assert!(h.state().notice.is_none(), "the notice went with its button");
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    assert_ne!(status(&h), first, "said again: a node of its own");
}

/// Plan A9-I17 (review of #401, item 1): dismissing an error is no answer to the notice beside it:
/// the notice's Undo stays. Before, the press on × was a press outside the notice, which took it
/// away.
#[test]
fn dismissing_an_error_keeps_the_notices_undo() {
    let mut h = harness_with(boards(), 0.25, egui::vec2(1366.0, 768.0), None);
    scan_and_edit_second(&mut h);
    h.get_by_label("Confirm and next").click();
    h.run_steps(3);
    h.get_by_label("Undo: Diagram 2, page 1: Corrected");
    h.state_mut().use_chess_models_folder(std::path::PathBuf::from("relative"));
    h.run_steps(2);
    h.get_by_label_contains("Dismiss: relative").click();
    h.run_steps(2);
    assert!(h.state().alert.is_none(), "dismissed");
    h.get_by_label("Undo: Diagram 2, page 1: Corrected");
}

/// Plan A9-I17 (review of #401, item 4): an error of an export is taken away when the next export
/// works, so it never stands beside the success; an error of another action stays.
#[test]
fn an_export_that_works_takes_its_earlier_error_away() {
    let mut h = harness();
    let id = h.state().views[0].id;
    let dir = std::env::temp_dir().join(format!("pdfcraft-i17-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pgn = pdfcraft_engine::chess::export::ChessFormat::Pgn;
    h.state_mut().export_chess_to(id, pgn, &dir.join("no-folder").join("book.pgn"));
    h.run_steps(4);
    assert_eq!(h.state().alert.as_ref().and_then(|a| a.key), Some("export"), "{:?}", h.state().said());
    h.state_mut().export_chess_to(id, pgn, &dir.join("book.pgn"));
    h.run_steps(4);
    assert!(dir.join("book.pgn").exists(), "written");
    assert!(h.state().alert.is_none(), "the stale error went: {:?}", h.state().said());
    // Another action's error is not the export's to take away.
    h.state_mut().use_chess_models_folder(std::path::PathBuf::from("relative"));
    h.state_mut().export_chess_to(id, pgn, &dir.join("again.pgn"));
    h.run_steps(4);
    assert!(h.state().alert.as_ref().is_some_and(|a| a.text.contains("can't be used as the chess models folder")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan A9-I17: Undo on the notice of a book's PGN kept for a document that kept none takes the
/// PGN away again.
#[test]
fn the_notice_of_a_kept_books_pgn_undoes_it() {
    let mut h = harness();
    let id = h.state().views[0].id;
    h.state_mut().set_book_pgn(id, "book.pgn", RUY_PGN.as_bytes());
    h.run_steps(4);
    assert!(h.state().session.chess_book_pgn(id).is_some(), "kept");
    let said = h.state().said().unwrap_or_default().to_owned();
    assert!(said.starts_with("Book's PGN book.pgn: "), "{said}");
    h.get_by_label(&format!("Undo: {said}")).click();
    h.run_steps(3);
    assert!(h.state().session.chess_book_pgn(id).is_none(), "taken away");
}

/// Plan A9-I15 (task 7, finding A6-11): the Chess panel's Diagrams and Text are tabs to
/// assistive technology, not buttons.
#[test]
fn the_chess_panels_tabs_are_tabs() {
    let mut h = harness();
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(2);
    for tab in ["Diagrams", "Text"] {
        h.get_by_role_and_label(egui::accesskit::Role::Tab, tab);
    }
}

/// Plan A9-I15 (task 7, finding R5-07): the editor's board is named by its diagram, never by its
/// FEN, which a screen reader would spell out, and each of its 64 squares has its place on the
/// screen, for a magnifier that follows the cursor.
#[test]
fn the_editors_board_is_named_by_its_diagram_and_its_squares_have_bounds() {
    use egui::accesskit::Role;
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    h.get_by_label_contains("Diagram 1 · ").click();
    h.run_steps(3);
    let grid = h.get_by_role(Role::Grid);
    assert_eq!(grid.accesskit_node().label().as_deref(), Some("Diagram board, page 1, diagram 1"));
    let cells: Vec<_> = grid.get_all_by_role(Role::GridCell).collect();
    assert_eq!(cells.len(), 64);
    assert!(cells.iter().all(|c| c.accesskit_node().raw_bounds().is_some_and(|b| b.width() > 1.0)), "every square has its place");
}

/// Plan A9-I15 (task 7, finding R5-07): To move is a radio group of its two choices, named, in
/// the Diagram tab and in the classic editor.
#[test]
fn to_move_is_a_named_radio_group() {
    use egui::accesskit::Role;
    for classic in [false, true] {
        let mut h = harness();
        h.state_mut().chess.classic_editor = classic;
        assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
        h.run_steps(3);
        h.get_by_label_contains("Diagram 1 · ").click();
        h.run_steps(3);
        let group = h.get_by_role_and_label(Role::RadioGroup, "To move");
        assert_eq!(group.get_all_by_role(Role::RadioButton).count(), 2, "classic editor: {classic}");
    }
}

/// Plan A9-I15 (task 7, finding A6-25): the analysis board says whose move it is and the move,
/// with its pieces in words, never its FEN.
#[test]
fn the_analysis_board_says_its_side_move_and_pieces() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    let board = h.get_by_label("Board, White to move, move 1");
    let pieces = board.accesskit_node().description().unwrap_or_default();
    assert!(pieces.starts_with("White: Ke1, Qd1") && pieces.contains("Black: Ke8"), "{pieces}");
    if std::env::var("PDFCRAFT_CHESS_SHOTS").is_ok() {
        for theme in ["light", "dark"] {
            h.state_mut().set_option(&egui::Context::default(), "theme", theme).unwrap();
            h.run_steps(3);
            shot(&mut h, &format!("analysis-board-{theme}.png"));
        }
    }
}

/// Plan A9-I15 (task 7): a chess question is a modal dialog to assistive technology, which takes
/// the window behind it out of reach.
#[test]
fn a_chess_question_is_a_modal_dialog() {
    let mut h = harness();
    draft_second(&mut h);
    h.state_mut().request_close_tab(&egui::Context::default(), 0);
    h.run_steps(2);
    let dialog = h.get_by_role(egui::accesskit::Role::Dialog);
    assert!(dialog.accesskit_node().data().is_modal());
    dialog.get_by_label("Keep editing");
}

/// Plan A9-G5a (decision D17): the app keeps the diagram corrections and the books' PGNs in its
/// data folder's `chess` (where the command line keeps them too), after bringing in what it kept
/// before in the recovery folder's `chess`, which it leaves as it was. An earlier build that goes
/// on writing there is seen at the next start, and said.
#[test]
fn the_app_keeps_its_chess_stores_in_one_place_and_brings_in_the_earlier_ones() {
    use pdfcraft_engine::chess::DocKeys;
    use pdfcraft_engine::chess::corrections::{DirStore, Kind, NewCorrection};
    let dir = corrections_dir("chess-data");
    let (data, earlier) = (dir.join("data").join("chess"), dir.join("Recovery").join("chess"));
    let book = DocKeys { id0: None, path: Some("C:/books/Livro.pdf".into()), name: Some("Livro.pdf".into()), size: Some(1234) };
    let pages: Vec<String> = vec!["fnv:p0".into(), "fnv:p1".into()];
    let correct = |store: &DirStore, page: usize| {
        let new = NewCorrection { page, rect: [0.1, 0.1, 0.4, 0.4], orig: None, fen: "4k3/8/8/8/8/8/8/4K3 w - - 0 1".into(), kind: Kind::Corrected };
        store.update(&book, pages.len(), |f| f.set(new, 1, &pages)).unwrap();
    };
    let before = DirStore::new(earlier.join("corrections"));
    correct(&before, 0);
    let source = correction_files(&earlier.join("corrections"));
    let source_bytes: Vec<Vec<u8>> = source.iter().map(|n| std::fs::read(earlier.join("corrections").join(n)).unwrap()).collect();
    let mut app = crate::support::chess_app();
    app.set_option(&egui::Context::default(), "language", "en").unwrap();
    app.use_chess_data(data.clone(), Some(earlier.clone()));
    let here = DirStore::new(data.join("corrections"));
    assert_eq!(here.load(&book, 2).unwrap().file.live().count(), 1, "brought in");
    let after: Vec<Vec<u8>> = source.iter().map(|n| std::fs::read(earlier.join("corrections").join(n)).unwrap()).collect();
    assert_eq!(after, source_bytes, "the earlier folder left as it was");
    assert!(app.all_said().all(|t| !t.contains("brought in")), "nothing to say the first time");
    // The earlier build goes on writing there: the next start brings it in, and says so.
    correct(&before, 1);
    let mut next = crate::support::chess_app();
    next.set_option(&egui::Context::default(), "language", "en").unwrap();
    next.use_chess_data(data.clone(), Some(earlier.clone()));
    assert_eq!(here.load(&book, 2).unwrap().file.live().count(), 2);
    assert_eq!(next.said(), Some("Diagram corrections or books' PGNs an earlier PdfCraft changed were brought in."));
    let _ = std::fs::remove_dir_all(dir);
}

// ─── Plan A9-I0a: the Chess column ──────────────────────────────────────────────────────────

/// The Diagrams list again, when a diagram's editor is in its place (plan A9-I0a).
fn to_list(h: &mut Harness<'static, PdfCraftApp>) {
    if h.state().chess_diagram_shown() {
        h.get_by_label("Back to Diagrams").click();
        h.run_steps(3);
    }
}

/// The Chess column as the last frame drew it (plan A9-I0a).
fn chess_column(h: &Harness<'static, PdfCraftApp>) -> egui::Rect {
    h.ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique("pdfcraft-chess-column"))).expect("the Chess column is shown")
}

/// Plan A9-I0a (§2.8.0, findings R4-03, A6-14): at 1366 × 768 the chess surfaces are one
/// column, the Inspector's, measured region by region as the plan's sketches are: its tabs
/// Diagrams · Text · Board in a row over its top, beside the Inspector's; a diagram opened puts its editor in the list's
/// place (it had a 320 pt column of its own beside the page, which fell to 29 %); "‹ Diagrams"
/// and Esc go back to the list, the diagram's row taking the keyboard; the board is the third
/// tab; and the page keeps all the column, the Tools and the rail leave it.
#[test]
fn the_chess_surfaces_are_one_column_beside_the_page() {
    let (width, rail, tools) = (1366.0, 48.0, 272.0);
    let mut h = harness_sized(boards(), egui::vec2(width, 768.0));
    scan_and_edit_second(&mut h);
    let column = chess_column(&h);
    let page = h.state().views[0].viewport_rect();
    // The tabs, in a row at the column's top.
    let tabs: Vec<egui::Rect> = ["Diagrams", "Text", "Board"]
        .iter()
        .map(|name| h.get_by(|n| n.role() == egui::accesskit::Role::Tab && n.label().is_some_and(|l| l == *name)).rect())
        .collect();
    for (tab, next) in tabs.iter().zip(tabs.iter().skip(1)) {
        assert!(
            tab.min.x >= column.min.x - 0.5
                && tab.min.y >= column.min.y - 0.5
                && tab.max.y <= column.min.y + 30.0
                && tab.max.x <= next.min.x + 0.5
                && (tab.center().y - next.center().y).abs() < 1.0,
            "{tabs:?} over {column:?}"
        );
    }
    // The editor in the list's place, in the column.
    let board = h.get_by_label_contains("Diagram board, ").rect();
    assert!(column.contains_rect(board) && board.min.y > tabs[0].max.y, "the editor's board {board:?} under the tabs, in {column:?}");
    assert!(h.query_by_label_contains("Diagram 1 · ").is_none(), "the list gives the editor its place");
    assert!(h.state().chess_diagram_shown());
    // Nothing else beside the page: the window is the Tools, the page, the column and the rail.
    // What is left is the dividers between them (the Tools collapsed for the column, plan A9-I0a).
    let tools = if h.state().left_open() { tools } else { 0.0 };
    let rest = width - tools - page.width() - column.width() - rail;
    assert!(rest.abs() <= 16.0, "page {page:?}, column {column:?}: {rest} pt of something else");
    assert!(page.max.x <= column.min.x + 0.5, "the page left of the column");

    // Back: the list, the diagram's row with the keyboard.
    h.get_by_label("Back to Diagrams").click();
    h.run_steps(3);
    assert!(!h.state().chess_diagram_shown());
    assert!(h.get_by_label_contains("Diagram 2 · ").is_focused(), "the row the diagram was opened from");
    assert_eq!(h.state().chess.editor.as_ref().map(|e| (e.page, e.index)), Some((0, 1)), "still selected, its changes kept");
    // Opened again, and Esc: the list again.
    h.get_by_label_contains("Diagram 2 · ").click();
    h.run_steps(3);
    assert!(h.state().chess_diagram_shown());
    host_key(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
    assert!(!h.state().chess_diagram_shown(), "Esc goes back to the list");
    h.get_by_label_contains("Diagram 1 · ");

    // The board, the column's third tab: in the column, the page as wide as before.
    column_tab(&mut h, "Board");
    let board = h.get_by_label_contains("Board, ").rect();
    assert!(chess_column(&h).contains_rect(board), "{board:?} in {:?}", chess_column(&h));
    assert!((h.state().views[0].viewport_rect().width() - page.width()).abs() < 1.0, "the page keeps its width");
    // With PDFCRAFT_CHESS_SHOTS set, pictures of the column at 1366 × 768.
    shot(&mut h, "i0a-board-1366.png");
}

/// Plan A9-I0a: Read mode has the same column, tabs and master-detail.
#[test]
fn read_mode_has_the_same_chess_column() {
    let mut h = harness_sized(boards(), egui::vec2(1366.0, 768.0));
    assert!(h.state_mut().execute(&egui::Context::default(), "view.read_mode"));
    h.run_steps(3);
    scan_and_edit_second(&mut h);
    assert!(h.state().chess_diagram_shown(), "the editor in the list's place");
    let column = chess_column(&h);
    assert!(column.contains_rect(h.get_by_label_contains("Diagram board, ").rect()));
    h.get_by_label("Back to Diagrams").click();
    h.run_steps(3);
    h.get_by_label_contains("Diagram 2 · ");
    column_tab(&mut h, "Board");
    assert!(h.state().chess_board_shown());
    assert_eq!(h.get_all_by_label_contains("Board, ").count(), 1, "one board, in the column");
}

/// Plan A9-I0a: with PDFCRAFT_CHESS_SHOTS set, pictures of the Chess column at the plan's screens
/// (1366 × 768, 1360 × 705, 1440 × 900, 1920 × 1080): the list, a diagram's editor in its place,
/// and the board. At each, the editor and the board are inside the column.
#[test]
fn the_chess_column_at_the_plans_screens() {
    for (w, ht) in [(1366.0, 768.0), (1360.0, 705.0), (1440.0, 900.0), (1920.0, 1080.0)] {
        let mut h = harness_sized(boards(), egui::vec2(w, ht));
        assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
        h.run_steps(4);
        shot(&mut h, &format!("i0a-{w}x{ht}-list.png"));
        h.get_by_label_contains("Diagram 2 · ").click();
        h.run_steps(4);
        // From 1,600 pt the editor stands in the second column (the second PR of I0a).
        let column = chess_second(&h).unwrap_or_else(|| chess_column(&h));
        assert!(column.contains_rect(h.get_by_label_contains("Diagram board, ").rect()), "{w}: the editor in the column");
        shot(&mut h, &format!("i0a-{w}x{ht}-editor.png"));
        column_tab(&mut h, "Board");
        h.run_steps(2);
        assert!(chess_column(&h).contains_rect(h.get_by_label_contains("Board, ").rect()), "{w}: the board in the column");
        shot(&mut h, &format!("i0a-{w}x{ht}-board.png"));
    }
}

// ─── Nothing of the Chess column outside it (lane B's screenshots for the help, A9-E1) ──────

/// What of the Chess column, as the last frame drew it, lies outside it sideways: each node
/// assistive technology sees, and each shape painted under a clip inside the column, level with the
/// column, that starts in it and runs past its right edge or ends in it and runs past its left edge
/// (by more than half a point, a point for a shape's stroke). egui widens a column's content to its
/// widest child, and a right-to-left row too wide for it runs off to the left: one such row moves
/// every other with it.
fn outside_the_column(h: &Harness<'static, PdfCraftApp>, when: &str) -> Vec<String> {
    let column = chess_column(h);
    let (left, right) = (column.min.x, column.max.x);
    let outside = |r: egui::Rect, slack: f32| {
        let level = r.center().y > column.min.y && r.center().y < column.max.y;
        let off_right = r.min.x >= left - slack && r.min.x < right - slack && r.max.x > right + slack;
        let off_left = r.max.x <= right + slack && r.max.x > left + slack && r.min.x < left - slack;
        level && (off_right || off_left)
    };
    // The docking workspace's splitter on the column's edge is the workspace's, not the column's.
    let mut out: Vec<String> = h
        .query_all_by(|n| n.bounding_box().is_some() && n.role() != egui::accesskit::Role::Splitter)
        .filter(|n| outside(n.rect(), 0.5))
        .map(|n| format!("{when}: {:?} {:?} at {:?}", n.accesskit_node().role(), n.accesskit_node().label().unwrap_or_default(), n.rect()))
        .collect();
    for clipped in &h.output().shapes {
        let (clip, r) = (clipped.clip_rect, clipped.shape.visual_bounding_rect());
        let under_the_column = clip.min.x >= left - 1.0 && clip.max.x <= right + 1.0;
        if under_the_column && r.is_finite() && outside(r, 1.0) {
            let what = match &clipped.shape {
                egui::Shape::Text(text) => format!("the text {:?}", text.galley.text()),
                _ => "a shape".to_owned(),
            };
            out.push(format!("{when}: {what} at {r:?}"));
        }
    }
    out
}

/// The Board tab's tool rail (the column's left 34 points), as the last frame drew it: each of
/// its controls that ends below the column or the window.
fn rail_below_the_column(h: &Harness<'static, PdfCraftApp>, when: &str) -> Vec<String> {
    let column = chess_column(h);
    let rail = egui::Rect::from_min_max(column.min, egui::pos2(column.min.x + 34.0, f32::INFINITY));
    let bottom = column.max.y.min(h.ctx.content_rect().max.y) + 0.5;
    h.query_all_by(|n| n.bounding_box().is_some())
        .filter(|n| rail.contains(n.rect().center()) && n.rect().max.y > bottom)
        .map(|n| format!("{when}: the rail's {:?} at {:?}, under {bottom}", n.accesskit_node().label().unwrap_or_default(), n.rect()))
        .collect()
}

/// [`shot`] in the light theme, then the dark one (and back to light).
fn shot_light_and_dark(h: &mut Harness<'static, PdfCraftApp>, name: &str) {
    if std::env::var("PDFCRAFT_CHESS_SHOTS").is_err() {
        return;
    }
    shot(h, &format!("{name}-light.png"));
    h.state_mut().set_option(&egui::Context::default(), "theme", "dark").unwrap();
    h.run_steps(3);
    shot(h, &format!("{name}-dark.png"));
    h.state_mut().set_option(&egui::Context::default(), "theme", "light").unwrap();
    h.run_steps(3);
}

/// Choose the Chess column's tab at `place` (0 Diagrams, 1 Text, 2 Board), whatever the language.
fn column_tab_at(h: &mut Harness<'static, PdfCraftApp>, place: usize) {
    let column = chess_column(h);
    h.query_all_by(|n| n.role() == egui::accesskit::Role::Tab && n.data().position_in_set() == Some(place + 1))
        .find(|n| column.x_range().contains(n.rect().center().x))
        .expect("the Chess column's tab")
        .click();
    h.run_steps(3);
}

/// Lane B's screenshots for the help (A9-E1), at the reference screen (1366 × 768, the Tools
/// collapsed for the column), in Brazilian Portuguese and in English: nothing of the Chess column
/// is outside it, on any of its three tabs — before a scan, with diagrams read, the Text tab, the
/// Board tab, the document's games in the moves' place (the Move list beside the page) and In the
/// book by material — and the Board tab's rail ends inside the window, the tools it has no room
/// for under its ⋯. Before, in Portuguese, the panel's header asked for more than the 360-point
/// column, and egui widened the column's content to it (the header's ⋯ and every row's state went
/// under the window's rail); the games list's header ran 59 points off to the left, taking the
/// list with it; and the rail's last button, the chess window's, was drawn under the window's
/// bottom edge. Pictures of each, light and dark, with `PDFCRAFT_CHESS_SHOTS`.
#[test]
fn nothing_of_the_chess_column_is_outside_it_at_1366() {
    let mut found = Vec::new();
    for language in ["pt-br", "en"] {
        let mut h = harness_sized(boards(), egui::vec2(1366.0, 768.0));
        h.state_mut().set_option(&egui::Context::default(), "language", language).unwrap();
        // The chess window's button on the rail, as on the desktop: kittest draws other windows
        // inside the main one, and the rail leaves the button out there.
        h.ctx.set_embed_viewports(false);
        h.state_mut().choose_right_panel(Some(RightPanel::Chess));
        h.run_steps(4);
        assert!(!h.state().left_open(), "{language}: the Tools collapsed for the column");
        let look = |h: &mut Harness<'static, PdfCraftApp>, found: &mut Vec<String>, what: &str| {
            found.extend(outside_the_column(h, &format!("{language}, {what}")));
            shot_light_and_dark(h, &format!("e1-{language}-{what}"));
        };
        look(&mut h, &mut found, "diagrams-before-a-scan");
        assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
        h.run_steps(4);
        assert!(diagrams(&h) > 0, "{language}: the diagrams read");
        look(&mut h, &mut found, "diagrams");
        column_tab_at(&mut h, 1);
        look(&mut h, &mut found, "text");
        column_tab_at(&mut h, 2);
        assert!(h.state().chess_board_shown(), "{language}: the Board tab");
        look(&mut h, &mut found, "board");
        found.extend(rail_below_the_column(&h, &format!("{language}, board")));
        if language == "en" {
            // The rail's tools with no room on it are under its ⋯, the chess window's among them.
            match h.query_by_label("More board tools") {
                Some(more) => {
                    more.click();
                    h.run_steps(2);
                    if h.query_by_label("Chess in its own window").is_none() {
                        found.push("en, board: the rail's ⋯ has no Chess in its own window".to_owned());
                    }
                    shot_light_and_dark(&mut h, "e1-en-board-more-tools");
                    h.key_press(egui::Key::Escape);
                    h.run_steps(2);
                }
                // Every tool on the rail, the chess window's too.
                None if h.query_by_label("Chess in its own window").is_some() => {}
                None => found.push("en, board: the rail has neither Chess in its own window nor a ⋯ (More board tools)".to_owned()),
            }
        }
        // The document's games in the moves' place, the moves beside the page.
        assert!(h.state_mut().execute(&egui::Context::default(), "chess.move_list"));
        h.run_steps(4);
        assert!(h.state().chess_moves_docked(), "{language}: the Move list beside the page");
        look(&mut h, &mut found, "board-games");
        found.extend(rail_below_the_column(&h, &format!("{language}, board-games")));
        // In the book by material (plan A9-N16b), with its pawns' kinds.
        assert!(h.state_mut().execute(&egui::Context::default(), "chess.find_material"));
        h.run_steps(3);
        look(&mut h, &mut found, "board-material");
    }
    assert!(found.is_empty(), "outside the Chess column at 1366 × 768:\n{}", found.join("\n"));
}

// ─── Plan A9-I0a: the columns the window's width allows ─────────────────────────────────────

/// The second column beside the Chess column, as the last frame drew it (from 1,600 pt).
fn chess_second(h: &Harness<'static, PdfCraftApp>) -> Option<egui::Rect> {
    h.ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique("pdfcraft-chess-second")))
}

/// Plan A9-I0a (§2.8.0, finding R4-03): at 1360 × 705 (1366 × 768 less the system's bars), a
/// diagram opened leaves the page at least 940 pt and the page fitted to its width at 60 % or
/// more (it had 390 pt and 29 %): the Chess column is 360 pt and the Tools panel is collapsed,
/// once a session, with a notice whose Undo brings it back. The same window a second time keeps
/// the Tools open, and a Chess column the user widened keeps its width.
#[test]
fn at_1366_a_diagram_opened_leaves_the_page_940_points() {
    // Opening the column collapses the Tools, with a notice whose Undo brings them back.
    let mut h = harness_sized(boards(), egui::vec2(1360.0, 705.0));
    assert!(h.state().left_open(), "the Tools panel shows");
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(3);
    assert!(!h.state().left_open(), "the Tools panel collapsed");
    h.get_by_label("Tools panel collapsed");
    h.get_by_label("Undo: Tools panel collapsed").click();
    h.run_steps(3);
    assert!(h.state().left_open(), "Undo brings the Tools back");
    // Once a session: the column closed and opened again leaves them.
    h.state_mut().choose_right_panel(None);
    h.run_steps(2);
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(3);
    assert!(h.state().left_open(), "collapsed once a session");
    // A diagram opened in a new session: the page keeps 940 pt.
    let mut h = harness_sized(boards(), egui::vec2(1360.0, 705.0));
    scan_and_edit_second(&mut h);
    h.run_steps(2);
    let (column, page) = (chess_column(&h), h.state().views[0].viewport_rect());
    assert!((column.width() - 360.0).abs() <= 2.0, "one column of 360 pt: {column:?}");
    assert!(page.width() >= 940.0, "the page keeps 940 pt: {page:?}");
    assert!(chess_second(&h).is_none(), "one column below 1,600 pt");
    assert!(h.state().chess_diagram_shown(), "the editor in the list's place");
    assert!(h.state_mut().execute(&egui::Context::default(), "view.fit_width_scrolling"));
    h.run_steps(3);
    let zoom = h.state().views[0].zoom();
    assert!(zoom >= 0.6, "fitted to its width at {zoom}");
    assert!(!h.state().left_open(), "the Tools panel collapsed");
    shot(&mut h, "i0a-1360x705.png");
}

/// Plan A9-I0a (decision 3): the budget never undoes what the user did in the session: the
/// Inspector dragged wider keeps its width when the Chess column opens.
#[test]
fn a_column_the_user_sized_keeps_its_width() {
    let mut h = harness_sized(boards(), egui::vec2(1360.0, 705.0));
    h.state_mut().choose_right_panel(Some(RightPanel::Comments));
    h.run_steps(3);
    // The user drags the Inspector to 500 pt (the workspace's divider sends this action).
    crate::support::right_panel_width(h.state_mut(), 500.0);
    h.run_steps(2);
    let before = 500.0_f32;
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(3);
    assert!((chess_column(&h).width() - before).abs() <= 2.0, "{before} kept: {:?}", chess_column(&h));
}

/// Plan A9-I0a: from 1,600 pt the Chess column has a second column beside it, the diagram being
/// edited, else the board; the list stays in sight beside the editor.
#[test]
fn from_1600_the_editor_or_the_board_stands_beside_the_column() {
    let mut h = harness_sized(boards(), egui::vec2(1700.0, 900.0));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(4);
    let second = chess_second(&h).expect("two columns");
    assert!((chess_column(&h).width() - 360.0).abs() <= 2.0 && (second.width() - 360.0).abs() <= 2.0, "{:?} {second:?}", chess_column(&h));
    assert!(second.contains_rect(h.get_by_label_contains("Board, ").rect()), "the board beside the list");
    h.get_by_label_contains("Diagram 2 · ").click();
    h.run_steps(3);
    assert!(second.contains_rect(h.get_by_label_contains("Diagram board, ").rect()), "the editor beside the list");
    assert!(chess_column(&h).contains_rect(h.get_by_label_contains("Diagram 1 · ").rect()), "the list stays");
    assert!(h.state().views[0].viewport_rect().width() >= 1700.0 - 720.0 - 48.0 - 272.0 - 4.0);
    shot(&mut h, "i0a-1700x900.png");
}

/// Plan A9-I0a (§2.8.0, findings R5-04): at 200 % of a 1366 × 768 screen (680 × 352 pt) the page
/// or the Chess column shows, never both: the column takes the page's place, every control of it
/// inside the window (Export ran off the column's edge), and F6 or its page button switch to the
/// page and back, the keyboard going along.
#[test]
fn under_1000_points_the_page_or_the_column_shows() {
    no_piece_model();
    let mut h = Harness::builder().with_size(egui::vec2(680.0, 352.0)).with_pixels_per_point(2.0).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::support::inline_chess_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.open_bytes(&egui::Context::default(), "boards.pdf", None, boards()).unwrap();
        app
    });
    h.run_steps(4);
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(4);
    let window = h.ctx.content_rect();
    assert!(window.width() < 1000.0, "{window:?}");
    let column = chess_column(&h);
    assert!(column.width() > window.width() * 0.8, "the column in the page's place: {column:?} in {window:?}");
    assert!(h.query_by_label_contains("Diagram 1 · ").is_some(), "the list in the column");
    let focusable: Vec<_> = h.query_all_by(|n| n.data().supports_action(egui::accesskit::Action::Focus)).collect();
    let mut seen = 0;
    // Across, every control in sight is inside the column and the window; down, the list scrolls
    // (a row cut by the window's foot is scrolled to).
    let shown = column.intersect(window);
    for node in focusable.iter().filter(|n| shown.contains(n.rect().center())) {
        let r = node.rect();
        let name = node.accesskit_node().label().unwrap_or_default();
        assert!(column.min.x - 0.5 <= r.min.x && r.max.x <= column.max.x.min(window.max.x) + 0.5, "{name:?} {r:?} out of {column:?}");
        seen += 1;
    }
    assert!(seen >= 5, "the column's controls: {seen}");
    host_key(&mut h, egui::Modifiers::NONE, egui::Key::F6);
    assert!(h.state().chess.budget.show_page, "F6: the page");
    assert!(h.query_by_label_contains("Diagram 1 · ").is_none(), "the column gave the page its place");
    host_key(&mut h, egui::Modifiers::NONE, egui::Key::F6);
    assert!(!h.state().chess.budget.show_page, "F6: the column again");
    h.run_steps(2);
    assert!(h.ctx.memory(|m| m.focused()).is_some(), "the keyboard went with it");
    h.get_by_label("Show the page (F6)").click();
    h.run_steps(3);
    assert!(h.state().chess.budget.show_page);
}

// ─── Plan A9, G3b: the games on the engine's store ───────────────────────────────────────────

/// Plan A9-G3b (§2.3): the app's games are in the engine's store, which the command line writes
/// too. Two games a tool imports while the app has three in memory are kept when the app autosaves
/// next (the write merges with the file, never over it; before: three), and come into the list.
/// The file names the document without its path, and the next session has all five.
#[test]
fn the_apps_autosave_keeps_the_games_a_tool_added() {
    use pdfcraft_engine::chess::games_store::{DirStore, GameRecord, GamesFile, Owner};
    use pdfcraft_engine::chess::pdfcraft_chess::game::Game;
    let s = store("merge");
    let path = s.dir().join("book.pdf").to_string_lossy().into_owned();
    let mut h = session(&s, "book.pdf", Some(&path), boards());
    h.state_mut().chess.board_mut().play_uci_line(&["e2e4".into()]);
    for m in ["d2d4", "c2c4"] {
        assert!(h.state_mut().execute(&egui::Context::default(), "chess.game.new"));
        h.state_mut().chess.board_mut().play_uci_line(&[m.into()]);
    }
    h.state_mut().flush_chess_games();
    h.state_mut().settle_chess_games();
    let files = chess_files(&s);
    assert_eq!(files.len(), 1);
    // A tool imports two games into the same document, merging into the running app's games.
    let keys = {
        let app = h.state();
        app.session.get(app.views[0].id).unwrap().doc_keys()
    };
    let store = DirStore::new(s.dir().join("chess").join("games"));
    let mut imported = GamesFile::empty(pdfcraft_engine::chess::corrections::DocRecord::new(&keys, 1));
    for (uid, moves) in [("cli-1", "g1f3"), ("cli-2", "b2b3")] {
        let mut g = Game::standard();
        g.play_uci(moves).unwrap();
        imported.games.push(GameRecord::of_game(uid.into(), 1, &g).unwrap());
    }
    let alive = |_: &str| true;
    let refused = store.keep(&keys, 1, imported.clone(), &Owner { me: None, live: &alive, merge: false });
    assert!(refused.is_err(), "the app autosaves these games: a tool must ask to merge");
    store.keep(&keys, 1, imported, &Owner { me: None, live: &alive, merge: true }).unwrap();
    // The app changes one of its games and autosaves.
    h.state_mut().chess.board_mut().play_uci_line(&["e7e5".into()]);
    h.state_mut().flush_chess_games();
    h.state_mut().settle_chess_games();
    let file = s.dir().join("chess").join("games").join(&files[0]);
    let text = std::fs::read_to_string(&file).unwrap();
    let kept: serde_json::Value = serde_json::from_str(&text).unwrap();
    let live: Vec<&str> =
        kept["games"].as_array().unwrap().iter().filter(|g| g["deleted"] != true).map(|g| g["pgn"].as_str().unwrap_or_default()).collect();
    assert_eq!(live.len(), 5, "the app's three and the tool's two: {live:?}");
    assert!(!text.contains("pdfcraft-chess-games-merge"), "no path in clear: {text}");
    assert_eq!(games(h.state()).0, ["1. e4", "1. d4", "1. c4 e5", "1. Nf3", "1. b3"], "taken into the list");
    drop(h);
    let h = session(&s, "book.pdf", Some(&path), boards());
    assert_eq!(games(h.state()).0.len(), 5, "and the next session has them");
}

/// Plan A9-G3b: the games an earlier build autosaved (`<id>.games` in the recovery folder's
/// `chess`) come back in this build, and that file is left as it was.
#[test]
fn the_games_an_earlier_build_autosaved_come_back() {
    let s = store("earlier");
    let dir = s.dir().join("chess");
    std::fs::create_dir_all(&dir).unwrap();
    let size = boards().len();
    let header = format!(
        r#"{{"format":"pdfcraft-chess-games","version":1,"keys":{{"name":"boards.pdf","size":{size}}},"instance":"instance-1-0.lock","games":2}}"#
    );
    let body = r#"{"active":1,"games":[{"pgn":"1. e4 e5 *","current":[0,0]},{"pgn":"1. d4 *","flipped":true}],"trash":[]}"#;
    let v1 = format!("{header}\n{body}\n");
    std::fs::write(dir.join("18c2f-1a-0.games"), &v1).unwrap();
    let h = session(&s, "boards.pdf", None, boards());
    assert_eq!(games(h.state()), (vec!["1. e4 e5".to_owned(), "1. d4".to_owned()], 1));
    assert!(h.state().chess.board().flipped);
    assert_eq!(std::fs::read_to_string(dir.join("18c2f-1a-0.games")).unwrap(), v1, "left as it was");
}

/// Plan A9-G2c (R3-04): a page inserted before the page a game came from takes the game's
/// diagram and the moves read on it along (Show in PDF goes to the page that moved), and the
/// next session finds them there too.
#[test]
fn a_page_inserted_before_takes_the_games_pages_along() {
    use pdfcraft_engine::chess::pdfcraft_chess::game::NodeSource;
    let s = store("anchors");
    let path = s.dir().join("book.pdf").to_string_lossy().into_owned();
    let mut h = session(&s, "book.pdf", Some(&path), boards());
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    h.state_mut().open_chess_board(0, 0);
    h.run_steps(2);
    {
        let b = h.state_mut().chess.board_mut();
        b.play_uci_line(&["e2e4".into()]);
        let e4 = b.game().current();
        assert!(b.game_mut().unwrap().set_source(e4, Some(NodeSource { page: 0, rect_user: [60.0, 500.0, 90.0, 512.0] })));
    }
    h.state_mut().flush_chess_games();
    h.state_mut().settle_chess_games();
    assert!(h.state_mut().apply_edit(&egui::Context::default(), Edit::InsertBlankPage { at: 0, width: 600.0, height: 800.0 }));
    h.run_steps(3);
    let pages = |h: &Harness<'static, PdfCraftApp>| {
        let b = h.state().chess.board();
        let e4 = b.game().node_at(&pdfcraft_engine::chess::pdfcraft_chess::game::NodePath::new(vec![0])).unwrap();
        (b.source.map(|s| s.page), b.game().source(e4).map(|s| s.page))
    };
    assert_eq!(pages(&h), (Some(1), Some(1)), "the diagram and the move follow their page");
    h.state_mut().flush_chess_games();
    h.state_mut().settle_chess_games();
    let app = h.state_mut();
    crate::support::answer_saves(Some(path.clone()));
    assert!(app.save_active(&egui::Context::default(), pdfcraft_ui_egui::SaveTarget::InPlace));
    drop(h);
    let bytes = std::fs::read(&path).unwrap();
    let h = session(&s, "book.pdf", Some(&path), bytes);
    assert_eq!(pages(&h), (Some(1), Some(1)), "and come back there");
}

// ─── Plan A9-I0b: the board never scrolls ───────────────────────────────────────────────────

/// The Board tab's regions as the last frame measured them (plan A9-I0b): header, board,
/// navigation, engine, trail, moves, bar.
fn board_regions(h: &Harness<'static, PdfCraftApp>) -> [egui::Rect; 7] {
    h.ctx.data(|d| d.get_temp::<[egui::Rect; 7]>(egui::Id::unique("pdfcraft-chess-board-regions"))).expect("the Board tab is drawn")
}

/// A main line of `n` moves, the knights going out and back (Nf3 Nf6 Ng1 Ng8 …).
fn dance(n: usize) -> String {
    let steps = ["Nf3", "Nf6", "Ng1", "Ng8"];
    let mut pgn = String::new();
    for i in 0..n {
        if i % 2 == 0 {
            pgn.push_str(&format!("{}. ", i / 2 + 1));
        }
        pgn.push_str(steps[i % 4]);
        pgn.push(' ');
    }
    pgn.push('*');
    pgn
}

/// The height of a row of the notation as drawn: the smallest step down between two of its
/// moves' rows.
fn row_pitch(h: &Harness<'static, PdfCraftApp>) -> f32 {
    let mut ys: Vec<f32> = h.query_all_by_label_contains("knight ").map(|n| n.rect().min.y).collect();
    ys.sort_by(f32::total_cmp);
    ys.windows(2).map(|w| w[1] - w[0]).filter(|d| *d > 1.0).fold(f32::INFINITY, f32::min)
}

/// Plan A9-I0b (§2.8.0 sketch (d), findings A6-12, A6-24): at 1366 × 768 (1360 × 705 inside) the
/// Board tab never scrolls. The board, its navigation, the engine's three lines, the trail, seven
/// rows of moves or more and the bar Game ▾ · Comment · FEN/PGN ▾ are all inside the Chess
/// column, each under the one before; without the engine the moves have ten rows or more. The
/// list was a 120 pt scroll area inside a panel that scrolled too, with the fields under it.
#[test]
fn the_board_tab_never_scrolls() {
    let mut h = harness_sized(boards(), egui::vec2(1360.0, 705.0));
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, &dance(120), &[0]);
    // The engine on (one that cannot start: its rows are kept all the same).
    h.state_mut().chess.study.engine_path = Some("this-engine-does-not-exist-anywhere.exe".into());
    h.state_mut().chess.study.analysis = true;
    h.run_steps(4);
    let column = chess_column(&h);
    let window = h.ctx.content_rect();
    let inside = |r: egui::Rect| column.contains_rect(r.shrink(0.5)) && window.contains_rect(r.shrink(0.5));
    let board = h.get_by_label_contains("Board, ").rect();
    let moves = h.get_by_label("Moves").rect();
    assert!(inside(board), "the board {board:?} in the column {column:?}");
    assert!(inside(moves), "the moves {moves:?} in the column {column:?}, not under its edge");
    let rows = row_pitch(&h);
    assert!(rows.is_finite() && moves.height() >= 7.0 * rows - 1.0, "{} rows of {rows} pt with the engine", moves.height() / rows);
    // Compact rows leave the board its room: 96 pt with the panel's 29 pt rows.
    assert!(rows <= 24.0 && board.width() >= 140.0, "rows of {rows} pt, the board {board:?}");
    // The regions, one under the other, the bar at the column's foot.
    let regions = board_regions(&h);
    let [header, square, nav, engine, trail, list, bar] = regions;
    for (a, b) in regions.iter().zip(regions.iter().skip(1)) {
        assert!(a.max.y <= b.min.y + 0.5, "{regions:?}");
    }
    for r in regions {
        assert!(inside(r) || r.height() == 0.0, "{r:?} in {column:?}");
    }
    assert!((header.height(), nav.height(), trail.height(), bar.height()) == (28.0, 28.0, 20.0, 24.0), "{regions:?}");
    assert!((engine.height() - 60.0).abs() < 0.5, "three lines of 20 pt: {engine:?}");
    assert!(square.contains_rect(board.shrink(0.5)) && list.contains_rect(moves.shrink(0.5)));
    assert!(column.max.y - bar.max.y < 16.0, "the bar at the column's foot: {bar:?} {column:?}");
    for name in ["Previous move (Left arrow)", "Flip board"] {
        assert!(nav.contains_rect(h.get_by_label(name).rect().shrink(0.5)), "{name} in the navigation row");
    }
    for name in ["Game", "Comment", "FEN/PGN"] {
        assert!(bar.contains_rect(h.get_by_label(name).rect().shrink(0.5)), "{name} in the bar {bar:?}");
    }
    assert!(header.contains(h.get_by_label("Stop the analysis").rect().center()));
    assert!(h.query_by_label("Move number:").is_none() && h.query_by_label("To move:").is_none(), "no set-up controls in Navigate (A6-24)");
    // The wheel over the board scrolls nothing.
    h.hover_at(board.center());
    h.run_steps(1);
    h.event(egui::Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -300.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(3);
    assert_eq!(h.get_by_label_contains("Board, ").rect(), board, "the board stays where it is");
    shot(&mut h, "i0b-1360x705-engine.png");
    // Without the engine: ten rows and more.
    h.state_mut().chess.study.analysis = false;
    h.run_steps(4);
    let moves = h.get_by_label("Moves").rect();
    assert!(inside(moves) && moves.height() >= 10.0 * rows - 1.0, "{} rows without the engine", moves.height() / rows);
    shot(&mut h, "i0b-1360x705.png");
    // With PDFCRAFT_CHESS_SHOTS set, the plan's other screens, the engine on.
    h.state_mut().chess.study.analysis = true;
    for (w, ht) in [(1366.0, 768.0), (1440.0, 900.0), (1920.0, 1080.0)] {
        h.set_size(egui::vec2(w, ht));
        h.run_steps(4);
        let moves = h.get_by_label("Moves").rect();
        let column = chess_second(&h).unwrap_or_else(|| chess_column(&h));
        assert!(column.contains_rect(moves.shrink(0.5)), "{w}: {moves:?} in {column:?}");
        shot(&mut h, &format!("i0b-{w}x{ht}.png"));
    }
}

/// Plan A9-I0b (§2.8.0, R5-04): at 200 % of a 1366 × 768 screen (680 × 352 pt) the Board tab
/// still fits its column: every control in sight is inside it and the window, the bar at its
/// foot.
#[test]
fn at_200_percent_the_board_tab_fits_its_column() {
    no_piece_model();
    let mut h = Harness::builder().with_size(egui::vec2(680.0, 352.0)).with_pixels_per_point(2.0).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::support::inline_chess_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.open_bytes(&egui::Context::default(), "boards.pdf", None, boards()).unwrap();
        app
    });
    h.run_steps(4);
    h.state_mut().show_chess_board();
    h.run_steps(4);
    put_game(&mut h, &dance(40), &[0]);
    h.run_steps(3);
    let (column, window) = (chess_column(&h), h.ctx.content_rect());
    let shown = column.intersect(window);
    let mut seen = 0;
    for node in h.query_all_by(|n| n.data().supports_action(egui::accesskit::Action::Focus)).filter(|n| shown.contains(n.rect().center())) {
        let r = node.rect();
        let name = node.accesskit_node().label().unwrap_or_default();
        // The moves' rows scroll in their own area; the rest is inside the column.
        assert!(column.min.x - 0.5 <= r.min.x && r.max.x <= column.max.x.min(window.max.x) + 0.5, "{name:?} {r:?} out of {column:?}");
        seen += 1;
    }
    assert!(seen >= 8, "the tab's controls: {seen}");
    let bar = board_regions(&h)[6];
    assert!(bar.max.y <= window.max.y + 0.5 && bar.max.y <= column.max.y + 0.5, "the bar in the window: {bar:?} {window:?}");
    for name in ["Game", "Comment", "FEN/PGN"] {
        assert!(bar.contains_rect(h.get_by_label(name).rect().shrink(0.5)), "{name}");
    }
    shot(&mut h, "i0b-680x352.png");
}

/// Plan A9-I0b (finding R8-07): in columns too, a long game builds only the rows in view (and the
/// one with the move shown): every one of its rows was built every frame.
#[test]
fn the_moves_in_columns_build_only_the_rows_in_view() {
    let mut h = harness();
    h.state_mut().set_option(&egui::Context::default(), "move-list-layout", "columns").unwrap();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, &dance(600), &[0]);
    h.run_steps(6);
    let built = h.query_all_by_label("knight f3").count();
    assert!(built > 0 && built < 60, "{built} of 150 knight-f3 moves built");
    // At the end, the move shown is built and in view.
    h.state_mut().chess.board_mut().game_mut().unwrap().go_to(usize::MAX);
    h.run_steps(6);
    let last = h.get_all_by_label("knight g8").last().expect("the last move built").rect();
    assert!(h.get_by_label("Moves").rect().intersects(last), "{last:?} in view");
}

/// Plan A9-I0b (§2.8.0: the bar took the sections' place): Game ▾ has the number of the game's
/// first move, its details and the document's games, the last two in the moves' place; FEN/PGN ▾
/// copies, and puts the FEN and PGN fields in the moves' place; "‹ Moves" and Esc go back.
/// Comment opens the comment fields under the moves.
#[test]
fn the_bar_holds_the_game_the_comment_and_the_fields() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    put_game(&mut h, "1. e4 e5 2. Nf3 *", &[0, 0, 0]);
    let moves = h.get_by_label("Moves").rect();
    // Game ▾: its details in the moves' place, then back.
    h.get_by_label("Game").click();
    h.run_steps(2);
    h.get_by_label("The game starts at move:");
    h.get_by_label("Game details").click();
    h.run_steps(3);
    assert!(h.query_by_label("Moves").is_none(), "the details in the moves' place");
    assert!(moves.contains(h.get_by_label("Event").rect().center()), "where the moves were");
    h.get_by_label("Back to the moves").click();
    h.run_steps(2);
    h.get_by_label("Moves");
    // The document's games, then Esc.
    h.get_by_label("Game").click();
    h.run_steps(2);
    h.get_by_label("Games in this document (1)").click();
    h.run_steps(3);
    h.get_by_label("Save all games as PGN…");
    click_board_title(&mut h);
    host_key(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
    h.get_by_label("Moves");
    // FEN/PGN ▾: the two fields in the moves' place.
    h.get_by_label("FEN/PGN").click();
    h.run_steps(2);
    h.get_by_label("Copy FEN");
    h.get_by_label("Edit the FEN and the PGN").click();
    h.run_steps(3);
    let pgn = h.get_by_label("PGN").rect();
    assert!(moves.contains(h.get_by_label("FEN").rect().center()) && pgn.height() > 100.0, "the PGN field fills the place: {pgn:?}");
    h.get_by_label("Back to the moves").click();
    h.run_steps(2);
    // Comment: the fields under the moves, and off again.
    assert!(h.query_by_label("Comment on this move").is_none());
    h.get_by_label("Comment").click();
    h.run_steps(3);
    let field = h.get_by_label("Comment on this move").rect();
    assert!(field.min.y >= h.get_by_label("Moves").rect().max.y - 0.5 && field.max.y <= board_regions(&h)[6].min.y + 0.5, "{field:?}");
    h.get_by_label("Comment").click();
    h.run_steps(3);
    assert!(h.query_by_label("Comment on this move").is_none());
}

// ─── Plan A9-I0c: the chess window and the breakpoints ──────────────────────────────────────

/// Plan A9-I0c (§2.8.0, finding R4-13): from 1,920 pt the two columns are 420 pt wide and the
/// diagram's editor board takes up to 380 pt of them (it stayed at 280 with 400 pt blank under it).
#[test]
fn from_1920_the_columns_are_420_and_the_editors_board_380() {
    let mut h = harness_sized(boards(), egui::vec2(1920.0, 1080.0));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(4);
    h.get_by_label_contains("Diagram 2 · ").click();
    h.run_steps(4);
    let (column, second) = (chess_column(&h), chess_second(&h).expect("two columns from 1,600 pt"));
    assert!((column.width() - 420.0).abs() <= 2.0 && (second.width() - 420.0).abs() <= 2.0, "{column:?} {second:?}");
    let board = h.get_by_label_contains("Diagram board, ").rect();
    assert!(second.contains_rect(board) && board.width() >= 379.0, "the editor's board: {board:?}");
    shot(&mut h, "i0c-1920x1080-editor.png");
}

/// Plan A9-I0c (§2.8.0 sketch (f), findings A6-12, R4-12): the chess window of 960 × 704 has the
/// board on the left and a column beside it with the tabs Moves · Diagrams · Text; the moves are
/// whole in the window (they started under its edge); the Diagrams tab is master-detail as the
/// Chess column is, the diagram's editor in the list's place in the window (it opened in the main
/// window), and "‹ Diagrams" goes back to the list.
#[test]
fn the_chess_window_has_the_column_and_its_master_detail() {
    let mut h = harness_restoring(window_settings(serde_json::json!({"detached": true, "size": [960.0, 704.0]})));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(4);
    // The scan showed its list in the window's column; the moves are its first tab.
    in_window(&h, "Moves").click();
    h.run_steps(2);
    put_game(&mut h, &dance(80), &[0]);
    let board = h.get_by_label_contains("Board, ").rect();
    assert!(board.width() >= 500.0, "the board as large as the window's height allows: {board:?}");
    let moves = moves_region(&h).rect();
    let window = h.get_all_by_label("Chess").find(|n| n.query_by_label(BACK).is_some()).expect("the chess window").rect();
    assert!(moves.min.x > board.max.x && window.contains_rect(moves.shrink(0.5)), "the moves beside the board, whole: {moves:?} {window:?}");
    in_window(&h, "FEN/PGN");
    // The Diagrams tab: the list, a diagram opened in its place, and back.
    in_window(&h, "Diagrams").click();
    h.run_steps(3);
    h.get_all_by_label("Chess").find(|n| n.query_by_label(BACK).is_some()).expect("the chess window").get_by_label_contains("Diagram 2 · ").click();
    h.run_steps(4);
    let editor = in_window(&h, "Back to Diagrams").rect();
    assert!(window.contains_rect(editor), "the editor in the window: {editor:?}");
    assert_eq!(h.get_all_by_label_contains("Diagram board, ").count(), 1, "one editor, in the window");
    assert!(!h.state().chess_diagram_shown(), "not in the main window's column");
    shot(&mut h, "i0c-window-960x704.png");
    in_window(&h, "Back to Diagrams").click();
    h.run_steps(3);
    assert!(
        h.get_all_by_label("Chess")
            .find(|n| n.query_by_label(BACK).is_some())
            .expect("the chess window")
            .query_by_label_contains("Diagram 2 · ")
            .is_some(),
        "the list again"
    );
    // Esc goes back too, from the window's editor.
    h.get_all_by_label("Chess").find(|n| n.query_by_label(BACK).is_some()).expect("the chess window").get_by_label_contains("Diagram 2 · ").click();
    h.run_steps(4);
    in_window(&h, "Back to Diagrams");
    host_key(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
    assert!(h.query_by_label("Back to Diagrams").is_none(), "Esc: the list again");
}

// ─── Plan A9-I0: Original / Read ────────────────────────────────────────────────────────────

/// Plan A9-I0 (§2.8.1, finding A6-14): the Diagram tab's Read | Original puts the page's own
/// picture of the diagram in the board's square, at the board's place and size, never beside or
/// under it (the tab had no picture of the original, and the page fell to 29 % to show it); Alt+O
/// switches back, and the choice stays for the next diagram.
#[test]
fn original_shows_the_pages_diagram_in_the_boards_square() {
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    h.get_by_label_contains("Diagram 1 · ").click();
    h.run_steps(4);
    let board = h.get_by_label_contains("Diagram board, ").rect();
    // The page drawn: its picture is what Original shows.
    let deadline = std::time::Instant::now() + NET;
    while h.state().render_pending() && std::time::Instant::now() < deadline {
        h.run_steps(2);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "Original").click();
    h.run_steps(4);
    assert!(h.query_by_label_contains("Diagram board, ").is_none(), "the board gives its square to the picture");
    let original = h.get_by_label("Original diagram, page 1, diagram 1").rect();
    assert!((original.min - board.min).length() < 1.0 && (original.size() - board.size()).length() < 1.0, "the same square: {original:?} {board:?}");
    assert!(h.query_by_label_contains("shows once its page is drawn").is_none(), "the page's picture is there");
    shot(&mut h, "i0-original.png");
    // Alt+O, over the tab: the board again.
    h.hover_at(original.center());
    h.run_steps(1);
    host_key(&mut h, egui::Modifiers::ALT, egui::Key::O);
    h.run_steps(2);
    assert_eq!(h.get_by_label_contains("Diagram board, ").rect(), board, "the board, where it was");
    assert!(h.query_by_label("Original diagram, page 1, diagram 1").is_none());
}

/// Plan A9-N5b (finding A8-06): the app keeps what detecting read of each page in its data
/// folder's `chess/reading`, so the book opened again (another app, as after a restart) reads
/// none of its pages again.
#[test]
fn a_book_opened_again_in_the_app_reads_none_of_its_pages() {
    use pdfcraft_engine::chess::DiskUse;
    let dir = corrections_dir("chess-reading");
    let data = dir.join("data").join("chess");
    let detect = || {
        let mut h = harness_on(boards(), 0.25);
        h.state_mut().use_chess_data(data.clone(), None);
        h.state_mut().start_chess_scan(true);
        h.run_steps(3);
        let id = h.state().views[0].id;
        assert!(h.state().chess.results_of(id).is_some_and(|r| r.diagram(0, 0).is_some()), "detected");
        h.state().session.chess_disk()
    };
    let first = detect();
    assert!(first.kept > 0 && first.read == 0, "{first:?}");
    assert_eq!(detect(), DiskUse { read: first.kept, ..Default::default() }, "nothing read again");
    assert!(data.join("reading").is_dir());
    let _ = std::fs::remove_dir_all(dir);
}

// ─── Plan A9-I8: layout that measures before it draws ───────────────────────────────────────

/// Plan A9-I8 (§2.8.1, finding A6-05): "Unconfirmed changes" is said in the row of Read |
/// Original, whose room is kept: the board never moves when it shows (it pushed it 24 pt down).
#[test]
fn the_unconfirmed_notice_never_moves_the_board() {
    let mut h = harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(3);
    h.get_all_by_label_contains("Diagram 2 · ").next().expect("the drawn board is listed").click();
    h.run_steps(3);
    let before = h.get_by_label_contains("Diagram board, ").rect();
    assert!(h.query_by_label("Unconfirmed changes").is_none());
    h.state_mut().chess.editor.as_mut().expect("the editor").position = pdfcraft_engine::chess::pdfcraft_chess::fen::parse(EDITED).unwrap();
    h.run_steps(3);
    h.get_by_label("Unconfirmed changes");
    assert_eq!(h.get_by_label_contains("Diagram board, ").rect(), before, "the board stays where it was");
}

/// Plan A9-I8 (§2.8.1, finding A6-15): the Chess column's scroll area keeps its bar's room: a
/// row of the list ends left of the bar instead of running under it to the column's edge.
#[test]
fn the_chess_columns_rows_end_left_of_its_scroll_bar() {
    let mut h = harness_sized(boards(), egui::vec2(1400.0, 300.0));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(4);
    let column = chess_column(&h);
    // The list's rows are under the window's edge: the wheel over the column brings them up.
    h.hover_at(column.center());
    h.run_steps(1);
    h.event(egui::Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -600.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(4);
    let row = h.get_all_by_label_contains("Diagram 1 · ").next().expect("listed").rect();
    let bar = h.ctx.global_style().spacing.scroll.bar_width;
    assert!(row.max.x <= column.max.x - 12.0 - bar + 0.5, "{row:?} under the bar ({bar} pt) of {column:?}");
}

/// Plan A9-I8 (§2.8.1): at 1366 × 768 (a column of 360 pt) the Diagram tab's header shows the
/// diagram's title whole (it was cut to "…"): the place in the walk is "1/1", "‹ Diagrams" its
/// arrow alone when need be, both whole in their tooltips and names.
#[test]
fn the_editors_header_keeps_the_diagrams_title_whole() {
    let mut h = harness_sized(boards(), egui::vec2(1360.0, 705.0));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    h.run_steps(4);
    h.get_all_by_label_contains("Diagram 2 · ").next().expect("listed").click();
    h.run_steps(4);
    let title = "Page 1 · diagram 2 of 2";
    let link = h.get_by_role_and_label(egui::accesskit::Role::Link, title).rect();
    let font = egui::TextStyle::Body.resolve(&h.ctx.global_style());
    let whole = h.ctx.fonts_mut(|f| f.layout_no_wrap(title.to_owned(), font, egui::Color32::WHITE).size().x);
    assert!(link.width() >= whole - 0.5, "the title {link:?} is {whole} pt wide");
    h.get_by_label("Back to Diagrams");
    assert!(chess_column(&h).contains_rect(link));
}

// ─── Plan A9-N2: one truth of the games for every export, in the app ────────────────────────

/// Plan A9-N2 (A8-03): the app's export gives every format the book's PGN and the document's own
/// games, as the tools do (it gave the PGN export the book's PGN, and no format the games): the
/// book's variation lost its brackets, so the reader cannot play White's a6 after 3...Nf6; with
/// the book's PGN the HTML gives that move the PGN's position, marked as the PGN's, and with no
/// book's PGN the document's game on the board does the same.
#[test]
fn every_export_format_is_linked_to_the_books_pgn_and_the_documents_games() {
    let dir = corrections_dir("n2-ui");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = book_pgn_harness("chapter.pdf", None, chapter_with("1.e4 e5 2.Nf3 Nc6 3.Bb5 Nf6 a6 4.Ba4"), dir.join("reference"));
    let id = h.state().views[0].id;
    let export = |h: &mut Harness<'static, PdfCraftApp>, name: &str| {
        let path = dir.join(name);
        h.state_mut().export_chess_to(id, pdfcraft_engine::chess::export::ChessFormat::Html, &path);
        h.run_steps(6);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{name}: {e}; said {:?}", h.state().said()))
    };
    let plain = export(&mut h, "plain.html");
    assert!(!plain.contains("data-reference=\"recovered\""), "nothing to link it to yet");
    h.state_mut().set_book_pgn(id, "book.pgn", RUY_PGN.as_bytes());
    h.run_steps(4);
    let with_pgn = export(&mut h, "with-pgn.html");
    assert!(with_pgn.contains("data-reference=\"recovered\""), "the book's PGN plays the move the reader could not: {with_pgn}");
    // The document's own game instead.
    h.state_mut().clear_book_pgn();
    h.run_steps(2);
    let (game, _) = pdfcraft_engine::chess::pdfcraft_chess::game::Game::from_pgn("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 *").unwrap();
    h.state_mut().chess.board_mut().set_game(game);
    h.run_steps(2);
    let with_games = export(&mut h, "with-games.html");
    assert!(with_games.contains("data-reference=\"recovered\""), "the document's game plays it: {with_games}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Plan A9-G3c, V4b (finding R3-10): the app keeps a book's cipher in its data folder's
/// `chess/cipher`: a book opened again starts its reading from the cipher kept for it (loaded
/// the first time a reading asks), and keeps what the reading ends with.
#[test]
fn a_books_kept_cipher_is_where_its_reading_starts_in_the_app() {
    use pdfcraft_engine::chess::cipher_store::DirStore;
    use pdfcraft_engine::chess::pdfcraft_chessvision::cipher::BookCipher;
    let dir = corrections_dir("chess-cipher");
    let data = dir.join("data").join("chess");
    let mut h = harness_on(boards(), 0.25);
    h.state_mut().use_chess_data(data.clone(), None);
    let id = h.state().views[0].id;
    let (keys, pages) = h.state().session.get(id).map(|d| (d.doc_keys(), d.info.pages.len())).unwrap();
    let seed = BookCipher::from_json(r#"{"entries":{"W":{"evidence":{"Q":{"legality":6,"glyph":0}},"examples":[]}}}"#).unwrap();
    DirStore::new(data.join("cipher")).keep(&keys, pages, &seed).unwrap();
    assert!(h.state().session.chess_cipher(id).is_none(), "nothing loaded before a reading asks");
    assert_eq!(h.state_mut().chess_cipher(id), Some(seed.clone()), "the kept cipher, loaded");
    // What the session learned since (another symbol) goes with the reading, and is kept after it.
    let mut learned = seed.clone();
    learned.merge(&BookCipher::from_json(r#"{"entries":{"X":{"evidence":{"R":{"legality":0,"glyph":2}},"examples":[]}}}"#).unwrap());
    h.state_mut().session.set_chess_cipher(id, learned.clone());
    h.state_mut().read_chess_text(0, false);
    h.run_steps(3);
    assert_eq!(h.state().session.chess_cipher(id).map(|c| c.proven().len()), Some(1), "the reading started from it");
    let kept = DirStore::new(data.join("cipher")).load(&keys, pages).unwrap().file.cipher;
    assert_eq!(kept, learned, "and kept what it ended with");
    let _ = std::fs::remove_dir_all(dir);
}
