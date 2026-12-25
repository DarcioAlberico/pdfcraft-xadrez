//! Chess ▸ PGN toolbar ▸ Source (T8) in the real shell (egui_kittest): a game of the book, read
//! in the Text tab, opened on the board at the move clicked; Show in PDF and Follow scrolling the
//! page to where a move was printed and outlining it, for a book's game and a captured one. The
//! PDF is built here: a heading and a game in Helvetica on page 1, a second page after it.

use egui::accesskit::Role;
use egui::{Modifiers, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use pdfcraft_engine::chess::pdfcraft_chessvision::doc::Inline;
use pdfcraft_ui_egui::{PdfCraftApp, RightPanel};

use crate::gpu;
use crate::support;

/// Seconds between two frames: a double-click is two presses at most 0.3 s apart, three frames
/// here, and three of 0.1 s add up to a little more.
const DT: f32 = 0.098;

/// The game printed on page 1, and the same as the board writes it.
const MOVES: &str = "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6";
const MOVETEXT: &str = "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6";

/// Two 600 × 800 pt pages: a heading and the game near the top of the first, a line of prose on
/// the second.
fn book() -> Vec<u8> {
    pdf(&[
        format!("BT /F1 24 Tf 60 760 Td (Chapter 1) Tj ET\nBT /F1 11 Tf 60 730 Td ({MOVES}) Tj ET\n"),
        "BT /F1 11 Tf 60 730 Td (The end of the chapter.) Tj ET\n".to_string(),
    ])
}

/// 600 × 800 pt pages with these contents, `F1` Helvetica.
fn pdf(pages: &[String]) -> Vec<u8> {
    pdf_turned(pages, 0)
}

/// [`pdf`] with every page turned by `/Rotate` `rotate`.
fn pdf_turned(pages: &[String], rotate: u32) -> Vec<u8> {
    pdf_sized(pages, rotate, [600, 800])
}

/// [`pdf_turned`] with pages `size` points wide and high.
fn pdf_sized(pages: &[String], rotate: u32, size: [u32; 2]) -> Vec<u8> {
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 4 + 2 * i)).collect();
    let mut objs = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!("<< /Type /Pages /Kids [{}] /Count {} /MediaBox [0 0 {} {}] >>", kids.join(" "), pages.len(), size[0], size[1]),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_string(),
    ];
    for (i, content) in pages.iter().enumerate() {
        let contents = 5 + 2 * i;
        objs.push(format!("<< /Type /Page /Parent 2 0 R /Rotate {rotate} /Contents {contents} 0 R /Resources << /Font << /F1 3 0 R >> >> >>"));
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

/// The app on the book, the Chess panel open on its Text tab, page 1 read. Frames are 0.1 s
/// apart, so two clicks a frame apart are a double-click.
fn harness() -> Harness<'static, PdfCraftApp> {
    harness_on(book())
}

/// [`harness`] on the PDF `bytes`.
fn harness_on(bytes: Vec<u8>) -> Harness<'static, PdfCraftApp> {
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 1000.0)).with_step_dt(DT).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::support::inline_chess_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.open_bytes(&egui::Context::default(), "book.pdf", None, bytes).unwrap();
        app.set_option(&egui::Context::default(), "left", "closed").unwrap();
        app
    });
    h.run_steps(4);
    support::wait_until(&mut h, "the page's text layer", |app| app.views[0].glyph_screen_pos(0, 0).is_some());
    h.state_mut().choose_right_panel(Some(RightPanel::Chess));
    h.run_steps(2);
    h.get_by_label("Text").click();
    h.run_steps(4);
    h.get_by_label("Recognised text of page 1");
    h
}

/// Where move `san` was printed, as the Text tab read it: (page, box in user space).
fn printed(h: &Harness<'static, PdfCraftApp>, san: &str) -> (usize, [f32; 4]) {
    let text = h.state().chess.text().expect("the page was read");
    let page = &text.chess.pages[0];
    let m = page
        .blocks
        .iter()
        .flat_map(|b| b.inlines())
        .find_map(|i| if let Inline::Move(m) = i { (m.san == san).then_some(m) } else { None })
        .unwrap_or_else(|| panic!("{san} on the page"));
    let r = m.source_rect.expect("its box");
    (page.index as usize, [r.x0, r.y0, r.x1, r.y1])
}

/// The Text tab's label of move `shown` (as printed: `e5`, `a6`), named by it and, after a comma,
/// its state (plan A9-I9: "d6, not checked").
fn text_move<'a>(h: &'a Harness<'static, PdfCraftApp>, shown: &'a str) -> egui_kittest::Node<'a> {
    let stated = format!("{shown}, ");
    h.query_all_by(move |n| {
        let name = n.label().or_else(|| n.value()).unwrap_or_default();
        n.role() == Role::Label && (name == shown || name.starts_with(&stated))
    })
    .next()
    .unwrap_or_else(|| panic!("{shown} in the Text tab"))
}

/// The board's notation's button for move `san`.
fn notation_move<'a>(h: &'a Harness<'static, PdfCraftApp>, san: &'a str) -> egui_kittest::Node<'a> {
    h.get_all_by_label(san).find(|n| n.accesskit_node().role() != Role::Label).unwrap_or_else(|| panic!("{san} in the notation"))
}

/// The Chess column's Text tab in front again (opening a game brought its Board tab to the
/// front; plan A9-I0a).
fn back_to_text(h: &mut Harness<'static, PdfCraftApp>) {
    h.get_by(|n| n.role() == Role::Tab && n.label().is_some_and(|l| l == "Text")).click();
    h.run_steps(3);
    h.get_by_label("Recognised text of page 1");
}

/// Two clicks at `at`, a frame apart: a double-click.
fn double_click_at(h: &mut Harness<'static, PdfCraftApp>, at: Pos2) {
    h.hover_at(at);
    h.run_steps(1);
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        }
        h.step();
    }
    h.run_steps(3);
}

/// Press `key` as the desktop app gets it: the frame's raw input goes through `raw_input_hook`
/// first, where the chess scope takes its keys.
fn host_key(h: &mut Harness<'static, PdfCraftApp>, key: egui::Key) {
    for pressed in [true, false] {
        let mut raw = std::mem::take(h.input_mut());
        raw.events.push(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE });
        *h.input_mut() = raw;
        h.step();
    }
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

fn games(h: &Harness<'static, PdfCraftApp>) -> usize {
    h.state().chess.games.collection().len()
}

/// The place of the move last shown on the page.
fn last_shown(h: &Harness<'static, PdfCraftApp>) -> Option<(usize, [f32; 4], bool)> {
    h.state().chess.source.shown().map(|s| (s.page, s.rect, s.scrolled))
}

/// A double-click on a move of the Text tab opens the book's game on the board at that move,
/// with every move keeping where it was printed, as a step of the list Undo takes back; opening
/// the same untouched game again shows it again rather than adding it twice, at the move clicked;
/// once the game was changed, it is opened as a new game. The context menu does the same.
#[test]
fn a_move_of_the_text_tab_opens_its_game_on_the_board() {
    let mut h = harness();
    assert_eq!(games(&h), 1);
    let at = text_move(&h, "a6").rect().center();
    double_click_at(&mut h, at);

    assert_eq!(movetext(&h), MOVETEXT, "the walker's game");
    assert_eq!(shown(&h), "a6", "at the move clicked");
    assert_eq!(games(&h), 1, "the blank game gave way to it");
    {
        let game = h.state().chess.board().game();
        let source = game.source(game.current()).expect("the move keeps its place");
        assert_eq!((source.page as usize, source.rect_user), printed(&h, "a6"));
        assert_eq!(h.state().chess.board().undo_label(), None, "opening a game is no step of the game");
    }
    // It is a step of the list: Undo takes it back out (the blank game is back), Redo puts it
    // back at the move clicked.
    assert!(h.state_mut().execute(&egui::Context::default(), "edit.undo"));
    h.run_steps(2);
    assert_eq!(h.state().said(), Some("Undid Open this game on the board"));
    assert_eq!((games(&h), movetext(&h).as_str()), (1, ""));
    assert!(h.state_mut().execute(&egui::Context::default(), "edit.redo"));
    h.run_steps(2);
    assert_eq!((movetext(&h).as_str(), shown(&h).as_str()), (MOVETEXT, "a6"));
    // The first click of the double-click outlined the move on the page.
    assert_eq!(h.state().views[0].session.flash.map(|f| (f.0, f.1)), Some(printed(&h, "a6")));
    // The board's notation names the move shown.
    notation_move(&h, "a6");
    // Opened again, untouched: the same game, now at e5.
    back_to_text(&mut h);
    let at = text_move(&h, "e5").rect().center();
    double_click_at(&mut h, at);
    assert_eq!((games(&h), shown(&h).as_str()), (1, "e5"));
    // Changed (a move played at the end), then opened again from the menu: a new game.
    h.state_mut().chess.board_mut().game_mut().unwrap().go_to(usize::MAX);
    h.state_mut().chess.board_mut().play_uci_line(&["b5a4".to_owned()]);
    h.run_steps(2);
    assert!(movetext(&h).ends_with("a6 4. Ba4"));
    back_to_text(&mut h);
    text_move(&h, "e5").click_secondary();
    h.run_steps(2);
    h.get_by_label("Open this game on the board").click();
    h.run_steps(3);
    assert_eq!(games(&h), 2, "the changed game is kept, the book's opened beside it");
    assert_eq!((movetext(&h).as_str(), shown(&h).as_str()), (MOVETEXT, "e5"));
}

/// The page each move of the board's game was printed on, in PGN order.
fn move_pages(h: &Harness<'static, PdfCraftApp>) -> Vec<Option<u32>> {
    use pdfcraft_engine::chess::pdfcraft_chess::game::Token;
    let game = h.state().chess.board().game();
    game.tokens().into_iter().filter_map(|t| if let Token::Move { node, .. } = t { Some(game.source(node).map(|s| s.page)) } else { None }).collect()
}

/// A game the book runs on onto the next page comes whole: a double-click on a move of page 1
/// reads page 2 too, and the board has the game to its last move there, each move keeping its
/// page. On page 2, whose moves have no position alone (the game began on page 1), a
/// double-click on one reads page 1 and opens the same game, at that move.
#[test]
fn a_game_running_on_to_the_next_page_opens_whole() {
    const WHOLE: &str = "1. e4 e5 2. Nf3 Nc6 3. d4 exd4 4. Nxd4 Nf6 5. Nc3 d6";
    let mut h = harness_on(pdf(&[
        "BT /F1 24 Tf 60 760 Td (Chapter 1) Tj ET\nBT /F1 11 Tf 60 730 Td (1.e4 e5 2.Nf3 Nc6 3.d4 exd4) Tj ET\n".to_string(),
        "BT /F1 11 Tf 60 730 Td (4.Nxd4 Nf6 5.Nc3 d6) Tj ET\n".to_string(),
    ]));
    let at = text_move(&h, "e5").rect().center();
    double_click_at(&mut h, at);
    assert_eq!(movetext(&h), WHOLE, "the game runs on to page 2");
    assert_eq!((shown(&h).as_str(), games(&h)), ("e5", 1));
    let pages: Vec<Option<u32>> = [0, 0, 0, 0, 0, 0, 1, 1, 1, 1].into_iter().map(Some).collect();
    assert_eq!(move_pages(&h), pages, "each move keeps its page");

    // Page 2 alone: its moves go on from page 1, so they have no position there.
    back_to_text(&mut h);
    h.state_mut().views[0].go_to_page(1);
    h.run_steps(4);
    h.get_by_label("Recognised text of page 2");
    assert!(h.state().chess.text().is_some_and(|t| t.chess.games.is_empty()), "no game on page 2 alone");
    let at = text_move(&h, "d6").rect().center();
    double_click_at(&mut h, at);
    assert_eq!((movetext(&h).as_str(), shown(&h).as_str()), (WHOLE, "d6"));
    assert_eq!(games(&h), 1, "the same game, untouched, shown again");
    assert_eq!(move_pages(&h), pages);
}

/// A move in prose with no game, on its page or the pages around it, opens nothing and says so.
#[test]
fn a_move_with_no_game_around_it_says_so() {
    let mut h = harness_on(pdf(&[
        "BT /F1 11 Tf 60 730 Td (A page of prose.) Tj ET\n".to_string(),
        "BT /F1 11 Tf 60 730 Td (Black should answer 23...d5 at once.) Tj ET\n".to_string(),
    ]));
    h.state_mut().views[0].go_to_page(1);
    h.run_steps(4);
    h.get_by_label("Recognised text of page 2");
    let at = h.get_all_by_label_contains("d5").find(|n| n.accesskit_node().role() == Role::Label).expect("the move").rect().center();
    double_click_at(&mut h, at);
    assert_eq!(games(&h), 1);
    assert!(h.state().chess.board().game().is_empty(), "nothing was opened");
    assert_eq!(h.state().said(), Some("No game was found for this move, on its page or the pages around it."));
}

/// With Follow on, walking the book's game walks the book: each move shown scrolls the page to
/// where it was printed (only when it is off screen) and outlines it. Show in PDF, in a move's
/// menu, does it once. A move with no place on the page shows nothing, and the switch says so.
#[test]
fn follow_scrolls_the_page_to_each_move_shown() {
    let mut h = harness();
    let at = text_move(&h, "e5").rect().center();
    double_click_at(&mut h, at);
    assert_eq!(shown(&h), "e5");
    // Off: walking the game leaves the page alone.
    let before = last_shown(&h);
    notation_move(&h, "knight c6").click();
    h.run_steps(2);
    assert_eq!((shown(&h).as_str(), last_shown(&h)), ("Nc6", before));
    // On (the rail's switch): the move shown at once, on screen already (the page scrolled a
    // little, its moves still in view), so outlined only: the page does not move.
    let on_page = h.state().views[0].page_screen_rect(0).expect("page 1 on screen").center();
    h.hover_at(on_page);
    h.run_steps(1);
    h.event(egui::Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -40.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(3);
    let page_before = h.state().views[0].page_screen_rect(0).expect("page 1 on screen");
    h.get_by_label("Follow the move on the page (F)").click();
    h.run_steps(3);
    assert!(h.state().chess.source.follow());
    let (page, rect) = printed(&h, "Nc6");
    assert_eq!(last_shown(&h), Some((page, rect, false)));
    assert_eq!(h.state().views[0].page_screen_rect(0), Some(page_before), "not scrolled");
    assert_eq!(h.state().views[0].session.flash.map(|f| (f.0, f.1)), Some((page, rect)));
    // The page is turned to page 2: the next move scrolls back to page 1, where it is.
    h.state_mut().views[0].go_to_page(1);
    h.run_steps(4);
    assert_eq!(h.state().views[0].current(), 1);
    notation_move(&h, "bishop b5").click();
    h.run_steps(4);
    let (page, rect) = printed(&h, "Bb5");
    assert_eq!(last_shown(&h), Some((page, rect, true)), "scrolled to it");
    assert_eq!(h.state().views[0].current(), 0, "back on page 1");
    let on_screen = h.state().views[0].page_screen_rect(0).is_some();
    assert!(on_screen, "page 1 is on screen");
    // The arrows walk the game (the click put the chess scope on): Follow follows.
    assert!(h.state().chess.in_scope());
    host_key(&mut h, egui::Key::ArrowLeft);
    assert_eq!(shown(&h), "Nc6");
    assert_eq!(last_shown(&h).map(|s| (s.0, s.1)), Some(printed(&h, "Nc6")));
    // Off again, and Show in PDF from a move's menu shows that move once.
    h.get_by_label("Follow the move on the page (F)").click();
    h.run_steps(2);
    assert!(!h.state().chess.source.follow());
    notation_move(&h, "e4").click_secondary();
    h.run_steps(2);
    let menu = h.get_all_by_label("Show in PDF").max_by(|a, b| a.rect().width().total_cmp(&b.rect().width())).expect("the menu item");
    menu.click();
    h.run_steps(3);
    assert_eq!(last_shown(&h).map(|s| (s.0, s.1)), Some(printed(&h, "e4")));
    // A move played on the board has no place: Show in PDF is off, Follow shows nothing.
    h.state_mut().chess.board_mut().game_mut().unwrap().go_to(usize::MAX);
    h.state_mut().chess.board_mut().play_uci_line(&["b5a4".to_owned()]);
    h.run_steps(2);
    let before = last_shown(&h);
    assert!(!h.state_mut().execute(&egui::Context::default(), "chess.source.show"), "nothing to show");
    assert_eq!(h.state().said(), Some("This move has no place on the page."));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.source.follow"));
    h.run_steps(3);
    assert!(h.state().chess.source.follow());
    assert_eq!(last_shown(&h), before, "nothing shown");
    h.get_by_label("Follow the move on the page: this move has no place on the page (F)");
}

/// A captured game (T7) keeps where its moves were printed too, and Follow walks it the same way.
#[test]
fn a_captured_game_follows_its_moves_on_the_page() {
    let mut h = harness();
    h.state_mut().show_chess_board();
    h.run_steps(3);
    h.get_by_label("Capture (automatic) (X)").click();
    h.run_steps(3);
    let (a, b) = {
        let v = &h.state().views[0];
        let a = v.text_matches(0, "1.e4").first().expect("1.e4 on the page").start;
        let b = v.text_matches(0, "a6").last().expect("a6 on the page").end - 1;
        (v.glyph_screen_pos(0, a).unwrap(), v.glyph_screen_pos(0, b).unwrap())
    };
    h.hover_at(a);
    h.run_steps(1);
    h.drag_at(a);
    h.run_steps(1);
    for k in 1..=4 {
        h.hover_at(a + (b - a) * (k as f32 / 4.0));
        h.run_steps(1);
    }
    h.drop_at(b);
    h.run_steps(3);
    assert_eq!(movetext(&h), MOVETEXT, "captured");
    assert_eq!(h.state().chess.board().undo_label().as_deref(), Some("Capture line"));
    // Follow on: the move shown (the last captured) at once, then each move walked to.
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.source.follow"));
    h.run_steps(3);
    let game = h.state().chess.board().game();
    let a6 = game.source(game.current()).expect("a captured move keeps its place");
    assert_eq!(last_shown(&h).map(|s| (s.0, s.1)), Some((a6.page as usize, a6.rect_user)));
    notation_move(&h, "knight f3").click();
    h.run_steps(3);
    let game = h.state().chess.board().game();
    let nf3 = game.source(game.current()).expect("a captured move keeps its place");
    assert_eq!(shown(&h), "Nf3");
    assert_eq!(last_shown(&h).map(|s| (s.0, s.1)), Some((nf3.page as usize, nf3.rect_user)));
    assert_ne!(a6.rect_user, nf3.rect_user);
}

/// A paragraph that runs on after its moves reads as a paragraph: each wrapped line of prose goes
/// back to the left edge of the tab, and a line of the PDF is never squeezed into the room left
/// beside the words before it (each inline in a child `Ui` of its own made the paragraph a
/// staircase, its last lines one letter wide down the tab's right edge).
#[test]
fn prose_after_the_moves_wraps_back_to_the_left_edge() {
    let h = harness_on(pdf(&[concat!(
        "BT /F1 24 Tf 60 760 Td (Chapter 1) Tj ET\n",
        "BT /F1 11 Tf 60 730 Td (1.e4 e5 2.Nf3 Nc6 3.Bb5 a6 The Spanish opening, named after a priest who) Tj ET\n",
        "BT /F1 11 Tf 60 716 Td (wrote about it in the sixteenth century, is one of the oldest openings and) Tj ET\n",
        "BT /F1 11 Tf 60 702 Td (is still played by the strongest players in the world today, at every level.) Tj ET\n",
    )
    .to_string()]));
    let left = h.get_by_label("Chapter 1").rect().left();
    // The paragraph's text, one node (plan A9-I9).
    let prose: Vec<egui::Rect> = h
        .get_all_by_role(Role::Paragraph)
        .filter(|n| {
            let text = n.accesskit_node().label().or_else(|| n.accesskit_node().value()).unwrap_or_default();
            ["priest", "sixteenth", "strongest"].iter().any(|w| text.contains(w))
        })
        .map(|n| n.rect())
        .collect();
    assert!(!prose.is_empty(), "the prose is in the Text tab");
    let row = text_move(&h, "a6").rect().height();
    assert!(prose.iter().any(|r| r.height() > row * 1.5), "the prose is long enough to wrap in the tab");
    for r in prose {
        // A label of several rows starts its later rows at the paragraph's left edge, so its box
        // does too; and it is never one narrow column.
        if r.height() > row * 1.5 {
            assert!((r.left() - left).abs() < 1.0, "a wrapped line goes back to the left edge ({r:?}, the edge at {left})");
        }
        assert!(r.width() > 60.0, "a line of prose is not squeezed into a column ({r:?})");
    }
}

// ─── Plan A9-N1: the printed move clicked on the page ───────────────────────────────────────

/// The screen point of the first glyph of `word` on page `page` (0-based), from the page's own
/// text layer: where a reader points at it, whatever the page's rotation and the zoom.
fn on_word(h: &Harness<'static, PdfCraftApp>, page: usize, word: &str) -> Pos2 {
    let v = &h.state().views[0];
    let m = v.text_matches(page, word).first().cloned().unwrap_or_else(|| panic!("{word} on page {}", page + 1));
    v.glyph_screen_pos(page, m.start).expect("on screen")
}

/// The position after move `san` as the page's reading has it.
fn fen_after(h: &Harness<'static, PdfCraftApp>, san: &str) -> String {
    let text = h.state().chess.text().expect("the page was read");
    text.chess.pages[0]
        .blocks
        .iter()
        .flat_map(|b| b.inlines())
        .find_map(|i| if let Inline::Move(m) = i { (m.san == san).then(|| m.fen.clone()).flatten() } else { None })
        .unwrap_or_else(|| panic!("{san} played on the page"))
}

fn board_fen(h: &Harness<'static, PdfCraftApp>) -> String {
    h.state().chess.board().game().fen()
}

/// An Alt+click at `at`: Alt held, a press and a release, Alt let go.
fn alt_click_at(h: &mut Harness<'static, PdfCraftApp>, at: Pos2) {
    h.event(egui::Event::ModifiersChanged(Modifiers::ALT));
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::ALT });
    }
    h.step();
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(3);
}

/// The app on `bytes` with the Chess panel closed: no page read as chess text yet. `inline`: the
/// reading and the game run inline (else on their threads, as in the app).
fn harness_unread(bytes: Vec<u8>, inline: bool) -> Harness<'static, PdfCraftApp> {
    let mut h = Harness::builder().with_size(egui::vec2(1366.0, 768.0)).with_step_dt(DT).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::support::chess_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.open_bytes(&egui::Context::default(), "book.pdf", None, bytes).unwrap();
        app.set_option(&egui::Context::default(), "left", "closed").unwrap();
        app.run_inline = inline;
        app
    });
    h.run_steps(4);
    support::wait_until(&mut h, "the page's text layer", |app| app.views[0].glyph_screen_pos(0, 0).is_some());
    h
}

/// Plan A9-N1: a double-click on a move printed on a page the Text tab read opens its game on the
/// board at that move (the position after it), as the Text tab's double-click does, and leaves
/// the word selected; the same game, untouched, is shown again at another move rather than added
/// twice. Over a move the pointer is a hand. A double-click on a word that is not a move changes
/// nothing on the board and says nothing.
#[test]
fn a_double_click_on_a_move_printed_on_the_page_opens_its_game_there() {
    let mut h = harness();
    assert_eq!(games(&h), 1);
    let a6 = on_word(&h, 0, "a6");
    double_click_at(&mut h, a6);
    assert_eq!(board_fen(&h), fen_after(&h, "a6"), "the position after the move");
    assert_eq!((movetext(&h).as_str(), shown(&h).as_str(), games(&h)), (MOVETEXT, "a6", 1));
    assert_eq!(h.state().views[0].selected_text().as_deref(), Some("a6"), "the word stays selected");
    let a6 = on_word(&h, 0, "a6");
    h.hover_at(a6);
    h.run_steps(2);
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::PointingHand, "a hand over the move");
    // Another move of the same game: shown again there, not added.
    back_to_text(&mut h);
    let at = on_word(&h, 0, "e5");
    double_click_at(&mut h, at);
    assert_eq!((board_fen(&h), shown(&h), games(&h)), (fen_after(&h, "e5"), "e5".to_owned(), 1));
    // A word of the heading: the board stays at e5, nothing is said.
    let said = h.state().said().map(str::to_owned);
    let chapter = on_word(&h, 0, "Chapter");
    h.hover_at(chapter);
    h.run_steps(2);
    assert_ne!(h.output().platform_output.cursor_icon, egui::CursorIcon::PointingHand, "no hand over prose");
    double_click_at(&mut h, chapter);
    assert_eq!((shown(&h).as_str(), games(&h)), ("e5", 1), "prose opens nothing");
    assert_eq!(h.state().views[0].selected_text().as_deref(), Some("Chapter"), "the word is selected, as before");
    assert_eq!(h.state().said().map(str::to_owned), said, "and nothing is said");
}

/// Plan A9-N1: Alt+click on a printed move opens it as the double-click does, without selecting
/// the word.
#[test]
fn an_alt_click_on_a_printed_move_opens_it_without_selecting() {
    let mut h = harness();
    let at = on_word(&h, 0, "Nc6");
    alt_click_at(&mut h, at);
    assert_eq!((board_fen(&h), shown(&h)), (fen_after(&h, "Nc6"), "Nc6".to_owned()));
    assert_eq!(h.state().views[0].selected_text(), None, "nothing selected");
    // On a word that is not a move: nothing.
    back_to_text(&mut h);
    let at = on_word(&h, 0, "Chapter");
    alt_click_at(&mut h, at);
    assert_eq!(shown(&h), "Nc6");
}

/// Plan A9-N1: on a page no one read (the Chess panel closed), a double-click on a printed move
/// reads the page first, as the Text tab reads it, and then opens the move's game there; the same
/// in Read mode, and with Alt+click. On a page turned by `/Rotate` and zoomed in, the pointer goes
/// to the page's user space through the same mapping that shows a move's box on the page.
#[test]
fn a_double_click_on_a_move_of_a_page_not_read_reads_it_first() {
    let mut h = harness_unread(book(), true);
    assert!(h.state().chess.text().is_none(), "no page read");
    let at = on_word(&h, 0, "a6");
    double_click_at(&mut h, at);
    assert!(h.state().chess.text().is_some_and(|t| t.page == 0), "page 1 was read for it");
    assert_eq!((board_fen(&h), shown(&h)), (fen_after(&h, "a6"), "a6".to_owned()));
    // Read mode: the same gesture, the same result.
    assert!(h.state_mut().execute(&egui::Context::default(), "view.read_mode"));
    h.run_steps(3);
    assert_eq!(h.state().mode, pdfcraft_ui_egui::Mode::Read);
    let at = on_word(&h, 0, "Nf3");
    double_click_at(&mut h, at);
    assert_eq!((board_fen(&h), shown(&h)), (fen_after(&h, "Nf3"), "Nf3".to_owned()));
    // Alt+click on a page not read: read first, then opened.
    let mut h = harness_unread(book(), true);
    let at = on_word(&h, 0, "Bb5");
    alt_click_at(&mut h, at);
    assert_eq!((board_fen(&h), shown(&h)), (fen_after(&h, "Bb5"), "Bb5".to_owned()));
    // Turned and zoomed: each move found where the page shows it.
    let mut h = harness_unread(pdf_turned(&[format!("BT /F1 11 Tf 60 730 Td ({MOVES}) Tj ET\n")], 90), true);
    h.state_mut().set_option(&egui::Context::default(), "zoom", "80").unwrap();
    h.run_steps(4);
    for san in ["e5", "Bb5", "Nc6"] {
        let at = on_word(&h, 0, san);
        assert!(h.state().views[0].viewport_rect().contains(at), "{san} in view at {at:?}");
        double_click_at(&mut h, at);
        assert_eq!((board_fen(&h), shown(&h)), (fen_after(&h, san), san.to_owned()), "turned page");
    }
}

/// Plan A9-N1: while the page is read for the gesture (on its threads, as in the app), "Reading the
/// page…" is at the foot of the page, said politely to screen readers; it goes once the game
/// opens.
#[test]
fn reading_the_page_is_said_at_its_foot_while_it_is_read() {
    let mut h = harness_unread(book(), false);
    let at = on_word(&h, 0, "a6");
    h.hover_at(at);
    h.run_steps(1);
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        }
        h.step();
    }
    // The frame after the double-click starts the page's reading and says so.
    h.step();
    let notice = h.get_by_label("Reading the page…");
    assert_eq!(notice.accesskit_node().role(), Role::Status);
    let page = h.state().views[0].page_screen_rect(0).expect("page 1 on screen");
    assert!(page.contains(notice.rect().center()), "on the page");
    support::wait_until(&mut h, "the game opened", |app| !app.chess.board().game().is_empty());
    h.run_steps(2);
    assert_eq!(shown(&h), "a6");
    assert!(h.query_by_label("Reading the page…").is_none(), "gone once the game opened");
}

/// Plan A9-N1, the journey "see a printed move on the board" (plan A9 §5, A8-02): from the page,
/// the Chess panel closed, one gesture, the double-click on the move. Before it, three: open the
/// Chess panel, its Text tab, and double-click the move there. Counted as the review journeys
/// count (`tests/chess.rs`): each click or key the user makes; the table line is printed.
#[test]
fn seeing_a_printed_move_on_the_board_takes_one_gesture() {
    let mut h = harness_unread(book(), true);
    assert!(h.state().chess.board().game().is_empty());
    let mut gestures = 0;
    let at = on_word(&h, 0, "Nc6");
    double_click_at(&mut h, at);
    gestures += 1;
    assert_eq!((board_fen(&h), shown(&h)), (fen_after(&h, "Nc6"), "Nc6".to_owned()));
    notation_move(&h, "knight c6");
    eprintln!("| See a printed move on the board | {gestures} | 1 |");
    assert!(gestures <= 1, "{gestures} gestures, the plan's target is 1");
}

/// Save what the window shows as `name` in the folder `PDFCRAFT_CHESS_SHOTS` names, when it names
/// one (to look at the result at 1366 × 768).
fn shot(h: &mut Harness<'static, PdfCraftApp>, name: &str) {
    if let Ok(dir) = std::env::var("PDFCRAFT_CHESS_SHOTS") {
        let _gpu = gpu::gpu();
        h.render().unwrap().save(std::path::Path::new(&dir).join(name)).unwrap();
    }
}

/// Plan A9-N1, the affordance at 1366 × 768 in both themes: over a move of the page read the
/// pointer is a hand (the underline is drawn under it; `PDFCRAFT_CHESS_SHOTS` saves the window to
/// look at), over prose it is not; and "Reading the page…" at the foot of a page being read.
#[test]
fn a_move_under_the_pointer_is_underlined_in_both_themes() {
    for theme in ["light", "dark"] {
        let mut h = harness_unread(book(), true);
        h.state_mut().set_option(&egui::Context::default(), "theme", theme).unwrap();
        h.state_mut().set_option(&egui::Context::default(), "zoom", "150").unwrap();
        h.run_steps(3);
        // Read the page through the gesture, then point at another move.
        let at = on_word(&h, 0, "e4");
        double_click_at(&mut h, at);
        assert_eq!(shown(&h), "e4");
        let bb5 = on_word(&h, 0, "Bb5");
        h.hover_at(bb5);
        h.run_steps(3);
        assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::PointingHand, "{theme}");
        shot(&mut h, &format!("n1-hover-{theme}.png"));
        h.hover_at(on_word(&h, 0, "Chapter"));
        h.run_steps(2);
        assert_ne!(h.output().platform_output.cursor_icon, egui::CursorIcon::PointingHand, "{theme}");
        // The notice, as the app shows it while a page is read (held here by a double-click on a
        // page whose diagrams were not detected, the scan not run yet).
        let mut h = harness_unread(book(), false);
        h.state_mut().set_option(&egui::Context::default(), "theme", theme).unwrap();
        h.run_steps(2);
        let at = on_word(&h, 0, "a6");
        h.hover_at(at);
        h.run_steps(1);
        for _ in 0..2 {
            for pressed in [true, false] {
                h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            }
            h.step();
        }
        h.step();
        if h.query_by_label("Reading the page…").is_some() {
            shot(&mut h, &format!("n1-reading-{theme}.png"));
        }
        support::wait_until(&mut h, "the game opened", |app| !app.chess.board().game().is_empty());
    }
}

// ─── Plan A9-N1b: the position after a printed move, the pointer resting on it ──────────────

/// A page with one move printed on it near its top, and a line of prose well below.
fn one_move() -> Vec<u8> {
    one_move_at(730)
}

/// A page with one move printed `y` points above its foot, and a line of prose 250 points below
/// it.
fn one_move_at(y: u32) -> Vec<u8> {
    let prose = y.saturating_sub(250);
    pdf(&[format!("BT /F1 11 Tf 60 {y} Td (1.e4) Tj ET\nBT /F1 11 Tf 60 {prose} Td (The end of the chapter.) Tj ET\n")])
}

/// The name of the position after `1.e4`, as the move list's preview names its own.
const AFTER_E4: &str = "Position after 1.e4";

/// How many move previews show.
fn previews(h: &Harness<'static, PdfCraftApp>) -> usize {
    h.query_all_by_label_contains("Position after").count()
}

/// Move `san`'s box on screen, from its box on the page (`size` points, not turned).
fn move_box(h: &Harness<'static, PdfCraftApp>, san: &str, size: [f32; 2]) -> egui::Rect {
    let (page, [x0, y0, x1, y1]) = printed(h, san);
    let r = h.state().views[0].page_screen_rect(page).expect("its page on screen");
    let at = |x: f32, y: f32| egui::pos2(r.left() + x / size[0] * r.width(), r.top() + (size[1] - y) / size[1] * r.height());
    egui::Rect::from_two_pos(at(x0, y0), at(x1, y1))
}

/// Plan A9-N1b: the pointer resting on a printed move of the page the Text tab read shows the
/// position after it once 400 ms have passed, not before: beside the move, never over it, inside
/// the window, named as the move list's preview is. The pointer can go from the move onto it, and
/// it stays (WCAG 1.4.13, hoverable); off the move and off it, it goes, and back on the move the
/// wait starts again.
#[test]
fn a_printed_move_rested_on_shows_its_position_beside_it() {
    let mut h = harness_on(one_move());
    let e4 = on_word(&h, 0, "e4");
    h.hover_at(e4);
    h.run_steps(3);
    assert_eq!(previews(&h), 0, "not before 400 ms");
    h.run_steps(3);
    let shown = h.get_by_label(AFTER_E4).rect();
    let mv = move_box(&h, "e4", [600.0, 800.0]);
    assert!(mv.contains(e4), "the pointer is on the move {mv:?}");
    assert!(shown.top() > mv.bottom(), "under the move {mv:?}, with room there: {shown:?}");
    assert!(h.ctx.content_rect().contains_rect(shown), "inside the window: {shown:?}");
    assert!(shown.width() >= 168.0 && shown.height() >= 168.0, "the move list's board: {shown:?}");
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::PointingHand, "still the hand");
    // From the move onto it, across the gap between them: it stays.
    let x = e4.x.clamp(shown.left().max(mv.left()) + 1.0, shown.right().min(mv.right()) - 1.0);
    for y in [(mv.bottom() + shown.top()) / 2.0, shown.top() + 4.0, shown.center().y] {
        h.hover_at(egui::pos2(x, y));
        h.run_steps(2);
        assert!(h.query_by_label(AFTER_E4).is_some(), "the pointer at {y} on its way onto it");
    }
    h.run_steps(10);
    assert!(h.query_by_label(AFTER_E4).is_some(), "it stays while the pointer is on it");
    // Off the move and the preview: gone.
    h.hover_at(on_word(&h, 0, "chapter"));
    h.run_steps(1);
    assert_eq!(previews(&h), 0, "off the move and the preview");
    // Back on the move: the wait starts again.
    h.hover_at(e4);
    h.run_steps(3);
    assert_eq!(previews(&h), 0, "waiting again");
    h.run_steps(3);
    assert!(h.query_by_label(AFTER_E4).is_some());
}

/// Plan A9-N1b (WCAG 1.4.13, dismissable): Esc closes the position shown, and only that: the
/// keyboard stays where it was (here on the Chess column's Text tab; egui would take it away), the word
/// selected on the page stays selected. It stays closed while the pointer stays on the move, and
/// shows again once the pointer has left the move and rested on it again.
#[test]
fn esc_closes_a_printed_moves_position_and_leaves_the_keyboard() {
    let mut h = harness_on(one_move());
    let chapter = on_word(&h, 0, "chapter");
    double_click_at(&mut h, chapter);
    let selected = h.state().views[0].selected_text();
    assert!(selected.as_deref().is_some_and(|s| s.starts_with("chapter")), "{selected:?}");
    // The keyboard on the Chess column's Text tab.
    h.get_by(|n| n.role() == Role::Tab && n.label().is_some_and(|l| l == "Text")).focus();
    h.run_steps(2);
    let focused = h.ctx.memory(|m| m.focused());
    assert!(focused.is_some(), "the keyboard on the Text tab");
    let e4 = on_word(&h, 0, "e4");
    h.hover_at(e4);
    h.run_steps(6);
    assert!(h.query_by_label(AFTER_E4).is_some());
    host_key(&mut h, egui::Key::Escape);
    assert_eq!(previews(&h), 0, "Esc closed it");
    assert_eq!(h.ctx.memory(|m| m.focused()), focused, "the keyboard where it was");
    assert_eq!(h.state().views[0].selected_text(), selected, "the word still selected");
    h.run_steps(6);
    assert_eq!(previews(&h), 0, "closed while the pointer stays on the move");
    h.hover_at(chapter);
    h.run_steps(2);
    h.hover_at(e4);
    h.run_steps(6);
    assert!(h.query_by_label(AFTER_E4).is_some(), "again once the pointer came back");
}

/// Plan A9-N1b: the position shown goes on a scroll and on a zoom, the wait starting again, and
/// when a double-click on the move opens its game (closed while the pointer stays), also on a page
/// the double-click had to read first; in Read mode it shows as in the others.
#[test]
fn a_printed_moves_position_goes_on_a_scroll_a_zoom_and_its_game_opening() {
    // The move in the middle of the page, which a zoom keeps in view.
    let mut h = harness_on(one_move_at(450));
    h.state_mut().set_option(&egui::Context::default(), "zoom", "150").unwrap();
    h.run_steps(3);
    let shows = |h: &mut Harness<'static, PdfCraftApp>, what: &str| {
        let at = on_word(h, 0, "e4");
        assert!(h.state().views[0].viewport_rect().contains(at), "{what}: the move in view at {at:?}");
        h.hover_at(at);
        h.run_steps(6);
        assert!(h.query_by_label(AFTER_E4).is_some(), "{what}");
    };
    shows(&mut h, "zoomed in");
    let before = on_word(&h, 0, "e4");
    h.event(egui::Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -1.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(1);
    assert_eq!(previews(&h), 0, "a scroll hides it");
    h.run_steps(10);
    assert_ne!(on_word(&h, 0, "e4"), before, "the page scrolled");
    shows(&mut h, "rested on again after the scroll");
    h.state_mut().set_option(&egui::Context::default(), "zoom", "120").unwrap();
    h.run_steps(1);
    assert_eq!(previews(&h), 0, "a zoom hides it");
    h.run_steps(10);
    shows(&mut h, "rested on again after the zoom");
    let at = on_word(&h, 0, "e4");
    double_click_at(&mut h, at);
    assert_eq!(shown(&h), "e4", "its game opened");
    h.hover_at(on_word(&h, 0, "e4"));
    h.run_steps(6);
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::PointingHand, "the pointer on the move");
    assert_eq!(previews(&h), 0, "closed by the double-click that opened its game");
    assert!(h.state_mut().execute(&egui::Context::default(), "view.read_mode"));
    h.run_steps(3);
    assert_eq!(h.state().mode, pdfcraft_ui_egui::Mode::Read);
    h.hover_at(on_word(&h, 0, "chapter"));
    h.run_steps(2);
    shows(&mut h, "in Read mode");
    // On a page not read yet, the double-click reads it and then opens the move: closed too,
    // though no move was under the pointer when the double-click came.
    let mut h = harness_unread(one_move(), true);
    let at = on_word(&h, 0, "e4");
    double_click_at(&mut h, at);
    assert_eq!(shown(&h), "e4", "the page read and the game opened");
    h.run_steps(6);
    assert_eq!(previews(&h), 0, "closed by the double-click that read the page and opened its game");
    // The panel that opened moved the page: the pointer goes back on the move.
    h.hover_at(on_word(&h, 0, "e4"));
    h.run_steps(1);
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::PointingHand, "the pointer on the move read");
}

/// Plan A9-N1b: with the move list's preview off in the preferences (one switch for a move's
/// position on hover), a printed move shows none, and it goes at once; nor does a move with no
/// position on its page alone (the top of a page going on from the page before), which still
/// opens with a double-click.
#[test]
fn no_position_shows_with_the_preview_off_or_for_a_move_without_one() {
    let mut h = harness_on(one_move());
    let e4 = on_word(&h, 0, "e4");
    h.hover_at(e4);
    h.run_steps(6);
    assert!(h.query_by_label(AFTER_E4).is_some(), "on");
    h.state_mut().set_option(&egui::Context::default(), "move-preview", "off").unwrap();
    h.run_steps(1);
    assert_eq!(previews(&h), 0, "off: gone at once");
    h.hover_at(on_word(&h, 0, "chapter"));
    h.run_steps(2);
    h.hover_at(e4);
    h.run_steps(6);
    assert_eq!(previews(&h), 0, "off");
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::PointingHand, "the move still opens");
    // Moves with no position on their page alone.
    let mut h = harness_on(pdf(&["BT /F1 11 Tf 60 730 Td (12...e5 13.Nf3 Nf6) Tj ET\n".to_string()]));
    {
        let text = h.state().chess.text().expect("the page was read");
        let m = text.chess.pages[0]
            .blocks
            .iter()
            .flat_map(|b| b.inlines())
            .find_map(|i| if let Inline::Move(m) = i { (m.san == "Nf3").then_some(m) } else { None })
            .expect("Nf3 read as a move");
        assert!(m.fen.is_none() && m.opens_game(), "no position, and it opens: {m:?}");
    }
    h.hover_at(on_word(&h, 0, "Nf3"));
    h.run_steps(6);
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::PointingHand, "it opens");
    assert_eq!(previews(&h), 0, "no position, no preview");
}

/// Plan A9-N1b at 1366 × 768 in both themes: a printed move near the window's right and bottom
/// edges shows its position over the move and kept inside the window, off the move
/// (`PDFCRAFT_CHESS_SHOTS` saves the window to look at).
#[test]
fn a_printed_moves_position_stays_inside_the_window_in_both_themes() {
    let size = [1200.0, 500.0];
    for theme in ["light", "dark"] {
        // A wide page, the move printed at its foot's right end.
        let page = "BT /F1 11 Tf 1140 20 Td (1.e4) Tj ET\nBT /F1 11 Tf 40 300 Td (A wide page.) Tj ET\n".to_string();
        let mut h = harness_unread(pdf_sized(&[page], 0, [1200, 500]), true);
        h.state_mut().set_option(&egui::Context::default(), "theme", theme).unwrap();
        // Read through the gesture, then the columns closed: the page as wide as the window.
        let at = on_word(&h, 0, "e4");
        double_click_at(&mut h, at);
        assert_eq!(shown(&h), "e4");
        h.state_mut().choose_right_panel(None);
        assert!(h.state_mut().execute(&egui::Context::default(), "view.fit_width_scrolling"));
        h.run_steps(4);
        // A click on the page lets go of the word the double-click selected.
        let blank = on_word(&h, 0, "wide") + egui::vec2(0.0, 80.0);
        h.hover_at(blank);
        h.run_steps(1);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: blank, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        }
        h.run_steps(2);
        let e4 = on_word(&h, 0, "e4");
        h.hover_at(e4);
        h.run_steps(6);
        let shown = h.get_by_label(AFTER_E4).rect();
        let mv = move_box(&h, "e4", size);
        let window = h.ctx.content_rect();
        eprintln!("{theme}: window {window:?}, move {mv:?}, preview {shown:?}, pointer {e4:?}");
        assert!(window.right() - mv.right() < 200.0 && window.bottom() - mv.bottom() < 200.0, "{theme}: the move near the window's corner: {mv:?}");
        assert!(window.contains_rect(shown), "{theme}: inside the window: {shown:?}");
        assert!(window.right() - shown.right() < 20.0, "{theme}: pushed in from the right edge: {shown:?}");
        assert!(shown.bottom() < mv.top(), "{theme}: over the move, no room under it: {mv:?} {shown:?}");
        assert!(shown.left() < e4.x && e4.x < shown.right(), "{theme}: the pointer can go straight up onto it");
        shot(&mut h, &format!("n1b-preview-{theme}.png"));
    }
}
