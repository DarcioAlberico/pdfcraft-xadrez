//! Chess ▸ List the book's errata… (plan A9-N19) in the real shell (egui_kittest): the whole book
//! read, what it printed that its moves do not bear out listed, each row leading to its move on
//! the page, and the list saved. The PDF is built here: a page of clean moves, then one with a
//! check and a capture too many, then one with a number out of sequence.

use std::path::Path;
use std::sync::Arc;

use craft::host::{Host, InlineJobs, Picked, ScriptedFiles};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pdfcraft_ui_egui::{PdfCraftApp, RightPanel};

use crate::support;

/// A line of `text` at `top` points from the top of the page, in `size` point Helvetica.
fn helv(top: f32, size: f32, text: &str) -> String {
    format!("BT /F1 {size} Tf 60 {} Td ({text}) Tj ET\n", 800.0 - top)
}

/// 600 × 800 pt pages with these contents, `F1` Helvetica.
fn pdf(pages: &[String]) -> Vec<u8> {
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 4 + 2 * i)).collect();
    let mut objs = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!("<< /Type /Pages /Kids [{}] /Count {} /MediaBox [0 0 600 800] >>", kids.join(" "), pages.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_string(),
    ];
    for (i, content) in pages.iter().enumerate() {
        let contents = 5 + 2 * i;
        objs.push(format!("<< /Type /Page /Parent 2 0 R /Contents {contents} 0 R /Resources << /Font << /F1 3 0 R >> >> >>"));
        objs.push(format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()));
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

/// Pin "no piece model" for this test process (plan A9-Q1a): the book has no diagram, but the
/// reading must not depend on the models installed on the machine.
fn no_piece_model() {
    let (none, _) = pdfcraft_engine::chess::pdfcraft_chessvision::models::ChessModels::from_files(Vec::new());
    pdfcraft_engine::chess::install_models(Some(none));
}

fn book() -> Vec<u8> {
    pdf(&[
        helv(100.0, 11.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6"),
        helv(100.0, 11.0, "1.Nf3 d5 2.Ng5+ Qd6 3.Ne6 Qb4 4.Nxd8 Kxd8"),
        helv(100.0, 11.0, "1.e4 e5 2.Nf3 Nc6 5.Bb5 a6"),
    ])
}

fn harness(bytes: Vec<u8>, files: ScriptedFiles) -> (Harness<'static, PdfCraftApp>, Arc<ScriptedFiles>) {
    no_piece_model();
    let files = Arc::new(files);
    let host = Host::builder(support::app_info()).files(files.clone()).jobs(Arc::new(InlineJobs)).build();
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 1000.0)).with_step_dt(0.1).build_eframe(move |cc| {
        support::install_runtime(&cc.egui_ctx);
        let mut app = support::test_app(Arc::new(host));
        app.run_inline = true;
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.open_bytes(&egui::Context::default(), "book.pdf", None, bytes).unwrap();
        app.set_option(&egui::Context::default(), "left", "closed").unwrap();
        app
    });
    h.run_steps(4);
    (h, files)
}

/// List the errata, and whether the book was read for it.
fn list(h: &mut Harness<'static, PdfCraftApp>) -> bool {
    h.state_mut().chess.job_scanned = None;
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.errata"));
    h.run_steps(3);
    h.get_by_label("The book's errata");
    h.state().chess.job_scanned.is_some()
}

/// A picture of the window, when `PDFCRAFT_CHESS_SHOTS` names a folder.
fn shot(h: &mut Harness<'static, PdfCraftApp>, name: &str) {
    if let Ok(dir) = std::env::var("PDFCRAFT_CHESS_SHOTS") {
        h.render().unwrap().save(Path::new(&dir).join(name)).unwrap();
    }
}

/// From the Chess panel's ⋯ menu: the misprints before the number to check, each with its page and
/// what is wrong; a kind can be left out. Show in PDF closes the list and outlines the move on its
/// page; asked again, the list is back without reading the book again, until the document changes.
#[test]
fn the_books_errata_are_listed_and_lead_to_their_moves() {
    let (mut h, _) = harness(book(), ScriptedFiles::answering([]));
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(2);
    h.get_by_label("More chess actions").click();
    h.run_steps(2);
    h.get_by_label("List the book's errata…").click();
    h.run_steps(4);
    h.get_by_label("Misprints: 2");
    h.get_by_label("To check: 1");
    let row = |h: &Harness<'static, PdfCraftApp>, name: &str| h.query_by_label_contains(name).map(|n| n.rect().top());
    let check = "Show in PDF, p. 2 · 2.Ng5+, printed with a check, but ";
    let capture = "Show in PDF, p. 2 · 4.Nxd8, printed as a capture, but ";
    let number = "Show in PDF, p. 3 · 5.Bb5, out of sequence: 3. was expected";
    let tops: Vec<f32> = [check, capture, number].iter().map(|n| row(&h, n).unwrap_or_else(|| panic!("{n} is not listed"))).collect();
    assert!(tops.is_sorted(), "{tops:?}");
    shot(&mut h, "errata-dialog.png");
    h.get_by_label("Misprints: 2").click();
    h.run_steps(2);
    assert!(row(&h, check).is_none() && row(&h, capture).is_none() && row(&h, number).is_some(), "the misprints left out");
    h.get_by_label("Misprints: 2").click();
    h.run_steps(2);
    h.get_by_label_contains(capture).click();
    h.run_steps(2);
    assert!(h.query_by_label("The book's errata").is_none(), "closed, to show the page");
    let (page, rect, _) = h.state().views[0].session.flash.expect("the move is outlined");
    assert_eq!(page, 1);
    assert!(rect[1] < 700.0 && rect[3] > 700.0 && rect[0] > 150.0, "4.Nxd8, on the line at 700 pt: {rect:?}");
    assert!(!list(&mut h), "the same book is not read again");
    h.get_by_label("Misprints: 2");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    let (_, id) = h.state().active_ids().unwrap();
    assert_eq!(h.state().session.get(id).unwrap().can_undo(), None, "the document is not changed");
    // A diagram corrected changes the moves played from it.
    use pdfcraft_engine::chess::corrections::{Correction, CorrectionFile, DocRecord, Kind};
    let mut corrected = CorrectionFile::new(DocRecord::default());
    corrected.entries.push(Correction {
        uid: "1".into(),
        page: 0,
        page_fp: "0".into(),
        prev_fp: None,
        next_fp: None,
        page_count: 3,
        rect: [0.1, 0.1, 0.4, 0.4],
        orig: None,
        fen: "4k3/8/8/8/8/8/8/4K3 w - - 0 1".into(),
        kind: Kind::Corrected,
        at: 0,
        rev: 1,
        deleted: false,
    });
    h.state_mut().session.set_chess_corrections(id, Some(corrected));
    assert!(list(&mut h), "read again with the corrections made since");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    h.state_mut().session.apply(id, pdfcraft_engine::Edit::RotatePages { pages: vec![0], degrees: 90 }).unwrap();
    h.run_steps(2);
    assert!(list(&mut h), "read again once the document changed");
}

/// A move under the fold: Show in PDF scrolls its page until the move is in sight, not to the
/// page's top, where the outline would fade unseen.
#[test]
fn a_move_low_on_its_page_is_scrolled_into_sight() {
    let low = pdf(&[helv(100.0, 11.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6"), helv(760.0, 11.0, "1.Nf3 d5 2.Ng5+ Qd6")]);
    let (mut h, _) = harness(low, ScriptedFiles::answering([]));
    h.state_mut().views[0].view.zoom = 2.0;
    h.state_mut().views[0].view.fit = craft::pages::Fit::None;
    h.run_steps(4);
    assert!(list(&mut h));
    h.get_by_label_contains("Show in PDF, p. 2").click();
    h.run_steps(4);
    let app = h.state();
    let (page, rect, _) = app.views[0].session.flash.expect("the move is outlined");
    let (_, id) = app.active_ids().unwrap();
    let info = &app.session.get(id).unwrap().info;
    let place = app.views[0].page_xform(page).expect("its page is drawn").user_rect(info, page, rect);
    let window = app.views[0].viewport_rect();
    assert!(page == 1 && window.contains_rect(place), "{place:?} in {window:?}");
}

/// Asked from the menu with the Chess column closed, the column opens: it says how far the reading
/// is, and has its Stop.
#[test]
fn the_reading_shows_the_chess_column() {
    let (mut h, _) = harness(book(), ScriptedFiles::answering([]));
    assert_ne!(h.state().right(), Some(RightPanel::Chess));
    assert!(list(&mut h));
    assert_eq!(h.state().right(), Some(RightPanel::Chess));
}

/// Save the list… writes the kinds shown, CSV (with the mark Excel needs) or Markdown as the
/// name's extension says, and the dialog stays; a cancelled picker writes nothing and a failed
/// write is said.
#[test]
fn the_list_of_errata_is_saved_as_shown() {
    let (csv, md, bad) = (Path::new("out/errata.csv"), Path::new("out/errata.md"), Path::new("out/full.csv"));
    let paths = |p: &Path| Picked::Paths(vec![p.to_path_buf()]);
    let (mut h, files) = harness(book(), ScriptedFiles::answering([paths(csv), paths(md), Picked::Cancelled, paths(bad)]).failing_writes(bad));
    assert!(list(&mut h));
    let save = |h: &mut Harness<'static, PdfCraftApp>| {
        h.get_by_label("Save the list…").click();
        h.run_steps(4);
        h.state().said().unwrap_or_default().to_owned()
    };
    let said = save(&mut h);
    assert!(said.contains("Errata saved to") && said.ends_with("errata.csv: 3."), "{said}");
    let text = String::from_utf8(files.file(csv).unwrap()).unwrap();
    assert!(text.starts_with("\u{feff}page,page_label,move,"), "{text}");
    assert_eq!(text.lines().count(), 4, "{text}");
    assert!(text.contains("2,2,4.,4.Nxd8,capture_mark,Nd8,"), "{text}");
    assert_eq!(files.requests()[0].file_name.as_deref(), Some("book.errata.csv"));
    h.get_by_label("Misprints: 2").click();
    h.run_steps(2);
    save(&mut h);
    let text = String::from_utf8(files.file(md).unwrap()).unwrap();
    assert!(text.starts_with("# Notation errata: book\n") && text.contains("5.Bb5") && !text.contains("4.Nxd8"), "{text}");
    save(&mut h);
    assert_eq!(files.written().len(), 2, "a cancelled picker writes nothing");
    save(&mut h);
    assert!(files.file(bad).is_none());
    assert!(h.query_all_by_label_contains("Couldn't write").count() > 0, "a failed write is said");
    h.get_by_label("The book's errata");
}

/// A book with nothing wrong says so, and has nothing to save.
#[test]
fn a_book_without_errata_says_so() {
    let (mut h, files) = harness(pdf(&[helv(100.0, 11.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6")]), ScriptedFiles::answering([]));
    assert!(list(&mut h));
    h.get_by_label("No misprint and nothing to check was found in the book.");
    h.get_by_label("Save the list…").click();
    h.run_steps(2);
    assert!(files.requests().is_empty(), "nothing to save");
}

/// Two pages, each with a 2.Nf3 the book's PGN plays from another position.
fn book_in_conflict() -> Vec<u8> {
    pdf(&[helv(100.0, 11.0, "1.e4 e5 \\(1...c5 2.Nf3\\) 2.Nf3 Nc6 3.Bb5"), helv(300.0, 11.0, "1.e4 e5 \\(1...c5 2.Nf3\\) 2.Nf3 Nc6 3.Bb5")])
}

const PGN: &str = "[White \"Ruy\"]\n\n1.e4 e5 2.Nf3 Nc6 3.Bb5 a6 *\n";

/// List the conflicts, and whether the book was read for it.
fn list_conflicts(h: &mut Harness<'static, PdfCraftApp>) -> bool {
    h.state_mut().chess.job_scanned = None;
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.conflicts"));
    h.run_steps(3);
    h.state().chess.job_scanned.is_some()
}

fn store(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pdfcraft-conflicts-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// The conflicts of every page in one list: a choice made in it is kept with the PGN, so it counts as
/// decided there, in the errata and when the list is asked again; the errata's reading serves the
/// list and the other way round. Show in PDF outlines the move on its page, and Save the list…
/// writes the rows shown with their choice.
#[test]
fn the_conflicts_with_the_pgn_are_listed_and_decided_for_the_whole_book() {
    let dir = store("list");
    let csv = Path::new("out/conflicts.csv");
    let (mut h, files) = harness(book_in_conflict(), ScriptedFiles::answering([Picked::Paths(vec![csv.to_path_buf()])]));
    // Without a PGN there is nothing to be in conflict with: said, and nothing read.
    assert!(!list_conflicts(&mut h));
    assert_eq!(h.state().said().unwrap_or_default(), "This document keeps no book's PGN.");
    let (_, id) = h.state().active_ids().unwrap();
    h.state_mut().chess.book_pgns.use_folder(dir.clone());
    h.state_mut().set_book_pgn(id, "book.pgn", PGN.as_bytes());
    h.run_steps(4);

    assert!(list(&mut h), "read for the errata");
    h.get_by_label("To check: 2");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!list_conflicts(&mut h), "the errata's reading serves the conflicts");
    h.get_by_label("Conflicts with the book's PGN");
    h.get_by_label("To review (2)");
    h.get_by_label("Decided (0)");
    h.get_by_label("Show in PDF, p. 2 · 2.Nf3, the book's PGN plays 2.Nf3 from another position · Ruy");
    shot(&mut h, "conflicts-dialog.png");

    let (book, pgn) = ("Keep the book's move, p. 1 · 2.Nf3", "Use the PGN's move, p. 2 · 2.Nf3");
    h.get_by_label(book).click();
    h.run_steps(3);
    h.get_by_label("To review (1)");
    h.get_by_label("Decided (1)");
    let decisions = |h: &Harness<'static, PdfCraftApp>| h.state().session.chess_book_pgn(id).unwrap().decisions.list.len();
    assert_eq!(decisions(&h), 1);
    shot(&mut h, "conflicts-decided.png");
    // The choice and its Undo fit under Show in PDF, however long a language says them.
    // (Those with the chess texts, but for Telugu: the fonts of the tests have none of its letters.)
    for lang in [
        "ar", "bg", "cs", "de", "el", "es", "fr", "hu", "it", "ja", "kk", "lt", "pl", "pt-br", "ru", "sl", "tr", "uk", "vi", "zh-hans", "zh-hant",
        "en",
    ] {
        h.state_mut().set_option(&egui::Context::default(), "language", lang).unwrap();
        h.run_steps(4);
        let rects = |role| h.get_all_by_role(role).map(|n| n.rect()).collect::<Vec<_>>();
        let radio = rects(egui::accesskit::Role::RadioButton).into_iter().min_by(|a, b| a.min.y.total_cmp(&b.min.y)).expect(lang);
        let buttons = rects(egui::accesskit::Role::Button);
        let show = buttons.iter().filter(|r| r.max.y < radio.min.y && r.min.y > radio.min.y - 70.0 && r.intersects(radio.expand(600.0)));
        let show = show.map(|r| (r.min.x, r.max.x)).max_by(|a, b| a.1.total_cmp(&b.1)).expect(lang);
        let undo = buttons.iter().filter(|r| (r.center().y - radio.center().y).abs() < 6.0 && r.min.x > radio.max.x);
        let undo = undo.min_by(|a, b| a.min.x.total_cmp(&b.min.x)).expect(lang);
        assert!(undo.width() > 20.0 && undo.max.x <= show.1 + 1.0, "{lang}: {undo:?} past {show:?}");
        if ["de", "el", "ar"].contains(&lang) {
            shot(&mut h, &format!("conflicts-decided-{lang}.png"));
        }
    }
    // Undone in its row, it is to review again; then made again.
    let undo = "Undo the choice, p. 1 · 2.Nf3";
    h.get_by_label(undo).click();
    h.run_steps(3);
    h.get_by_label("To review (2)");
    assert!(h.query_by_label(undo).is_none(), "only where there is a choice");
    assert_eq!(decisions(&h), 0);
    h.get_by_label(book).click();
    h.run_steps(3);
    assert_eq!(decisions(&h), 1);
    // Those decided left out, the other is the one saved.
    h.get_by_label("Decided (1)").click();
    h.run_steps(2);
    assert!(h.query_by_label(book).is_none());
    h.get_by_label("Save the list…").click();
    h.run_steps(4);
    let text = String::from_utf8(files.file(csv).unwrap()).unwrap();
    assert!(text.starts_with("\u{feff}page,page_label,move,printed,pgn_move,game,"), "{text}");
    assert!(text.lines().count() == 2 && text.contains("\r\n2,2,2.,2.Nf3,2.Nf3,Ruy,") && text.ends_with(",text,\r\n"), "{text}");
    assert_eq!(files.requests()[0].file_name.as_deref(), Some("book.conflicts.csv"));
    h.get_by_label(pgn).click();
    h.run_steps(3);
    h.get_by_label("Decided (2)").click();
    // The dialog grows back with its rows, and settles, before one is clicked.
    h.run_steps(5);

    h.get_by_label_contains("Show in PDF, p. 2").click();
    h.run_steps(3);
    assert!(h.query_by_label("Conflicts with the book's PGN").is_none(), "closed, to show the page");
    let (page, rect, _) = h.state().views[0].session.flash.expect("the move is outlined");
    assert!(page == 1 && rect[1] < 500.0 && rect[3] > 500.0, "{page} {rect:?}");
    // The move kept as the book prints it is no erratum; the other is still one to check.
    assert!(!list(&mut h));
    h.get_by_label("To check: 1");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!list_conflicts(&mut h), "not read again for the choices made");
    h.get_by_label("Decided (2)");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!((decisions(&h), h.state().session.get(id).unwrap().can_undo()), (2, None), "the document is not changed");
    let _ = std::fs::remove_dir_all(dir);
}

/// From the Text tab's menu, where the PGN is; a book the PGN has whole says it has no conflict.
#[test]
fn a_book_without_conflicts_says_so() {
    let dir = store("none");
    let (mut h, _) = harness(pdf(&[helv(100.0, 11.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6")]), ScriptedFiles::answering([]));
    let (_, id) = h.state().active_ids().unwrap();
    h.state_mut().chess.book_pgns.use_folder(dir.clone());
    h.state_mut().set_book_pgn(id, "book.pgn", PGN.as_bytes());
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(3);
    h.get_by_label("Text").click();
    h.run_steps(4);
    h.get_by_label("More Text tab actions").click();
    h.run_steps(2);
    h.get_by_label("List conflicts with the book's PGN…").click();
    h.run_steps(4);
    h.get_by_label("No move of the book is in conflict with its PGN.");
    let _ = std::fs::remove_dir_all(dir);
}
