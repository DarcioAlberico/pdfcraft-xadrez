use pdfcraft_chess::fen::parse_placement;
use pdfcraft_chess::nag;
use pdfcraft_chess::placement::{Color, Piece, PieceKind, Square};
use pdfcraft_chess::recognize::decode::Change;
use pdfcraft_chess::recognize::side::{SideSource, SideToMove};
use pdfcraft_chess::rules::check_position;
use pdfcraft_chess::san::{Lang, San};
use proptest::prelude::*;

mod at_point;
mod board;
mod compat;
mod errata;
mod exercises;
mod fragment;
mod from_games;
mod html;
mod markdown;
mod worksheet;

use super::*;
use crate::board::Unreadable;
use crate::chess_text::{ChessLine, ChessRun, ChessSpan, LangGuess, LangTally};
use crate::coords::Rotation;

const PAGE_H: f32 = 800.0;

fn geometry() -> PageGeometry {
    PageGeometry::new(PageRect::new(0.0, 0.0, 600.0, PAGE_H), Rotation::R0).unwrap()
}

/// Runs from space-separated tokens: `12.` / `12...` prefixes are move numbers, readable SAN is a
/// move, a NAG glyph is a NAG, the rest is prose (joined, as `chess_text` joins it). A token
/// starting with `*` is set in bold.
fn runs(text: &str) -> Vec<(ChessRun, bool)> {
    let mut out: Vec<(ChessRun, bool)> = Vec::new();
    for tok in text.split(' ').filter(|t| !t.is_empty()) {
        let (tok, bold) = match tok.strip_prefix('*') {
            Some(t) => (t, true),
            None => (tok, false),
        };
        let digits = tok.chars().take_while(char::is_ascii_digit).count();
        let mut rest = tok;
        if digits > 0 && tok[digits..].starts_with('.') {
            let dots = tok[digits..].chars().take_while(|c| *c == '.').count();
            out.push((ChessRun::MoveNumber { number: tok[..digits].parse().unwrap(), black: dots >= 3 }, bold));
            rest = &tok[digits + dots..];
            if rest.is_empty() {
                continue;
            }
        }
        let starts_like_move = rest.starts_with(|c: char| ('a'..='h').contains(&c) || "KQRBNO♔♕♖♗♘♚♛♜♝♞".contains(c));
        if starts_like_move && let Ok(san) = San::read(rest, Lang::En) {
            out.push((ChessRun::Move { san, text: rest.to_owned(), repaired: None }, bold));
        } else if let Some(n) = nag::by_glyph(rest) {
            out.push((ChessRun::Nag(n.code), bold));
        } else if let Some((ChessRun::Text(prev), _)) = out.last_mut() {
            prev.push(' ');
            prev.push_str(rest);
        } else {
            out.push((ChessRun::Text(rest.to_owned()), bold));
        }
    }
    out
}

/// A line of runs whose top is at view `y`, from `x`, 7 pt a character, 12 pt high.
fn line_at(x: f32, y: f32, text: &str) -> ChessLine {
    let mut cx = x;
    let spans: Vec<ChessSpan> = runs(text)
        .into_iter()
        .map(|(run, bold)| {
            let chars = match &run {
                ChessRun::Text(s) => s.chars().count(),
                ChessRun::Move { text, .. } => text.chars().count(),
                ChessRun::MoveNumber { .. } => 3,
                _ => 1,
            } as f32;
            let rect = ViewRect::new(cx, y, cx + 7.0 * chars, y + 12.0);
            cx += 7.0 * chars + 4.0;
            ChessSpan { run, rect, bold }
        })
        .collect();
    let rect = ViewRect::new(x, y, cx, y + 12.0);
    ChessLine { spans, rect }
}

fn line(y: f32, text: &str) -> ChessLine {
    line_at(40.0, y, text)
}

fn page_text(lines: Vec<ChessLine>) -> ChessPageText {
    ChessPageText {
        lines,
        lang: LangGuess { lang: Lang::En, confidence: 1.0 },
        quality: TextQuality::Good,
        hidden: 0.0,
        unknown_chess_fonts: Vec::new(),
        lang_tally: LangTally::default(),
    }
}

/// A user-space box from a view-space top and height.
fn user_box(x0: f32, top: f32, x1: f32, bottom: f32) -> PageRect {
    PageRect::new(x0, PAGE_H - bottom, x1, PAGE_H - top)
}

fn reading(index: usize, top: f32, fen: &str, accepted: bool, assumed: bool) -> BoardReading {
    let placement = parse_placement(fen).unwrap();
    let color = if fen.split(' ').nth(1) == Some("b") { Color::Black } else { Color::White };
    BoardReading {
        index,
        bbox_user: user_box(40.0, top, 190.0, top + 150.0),
        source: ReadingSource::Model,
        dpi: 220.0,
        outcome: Ok(ReadPosition {
            placement,
            fen: fen.to_owned(),
            legality: check_position(&placement),
            side: SideToMove { color, source: if assumed { SideSource::Default } else { SideSource::Text }, conflicting: false },
            orientation: None,
            min_confidence: if accepted { 0.99 } else { 0.62 },
            uncertain: Vec::new(),
            repairs: Vec::new(),
            accepted,
            mate: None,
            goal: None,
        }),
    }
}

fn input<'a>(index: u32, text: &'a ChessPageText, diagrams: &'a [BoardReading], hints: &'a [BlockHint], reviews: &'a [TextReview]) -> PageInput<'a> {
    PageInput { index, geometry: geometry(), text, diagrams, hints, reviews, ocr: false }
}

fn kinds(page: &ChessPage) -> Vec<String> {
    page.blocks
        .iter()
        .map(|b| match b {
            Block::Heading { inlines, .. } => format!("H:{}", plain_text(inlines)),
            Block::Paragraph { inlines, .. } => format!("P:{}", plain_text(inlines)),
            Block::Diagram(d) => format!("D{}", d.number),
        })
        .collect()
}

fn moves(page: &ChessPage) -> Vec<(String, MoveStatus)> {
    page.blocks
        .iter()
        .flat_map(|b| b.inlines())
        .filter_map(|i| match i {
            Inline::Move(m) => Some((format!("{}{}", m.number.map(|n| n.text()).unwrap_or_default(), m.text), m.status)),
            _ => None,
        })
        .collect()
}

/// After 1.e4 e5 2.Bc4 Nc6: White to play 3.Qh5.
const SCHOLAR: &str = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/8/PPPP1PPP/RNBQK1NR w KQkq - 2 3";

/// The synthetic page of the blueprint's check: a heading, a paragraph, a diagram and its
/// solution with a NAG, a variation and a result, then a game from the initial position with an
/// illegal move.
fn showcase() -> (ChessPageText, Vec<BoardReading>, Vec<BlockHint>) {
    let text = page_text(vec![
        line(20.0, "Chapter 1"),
        // Prose before any diagram: its move has no position.
        line(40.0, "White to play and win. See 23.Nf5 at www.example.org."),
        // Diagram 0 stands at 60..210.
        line(230.0, "3.Qh5 ! Nf6 ?? ( 3...g6 4.Qf3 ) 4.Qxf7# 1-0"),
        line(260.0, "A classic trap."),
        line(300.0, "A game"),
        line(320.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6 4.Bd7 dxc6 5.O-O"),
    ]);
    let diagrams = vec![reading(0, 60.0, SCHOLAR, true, false)];
    let hints = vec![
        BlockHint { kind: HintKind::Heading { level: 1 }, rect: user_box(30.0, 15.0, 300.0, 35.0) },
        BlockHint { kind: HintKind::Heading { level: 2 }, rect: user_box(30.0, 295.0, 300.0, 315.0) },
    ];
    (text, diagrams, hints)
}

/// A chapter title that names a move in its words (Pinski: `The Italian Regretted: White Plays
/// 5 d3`) is a heading: the game before it ends there, its move is left unplayed, and the
/// introduction's moves after it replay from the start. A line of moves set large under a heading
/// hint is a main line, a paragraph, and so is a hint over a game's moves with a word or two.
#[test]
fn a_title_that_names_a_move_is_a_heading_and_a_main_line_is_not() {
    let text = page_text(vec![
        line(20.0, "1.e4 e5 2.Nf3 Nc6 3.Bc4 Bc5"),
        line(60.0, "The Italian Regretted: White Plays 5.d3"),
        line(100.0, "Black should equalise after 1.e4 e5 2.Nf3 Nc6"),
        line(140.0, "1.d4 d5 2.c4"),
        line(180.0, "Game 5 1.e4 e5"),
    ]);
    let hints: Vec<BlockHint> = [60.0, 140.0, 180.0]
        .iter()
        .map(|y| BlockHint { kind: HintKind::Heading { level: 1 }, rect: user_box(30.0, y - 5.0, 560.0, y + 15.0) })
        .collect();
    let doc = build_page(&input(0, &text, &[], &hints, &[]));
    let page = &doc.pages[0];
    assert_eq!(
        kinds(page),
        vec![
            "P:1.e4 e5 2.Nf3 Nc6 3.Bc4 Bc5",
            "H:The Italian Regretted: White Plays 5.d3",
            "P:Black should equalise after 1.e4 e5 2.Nf3 Nc6",
            "P:1.d4 d5 2.c4",
            "P:Game 5 1.e4 e5",
        ]
    );
    let statuses = moves(page);
    assert_eq!(statuses.get(6), Some(&("5.d3".to_owned(), MoveStatus::Unchecked)), "the title's move is not played");
    assert!(statuses.get(7..11).is_some_and(|after| after.iter().all(|(_, s)| *s == MoveStatus::Valid)), "{statuses:?}");
}

#[test]
fn the_showcase_page_becomes_the_expected_doc() {
    let (text, diagrams, hints) = showcase();
    let doc = build_page(&input(0, &text, &diagrams, &hints, &[]));
    let page = &doc.pages[0];
    assert_eq!(
        kinds(page),
        vec![
            "H:Chapter 1",
            "P:White to play and win. See 23.Nf5 at www.example.org.",
            "D0",
            "P:3.Qh5! Nf6?? (3...g6 4.Qf3) 4.Qxf7# 1-0",
            "P:A classic trap.",
            "H:A game",
            "P:1.e4 e5 2.Nf3 Nc6 3.Bb5 a6 4.Bd7 dxc6 5.O-O",
        ]
    );
    use MoveStatus::*;
    assert_eq!(
        moves(page),
        vec![
            ("23.Nf5".into(), Unchecked),
            ("3.Qh5".into(), Valid),
            ("Nf6".into(), Valid),
            ("3...g6".into(), Valid),
            ("4.Qf3".into(), Valid),
            ("4.Qxf7#".into(), Valid),
            ("1.e4".into(), Valid),
            ("e5".into(), Valid),
            ("2.Nf3".into(), Valid),
            ("Nc6".into(), Valid),
            ("3.Bb5".into(), Valid),
            ("a6".into(), Valid),
            ("4.Bd7".into(), Illegal),
            ("dxc6".into(), NotReached),
            ("5.O-O".into(), NotReached),
        ]
    );
    // The diagram: read, accepted, linked, nothing to review.
    let Block::Diagram(d) = &page.blocks[2] else { panic!() };
    assert_eq!(d.reading.as_ref().map(|r| (r.fen.as_str(), r.accepted, r.legal())), Some((SCHOLAR, true, true)));
    assert!(d.lichess_url.as_deref().is_some_and(|u| u.starts_with("https://lichess.org/analysis/")));
    assert!(d.review.is_empty(), "{:?}", d.review);
    assert_eq!(d.source_rect, UserRect::new(user_box(40.0, 60.0, 190.0, 210.0)));
    // Two games: the solution from the diagram, the game from the initial position.
    assert_eq!(doc.games.len(), 2);
    let solution = &doc.games[0];
    assert_eq!(solution.origin, GameOrigin::Diagram { page: 0, diagram: 0, accepted: true });
    assert!(solution.trusted && solution.flags.is_empty());
    assert_eq!(solution.score.result, GameResult::WhiteWins);
    let pgn = pgn::write_game(&solution.score);
    assert!(pgn.ends_with("\n\n3. Qh5 $1 Nf6 $4 (3... g6 4. Qf3) 4. Qxf7# 1-0\n"), "{pgn}");
    assert!(pgn.contains(&format!("[FEN \"{SCHOLAR}\"]")) && pgn.contains("[PdfDiagram \"1\"]"), "{pgn}");
    let game = &doc.games[1];
    assert_eq!(game.origin, GameOrigin::Initial);
    let pgn = pgn::write_game(&game.score);
    assert!(pgn.ends_with("\n\n1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 {4.Bd7 dxc6 5.O-O} *\n"), "{pgn}");
    assert!(!pgn.contains("[FEN"));
    let flags: Vec<&ReviewFlag> = game.flags.iter().map(|f| &f.flag).collect();
    assert_eq!(flags, vec![&ReviewFlag::IllegalMove { text: "4.Bd7".into(), near: vec![] }]);
    // Moves point at their nodes; the node is the move.
    for m in page.blocks.iter().flat_map(|b| b.inlines()).filter_map(|i| if let Inline::Move(m) = i { Some(m) } else { None }) {
        match m.game {
            Some(r) => {
                let node = &doc.games[r.game].score.nodes[r.node];
                assert_eq!((Some(&node.san), Some(&node.fen)), (Some(&m.san), m.fen.as_ref()));
            }
            None => assert_ne!(m.status, MoveStatus::Valid),
        }
    }
    // The web address became a link.
    assert!(page.blocks[1].inlines().iter().any(|i| matches!(i, Inline::Link { url, .. } if url == "https://www.example.org")));
}

#[test]
fn the_doc_and_its_games_survive_json_and_pgn() {
    let (text, diagrams, hints) = showcase();
    let doc = build_page(&input(0, &text, &diagrams, &hints, &[]));
    let json = doc.to_json().unwrap();
    assert!(json.contains("\"type\":\"diagram\"") && json.contains("\"status\":\"illegal\""));
    assert_eq!(ChessDoc::from_json(&json).unwrap(), doc);
    let scores: Vec<GameScore> = doc.games.iter().map(|g| g.score.clone()).collect();
    pgn::tests::assert_reads_back(&scores, &doc.pgn());
    assert!(ChessDoc::from_json(&" ".repeat(MAX_JSON_BYTES + 1)).is_err());
}

/// Plan A9-N4: what the solver found for the mate the page asks is for review when the side to
/// move has no mate (with the best try and the defence that refutes it) or more than one key; a
/// unique key, or both sides mating, flags nothing more; the JSON reads back.
#[test]
fn a_mate_with_no_key_or_many_keys_is_for_review() {
    use crate::board::MateFinding;
    use pdfcraft_chess::mate::{DEFAULT_MATE_BUDGET, solve};
    let flags = |fen: &str, finding: Option<MateFinding>| {
        let mut r = reading(0, 60.0, fen, true, false);
        if let Ok(p) = &mut r.outcome {
            p.mate = finding;
        }
        let text = page_text(vec![]);
        let doc = build_page(&input(0, &text, &[r], &[], &[]));
        assert_eq!(ChessDoc::from_json(&doc.to_json().unwrap()).unwrap(), doc);
        let Block::Diagram(d) = &doc.pages[0].blocks[0] else { panic!() };
        d.review.clone()
    };
    let solved = |fen: &str, n| Some(MateFinding::Solved(solve(fen, n, DEFAULT_MATE_BUDGET).unwrap()));
    let none = "8/8/8/4k3/8/8/8/K6R w - - 0 1";
    let got = flags(none, solved(none, 2));
    assert!(got.iter().any(|f| matches!(f, ReviewFlag::NoMate { n: 2, best_try: Some(_), refutation: Some(_) })), "{got:?}");
    let cook = "6k1/5ppp/8/8/8/8/5PPP/R2R2K1 w - - 0 1";
    let got = flags(cook, solved(cook, 1));
    assert!(got.contains(&ReviewFlag::ManyKeys { n: 1, keys: vec!["Ra8#".into(), "Rd8#".into()] }), "{got:?}");
    let sound = "8/8/8/8/4R3/6k1/8/4K2R w K - 0 1";
    let got = flags(sound, solved(sound, 2));
    assert!(!got.iter().any(|f| matches!(f, ReviewFlag::NoMate { .. } | ReviewFlag::ManyKeys { .. })), "{got:?}");
    let got = flags(sound, Some(MateFinding::BothSides { n: 2 }));
    assert!(!got.iter().any(|f| matches!(f, ReviewFlag::NoMate { .. } | ReviewFlag::ManyKeys { .. })), "{got:?}");
}

#[test]
fn a_rejected_repaired_reading_seeds_an_untrusted_game() {
    let mut r = reading(0, 60.0, SCHOLAR, false, false);
    if let Ok(p) = &mut r.outcome {
        p.repairs = vec![Change { square: Square::parse("c6").unwrap(), from: None, to: Some(Piece::new(Color::Black, PieceKind::Knight)) }];
    }
    let text = page_text(vec![line(230.0, "3.Qh5 Nf6 4.Qxf7#")]);
    let doc = build_page(&input(4, &text, &[r], &[], &[]));
    let Block::Diagram(d) = &doc.pages[0].blocks[0] else { panic!() };
    assert_eq!(d.lichess_url, None, "a repaired reading gets no link");
    assert!(d.review.contains(&ReviewFlag::NotAccepted { min_confidence: 0.62 }));
    assert!(d.review.iter().any(|f| matches!(f, ReviewFlag::RepairedSquares { changes } if changes[0].square == "c6" && changes[0].to == Some('n'))));
    let game = &doc.games[0];
    assert!(!game.trusted);
    assert_eq!(game.origin, GameOrigin::Diagram { page: 4, diagram: 0, accepted: false });
    assert_eq!(game.flags[0].flag, ReviewFlag::UntrustedStart { page: 4, diagram: 0 });
    assert_eq!(game.score.mainline().len(), 3, "the moves are still checked against the reading");
}

/// Plan A9-T1a (R3-03): a reading is legal when `fen::parse` reads it, and the walk starts from it
/// as read once. A position given as its placement alone (a correction may say only that; White
/// is to move) or with the `_` of a lichess URL was legal and still started nothing, because the
/// walk read the text again as `cozy-chess` does: six fields between single spaces.
#[test]
fn a_legal_reading_starts_the_moves_after_it_however_its_fen_is_written() {
    let placement = SCHOLAR.split(' ').next().unwrap();
    for fen in [SCHOLAR.to_owned(), placement.to_owned(), SCHOLAR.replace(' ', "_"), format!("{placement}  w  KQkq - 2 3")] {
        let r = reading(0, 60.0, &fen, true, false);
        let text = page_text(vec![line(230.0, "3.Qh5 Nf6 4.Qxf7#")]);
        let doc = build_page(&input(0, &text, &[r], &[], &[]));
        assert_eq!(moves(&doc.pages[0]).iter().map(|(_, s)| *s).collect::<Vec<_>>(), [MoveStatus::Valid; 3], "{fen}");
        assert_eq!(doc.games.len(), 1, "{fen}");
        assert_eq!(doc.games[0].origin, GameOrigin::Diagram { page: 0, diagram: 0, accepted: true }, "{fen}");
    }
}

#[test]
fn moves_after_an_unreadable_diagram_stay_unchecked() {
    let mut r = reading(0, 60.0, SCHOLAR, true, false);
    r.outcome = Err(Unreadable::NoModel);
    let text = page_text(vec![line(230.0, "1.Qh5 Nf6 2.Qxf7#"), line(300.0, "1.e4 e5")]);
    let doc = build_page(&input(0, &text, &[r], &[], &[]));
    assert!(doc.games.is_empty(), "not even `1.` starts a game from the initial position here");
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Unchecked));
    let Block::Diagram(d) = &doc.pages[0].blocks[0] else { panic!() };
    assert_eq!(d.review, vec![ReviewFlag::Unreadable { reason: "no piece model is loaded".into() }, ReviewFlag::NoStartPosition]);
}

#[test]
fn a_position_after_caption_sets_the_side_and_number_and_is_not_played() {
    // Read with White to move, assumed, at move 1; the caption names the move that led to it.
    let fen = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/8/PPPP1PPP/RNBQK1NR b KQkq - 0 1";
    let text = page_text(vec![line(230.0, "Position after: 2...Nc6"), line(250.0, "3.Qh5 Nf6 4.Qxf7#")]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, fen, true, true)], &[], &[]));
    use MoveStatus::*;
    assert_eq!(moves(&doc.pages[0]), vec![("2...Nc6".into(), Caption), ("3.Qh5".into(), Valid), ("Nf6".into(), Valid), ("4.Qxf7#".into(), Valid)]);
    let game = &doc.games[0];
    assert_eq!(game.score.start_fen.as_deref(), Some("r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/8/PPPP1PPP/RNBQK1NR w KQkq - 0 3"));
    assert!(game.flags.is_empty(), "{:?}", game.flags);
    assert!(pgn::write_game(&game.score).contains("3. Qh5 Nf6 4. Qxf7#"));
    // In Portuguese, without a colon, after a White move: Black to move at the same number.
    let fen = "rnbqkbnr/pppp1ppp/8/4p3/2B1P3/5Q2/PPPP1PPP/RNB1K1NR w KQkq - 0 1";
    let text = page_text(vec![line(230.0, "Posição após 3.Qf3"), line(250.0, "3...Nc6")]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, fen, true, true)], &[], &[]));
    assert_eq!(moves(&doc.pages[0]), vec![("3.Qf3".into(), Caption), ("3...Nc6".into(), Valid)]);
    assert_eq!(doc.games[0].score.start_fen.as_deref(), Some("rnbqkbnr/pppp1ppp/8/4p3/2B1P3/5Q2/PPPP1PPP/RNB1K1NR b KQkq - 0 3"));
}

#[test]
fn a_caption_keeps_en_passant_and_the_castling_rights_its_move_left() {
    // After 1...d5 the e4 pawn takes en passant: the caption leaves the square passed.
    let fen = "rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq - 0 1";
    let text = page_text(vec![line(230.0, "Position after: 2...d5"), line(250.0, "3.exd6")]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, fen, true, true)], &[], &[]));
    assert_eq!(moves(&doc.pages[0]), vec![("2...d5".into(), MoveStatus::Caption), ("3.exd6".into(), MoveStatus::Valid)]);
    assert_eq!(doc.games[0].score.start_fen.as_deref(), Some("rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 3"));
    // After Black castles, Black's rights go and White's stay: White can still castle.
    let fen = "rnbq1rk1/ppppbppp/5n2/4p3/4P3/5N2/PPPPBPPP/RNBQK2R w KQkq - 0 1";
    let text = page_text(vec![line(230.0, "Position after: 4...O-O"), line(250.0, "5.O-O")]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, fen, true, true)], &[], &[]));
    assert_eq!(moves(&doc.pages[0]), vec![("4...O-O".into(), MoveStatus::Caption), ("5.O-O".into(), MoveStatus::Valid)]);
    assert_eq!(doc.games[0].score.start_fen.as_deref(), Some("rnbq1rk1/ppppbppp/5n2/4p3/4P3/5N2/PPPPBPPP/RNBQK2R w KQ - 0 5"));
}

#[test]
fn a_caption_that_is_the_open_games_next_move_is_played() {
    // The game reaches 2.Bc4; the diagram reprints the position after Black's reply, captioned
    // with it: the reply is the game's move, and the game goes on past the diagram.
    let text = page_text(vec![line(20.0, "1.e4 e5 2.Bc4"), line(230.0, "Position after: 2...Nc6"), line(250.0, "3.Qh5 Nf6 4.Qxf7#")]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, SCHOLAR, true, true)], &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    assert_eq!(doc.games.len(), 1);
    assert!(pgn::write_game(&doc.games[0].score).contains("1. e4 e5 2. Bc4 Nc6 3. Qh5 Nf6 4. Qxf7#"));
}

#[test]
fn a_caption_goes_back_to_the_move_its_diagram_shows() {
    // Two answers to 2.Nf3, each with 3.Bb5; the diagram after the second line's analysis is of
    // the first line (after `2...Nc6 3.Bb5`), though the second can play the caption's move too.
    let first = "r1bqkbnr/pppp1ppp/2n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 0 1";
    let read = |fen: &str, after: &str| {
        let text = page_text(vec![
            line(20.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6"),
            line(34.0, "2...d6 3.Bb5+ c6"),
            line(230.0, "Position after: 3.Bb5"),
            line(250.0, after),
        ]);
        build_page(&input(0, &text, &[reading(0, 60.0, fen, true, true)], &[], &[]))
    };
    let doc = read(first, "3...Nf6 4.O-O");
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    assert_eq!(doc.games.len(), 1);
    let written = pgn::write_game(&doc.games[0].score);
    assert!(written.contains("3. Bb5 a6 (3... Nf6 4. O-O)"), "{written}");
    // The second line's own diagram: the reading stays on it.
    let second = "rnbqkbnr/ppp2ppp/3p4/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 0 1";
    let written = pgn::write_game(&read(second, "3...Nd7 4.O-O").games[0].score);
    assert!(written.contains("3... Nd7 4. O-O"), "{written}");
    assert!(written.contains("2... d6 3. Bb5+ c6"), "{written}");
}

#[test]
fn a_labelled_line_starts_where_the_others_of_its_group_do() {
    let read = |lines: &[&str]| {
        let lines = lines.iter().zip(0u8..).map(|(l, i)| line(20.0 + 14.0 * f32::from(i), l)).collect();
        let doc = build_page(&input(0, &page_text(lines), &[], &[], &[]));
        assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
        assert_eq!(doc.games.len(), 1);
        // The moves alone: what the lines are, not the labels and words in their comments.
        let written = pgn::write_game(&doc.games[0].score);
        let moves = written.split_once("\n\n").map_or("", |(_, m)| m);
        let bare: Vec<&str> = moves.split('{').map(|part| part.rsplit('}').next().unwrap_or_default()).collect();
        bare.concat().split_whitespace().collect::<Vec<_>>().join(" ").replace(" )", ")")
    };
    // After `B1)` the text goes back to `A)`'s line, from which `B2)`'s 3...Nf6 is no answer to
    // 3.Bb5; and `C)` goes back past all of them.
    let written =
        read(&["1.e4 e5", "A) 2.Nc3 Nf6", "B) 2.Nf3 Nc6 3.Bb5", "B1) 3...a6 4.Ba4 d6 while 3.Bc4 Bc5", "B2) 3...Nf6 4.O-O", "C) 2.Bc4 Nf6"]);
    assert_eq!(written, "1. e4 e5 2. Nc3 (2. Nf3 Nc6 3. Bb5 3... a6 (3... Nf6 4. O-O) 4. Ba4 d6) (2. Bc4 Nf6) 2... Nf6 3. Bc4 Bc5 *");
    // A list of the lines, then each under its heading.
    let written = read(&["1.e4 e5 2.Nf3 and now A) 2...Nc6 or B) 2...d6", "A) 2...Nc6 3.Bb5 a6", "B) 2...d6 3.d4"]);
    assert!(written.contains("2... Nc6 (2... d6 3. d4) 3. Bb5 a6"), "{written}");
    // Another part's `A)` starts its own group: its `B)` is not the first part's.
    let written = read(&["1.e4 e5", "A) 2.Nc3 Nf6", "B) 2.Nf3 Nc6 3.Bb5 a6 4.Ba4", "A) 4...Nf6 5.O-O", "B) 4...d6 5.O-O"]);
    assert!(written.contains("4... Nf6 (4... d6 5. O-O) 5. O-O"), "{written}");
}

/// The position after `1.e4 e5 2.Nf3 d6 3.d4 exd4 4.Nxd4`, which no text below plays to its end: a
/// diagram of it starts a game of its own.
const PHILIDOR: &str = "rnbqkbnr/ppp2ppp/3p4/8/3NP3/8/PPP2PPP/RNBQKB1R b KQkq - 0 1";

/// The moves of `doc`'s game `n` as PGN, its tags and comments left out.
fn bare(doc: &ChessDoc, n: usize) -> String {
    let written = pgn::write_game(&doc.games[n].score);
    let moves = written.rsplit_once("]\n\n").map_or(written.as_str(), |(_, m)| m);
    let bare: Vec<&str> = moves.split('{').map(|part| part.rsplit('}').next().unwrap_or_default()).collect();
    bare.concat().split_whitespace().collect::<Vec<_>>().join(" ").replace(" )", ")")
}

/// `text` with the diagrams `fens` at 60 and 330: what is after each goes from 230 and 500.
fn read_around(lines: &[(f32, &str)], fens: &[&str]) -> ChessDoc {
    let text = page_text(lines.iter().map(|(y, l)| line(*y, l)).collect());
    let diagrams: Vec<_> = fens.iter().zip([(0, 60.0), (1, 330.0)]).map(|(fen, (n, y))| reading(n, y, fen, true, true)).collect();
    let doc = build_page(&input(0, &text, &diagrams, &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    doc
}

#[test]
fn the_text_goes_back_to_the_bold_line_after_a_diagram_of_its_analysis() {
    let lines = [(20.0, "*1.e4 *e5 *2.Nf3"), (34.0, "2...d6 3.d4"), (230.0, "4...Nf6 5.Nc3"), (250.0, "*2...Nc6 *3.Bb5")];
    let doc = read_around(&lines, &[PHILIDOR]);
    assert_eq!(doc.games.len(), 2);
    assert_eq!(bare(&doc, 0), "1. e4 e5 2. Nf3 Nc6 (2... d6 3. d4) 3. Bb5 *");
    assert_eq!(bare(&doc, 1), "4... Nf6 5. Nc3 *");
    // Not past a heading: the chapter's game has ended.
    let mut walker = games::Walker::with_rules(WalkRules::BOOK);
    let loc = games::Loc { page: 0, rect: None };
    let san = |t: &str| San::read(t, Lang::En).unwrap();
    let number = |number, black| Some(MoveNumber { number, black });
    let seed = games::Seed {
        page: 0,
        diagram: 0,
        puzzle: None,
        side_assumed: true,
        fen: pdfcraft_chess::fen::Fen::parse(PHILIDOR).ok(),
        accepted: true,
        worded: false,
    };
    for heading in [false, true] {
        for (n, t, bold) in [(number(1, false), "e4", true), (None, "e5", true), (number(1, true), "c5", false)] {
            assert_eq!(walker.play(n, &san(t), t, bold, loc).status, MoveStatus::Valid);
        }
        walker.diagram(seed.clone());
        assert_eq!(walker.play(number(4, true), &san("Nf6"), "Nf6", false, loc).status, MoveStatus::Valid);
        if heading {
            walker.heading(Vec::new());
        }
        let back = walker.play(number(2, false), &san("Nf3"), "Nf3", true, loc).status;
        assert_eq!(back, if heading { MoveStatus::Unchecked } else { MoveStatus::Valid });
    }
}

#[test]
fn a_labelled_line_goes_back_past_a_diagram_with_words_before_its_move() {
    let lines = [
        (20.0, "1.e4 e5 2.Nf3"),
        (34.0, "A) 2...d6 3.d4"),
        (230.0, "4...Nf6 5.Nc3"),
        (250.0, "B) Nevertheless, there is a second answer. 2...Nc6 3.Bb5"),
    ];
    let doc = read_around(&lines, &[PHILIDOR]);
    assert_eq!(bare(&doc, 0), "1. e4 e5 2. Nf3 2... d6 (2... Nc6 3. Bb5) 3. d4 *");
    assert_eq!(bare(&doc, 1), "4... Nf6 5. Nc3 *");
}

#[test]
fn a_labelled_line_goes_back_past_a_long_game_quoted_to_the_end() {
    // The game quoted has its own third move, and is longer than an opening only quoted.
    let quoted = "1.d4 d5 2.c4 e6 3.Nc3 Nf6 4.Bg5 Be7 5.e3 O-O 6.Nf3 Nbd7";
    let doc =
        read_around(&[(20.0, "1.e4 e5 2.Nf3 Nc6"), (34.0, "(D2a) 3.Bb5 a6 4.Ba4"), (48.0, quoted), (62.0, "(D2b) Another way is 3.Bc4 Bc5")], &[]);
    assert_eq!(bare(&doc, 0), "1. e4 e5 2. Nf3 Nc6 3. Bb5 (3. Bc4 Bc5) 3... a6 4. Ba4 *");
    assert_eq!(doc.games.len(), 2);
}

#[test]
fn a_caption_goes_back_to_the_game_its_diagram_is_of() {
    let shown = "rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 0 1";
    let lines = [(20.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5"), (230.0, "4...Nf6 5.Nc3"), (500.0, "Position after: 2.Nf3"), (520.0, "2...Nf6 3.Nxe5")];
    let doc = read_around(&lines, &[PHILIDOR, shown]);
    assert_eq!(doc.games.len(), 2);
    assert_eq!(bare(&doc, 0), "1. e4 e5 2. Nf3 Nc6 (2... Nf6 3. Nxe5) 3. Bb5 *");
}

#[test]
fn the_move_after_one_only_spoken_of_is_its_alternative() {
    // 2.Nf3 could be the main line's next move too (after 1...e5).
    let doc = read_around(&[(20.0, "1.e4 e5"), (34.0, "1...c5 where the slow move Nc3 is known, but here 2.Nf3 d6")], &[]);
    assert_eq!(bare(&doc, 0), "1. e4 e5 (1... c5 2. Nc3 (2. Nf3 d6)) *");
    // So is a caption's move when its diagram was not read.
    let doc = read_around(&[(20.0, "1.e4 e5"), (34.0, "1...c5 2.Nf3"), (48.0, "Position after: 2.Nf3"), (62.0, "2...d6 3.d4")], &[]);
    assert_eq!(bare(&doc, 0), "1. e4 e5 (1... c5 2. Nf3 2... d6 3. d4) *");
    // Without the caption's cue it is the main line's, as before.
    let doc = read_around(&[(20.0, "1.e4 e5"), (34.0, "1...c5 2.Nf3 is good."), (48.0, "2.Nf3 Nc6")], &[]);
    assert_eq!(bare(&doc, 0), "1. e4 e5 (1... c5 2. Nf3) 2. Nf3 Nc6 *");
}

#[test]
fn an_idea_the_text_speaks_of_is_no_error() {
    let read = |ocr: bool| {
        let mut walker = games::Walker::with_rules(WalkRules::BOOK);
        walker.read_by_ocr(ocr);
        let loc = games::Loc { page: 0, rect: None };
        let mut play = |number: Option<(u16, bool)>, text: &str, before: &str| {
            walker.text(before);
            let number = number.map(|(number, black)| MoveNumber { number, black });
            walker.play(number, &San::read(text, Lang::En).unwrap(), text, false, loc).status
        };
        let said = [
            play(Some((1, false)), "e4", ""),
            play(None, "e5", ""),
            play(None, "Nh5", "White dreams of the jump"),
            play(Some((2, false)), "Nf3", "but"),
        ];
        // A number says the text plays it, and so does standing right after a move.
        let played = [play(Some((2, true)), "Nh4", "Not"), play(Some((2, true)), "Nc6", ""), play(None, "Bh6", "")];
        let flags = walker.finish().games[0].flags.len();
        (said, played, flags)
    };
    use MoveStatus::{Illegal, Unchecked, Valid};
    assert_eq!(read(false), ([Valid, Valid, Unchecked, Valid], [Illegal, Valid, Illegal], 2));
    // A scan's letters may be misread: the move stays for review.
    assert_eq!(read(true), ([Valid, Valid, Illegal, Valid], [Illegal, Valid, Illegal], 3));
}

#[test]
fn a_move_only_spoken_of_is_no_conflict_with_the_books_pgn() {
    let index = reference::ReferenceIndex::from_pgn("1.e4 e5 2.Nf3 Nc6 *").unwrap();
    let kind = |text: &str| {
        let doc = read_around(&[(20.0, text)], &[]);
        reference::align(&doc, &index).moves.get(3).map(|l| l.kind)
    };
    use reference::LinkKind::{Absent, Conflict};
    assert_eq!(kind("1.e4 e5 1...c5 and now the move Nf3 is a threat"), Some(Absent));
    // One with a number, or that the text goes on from, is played.
    assert_eq!(kind("1.e4 e5 1...c5 and now the move 2.Nf3 is a threat"), Some(Conflict));
    assert_eq!(kind("1.e4 e5 1...c5 and now the move Nf3 d6 is played"), Some(Conflict));
}

#[test]
fn the_moves_that_follow_tell_the_line() {
    // 3.d4 can be played after 2...d6, the line just read; only after 2...Nc6 can a knight take it.
    let first = [(20.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6"), (34.0, "2...d6 3.Bc4")];
    let read = |then: &str| bare(&read_around(&[first[0], first[1], (48.0, then)], &[]), 0);
    assert_eq!(read("Or 3.d4 Nxd4 4.Nxd4 exd4"), "1. e4 e5 2. Nf3 Nc6 (2... d6 3. Bc4) 3. Bb5 (3. d4 Nxd4 4. Nxd4 exd4) 3... a6 *");
    assert_eq!(read("Or 3.d4 exd4 4.Nxd4"), "1. e4 e5 2. Nf3 Nc6 (2... d6 3. Bc4 (3. d4 exd4 4. Nxd4)) 3. Bb5 a6 *");
    // Words between the moves: they are not one run, and say nothing.
    assert_eq!(read("Or 3.d4 and then"), "1. e4 e5 2. Nf3 Nc6 (2... d6 3. Bc4 (3. d4)) 3. Bb5 a6 *");
    // A move that the line read cannot take at all goes where it can be played.
    assert_eq!(read("After 4.Bxc6 all is well"), "1. e4 e5 2. Nf3 Nc6 (2... d6 3. Bc4) 3. Bb5 a6 4. Bxc6 *");
}

#[test]
fn a_move_far_ahead_tells_the_line_when_all_of_them_play_there() {
    let first = [(20.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6"), (34.0, "2...d6 3.Bc4")];
    let read = |then: &str| bare(&read_around(&[first[0], first[1], (48.0, then)], &[]), 0);
    // Seven moves can be played after 2...d6 too; the eighth is the knight's of 2...Nc6.
    assert_eq!(
        read("Or 3.d4 exd4 4.Nxd4 Nf6 5.Nc3 Be7 6.Be2 Nxd4"),
        "1. e4 e5 2. Nf3 Nc6 (2... d6 3. Bc4) 3. Bb5 (3. d4 exd4 4. Nxd4 Nf6 5. Nc3 Be7 6. Be2 Nxd4) 3... a6 *"
    );
    // One move more may be chance: the line read last keeps moves that no line plays whole.
    let text = page_text(vec![line(20.0, first[0].1), line(34.0, first[1].1), line(48.0, "Or 3.d4 exd4 4.Nxd4 Nf6 5.Nc3 Be7 6.Be2 Nxd4 7.Qa8")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    assert_eq!(bare(&doc, 0), "1. e4 e5 2. Nf3 Nc6 (2... d6 3. Bc4 (3. d4 exd4 4. Nxd4 Nf6 5. Nc3 Be7 6. Be2)) 3. Bb5 a6 *");
}

/// Past words, brackets and other lines' paragraphs too, by the numbers: opening books print a line a
/// move or two at a time (Jones, Coffeehouse Repertoire).
#[test]
fn the_line_past_words_brackets_and_paragraphs_tells_where_a_move_goes() {
    let read = |then: &[&str]| {
        let mut lines = vec![(20.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6"), (60.0, "2...d6 3.Bc4")];
        lines.extend(then.iter().zip([100.0, 140.0, 180.0]).map(|(text, y)| (y, *text)));
        // A black move's number is written again after a comment: which moves have one is not looked at.
        let line = bare(&build_page(&input(0, &page_text(lines.iter().map(|(y, l)| line(*y, l)).collect()), &[], &[], &[])), 0);
        line.replace(" 3... ", " ").replace(" 4... ", " ")
    };
    let knight = "1. e4 e5 2. Nf3 Nc6 (2... d6 3. Bc4) 3. Bb5 (3. d4 Nxd4 4. Nxd4 exd4) a6 *";
    assert_eq!(read(&["Or 3.d4 runs into 3...Nxd4 and then 4.Nxd4 exd4"]), knight);
    assert_eq!(read(&["Or 3.d4 when", "3...Nxd4 4.Nxd4 is met by 4...exd4"]), knight);
    let bracket = read(&["Or 3.d4 (or 3.c3 too) 3...Nxd4 4.Nxd4 exd4"]);
    assert!(bracket.contains("3. Bb5 (3. d4 Nxd4 4. Nxd4 exd4)"), "{bracket}");
    // A paragraph of another line, from an earlier number, is passed over.
    let aside = read(&["Or 3.d4 now", "3.c3 Nf6 4.d3", "3...exd4 4.Nxd4 Nxd4"]);
    assert!(aside.contains("3. Bb5 (3. d4 exd4 4. Nxd4 Nxd4)"), "{aside}");
    // `3.d4 now` breaks off: what follows may be its, and is no evidence of `3.Bc4`'s place.
    let broken = read(&["Or 3.d4 now", "3.c3 Nf6 4.d3", "3...Nd4 4.Nxd4 exd4"]);
    assert!(broken.contains("(2... d6 3. Bc4"), "{broken}");
    // One that no place plays whole, or a line of two moves, may be chance: the line read last keeps it.
    for then in ["Or 3.d4 runs into 3...Nxd4 and then 4.Nxd4 Qa1", "Or 3.d4 runs into 3...Nxd4 and then 4.c3"] {
        assert!(read(&[then]).starts_with("1. e4 e5 2. Nf3 Nc6 (2... d6 3. Bc4 (3. d4"), "{}", read(&[then]));
    }
    // Another line's number ends it: `3...Nxd4` is of the move after it.
    let ends = read(&["Or 3.d4 but not 2.f4 as in 3...Nxd4 4.Nxd4 exd4"]);
    assert!(ends.contains("(3. d4)") && ends.contains("2... d6 3. Bc4 (3. d4"), "{ends}");
}

#[test]
fn a_number_that_ends_a_paragraph_is_the_next_ones_first_moves() {
    // Without it `d6` is Black's fourth move, after `4.O-O`.
    let read = |set_up: &str| {
        bare(&read_around(&[(20.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6"), (34.0, "3...Nf6 4.O-O"), (90.0, set_up), (160.0, "d6 4.d4")], &[]), 0)
    };
    let expected = "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 (3... Nf6 4. O-O) (3... d6 4. d4) *";
    assert_eq!(read("The strength of this set-up:3..."), expected);
    assert_eq!(read("3..."), expected);
    for (text, number) in [("8.", Some((8, false))), ("set-up:14...", Some((14, true))), ("(see 6\u{2026}", Some((6, true)))] {
        assert_eq!(super::build::number_left(text).map(|n| (n.number, n.black)), number, "{text}");
    }
    for text in ["on page 12.", "in 2004.", "1.2...", "0.", "...", "14", "", "drawn 1-0..."] {
        assert_eq!(super::build::number_left(text), None, "{text}");
    }
}

/// The page `text`, read by OCR or from the book's own text, and whether each of its moves plays.
fn read_line(text: &str, ocr: bool) -> (ChessDoc, Vec<MoveStatus>) {
    let text = page_text(vec![line(230.0, text)]);
    let doc = build_page(&PageInput { ocr, ..input(0, &text, &[], &[], &[]) });
    let statuses = moves(&doc.pages[0]).into_iter().map(|(_, s)| s).collect();
    (doc, statuses)
}

/// `line` with each move `text` printed there with an `S` for its rank, as an old OCR layer has it.
fn line_with_s(y: f32, text: &str) -> ChessLine {
    let mut line = line(y, &text.replace('S', "5"));
    let mut printed = text.split_whitespace().map(|w| w.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.')).collect::<Vec<_>>().into_iter();
    for span in &mut line.spans {
        if let ChessRun::Move { text, .. } = &mut span.run {
            *text = printed.by_ref().find(|w| w.replace('S', "5") == *text).unwrap().to_owned();
        }
    }
    line
}

#[test]
fn the_position_settles_a_rank_printed_as_an_s() {
    let read = |text: &str| build_page(&input(0, &page_text(vec![line_with_s(20.0, text)]), &[], &[], &[]));
    // Only one of the two ranks can be reached.
    let doc = read("1.e4 e5 2.Nf3 Nc6 3.BbS Nf6 4.Ng5 KeS 5.NdS");
    assert_eq!(bare(&doc, 0), "1. e4 e5 2. Nf3 Nc6 3. Bb5 Nf6 4. Ng5 *");
    let doc = read("1.e4 e5 2.Nf3 Nc6 3.Bb5 Bc5 4.O-O KfS");
    assert_eq!(moves(&doc.pages[0]).last().map(|(_, s)| *s), Some(MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    let Some(Inline::Move(m)) = doc.pages[0].blocks.iter().flat_map(|b| b.inlines()).last() else { panic!("a move") };
    assert_eq!((m.text.as_str(), m.san.as_str()), ("KfS", "Kf8"));
    assert!(matches!(m.review.as_slice(), [ReviewFlag::TextRepaired { from, to, .. }] if from == "KfS" && to == "Kf8"), "{:?}", m.review);
    // Both can, and the moves right after say which; nothing does: neither is played.
    let start = "4k3/8/8/8/1R6/8/8/4K3 w - - 0 1";
    let from = |text: &str| build_page(&input(0, &page_text(vec![line_with_s(230.0, text)]), &[reading(0, 60.0, start, true, false)], &[], &[]));
    assert_eq!(bare(&from("1.RbS Kd7 2.Rd5+"), 0), "1. Rb5 Kd7 2. Rd5+ *");
    assert_eq!(bare(&from("1.RbS Kd7 2.Rd8"), 0), "1. Rb8+ Kd7 2. Rd8+ *");
    // A move after it with its own rank not settled is no evidence.
    assert_eq!(bare(&from("1.RbS Kd7 2.RdS+"), 0), "*");
    let doc = from("1.RbS wins");
    assert_eq!(bare(&doc, 0), "*");
    assert_eq!(moves(&doc.pages[0]), [("1.RbS".to_owned(), MoveStatus::Ambiguous)]);
}

#[test]
fn an_opening_the_text_only_quotes_leaves_the_game_open() {
    let read = |quote: &str, then: &str| {
        let lines = [(20.0, "*1.e4 *e5 *2.Nf3 *Nc6 *3.Bb5 a solid option is 3.Bc4"), (34.0, quote), (48.0, then)];
        build_page(&input(0, &page_text(lines.iter().map(|(y, l)| line(*y, l)).collect()), &[], &[], &[]))
    };
    // A running head's first page, a book's title: the bold line goes on.
    for quote in ["Volume 8: 1.e4 e5", "Recommended by Cox in Starting Out: 1.d4", "the order 1.d4 Nf6 2.c4 e6"] {
        let doc = read(quote, "*3...a6 *4.Ba4 *Nf6");
        assert_eq!(doc.games.len(), 2, "{quote}");
        assert_eq!(bare(&doc, 0), "1. e4 e5 2. Nf3 Nc6 3. Bb5 (3. Bc4) 3... a6 4. Ba4 Nf6 *", "{quote}");
    }
    // So does the analysis, when the moves right after say it is meant.
    let doc = read("Volume 8: 1.d4 d5", "or 3...a6 4.Ba4 Nf6 5.O-O");
    assert_eq!(bare(&doc, 0), "1. e4 e5 2. Nf3 Nc6 3. Bb5 (3. Bc4) 3... a6 4. Ba4 Nf6 5. O-O *");
    // More moves than a quoted opening has are a game: what does not fit it is not the one before's.
    let doc = read("Smith - Jones 1.d4 d5 2.c4 e6 3.Nc3 Nf6 4.Bg5 Be7 5.e3 O-O", "*3...Nd4 *4.Nxd4 *exd4");
    assert_eq!(bare(&doc, 0), "1. e4 e5 2. Nf3 Nc6 3. Bb5 (3. Bc4) *");
}

#[test]
fn a_cited_games_result_does_not_end_the_analysis() {
    let cited = |after: &str| {
        let lines = [(20.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5"), (34.0, after), (48.0, "B) 3...Nf6 4.O-O")];
        read_around(&lines, &[])
    };
    for after in ["A) 3...a6 4.Ba4 1-0 Smith-Jones, London 2010;", "A) 3...a6 4.Ba4 1-0 Van Foreest\u{2013}Jones, London 2010;"] {
        let doc = cited(after);
        assert_eq!(doc.games.len(), 1);
        assert_eq!(bare(&doc, 0), "1. e4 e5 2. Nf3 Nc6 3. Bb5 3... a6 (3... Nf6 4. O-O) 4. Ba4 *", "the result was the other game's");
    }
    // With nothing after it, the result stays the game's.
    let doc = read_around(&[(20.0, "1.e4 e5 2.Nf3 Nc6 1-0 Smith-Jones, London 2010")], &[]);
    assert_eq!(bare(&doc, 0), "1. e4 e5 2. Nf3 Nc6 1-0");
    for (rest, cites) in [
        ("Hou Yifan-Ilincic, Budapest", true),
        ("Smith-Jones", true),
        ("White-", false),
        ("A well-known trap", false),
        ("White wins by A-B", false),
        ("-", false),
        ("", false),
    ] {
        assert_eq!(games::cites_players(rest), cites, "{rest}");
    }
}

#[test]
fn the_text_after_the_result_still_speaks_of_the_game() {
    let lines = [(20.0, "1.e4 e5 2.Nf3 Nc6 1-0"), (34.0, "Because of 3.Bb5 a6 or even 2...d6 3.d4"), (48.0, "1.d4 d5 2.c4")];
    let doc = read_around(&lines, &[]);
    assert_eq!(doc.games.len(), 2);
    assert_eq!(bare(&doc, 0), "1. e4 e5 2. Nf3 Nc6 (2... d6 3. d4) 3. Bb5 a6 1-0", "the result is its own");
    assert_eq!(bare(&doc, 1), "1. d4 d5 2. c4 *");
    // The next game may begin as the last did.
    assert_eq!(read_around(&[(20.0, "1.e4 e5 1-0 1.e4 e5 0-1")], &[]).games.len(), 2);
    // Moves of another place, or that do not go on as printed, are not its.
    for other in ["7.Rd1 h6", "3.Bb5 Bxb5"] {
        let doc = build_page(&input(0, &page_text(vec![line(20.0, "1.e4 e5 2.Nf3 Nc6 1-0"), line(34.0, other)]), &[], &[], &[]));
        assert_eq!(bare(&doc, 0), "1. e4 e5 2. Nf3 Nc6 1-0", "{other}");
        assert!(moves(&doc.pages[0]).iter().skip(4).all(|(_, s)| *s == MoveStatus::Unchecked), "{other}");
    }
}

#[test]
fn a_diagrams_game_starts_at_the_first_move_that_can_start_it() {
    let read = |text: &str, ocr: bool| {
        let text = page_text(vec![line(230.0, text)]);
        let doc = build_page(&PageInput { ocr, ..input(0, &text, &[reading(0, 60.0, PHILIDOR, true, true)], &[], &[]) });
        assert_eq!(doc.games.len(), 1);
        bare(&doc, 0)
    };
    // The text spoke of an earlier move first; the bold one is the book's line.
    assert_eq!(read("Often by the order 2.d4 exd4 and here *4...Nf6", false), "4... Nf6 *");
    // Of an idea in a later one.
    assert_eq!(read("Since 7.Qxd8 is a threat, 4...Nf6 is best", false), "4... Nf6 *");
    // Or the moves after it say so.
    assert_eq!(read("Often by the order 2.d4 exd4 and here 4...Nf6 5.Nc3 Be7", true), "4... Nf6 5. Nc3 Be7 *");
    // A later move alone, or one in the same run of moves, may be the lost line's; a number read
    // by OCR may be wrong.
    assert_eq!(read("Often by the order 2.d4 exd4 and here 4...Nf6", false), "*");
    assert_eq!(read("Often by the order 2.d4 exd4 4...Nf6 5.Nc3 Be7", false), "*");
    assert_eq!(read("Often by the order 2.d4 exd4 and here *4...Nf6", true), "*");
}

#[test]
fn the_move_just_played_led_to_the_diagram() {
    for text in [
        "White has just played 4.Nxd4 and now 4...Nf6 5.Nc3",
        "White hasjust moved 4.Nxd4 and now 4...Nf6 5.Nc3",
        "As brancas acabam de jogar 4.Nxd4 e agora 4...Nf6 5.Nc3",
    ] {
        let page = page_text(vec![line(230.0, text)]);
        let doc = build_page(&input(0, &page, &[reading(0, 60.0, PHILIDOR, true, true)], &[], &[]));
        assert_eq!(bare(&doc, 0), "4... Nf6 5. Nc3 *", "{text}");
        let statuses: Vec<MoveStatus> = moves(&doc.pages[0]).into_iter().map(|(_, s)| s).collect();
        assert_eq!(statuses, [MoveStatus::Caption, MoveStatus::Valid, MoveStatus::Valid], "{text}");
        let written = pgn::write_game(&doc.games[0].score);
        assert!(written.contains("4. Nxd4") || written.contains("4.Nxd4"), "the author's sentence stays whole: {written}");
    }
}

#[test]
fn a_castling_cut_between_two_lines_is_a_move() {
    let read = |first: &str, second: &str| {
        let doc = build_page(&input(0, &page_text(vec![line(230.0, first), line(244.0, second)]), &[], &[], &[]));
        bare(&doc, 0)
    };
    let short = "1. e4 e5 2. Nf3 Nf6 3. Bc4 Bc5 4. O-O Nc6 *";
    assert_eq!(read("1.e4 e5 2.Nf3 Nf6 3.Bc4 Bc5 4.0-", "0 Nc6"), short);
    assert_eq!(read("1.e4 e5 2.Nf3 Nf6 3.Bc4 Bc5 4.O\u{2013}", "O Nc6"), short);
    let long = "1. d4 d5 2. Nc3 Nc6 3. Bf4 Bf5 4. Qd2 Qd7 5. O-O-O e6 *";
    assert_eq!(read("1.d4 d5 2.Nc3 Nc6 3.Bf4 Bf5 4.Qd2 Qd7 5.0-0-", "0 e6"), long);
    assert_eq!(read("1.d4 d5 2.Nc3 Nc6 3.Bf4 Bf5 4.Qd2 Qd7 5.0-", "0-0 e6"), long);
    // The rest may read as a castling of its own, and the number may stand in the words.
    let (mut end, mut start) = (line(230.0, "x"), line(244.0, "x"));
    end.spans[0].run = ChessRun::Text("and 9...0-".into());
    start.spans[0].run = ChessRun::Move { san: San::read("O-O", Lang::En).unwrap(), text: "0-0".into(), repaired: None };
    let joined = crate::doc::fragment::join_hyphens(&[end, start]);
    let runs: Vec<String> = joined[0]
        .spans
        .iter()
        .map(|s| match &s.run {
            ChessRun::Text(t) => t.clone(),
            ChessRun::MoveNumber { number, black } => format!("{number} {black}"),
            ChessRun::Move { san, text, .. } => format!("{} {text}", san.to_english()),
            _ => String::new(),
        })
        .collect();
    assert_eq!((runs, joined[1].spans.len()), (vec!["and".to_owned(), "9 true".to_owned(), "O-O-O 0-0-0".to_owned()], 0));
    // A result, a score and other words are not castlings.
    for (first, second) in [("1.e4 e5 0-", "1"), ("1.e4 e5 lost 10-", "0"), ("1.e4 e5 and 0-", "0.5"), ("1.e4 e5 O-", "Olive")] {
        assert!(!read(first, second).contains("O-O"), "{first} {second}");
    }
}

#[test]
fn many_moves_after_it_tell_a_move_with_a_sign_misread() {
    let line = |third: &str, rest: &str| read_line(&format!("1.e4 e5 2.Nf3 Nc6 3.{third} a6 4.Ba4 Nf6 {rest}"), true);
    let rest = "5.O-O Be7 6.Re1 b5";
    // Its rank, its file, its piece lost.
    for third in ["Bb6", "Bd5", "b5"] {
        let (doc, _) = line(third, rest);
        assert_eq!(mainline(&doc).get(4).copied(), Some("Bb5"), "{third}");
        let flags: Vec<ReviewFlag> = walked(&doc).into_iter().flat_map(|(_, _, _, flags)| flags).collect();
        assert!(matches!(flags.as_slice(), [ReviewFlag::TextRepaired { to, .. }] if to == "3.Bb5"), "{third}: {flags:?}");
    }
    // Another piece elsewhere, or both the file and the rank wrong: no move with one sign changed.
    for third in ["Qb6", "Qa7", "Bh6"] {
        assert_eq!(line(third, rest).1[4], MoveStatus::Illegal, "{third}");
    }
    // Too few of the moves after it play.
    assert_eq!(line("Bb6", "5.O-O Qh3 6.Re1 b5").1[4], MoveStatus::Illegal);
    // The king's pawn goes to e3 or e4 and the moves after it do not say which.
    assert_eq!(read_line("1.d4 d5 2.e5 a6 3.a3 b6 4.b3 c6 5.c3 h6", true).1[2], MoveStatus::Illegal);
}

#[test]
fn many_moves_after_it_tell_a_misprint_of_the_books_own_text() {
    let (doc, _) = read_line("1.e4 e5 2.Nf3 Nc6 3.Bb6 a6 4.Ba4 Nf6 5.O-O Be7 6.Re1 b5", false);
    assert_eq!(mainline(&doc).get(4).copied(), Some("Bb5"));
    let flags: Vec<ReviewFlag> = walked(&doc).into_iter().flat_map(|(_, _, _, flags)| flags).collect();
    assert!(matches!(flags.as_slice(), [ReviewFlag::TextRepaired { from, to, .. }] if from == "3.Bb6" && to == "3.Bb5"), "{flags:?}");
    // Its next few moves alone say nothing there.
    assert_eq!(read_line("1.e4 e5 2.Nf3 Nc6 3.Bb6 a6 4.Ba4 Nf6", false).1[4], MoveStatus::Illegal);
}

#[test]
fn a_reply_without_a_number_is_told_by_the_moves_past_the_words() {
    let read = |then: &str| read_line(&format!("1.e4 e5 2.Nf3 Nc6 3.Bb5 Ng6 {then}"), false);
    let (doc, _) = read("4.O-O and after that 4...Nxe4 5.Re1 Nd6 6.Nxe5");
    assert_eq!(mainline(&doc), ["e4", "e5", "Nf3", "Nc6", "Bb5", "Nf6", "O-O", "Nxe4", "Re1", "Nd6", "Nxe5"]);
    // The moves past the words are another place's.
    assert_eq!(read("4.O-O and after that 7...Nxe4 8.Re1 Nd6 9.Nxe5").1[5], MoveStatus::Illegal);
}

#[test]
fn an_opening_quoted_under_a_diagram_starts_a_game() {
    // The diagram is numbered from 1, and its own pawn can go to e4 too.
    let ending = "4k3/8/8/8/8/3K4/4P3/8 w - - 0 1";
    let read = |then: &str| {
        let lines = [(230.0, "1.Kd4 Kd7 2.Kd5 Ke7"), (250.0, then)];
        build_page(&input(0, &page_text(lines.iter().map(|(y, l)| line(*y, l)).collect()), &[reading(0, 60.0, ending, true, true)], &[], &[]))
    };
    let doc = read("This is as useful as after 1.e4 c5 2.Nf3 Nc6 3.Nc3 in the opening");
    assert_eq!(bare(&doc, 0), "1. Kd4 Kd7 2. Kd5 Ke7 *");
    assert_eq!(bare(&doc, 1), "1. e4 c5 2. Nf3 Nc6 3. Nc3 *");
    // Another first move of the diagram's, whose moves play there: its variation.
    let doc = read("This is better than 1.e4 Ke7 2.e5 Ke6 3.Ke4 to hold");
    assert_eq!(doc.games.len(), 1);
    assert_eq!(bare(&doc, 0), "1. Kd4 (1. e4 Ke7 2. e5 Ke6 3. Ke4) 1... Kd7 2. Kd5 Ke7 *");
    // A game at odds: the first moves of its variation play from the initial position too.
    let odds = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/R1BQKBNR w KQkq - 0 1";
    let lines = [(230.0, "1.d4 d5 2.Nf3 Nf6"), (250.0, "Another way is 1.e4 c5 2.Nf3 d6 3.d4 cxd4")];
    let text = page_text(lines.iter().map(|(y, l)| line(*y, l)).collect());
    assert_eq!(build_page(&input(0, &text, &[reading(0, 60.0, odds, true, true)], &[], &[])).games.len(), 1);
    // Too few moves to say it is no variation with a misprint in it.
    assert_eq!(read("This is as useful as 1.e4 c5 now").games.len(), 1);
}

#[test]
fn the_moves_that_follow_tell_which_piece_was_misread() {
    // 3.Kb5 is no move: the bishop's is the only one to b5, and the moves after it play.
    let (doc, _) = read_line("1.e4 e5 2.Nf3 Nc6 3.Kb5 a6 4.Ba4 Nf6 5.Nc3", true);
    assert_eq!(mainline(&doc), ["e4", "e5", "Nf3", "Nc6", "Bb5", "a6", "Ba4", "Nf6", "Nc3"]);
    let flags: Vec<ReviewFlag> = walked(&doc).into_iter().flat_map(|(_, _, _, flags)| flags).collect();
    assert!(matches!(flags.as_slice(), [ReviewFlag::TextRepaired { from, to, .. }] if from == "3.Kb5" && to == "3.Bb5"), "{flags:?}");
    // So few moves do not say the book's own text has a misprint.
    assert_eq!(read_line("1.e4 e5 2.Nf3 Nc6 3.Kb5 a6 4.Ba4 Nf6 5.Nc3", false).1[4], MoveStatus::Illegal);
    // Too few moves after it, or moves that do not play: it stays illegal.
    assert_eq!(read_line("1.e4 e5 2.Nf3 Nc6 3.Qb5 a6 4.Ba4", true).1[4], MoveStatus::Illegal);
    assert_eq!(read_line("1.e4 e5 2.Nf3 Nc6 3.Kb5 a6 4.Bb4 Nf6 5.Nc3", true).1[4], MoveStatus::Illegal);
    // The queen and the bishop both reach e2, and the moves after it say nothing of which.
    assert_eq!(read_line("1.e4 e5 2.Nf3 a6 3.Re2 h6 4.a3 h5 5.a4", true).1[4], MoveStatus::Illegal);
    // Neither a square nor a pawn's move is read otherwise by so few.
    assert_eq!(read_line("1.e4 e5 2.Nf3 Nc6 3.Bb6 a6 4.Ba4 Nf6 5.Nc3", true).1[4], MoveStatus::Illegal);
    assert_eq!(read_line("1.e4 e5 2.Nf3 Nc6 3.b5 a6 4.Ba4 Nf6 5.Nc3", true).1[4], MoveStatus::Illegal);
}

#[test]
fn a_lost_line_goes_on_at_the_move_the_next_number_tells() {
    // 5.d3 is a running head's, read once: the reply before the text's own 5.d3 is 4...Nf6.
    let (doc, statuses) = read_line("1.e4 e5 2.Nf3 Nc6 3.Bc4 Bc5 4.c3 5.d3 Nf6 5.d3 a6", false);
    assert_eq!(mainline(&doc), ["e4", "e5", "Nf3", "Nc6", "Bc4", "Bc5", "c3", "Nf6", "d3", "a6"]);
    assert_eq!(statuses.iter().filter(|s| **s != MoveStatus::Valid).count(), 1);
    // The head comes with a diagram the text has not reached: the game before it goes on.
    let text = page_text(vec![line(20.0, "1.e4 e5 2.Nf3 Nc6 3.Bc4 Bc5 4.c3"), line(230.0, "5.d3"), line(250.0, "Nf6 5.d3 a6")]);
    let shown = [reading(0, 60.0, "r1bqk2r/pppp1ppp/2n2n2/2b1p3/2B1P3/2PP1N2/PP3PPP/RNBQK2R b KQkq - 0 5", true, false)];
    let doc = build_page(&input(0, &text, &shown, &[], &[]));
    assert_eq!(mainline(&doc), ["e4", "e5", "Nf3", "Nc6", "Bc4", "Bc5", "c3", "Nf6", "d3", "a6"]);
    // The next number says another move: a move is missing, and the line stays lost.
    assert_eq!(read_line("1.e4 e5 2.Nf3 Nc6 3.Bc4 Bc5 4.c3 6.d3 Nf6 7.d3 a6", false).1[8], MoveStatus::NotReached);
}

#[test]
fn the_moves_that_follow_go_back_to_a_waiting_game() {
    // Nothing in bold, no label: the run alone says the text left the diagram's line.
    let lines = |then| [(20.0, "1.e4 e5 2.Nf3 Nc6"), (34.0, "2...d6 3.d4"), (230.0, "4...Nf6 5.Nc3"), (250.0, then)];
    let doc = read_around(&lines("3.Bb5 a6 4.Bxc6 dxc6"), &[PHILIDOR]);
    assert_eq!(bare(&doc, 0), "1. e4 e5 2. Nf3 Nc6 (2... d6 3. d4) 3. Bb5 a6 4. Bxc6 dxc6 *");
    assert_eq!(bare(&doc, 1), "4... Nf6 5. Nc3 *");
}

/// The diagrams of one page, `fens` read there with whether the gate accepted each, and what the
/// moves printed after each ("after") make of them.
fn mended(diagrams: &[(&str, bool)], after: &[&str]) -> ChessDoc {
    let tops = [60.0, 330.0];
    let text = page_text(after.iter().zip(tops).map(|(l, y)| line(y + 170.0, l)).collect());
    let readings: Vec<_> = diagrams.iter().zip(tops).enumerate().map(|(n, ((fen, ok), y))| reading(n, y, fen, *ok, true)).collect();
    build_page(&input(0, &text, &readings, &[], &[]))
}

fn board_told(doc: &ChessDoc, n: usize) -> Option<Vec<String>> {
    let d = doc.pages[0].blocks.iter().filter_map(|b| if let Block::Diagram(d) = b { Some(d) } else { None }).nth(n).unwrap();
    d.review.iter().find_map(|f| match f {
        ReviewFlag::BoardFromMoves { changes, .. } => {
            Some(changes.iter().map(|c| format!("{}{}{}", c.square, c.from.unwrap_or('.'), c.to.unwrap_or('.'))).collect())
        }
        _ => None,
    })
}

#[test]
fn the_moves_choose_between_two_readings_of_one_diagram() {
    // The white queen of the second print is read as a bishop; h7 is misread in the first.
    let right = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/8/PPPP1PPP/RNBQK1NR w KQkq - 0 1";
    let first = "r1bqkbnr/pppp1ppb/2n5/4p3/2B1P3/8/PPPP1PPP/RNBQK1NR w KQkq - 0 1";
    let second = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/8/PPPP1PPP/RNBBK1NR w KQkq - 0 1";
    let moves_after = ["1.Nf3 d6", "1.Qh5 Nf6 2.Qxf7#"];
    let doc = mended(&[(first, false), (second, false)], &moves_after);
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    // Only the square the moves speak of is taken from the other reading; the reading is kept.
    assert_eq!(board_told(&doc, 1), Some(vec!["d1BQ".to_owned()]));
    assert_eq!(board_told(&doc, 0), None);
    let Some(Block::Diagram(d)) = doc.pages[0].blocks.iter().filter(|b| matches!(b, Block::Diagram(_))).nth(1) else { panic!() };
    assert_eq!(d.reading.as_ref().unwrap().fen, second);
    assert_eq!(d.shown().unwrap().fen.split(' ').next(), right.split(' ').next());
    let game = doc.games.last().unwrap();
    assert!(!game.trusted);
    // Walked again from its JSON, the document is the same.
    let again = walk(&ChessDoc::from_json(&doc.to_json().unwrap()).unwrap().pages, WalkRules::BOOK);
    assert_eq!(again, doc);
    // An accepted reading is not touched, whatever its moves say; nor is one with no other reading.
    assert_eq!(board_told(&mended(&[(first, false), (second, true)], &moves_after), 1), None);
    assert_eq!(board_told(&mended(&[(second, false)], &moves_after[1..]), 0), None);
}

#[test]
fn a_later_position_of_the_game_is_no_other_reading_of_a_diagram() {
    // The queen stands on h5 in the first diagram: she moved there, she was not misread on d1.
    let later = "r1bqkbnr/pppp1ppp/2n5/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 0 1";
    let earlier = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/8/PPPP1PPP/RNBQK1NR w KQkq - 0 1";
    let doc = mended(&[(later, false), (earlier, false)], &["1.Nf3 d6", "1.Qxf7#"]);
    assert_eq!(board_told(&doc, 1), None);
    let doc = mended(&[(later, false), (earlier, false)], &["1.Nf3 d6", "1.Qxe5+ Nge7 2.Qxg7 d6"]);
    assert_eq!(board_told(&doc, 1), None);
}

#[test]
fn a_queen_read_as_the_lost_king_is_no_move() {
    // The second print lost the king on e8 and read the queen on d8 as one: no piece moved there.
    let right = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/8/PPPP1PPP/RNBQK1NR w - - 0 1";
    let wrong = "r1bk1bnr/pppp1ppp/2n5/4p3/2B1P3/8/PPPP1PPP/RNBQK1NR w - - 0 1";
    let doc = mended(&[(right, false), (wrong, false)], &["1.Nf3 d6", "1.Qh5 Qe7 2.Nf3 Nf6"]);
    assert_eq!(board_told(&doc, 1), Some(vec!["d8kq".to_owned(), "e8.k".to_owned()]));
}

#[test]
fn a_board_told_later_than_the_first_move_that_stops_is_found() {
    // 1.Nc6 is a slip on any board; the line after it needs the queen.
    let first = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/8/PPPP1PPP/RNBQK1NR w KQkq - 0 1";
    let second = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/8/PPPP1PPP/RNBBK1NR w KQkq - 0 1";
    let doc = mended(&[(first, false), (second, false)], &["1.Nf3 d6", "1.Nc6 or 1.Qh5 Nf6 2.Qxf7#"]);
    assert_eq!(board_told(&doc, 1), Some(vec!["d1BQ".to_owned()]));
}

/// Two prints of a diagram read wrong on one square, each its own way: nearly all the moves tell
/// the piece neither reading gives. So they do on a square the reading itself was not sure of.
#[test]
fn nearly_all_the_moves_tell_a_piece_no_reading_gives() {
    let print = |d1: char| format!("r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/8/PPPP1PPP/RNB{d1}K1NR w KQkq - 0 1");
    let (bishop, rook) = (print('B'), print('R'));
    let line_of = "1.Qh5 g6 2.Qf3 Nf6 3.Qb3 Qe7 4.Nf3 Bg7";
    let queen = Some(vec!["d1BQ".to_owned()]);
    let twice = |after: &str| board_told(&mended(&[(&rook, false), (&bishop, false)], &["1.Nf3 d6", after]), 1);
    assert_eq!(twice(line_of), queen);
    // A few more moves played, and the rest not: another board may do as well.
    assert_eq!(twice("1.Qh5 g6 2.Qf3 Nf6 3.Qb3 Qe7 4.Kd5 h6 5.Ke6 a6"), None);
    assert_eq!(twice("1.Qh5 g6 2.Qf3 Nf6"), None);
    // One print: the piece is told only on a square the model doubted.
    let once = |unsure: bool| {
        let mut r = reading(0, 60.0, &bishop, false, true);
        if unsure && let Ok(p) = &mut r.outcome {
            p.uncertain.push(pdfcraft_chess::recognize::Uncertain {
                square: Square::parse("d1").unwrap(),
                confidence: 0.4,
                alternative: None,
                alternative_confidence: 0.3,
            });
        }
        board_told(&build_page(&input(0, &page_text(vec![line(230.0, line_of)]), &[r], &[], &[])), 0)
    };
    assert_eq!(once(true), queen);
    assert_eq!(once(false), None);
}

/// A text layer that sets an `S` for a 5 was made by an OCR, and its file letters are as doubtful:
/// 3.e3 after 1.e4 is 3.c3.
#[test]
fn a_page_with_misread_ranks_is_read_as_an_ocrs() {
    let status = |misread: usize| {
        let mut text = page_text(vec![line(230.0, "1.e4 e5 2.Nf3 Nc6 3.e3 d5 4.exd5 Qxd5")]);
        let fives = text.lines[0].spans.iter_mut().filter_map(|s| match &mut s.run {
            ChessRun::Move { text, .. } if text.ends_with("d5") => Some(text),
            _ => None,
        });
        fives.take(misread).for_each(|t| *t = t.replace("d5", "dS"));
        moves(&build_page(&input(0, &text, &[], &[], &[])).pages[0])[4].1
    };
    assert_eq!([0, 1, 2].map(status), [MoveStatus::Illegal, MoveStatus::Illegal, MoveStatus::Valid]);
}

/// A summary after a game quotes the opening again, then speaks of a move the game played.
#[test]
fn a_summary_goes_back_to_the_games_own_move() {
    let game = "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6 4.Ba4 Nf6 5.Qe2 Be7 1-0";
    let last = |quoted: &str, mv: &str| {
        let summary = format!("In the game 3...a6 was played. After {quoted} Black is fine, and White chose {mv}");
        let text = page_text(vec![line(60.0, game), line(100.0, &summary)]);
        moves(&build_page(&input(0, &text, &[], &[], &[])).pages[0]).last().cloned().unwrap().1
    };
    // Ten moves quoted, more than an opening's few; the move alone, with none after it.
    let quoted = "1.d4 d5 2.c4 e6 3.Nc3 c6 4.e4 dxe4 5.Nxe4 Bb4+";
    assert_eq!(last(quoted, "4.Ba4"), MoveStatus::Valid);
    // Not a move the game played; nor one from before games part.
    assert_ne!(last(quoted, "5.Bb3"), MoveStatus::Valid);
    assert_ne!(last(quoted, "3.Bb5"), MoveStatus::Valid);
    // A line this long is a game of its own.
    let long = format!("{quoted} 6.Bd2 Qxd4 7.Bxb4 Qxe4+ 8.Be2 Na6 9.Ba5 Bd7");
    assert_ne!(last(&long, "4.Ba4"), MoveStatus::Valid);
}

/// The side told by a move number near a diagram gives way to the first move's own number, where
/// the words' or the position's does not; nor where the text speaks of another choice for the move
/// that led to the diagram (`Black should have played 41...`), and the line goes on in bold.
#[test]
fn the_first_moves_number_corrects_a_side_told_by_a_number() {
    let start = |source: SideSource, number: u32, played: &str| {
        let fen = &format!("8/8/4k3/8/8/4K3/r7/7R w - - 0 {number}");
        let text = page_text(vec![line(230.0, played)]);
        let mut read = reading(0, 60.0, fen, true, false);
        read.outcome.as_mut().unwrap().side.source = source;
        let doc = build_page(&input(0, &text, &[read], &[], &[]));
        (doc.games[0].score.start_fen.clone().unwrap(), moves(&doc.pages[0])[0].1)
    };
    let black = ("8/8/4k3/8/8/4K3/r7/7R b - - 0 41".to_owned(), MoveStatus::Valid);
    assert_eq!(start(SideSource::MoveNumber, 42, "*41...Ra3+ 42.Kd4 Rh3"), black);
    assert_eq!(start(SideSource::MoveNumber, 45, "41...Ra3+ 42.Kd4 Rh3"), black);
    assert_eq!(start(SideSource::MoveNumber, 42, "41...Ra3+ 42.Kd4 Rh3"), black);
    assert_eq!(start(SideSource::MoveNumber, 42, "41...Ra3+ *42.Rh6+ Kd5").1, MoveStatus::Illegal);
    assert_eq!(start(SideSource::Text, 42, "*41...Ra3+ 42.Kd4 Rh3").1, MoveStatus::Illegal);
}

/// A move without a number that cannot be played from the diagram is an idea the text speaks of:
/// the game starts with the numbered move after it.
#[test]
fn an_idea_under_a_diagram_does_not_start_its_game() {
    let start = |text: &str| {
        let text = page_text(vec![line(230.0, text)]);
        let doc = build_page(&input(0, &text, &[reading(0, 60.0, PHILIDOR, true, true)], &[], &[]));
        moves(&doc.pages[0]).iter().map(|(_, s)| *s).collect::<Vec<_>>()
    };
    use MoveStatus::{Unchecked, Valid};
    let after = "here. After 4...Nf6 5.Nc3 Be7";
    assert_eq!(start(&format!("There is no answer to the threat of Qh7 {after}")), [Unchecked, Valid, Valid, Valid]);
    assert_eq!(start("Black plays Nf6 Nc3 Be7"), [Valid, Valid, Valid]);
    // White's move, and the diagram's side is only assumed: a line starts so, but not with a mate.
    assert_ne!(start(&format!("White would like Bb5 {after}"))[0], Unchecked);
    assert_eq!(start(&format!("The threat is Bb5# {after}")), [Unchecked, Valid, Valid, Valid]);
    // A move that comes after another is not the first, even where it plays.
    assert_eq!(start(&format!("A good plan is the walk to c6, followed by Be7 {after}")), [Unchecked, Valid, Valid, Valid]);
}

/// Nor is it an idea when another diagram of the page waits for that move.
#[test]
fn a_move_of_the_pages_other_diagram_starts_its_game() {
    let text = page_text(vec![line(430.0, "Black plays Nf6 Nc3 Be7")]);
    let rook = "8/8/4k3/8/8/4K3/r7/7R w - - 0 1";
    let diagrams = [reading(0, 60.0, PHILIDOR, true, true), reading(1, 260.0, rook, true, false)];
    let doc = build_page(&input(0, &text, &diagrams, &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
}

/// After a diagram whose moves do not fit it, a `1.` the initial position takes starts a game.
#[test]
fn a_first_move_starts_a_game_after_a_diagrams_lost_moves() {
    let text = page_text(vec![line(230.0, "Here 10.Nc4 is important. 1.e4 e5 2.Nf3 Nc6")]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, PHILIDOR, true, true)], &[], &[]));
    let statuses: Vec<MoveStatus> = moves(&doc.pages[0]).iter().map(|(_, s)| *s).collect();
    assert_ne!(statuses[0], MoveStatus::Valid);
    assert_eq!(statuses[1..], [MoveStatus::Valid; 4]);
}

/// The open game has no move of the number printed: the text is back in the game before it, and
/// the one move after it is enough to say so. Not where an OCR read the page, nor with no move.
#[test]
fn a_number_out_of_reach_goes_back_to_the_game_before() {
    let game = "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6 4.Ba4 Nf6 5.O-O Be7 6.Re1 b5";
    let last = |text: &str, ocr: bool| {
        let page = page_text(vec![line(60.0, game), line(100.0, text)]);
        let input = PageInput { ocr, ..input(0, &page, &[], &[], &[]) };
        moves(&build_page(&input).pages[0]).last().cloned().unwrap().1
    };
    let text = "White seldom plays 1.d4 d5 here. An alternative is 6.d3 d6";
    assert_eq!(last(text, false), MoveStatus::Valid);
    assert_ne!(last(text, true), MoveStatus::Valid);
    assert_ne!(last("White seldom plays 1.d4 d5 here. An alternative is 6.d3", false), MoveStatus::Valid);
    assert_ne!(last("White seldom plays 1.d4 d5 here. An alternative is 6.d3 Ke7", false), MoveStatus::Valid);
}

/// Squares named one after another are where the pieces stand, not moves: none is judged, and the
/// game around them goes on.
#[test]
fn a_list_of_squares_is_no_line_of_play() {
    let read = |text: &str| moves(&build_page(&input(0, &page_text(vec![line(60.0, text)]), &[], &[], &[])).pages[0]);
    let all = read("1.e4 e5 2.Nf3 Nc6 with weak pawns on b6 , b7 , e6 and g6 . 3.Bb5 a6");
    let unchecked: Vec<&str> = all.iter().filter(|(_, s)| *s == MoveStatus::Unchecked).map(|(m, _)| m.as_str()).collect();
    assert_eq!(unchecked, ["b6", "b7", "e6", "g6"], "{all:?}");
    assert!(all.iter().filter(|(_, s)| *s == MoveStatus::Valid).count() == 6, "{all:?}");
    // Three are too few, and moves with no comma between them are a line.
    assert!(read("1.e4 e5 2.Nf3 Nc6 on b6 , b7 , e6 3.Bb5").iter().any(|(_, s)| *s == MoveStatus::Illegal));
    assert!(read("1.e4 e5 2.Nf3 Nc6 Bb5 a6 Ba4 Nf6").iter().all(|(_, s)| *s == MoveStatus::Valid));
}

/// `47.3)` is exercise 3 of set 47: over its diagram, and over its solution pages later. The
/// columns of a page read across (1, 3, 2, 4) are one set's.
#[test]
fn a_sets_label_names_its_exercise() {
    use crate::doc::build::solution_name;
    assert_eq!(solution_name(" 47.3) "), Some((3, Some(47))));
    for text in ["47.3", "47.3) Qh5", "0.3)", "47.0)", "1234.1)", "+1.5)"] {
        assert_eq!(solution_name(text), None, "{text}");
    }
    let rook = "8/8/4k3/8/8/4K3/r7/7R w - - 0 1";
    let heading = |top: f32| BlockHint { kind: HintKind::Heading { level: 2 }, rect: user_box(30.0, top - 5.0, 300.0, top + 15.0) };
    // The reader keeps `47.3)` as one word of text.
    let words = |top: f32, text: &str| {
        let mut l = line(top, "x");
        l.spans[0].run = ChessRun::Text(text.to_owned());
        l
    };
    let set = |n: u32, first: &str, second: &str, labels: [u32; 2]| {
        let text = page_text(vec![
            line(20.0, &format!("Set {n}")),
            words(55.0, &format!("{n}.{})", labels[0])),
            words(255.0, &format!("{n}.{})", labels[1])),
        ]);
        (text, [reading(0, 75.0, first, true, false), reading(1, 275.0, second, true, false)])
    };
    let (p0, d0) = set(47, SCHOLAR, rook, [3, 2]);
    let (p1, d1) = set(48, rook, SCHOLAR, [3, 2]);
    let p2 = page_text(vec![words(60.0, "47.2)"), line(80.0, "1.Rh6+ Kd5"), words(120.0, "47.3)"), line(140.0, "3.Qh5 Nf6 4.Qxf7#")]);
    let hints = [heading(20.0)];
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &d0, &hints, &[]));
    b.add_page(&input(1, &p1, &d1, &hints, &[]));
    b.add_page(&input(2, &p2, &[], &[], &[]));
    let doc = b.finish();
    assert!(moves(&doc.pages[2]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?} {:?}", moves(&doc.pages[2]), kinds(&doc.pages[2]));
    let origins: Vec<_> = doc.games.iter().map(|g| g.origin).collect();
    assert_eq!(origins, [GameOrigin::Diagram { page: 0, diagram: 1, accepted: true }, GameOrigin::Diagram { page: 0, diagram: 0, accepted: true }]);
}

#[test]
fn a_label_says_its_group() {
    for (label, group) in [("A", ("(A)", true)), ("C", ("(A)", false)), ("a", ("(a)", true)), ("b", ("(a)", false))] {
        assert_eq!(games::label_group(label), group);
    }
    for (label, group) in [
        ("A1", ("A", true)),
        ("B10", ("B", false)),
        ("A2221", ("A222", true)),
        ("A2222", ("A222", false)),
        ("B2.1", ("B2", true)),
        ("A1.2.3", ("A1.2", false)),
        ("D2a", ("D2", true)),
        ("D2b", ("D2", false)),
        ("M2b834", ("M2b83", false)),
    ] {
        assert_eq!(games::label_group(label), group);
    }
    assert_eq!(games::label_group(""), ("(A)", false));
    assert_eq!(games::ending_label("or perhaps (B2)"), Some("B2"));
    assert_eq!(games::ending_label("A)"), Some("A"));
    assert_eq!(games::ending_label("and (D2c)"), Some("D2c"));
    // A move in full, a square with its piece and a word are no labels.
    for text in ["", ")", "(see game 3)", "A) or", "A12345678901234)", "é)", "R1a3)", "Nb3)", "D2ab)", "Da2)"] {
        assert_eq!(games::ending_label(text), None, "{text}");
    }
    assert_eq!(games::starting_label("B) Nevertheless, there is"), Some("B"));
    assert_eq!(games::starting_label(" (A2.1) Opening the position"), Some("A2.1"));
    assert_eq!(games::starting_label("(M2b92) I also looked at"), Some("M2b92"));
    for text in ["", ")", "x)y", "B)", "see B) there", "(1-0) and", "é) words"] {
        assert_eq!(games::starting_label(text), None, "{text}");
    }
}

#[test]
fn a_caption_needs_its_cue_its_piece_in_place_and_an_agreeing_side() {
    let fen = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/8/PPPP1PPP/RNBQK1NR w KQkq - 0 1";
    let caption = |words: &str, assumed: bool| {
        let text = page_text(vec![line(230.0, &format!("{words} 2...Nc6")), line(250.0, "3.Qh5")]);
        let doc = build_page(&input(0, &text, &[reading(0, 60.0, fen, true, assumed)], &[], &[]));
        moves(&doc.pages[0]).first().map(|(_, s)| *s)
    };
    assert_eq!(caption("Position after:", true), Some(MoveStatus::Caption));
    assert_eq!(caption("Stellung nach", true), Some(MoveStatus::Caption));
    // No cue: the move is read as the game's first, which it cannot be.
    assert_eq!(caption("Black played", true), Some(MoveStatus::Illegal));
    assert_eq!(caption("Thereafter", true), Some(MoveStatus::Illegal));
    // The reading said White to move, not assumed, and the caption agrees: only the number.
    assert_eq!(caption("Position after:", false), Some(MoveStatus::Caption));
    // A move still to come is never a caption: its piece is not on its square yet.
    let text = page_text(vec![line(230.0, "Position after: 3.Qh5"), line(250.0, "3...Nf6")]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, fen, true, true)], &[], &[]));
    assert_eq!(moves(&doc.pages[0]).first().map(|(_, s)| *s), Some(MoveStatus::Valid));
    // Black to move, said by the reading (not assumed): a caption that leaves White to move is
    // not believed.
    let black = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/8/PPPP1PPP/RNBQK1NR b KQkq - 0 1";
    let text = page_text(vec![line(230.0, "Position after: 2...Nc6")]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, black, true, false)], &[], &[]));
    assert_eq!(moves(&doc.pages[0]).first().map(|(_, s)| *s), Some(MoveStatus::Illegal));
}

#[test]
fn the_first_moves_number_sets_an_assumed_side_and_the_move_number() {
    // A rook ending read with White to move, assumed; the text says Black moves at move 41.
    let fen = "8/8/4k3/8/8/4K3/r7/7R w - - 0 1";
    let text = page_text(vec![line(230.0, "41...Ra3+ 42.Kd4 Rh3")]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, fen, true, true)], &[], &[]));
    let game = &doc.games[0];
    assert_eq!(game.score.start_fen.as_deref(), Some("8/8/4k3/8/8/4K3/r7/7R b - - 0 41"));
    assert_eq!(game.flags[0].flag, ReviewFlag::SideFromMoveNumber);
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid));
    assert!(pgn::write_game(&game.score).contains("41... Ra3+ 42. Kd4 Rh3"));
    // Not assumed: the reading wins, the conflict is flagged and the number not believed.
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, fen, true, false)], &[], &[]));
    assert_eq!(doc.games[0].flags[0].flag, ReviewFlag::SideConflict);
    assert_eq!(moves(&doc.pages[0])[0].1, MoveStatus::Illegal, "Ra3+ is not a White move");
}

#[test]
fn unbracketed_second_solutions_and_brackets_become_variations() {
    // 3.Qh5 Nf6 4.Qxf7#, then the text's second line: 3...g6 4.Qf3 as an alternative to 3...Nf6.
    let text = page_text(vec![line(230.0, "3.Qh5 Nf6 4.Qxf7# . If 3...g6 then 4.Qf3 [ 4.Qxe5+ Qe7 ] Nf6")]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, SCHOLAR, true, false)], &[], &[]));
    let pgn = pgn::write_game(&doc.games[0].score);
    // Mate with no result printed: the board's result (plan A9-F4, one writer for both trees).
    assert!(pgn.ends_with("3. Qh5 Nf6 (3... g6 {then} 4. Qf3 (4. Qxe5+ Qe7) 4... Nf6) 4. Qxf7# {. If} 1-0\n"), "{pgn}");
}

#[test]
fn a_game_runs_on_across_pages_and_a_new_one_starts_at_one() {
    let p0 = page_text(vec![line(700.0, "1.e4 e5 2.Nf3")]);
    let p1 = page_text(vec![line(40.0, "Nc6 3.Bb5 . Another game: 1.d4 d5")]);
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &[], &[], &[]));
    b.add_page(&input(1, &p1, &[], &[], &[]));
    let doc = b.finish();
    assert_eq!(doc.games.len(), 2);
    assert_eq!(doc.games[0].score.mainline().len(), 5);
    assert_eq!(doc.games[1].page, 1);
    let r = |i: usize| doc.pages[1].blocks[0].inlines().iter().filter_map(|x| if let Inline::Move(m) = x { m.game } else { None }).nth(i);
    assert_eq!(r(0), Some(NodeRef { game: 0, node: 3 }));
    assert_eq!(r(2), Some(NodeRef { game: 1, node: 0 }));
}

/// Two diagrams, then both texts: each text starts from the diagram its first move is legal in,
/// not from the last one read.
#[test]
fn texts_after_two_diagrams_find_their_own() {
    let rook = "8/8/4k3/8/8/4K3/r7/7R w - - 0 1";
    let text = page_text(vec![line(380.0, "3.Qh5 Nf6 4.Qxf7#"), line(410.0, "1.Rh6+ Kd5 2.Rh5+")]);
    let diagrams = [reading(0, 60.0, SCHOLAR, true, false), reading(1, 220.0, rook, true, false)];
    let doc = build_page(&input(0, &text, &diagrams, &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    assert_eq!(doc.games.len(), 2);
    assert_eq!(doc.games[0].origin, GameOrigin::Diagram { page: 0, diagram: 0, accepted: true });
    assert_eq!(doc.games[1].origin, GameOrigin::Diagram { page: 0, diagram: 1, accepted: true });
    for game in &doc.games {
        assert!(game.flags.iter().any(|f| f.flag == ReviewFlag::DiagramMatchedByMove));
    }
    // A `1.` that would be another first move of the open game, and fits a diagram with no text
    // yet, starts that diagram's game.
    let rook = "8/8/4k3/8/8/4K3/r5P1/7R w - - 0 1";
    let pawn = "8/8/8/3k4/8/8/6P1/K7 w - - 0 1";
    let text = page_text(vec![line(380.0, "1.Rh6+ Kd5 2.Rh5+"), line(410.0, "1.g3 Ke4")]);
    let two = [reading(0, 60.0, rook, true, false), reading(1, 220.0, pawn, true, false)];
    let doc = build_page(&input(0, &text, &two, &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    assert_eq!(doc.games.len(), 2);
    assert_eq!(doc.games[1].origin, GameOrigin::Diagram { page: 0, diagram: 1, accepted: true });
    // A text that fits the diagram just before it needs no match.
    let doc = build_page(&input(0, &page_text(vec![line(380.0, "1.Rh6+ Kd5")]), &diagrams, &[], &[]));
    assert_eq!(doc.games[0].origin, GameOrigin::Diagram { page: 0, diagram: 1, accepted: true });
    assert!(doc.games[0].flags.is_empty());
}

/// A book can print another position's diagram in a line (the page before's again): the first move
/// after it is legal there, and those after it play only in the game.
#[test]
fn a_game_goes_on_past_a_diagram_its_moves_do_not_play_from() {
    let game = (20.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6");
    let doc = read_around(&[game, (230.0, "3...Nf6 4.O-O Be7 5.Re1")], &[PHILIDOR]);
    assert_eq!(doc.games.len(), 1);
    assert_eq!(bare(&doc, 0), "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 (3... Nf6 4. O-O Be7 5. Re1) *");
    assert!(doc.games[0].flags.iter().any(|f| f.flag == ReviewFlag::ContinuedPastDiagram { page: 0, diagram: 0 }));
    // Moves that play from the diagram too are its own.
    assert_eq!(read_around(&[game, (230.0, "3...Nf6 4.Nc3 Be7")], &[PHILIDOR]).games.len(), 2);
    // A later move of the line starts nothing from it, though it could.
    let (rook, no_rook) = ("8/8/4k3/8/8/4K3/r7/7R w - - 0 1", "8/8/4k3/8/8/4K3/8/7R w - - 0 1");
    let doc = read_around(&[(230.0, "1.Rh6+ Kd5"), (500.0, "1.Rh5 Ra3+ 2.Kf4 Ra4+"), (530.0, "1.Rh4 Ra3+")], &[rook, no_rook]);
    assert_eq!(doc.games.len(), 1);
}

/// A game goes on past a diagram of the position it reached, the book reprinting it on the next
/// page; and past a diagram its next move cannot start from, flagged.
#[test]
fn a_game_goes_on_past_a_diagram_of_its_own_position() {
    let after = "rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 0 1";
    let p0 = page_text(vec![line(700.0, "1.e4 e5 2.Nf3")]);
    let p1 = page_text(vec![line(230.0, "Black to play. 2...Nc6 3.Bb5")]);
    for (fen, assumed, flagged) in [(after, true, false), (SCHOLAR, false, true)] {
        let mut b = DocBuilder::new();
        b.add_page(&input(0, &p0, &[], &[], &[]));
        b.add_page(&input(1, &p1, &[reading(0, 60.0, fen, true, assumed)], &[], &[]));
        let doc = b.finish();
        assert_eq!(doc.games.len(), 1, "{fen}");
        assert_eq!(doc.games[0].score.mainline().len(), 5);
        assert!(moves(&doc.pages[1]).iter().all(|(_, s)| *s == MoveStatus::Valid));
        assert_eq!(doc.games[0].flags.iter().any(|f| f.flag == ReviewFlag::ContinuedPastDiagram { page: 1, diagram: 0 }), flagged);
        // The words between the diagram and the move are the game's, where they stand (plan A9-L2).
        let pgn = pgn::write_game(&doc.games[0].score);
        assert!(pgn.contains("2. Nf3 {Black to play.} 2... Nc6"), "{pgn}");
        // The game remembers the diagram that reprints its position, not the other (plan A8 P8b).
        let shown = if flagged { Vec::new() } else { vec![crate::doc::games::DiagramAt::new(1, 0)] };
        assert_eq!(doc.games[0].shown, shown, "{fen}");
    }
}

/// The PGN of a game, its whitespace collapsed.
fn one_line_pgn(game: &Game) -> String {
    pgn::write_game(&game.score).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Plan A9-L2 (A2-01): what is printed between a diagram and the move that settles it reaches the
/// PGN and the board. A game that goes on past a diagram reprinting its position takes the words
/// where they stand (A2's E1); a game that starts from the diagram takes them as its first
/// comment, a "position after" caption's cue left to the diagram; and a sign there is kept too.
#[test]
fn the_text_between_a_diagram_and_its_move_reaches_the_game() {
    let after = "r1bqkbnr/pppp1ppp/2n5/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 2 3";
    let text = page_text(vec![line(20.0, "1.e4 e5 2.Nf3 Nc6"), line(230.0, "This knight jump is the key idea. 3.Bb5 a6 4.Ba4 Nf6")]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, after, true, false)], &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    let [game] = doc.games.as_slice() else { panic!("{} games", doc.games.len()) };
    let pgn = one_line_pgn(game);
    assert!(pgn.contains("2. Nf3 Nc6 {This knight jump is the key idea.} 3. Bb5 a6"), "{pgn}");
    // A game from the diagram: its first comment, in the PGN and on the board.
    let text = page_text(vec![line(230.0, "White to play wins at once. 3.Qh5 Nf6 4.Qxf7#")]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, SCHOLAR, true, false)], &[], &[]));
    let [game] = doc.games.as_slice() else { panic!("{} games", doc.games.len()) };
    assert_eq!(game.score.comment, "White to play wins at once.");
    assert!(one_line_pgn(game).contains("{White to play wins at once.} 3. Qh5 Nf6 4. Qxf7#"), "{}", one_line_pgn(game));
    let board = crate::doc::games::to_game(&game.score).unwrap();
    assert_eq!(board.game.comment(0), "White to play wins at once.");
    // A caption's cue is the diagram's; the words around it are the game's.
    let fen = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/8/PPPP1PPP/RNBQK1NR b KQkq - 0 1";
    let text = page_text(vec![line(230.0, "A sharp line. Position after: 2...Nc6"), line(250.0, "Black is lost. 3.Qh5 Nf6 4.Qxf7#")]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, fen, true, true)], &[], &[]));
    assert_eq!(moves(&doc.pages[0])[0].1, MoveStatus::Caption);
    assert_eq!(doc.games[0].score.comment, "A sharp line. Black is lost.");
    // A sign before the first move stays, as the comment's glyph.
    let text = page_text(vec![line(230.0, "± 3.Qh5 Nf6 4.Qxf7#")]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, SCHOLAR, true, false)], &[], &[]));
    assert_eq!(doc.games[0].score.comment, nag::shown(nag::by_glyph("±").unwrap().code));
    // The PGN reads back as the game.
    let scores: Vec<GameScore> = doc.games.iter().map(|g| g.score.clone()).collect();
    pgn::tests::assert_reads_back(&scores, &doc.pgn());
}

/// Plan A9-L2 (A2-01): a bracket printed after a diagram set inside a variation closes that
/// variation, so the main line's next move is the main line's (no `ImpliedClose`, no move
/// played inside the variation).
#[test]
fn a_bracket_after_a_diagram_closes_its_variation() {
    let castled = "r1bqkb1r/pppp1ppp/2n2n2/1B2p3/4P3/5N2/PPPP1PPP/RNBQ1RK1 b kq - 5 4";
    let text = page_text(vec![line(20.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6 ( 3...Nf6 4.O-O"), line(230.0, "Berlin wall. ) 4.Ba4 Nf6")]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, castled, true, false)], &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    let [game] = doc.games.as_slice() else { panic!("{} games", doc.games.len()) };
    assert!(!game.flags.iter().any(|f| matches!(f.flag, ReviewFlag::ImpliedClose { .. })), "{:?}", game.flags);
    let pgn = one_line_pgn(game);
    assert!(pgn.contains("3. Bb5 a6 (3... Nf6 4. O-O {Berlin wall.}) 4. Ba4 Nf6"), "{pgn}");
}

/// Plan A9-L2 (A2-02, the walker's part): text after a move's variations is the next move's
/// comment before, written after the variations and read back there, and on the board; with no
/// move after it, the last move's comment.
#[test]
fn text_after_a_moves_variations_comes_before_the_next_move() {
    let text = page_text(vec![line(230.0, "1.e4 e5 2.Nf3 ( 2.Bc4 Nf6 ) Better is the knight. Nc6 3.Bb5")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    let [game] = doc.games.as_slice() else { panic!("{} games", doc.games.len()) };
    let pgn = one_line_pgn(game);
    assert!(pgn.contains("2. Nf3 (2. Bc4 Nf6) {Better is the knight.} 2... Nc6 3. Bb5"), "{pgn}");
    let scores: Vec<GameScore> = doc.games.iter().map(|g| g.score.clone()).collect();
    pgn::tests::assert_reads_back(&scores, &doc.pgn());
    // On the board it is that move's comment before.
    let board = crate::doc::games::to_game(&game.score).unwrap();
    let nc6 = game.score.mainline()[3];
    assert_eq!(board.game.comment_before(board.node(nc6).unwrap()), "Better is the knight.");
    // With no move after it, it stays on the last move.
    let text = page_text(vec![line(230.0, "1.e4 e5 2.Nf3 ( 2.Bc4 Nf6 ) The end.")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    assert!(one_line_pgn(&doc.games[0]).contains("2. Nf3 {The end.} (2. Bc4 Nf6)"), "{}", one_line_pgn(&doc.games[0]));
}

/// A diagram set inside a variation, of the position the variation reached, keeps the game and
/// the variation open: the moves after it go on in the variation, and the main line after its
/// bracket (Chess Evolution sets diagrams in its `[ ]` analysis).
#[test]
fn a_diagram_inside_a_variation_keeps_the_variation() {
    let bc5 = "r1bqk1nr/pppp1ppp/2n5/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4";
    let p0 = page_text(vec![line(700.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5 [ 3.Bc4 Bc5")]);
    let p1 = page_text(vec![line(230.0, "4.c3 Nf6 ] 3...a6 4.Ba4")]);
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &[], &[], &[]));
    b.add_page(&input(1, &p1, &[reading(0, 60.0, bc5, true, false)], &[], &[]));
    let doc = b.finish();
    assert!(doc.pages.iter().all(|p| moves(p).iter().all(|(_, s)| *s == MoveStatus::Valid)), "{:?}", moves(&doc.pages[1]));
    let [game] = doc.games.as_slice() else { panic!("{} games", doc.games.len()) };
    let pgn = pgn::write_game(&game.score).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(pgn.contains("3. Bb5 (3. Bc4 Bc5 4. c3 Nf6) 3... a6 4. Ba4"), "{pgn}");
    assert!(game.flags.is_empty(), "{:?}", game.flags);
}

/// Plan A9-L4 (A2-03): a move without a number right after a preposition or a determiner that ends
/// prose is prose, kept in the comment unchecked: a bare square, in a whole book
/// (`…does not come to d3`; here `d6`, which Black could play), and a piece's move with
/// [`WalkRules::prose_pieces`] (`Stops any ♘xf5`; here `Nxe5`, which White could). Before, each
/// was played into the game as valid and the book's next move went astray. A numbered one, or
/// one set in bold, is still a move, and a `…d5` idea stays text.
#[test]
fn a_move_in_a_sentence_stays_prose() {
    let walked_with = |text: &str, rules: WalkRules| {
        let text = page_text(vec![line(230.0, text)]);
        let doc = walk(&build_page(&input(0, &text, &[], &[], &[])).pages, rules);
        // The PGN's lines wrapped where they may, one space between words.
        let pgn = doc.pgn().split_whitespace().collect::<Vec<_>>().join(" ");
        (moves(&doc.pages[0]), pgn)
    };
    let walked = |text: &str| walked_with(text, WalkRules::BOOK);
    let (got, pgn) = walked("1.e4 e5 2.Nf3 and Black guards the pawn by moving the d-pawn to d6 or 2...Nc6 3.Bb5");
    assert!(got.contains(&("d6".to_owned(), MoveStatus::Unchecked)), "{got:?}");
    assert!(got.iter().filter(|(t, _)| t != "d6").all(|(_, s)| *s == MoveStatus::Valid), "{got:?}");
    assert!(pgn.contains("2... Nc6 3. Bb5") && pgn.contains("to d6"), "{pgn}");
    let pieces = WalkRules { prose_pieces: true, ..WalkRules::BOOK };
    let (got, pgn) = walked_with("1.e4 e5 2.Nf3 Nc6 and White threatens any Nxe5 at once 3.Bb5 a6", pieces);
    assert!(got.contains(&("Nxe5".to_owned(), MoveStatus::Unchecked)), "{got:?}");
    assert!(pgn.contains("3. Bb5 a6"), "{pgn}");
    // A whole book reads such a piece's move as before (see `WalkRules::BOOK`).
    let (got, _) = walked("1.e4 e5 2.Nf3 Nc6 and White threatens any Nxe5 at once 3.Bb5 a6");
    assert!(got.contains(&("Nxe5".to_owned(), MoveStatus::Valid)), "{got:?}");
    // Numbered or bold, it is a move.
    let (got, _) = walked("1.e4 e5 2.Nf3 and then to 2...d6 3.d4");
    assert!(got.iter().all(|(_, s)| *s == MoveStatus::Valid), "{got:?}");
    let (got, _) = walked("1.e4 e5 2.Nf3 and the reply to *d6 3.d4");
    assert!(got.contains(&("d6".to_owned(), MoveStatus::Valid)), "{got:?}");
    // An idea with an ellipsis stays text.
    let (got, pgn) = walked("1.e4 e5 2.Nf3 with the idea …d5 later 2...Nc6");
    assert!(!got.iter().any(|(t, _)| t.contains("d5")) && pgn.contains("…d5"), "{got:?} {pgn}");
}

/// After an alternative written as prose, the text goes back to the main line: a move the
/// alternative cannot play is tried there.
#[test]
fn the_main_line_resumes_after_a_prose_alternative() {
    let text = page_text(vec![line(230.0, "1.e4 e5 2.Nf3 Nc6 . Instead 2.Bc4 Nf6 is calmer. 3.Nxe5 Nxe5")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    let score = &doc.games[0].score;
    let main: Vec<&str> = score.mainline().iter().map(|&n| score.nodes[n].san.as_str()).collect();
    assert_eq!(main, ["e4", "e5", "Nf3", "Nc6", "Nxe5", "Nxe5"]);
}

/// After a prose digression, a numbered move that is exactly the main line's next move goes back
/// to the main line, even though it could also be an alternative inside the digression
/// (Dvoretsky's `2...Kd7? 3.Kf4 … 9.Kf5` and then `3.Kd4 Kf6!`). Here `3.Bb5` would be legal in
/// the `2...d6` line too (with check), where `a6` could not answer it.
#[test]
fn a_move_that_is_the_main_lines_next_goes_back_to_it() {
    let text = page_text(vec![line(230.0, "1.e4 e5 2.Nf3 Nc6! If 2...d6? 3.d4 Nd7 4.Bc4 c6 is passive. 3.Bb5 a6 4.Ba4 Nf6")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    let score = &doc.games[0].score;
    let main: Vec<&str> = score.mainline().iter().map(|&n| score.nodes[n].san.as_str()).collect();
    assert_eq!(main, ["e4", "e5", "Nf3", "Nc6", "Bb5", "a6", "Ba4", "Nf6"]);
    // A move that goes straight on from the digression stays in it: `2.Nf3` continues `1...c5`.
    let text = page_text(vec![line(230.0, "1.e4 e5! Not 1...c5 2.Nf3 d6 here.")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    let score = &doc.games[0].score;
    let main: Vec<&str> = score.mainline().iter().map(|&n| score.nodes[n].san.as_str()).collect();
    assert_eq!(main, ["e4", "e5"]);
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid));
}

fn mainline(doc: &ChessDoc) -> Vec<&str> {
    let score = &doc.games[0].score;
    score.mainline().iter().map(|&n| score.nodes[n].san.as_str()).collect()
}

/// Books print their main line in bold and the analysis in regular type. Analysis that comes
/// before the main line (Dvoretsky's `Black wins after 1...Be6+ 2.Kg6`, then the game's bold
/// `1...Bxg7?`) is not the main line: the bold moves are, and the game goes on from them.
#[test]
fn bold_moves_are_the_main_line_when_analysis_comes_first() {
    let text = page_text(vec![line(230.0, "After 3.Qf3 Nf6 4.Qb3 it is level. *3.Qh5 *Nf6 Better 3...g6 4.Qf3 Nf6 *4.Qxf7#")]);
    let diagrams = [reading(0, 60.0, SCHOLAR, true, false)];
    let doc = build_page(&input(0, &text, &diagrams, &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    assert_eq!(mainline(&doc), ["Qh5", "Nf6", "Qxf7#"]);
    assert_eq!(doc.games.len(), 1);
    // The analysis is still there, as variations, and the bold flag is kept on the moves.
    let pgn = one_line_pgn(&doc.games[0]).replace(" )", ")");
    assert!(pgn.contains("3. Qh5 (3. Qf3 Nf6 4. Qb3") && pgn.contains("(3... g6 4. Qf3 Nf6) 4. Qxf7#"), "{pgn}");
    let bold: Vec<bool> =
        doc.pages[0].blocks.iter().flat_map(|b| b.inlines()).filter_map(|i| if let Inline::Move(m) = i { Some(m.bold) } else { None }).collect();
    assert_eq!(bold, [false, false, false, true, true, false, false, false, true]);
    // Without weights (OCR, documents read before) the first chain stays the main line.
    let plain = page_text(vec![line(230.0, "After 3.Qf3 Nf6 4.Qb3 it is level. 3.Qh5 Nf6 Better 3...g6 4.Qf3 Nf6 4.Qxf7#")]);
    let doc = build_page(&input(0, &plain, &diagrams, &[], &[]));
    assert_eq!(mainline(&doc), ["Qf3", "Nf6", "Qb3"]);
}

/// A scan's text layer may give one move of the bold line the regular weight: printed between two
/// bold ones, nothing but signs around it and the numbers in order, it is the bold line's.
#[test]
fn a_regular_move_right_between_two_bold_ones_is_the_bold_lines() {
    let bold = |text: &str| -> Vec<bool> {
        let doc = build_page(&input(0, &page_text(vec![line(20.0, text)]), &[], &[], &[]));
        doc.pages[0].blocks.iter().flat_map(|b| b.inlines()).filter_map(|i| if let Inline::Move(m) = i { Some(m.bold) } else { None }).collect()
    };
    assert_eq!(bold("*1.e4 *e5 2.Nf3 *Nc6 *3.Bb5"), [true; 5]);
    assert_eq!(bold("*1.e4 *e5 *2.Nf3! Nc6!? *3.Bb5"), [true; 5]);
    // A bracket, a word, a number out of order, two regular moves together: the analysis stays so.
    assert_eq!(bold("*1.e4 *e5 ( 2.Nf3 ) *Nc6"), [true, true, false, true]);
    assert_eq!(bold("*1.e4 *e5 or 2.Nf3 *Nc6"), [true, true, false, true]);
    assert_eq!(bold("*1.e4 *e5 1.d4 *d5"), [true, true, false, true]);
    assert_eq!(bold("*1.e4 *e5 2.Nf3 Nc6 *2.Nc3"), [true, true, false, false, true]);
    assert_eq!(bold("*1.e4 *e5 2.Nf3 *2.Nc3"), [true, true, false, true]);
}

/// A bracket whose end a scan lost does not take the game with it: the bold move that goes on the
/// bold line by its number is the game's. A bracket with bold moves of its own keeps them.
#[test]
fn a_bold_move_leaves_a_bracket_that_was_never_closed() {
    let pgn = |text: &str| one_line_pgn(&build_page(&input(0, &page_text(vec![line(20.0, text)]), &[], &[], &[])).games[0]).replace(" )", ")");
    // `2.d4` is an alternative to `2.Nf3` in the bracket too: only its weight says whose it is.
    let read = pgn("*1.e4 *e5 ( 1...c5 2.Nf3 e6 *2.d4 *exd4 *3.c3");
    assert!(read.ends_with("1. e4 e5 (1... c5 2. Nf3 e6) 2. d4 exd4 3. c3 *"), "{read}");
    // And moves that could be played in the bracket too.
    let read = pgn("*1.e4 *e5 ( 1...c5 2.Nf3 Nf6 *2.Nc3 *Nc6 *3.f4 *d6");
    assert!(read.ends_with("1. e4 e5 (1... c5 2. Nf3 Nf6) 2. Nc3 Nc6 3. f4 d6 *"), "{read}");
    let read = pgn("*1.e4 *e5 ( 1...c5 2.Nf3 *e6 *2.d4 ) *2.Nc3");
    assert!(read.ends_with("1. e4 e5 (1... c5 2. Nf3 (2. d4) 2... e6) 2. Nc3 *"), "{read}");
    let read = pgn("*1.e4 *e5 ( 1...c5 2.Nf3 e6 2.d4 ) *2.Nc3");
    assert!(read.ends_with("1. e4 e5 (1... c5 2. Nf3 (2. d4) 2... e6) 2. Nc3 *"), "{read}");
}

/// Two brackets set together are one, and so are the two that close it: no variation starts with
/// another. One that closes alone closes it.
#[test]
fn two_brackets_together_are_one() {
    let pgn = |text: &str| one_line_pgn(&build_page(&input(0, &page_text(vec![line(20.0, text)]), &[], &[], &[])).games[0]).replace(" )", ")");
    let want = "1. e4 e5 (1... c5 2. Nf3) 2. Nc3 Nc6 *";
    for text in ["1.e4 e5 (( 1...c5 2.Nf3 ) 2.Nc3 Nc6", "1.e4 e5 (( 1...c5 2.Nf3 )) 2.Nc3 Nc6"] {
        assert!(pgn(text).ends_with(want), "{text}: {}", pgn(text));
    }
    // Closed by one, it leaves the reading on the main line, where the result is the game's.
    let result = pgn("1.e4 e5 (( 1...c5 2.Nf3 ) 2.Nc3 Nc6 1-0");
    assert!(result.ends_with("2. Nc3 Nc6 1-0"), "{result}");
    // Inside another, and closed one by one: each bracket its own.
    let nested = pgn("1.e4 e5 ( 1...c5 2.Nf3 (( 2.d4 cxd4 )) 2...e6 ) 2.Nc3 Nc6");
    assert!(nested.ends_with("1. e4 e5 (1... c5 2. Nf3 (2. d4 cxd4) 2... e6) 2. Nc3 Nc6 *"), "{nested}");
    let apart = pgn("1.e4 e5 ( 1...c5 2.Nf3 ( 2.d4 cxd4 )) 2.Nc3 Nc6");
    assert!(apart.ends_with("1. e4 e5 (1... c5 2. Nf3 (2. d4 cxd4)) 2. Nc3 Nc6 *"), "{apart}");
}

/// Analysis that goes straight on from the bold line's last move (`4...Kg4`, then `Tarrasch had
/// expected 5.Kf6? c4`) is not the main line either: the next bold move (`5.Kg6!`) takes its place.
#[test]
fn a_bold_move_takes_the_place_of_analysis_that_went_on_from_it() {
    let text = page_text(vec![line(230.0, "*1.e4 *e5 *2.Nf3 *Nc6 He expected 3.Bc4 Nf6 4.d3 here. *3.Bb5 *a6")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    assert_eq!(mainline(&doc), ["e4", "e5", "Nf3", "Nc6", "Bb5", "a6"]);
    // All in regular type, the line read first stays the main line.
    let text = page_text(vec![line(230.0, "1.e4 e5 2.Nf3 Nc6 He expected 3.Bc4 Nf6 4.d3 here. 3.Bb5 a6")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    assert_eq!(mainline(&doc), ["e4", "e5", "Nf3", "Nc6", "Bc4", "Nf6", "d3"]);
    // All in bold, nothing changes either: a book that sets everything in bold says nothing.
    let text = page_text(vec![line(230.0, "*1.e4 *e5 *2.Nf3 *Nc6 He expected *3.Bc4 *Nf6 *4.d3 here. *3.Bb5 *a6")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    assert_eq!(mainline(&doc), ["e4", "e5", "Nf3", "Nc6", "Bc4", "Nf6", "d3"]);
}

/// An unnumbered bold move goes on from the bold line too (Fischer prints `6 …` and `e5` on
/// separate lines, after the regular `6 ♗c4`), but not after a bold move that failed: there it
/// would be read a ply early, as the other side's move (`2.Bxf7`, then `e5` as White's pawn).
#[test]
fn an_unnumbered_bold_move_goes_on_from_the_last_bold_move_played() {
    let text = page_text(vec![line(230.0, "*1.e4 *e5 *2.Nf3 *Nc6 *3.Bb5 Instead 3.Bc4 is the Italian. *a6")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    assert_eq!(mainline(&doc), ["e4", "e5", "Nf3", "Nc6", "Bb5", "a6"]);
    let text = page_text(vec![line(230.0, "*1.e4 *d6 Or 1...c5 2.Nf3 here. *2.Bxf7 *e5")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    let read = moves(&doc.pages[0]);
    assert_eq!(read.last(), Some(&("e5".to_owned(), MoveStatus::NotReached)), "{read:?}");
    assert_eq!(mainline(&doc), ["e4", "d6"]);
}

/// A bold move that the bold line cannot take, read inside a line of analysis, does not make that
/// analysis the main line.
#[test]
fn a_bold_move_inside_analysis_does_not_make_it_the_main_line() {
    let text = page_text(vec![line(230.0, "*1.e4 *e5 Or 1...c5 2.Nf3 d6 *3.Bb5+")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    assert_eq!(mainline(&doc), ["e4", "e5"]);
}

/// A move's weight is kept in the document's JSON only when it is bold, so documents written
/// before it was kept read as they did.
#[test]
fn a_moves_weight_is_in_the_json_only_when_bold() {
    let text = page_text(vec![line(230.0, "*1.e4 e5")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    let json = doc.to_json().unwrap();
    assert_eq!(json.matches("\"bold\":true").count(), 1, "{json}");
    assert!(!json.contains("\"bold\":false"));
    assert_eq!(ChessDoc::from_json(&json).unwrap(), doc);
    let old = json.replace(",\"bold\":true", "");
    let read = ChessDoc::from_json(&old).unwrap();
    assert!(read.pages[0].blocks.iter().flat_map(|b| b.inlines()).all(|i| !matches!(i, Inline::Move(m) if m.bold)));
}

/// Pages read before are judged again from what is printed: replaying a finished document's
/// pages gives the same document, whatever statuses they carried.
#[test]
fn read_pages_replay_into_the_same_document() {
    let (text, diagrams, hints) = showcase();
    let doc = build_page(&input(0, &text, &diagrams, &hints, &[]));
    let mut stale = doc.pages.clone();
    for block in &mut stale[0].blocks {
        if let Block::Paragraph { inlines, .. } = block {
            for inline in inlines {
                if let Inline::Move(m) = inline {
                    m.status = MoveStatus::Illegal;
                    m.game = None;
                }
            }
        }
    }
    let mut builder = DocBuilder::new();
    for page in stale {
        builder.add_read_page(page);
    }
    assert_eq!(builder.finish(), doc);
}

/// Brackets after a move holding the replies to it: they are played after it, and the main
/// line's own reply still goes first.
#[test]
fn brackets_can_hold_the_replies_to_a_move() {
    let text = page_text(vec![line(230.0, "1.e4 ( 1...c5 2.Nf3 ; 1...e6 2.d4 ) 1...e5 2.Nf3")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    let score = &doc.games[0].score;
    let main: Vec<&str> = score.mainline().iter().map(|&n| score.nodes[n].san.as_str()).collect();
    assert_eq!(main, ["e4", "e5", "Nf3"]);
    let pgn = pgn::write_game(score);
    assert!(pgn.contains("1. e4 e5 (1... c5 2. Nf3") && pgn.contains("(1... e6 2. d4)"), "{pgn}");
    // A bracket whose first move is an alternative stays one.
    let text = page_text(vec![line(230.0, "1.e4 e5 2.Nf3 ( 2.Bc4 Nf6 ) Nc6")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    let pgn = pgn::write_game(&doc.games[0].score);
    assert!(pgn.contains("2. Nf3 (2. Bc4 Nf6) 2... Nc6"), "{pgn}");
}

/// One diagram, the solution for each side to move: Black's first (`1...Kd5`, the side taken
/// from the move number), then White's (`1.Rh6+`). Each is a game from the diagram.
#[test]
fn a_diagram_can_have_a_solution_for_each_side() {
    let rook = "8/8/4k3/8/8/4K3/r7/7R w - - 0 1";
    let text = page_text(vec![line(230.0, "If Black is on move, 1...Kd5 2.Rh5+ . White plays 1.Rh6+ Kd5 2.Rh5+")]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, rook, true, true)], &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    assert_eq!(doc.games.len(), 2);
    assert_eq!(doc.games[0].score.start_fen.as_deref(), Some("8/8/4k3/8/8/4K3/r7/7R b - - 0 1"));
    assert_eq!(doc.games[1].score.start_fen.as_deref(), Some("8/8/4k3/8/8/4K3/r7/7R w - - 0 1"));
    assert_eq!(doc.games[1].origin, GameOrigin::Diagram { page: 0, diagram: 0, accepted: true });
}

/// Main lines set larger than the notes: a block with moves is a paragraph even when its size
/// makes it a heading, so it does not end the game.
#[test]
fn a_block_with_moves_is_never_a_heading() {
    let text = page_text(vec![line(40.0, "1.e4 e5"), line(70.0, "Both sides open."), line(100.0, "2.Nf3 Nc6")]);
    let hints = [
        BlockHint { kind: HintKind::Heading { level: 2 }, rect: user_box(30.0, 35.0, 300.0, 55.0) },
        BlockHint { kind: HintKind::Heading { level: 2 }, rect: user_box(30.0, 95.0, 300.0, 115.0) },
    ];
    let doc = build_page(&input(0, &text, &[], &hints, &[]));
    assert!(kinds(&doc.pages[0]).iter().all(|k| k.starts_with("P:")), "{:?}", kinds(&doc.pages[0]));
    assert_eq!(doc.games.len(), 1);
    assert_eq!(doc.games[0].score.mainline().len(), 4);
}

/// A game collection: the last game's diagram (at move 26), then the next game from move 1.
#[test]
fn a_new_game_from_one_after_a_later_diagram() {
    // White to play move 27.
    let after = "1r3rk1/3b1p1p/1q1p2p1/3Pb3/1p6/P7/1PR1BQPP/5R1K w - - 0 27";
    let text = page_text(vec![line(230.0, "27.Bc4 Rb7 . Next game 1.c4 Nf6 2.Nc3 g6")]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, after, true, false)], &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    assert_eq!(doc.games.len(), 2);
    assert_eq!(doc.games[1].origin, GameOrigin::Initial);
}

/// A game collection prints a chapter's exercises before its first game (Huschenbeth, *Carlsen vs.
/// Caruana*): the game's `1.e4`, which the exercise cannot play, starts from the initial position
/// and the whole game is played, instead of stopping at its first move. A `1.` that neither can
/// play stays the exercise's, flagged.
#[test]
fn a_first_game_after_a_chapters_exercises_starts_from_the_initial_position() {
    let p0 = page_text(vec![line(215.0, "White to play (Game 1)")]);
    let p1 = page_text(vec![line(100.0, "Game 1"), line(160.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6")]);
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &[reading(0, 60.0, ROOK, true, false)], &[], &[]));
    b.add_page(&input(1, &p1, &[], &[], &[]));
    let doc = b.finish();
    assert!(moves(&doc.pages[1]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[1]));
    let [game] = doc.games.as_slice() else { panic!("{} games", doc.games.len()) };
    assert_eq!(game.origin, GameOrigin::Initial);
    assert_eq!(game.score.mainline().len(), 6);
    // A first move neither the exercise nor the initial position can play is the exercise's.
    let p1 = page_text(vec![line(160.0, "1.Qh7+ Kf8 2.Qh8+")]);
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &[reading(0, 60.0, ROOK, true, false)], &[], &[]));
    b.add_page(&input(1, &p1, &[], &[], &[]));
    let doc = b.finish();
    assert_eq!(moves(&doc.pages[1]).first(), Some(&("1.Qh7+".to_owned(), MoveStatus::Illegal)));
    assert_eq!(doc.games.first().map(|g| g.origin), Some(GameOrigin::Diagram { page: 0, diagram: 0, accepted: true }));
}

/// A game's header after a chapter's exercises (Huschenbeth: `Game 42`, the players and the
/// event, then `1.Nf3`): the exercises are not the header's game, even when one of them could
/// play its first move (a knight on e5), nor does an exercise that could not be read block it.
#[test]
fn a_games_header_after_the_exercises_starts_its_game_from_the_initial_position() {
    let knight = "4k3/8/8/4N3/8/8/8/4K3 w - - 0 1";
    let header = |top: f32| {
        vec![
            line(top, "Game 42"),
            line(top + 30.0, "Caruana (2827) - Carlsen (2840)"),
            line(top + 44.0, "Pro Chess League (5), 2017"),
            line(top + 90.0, "1.Nf3 Nf6 2.g3 b5 3.Bg2 Bb7"),
        ]
    };
    let unreadable = {
        let mut r = reading(0, 60.0, knight, true, false);
        r.outcome = Err(Unreadable::NoModel);
        r
    };
    for exercise in [reading(0, 60.0, knight, true, false), unreadable] {
        let p0 = page_text(vec![line(215.0, "White to play (Game 47)")]);
        let p1 = page_text(header(100.0));
        let mut b = DocBuilder::new();
        b.add_page(&input(0, &p0, std::slice::from_ref(&exercise), &[], &[]));
        b.add_page(&input(1, &p1, &[], &[], &[]));
        let doc = b.finish();
        assert!(moves(&doc.pages[1]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[1]));
        let [game] = doc.games.as_slice() else { panic!("{} games", doc.games.len()) };
        assert_eq!(game.origin, GameOrigin::Initial);
        assert_eq!((game.score.roster.white.as_str(), game.score.roster.black.as_str()), ("Caruana", "Carlsen"));
    }
    // Without the header, a first move the exercise can play is the exercise's solution.
    let p0 = page_text(vec![line(215.0, "White to play")]);
    let p1 = page_text(vec![line(100.0, "1.Nf3 Kd7 2.Nd4")]);
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &[reading(0, 60.0, knight, true, false)], &[], &[]));
    b.add_page(&input(1, &p1, &[], &[], &[]));
    let doc = b.finish();
    assert_eq!(doc.games.first().map(|g| g.origin), Some(GameOrigin::Diagram { page: 0, diagram: 0, accepted: true }));
}

/// A book that prints its game in bold and its analysis in regular type sets a diagram of the
/// game's position after the analysis (Huschenbeth: `36...Kh8?`, `36...exd5 37.exd5 cxd5` in
/// regular type, the diagram after `36...Kh8`, then `37.Rfd1?`). The diagram shows where the bold
/// line stands, not the analysis: the game goes on past it from the bold line, as one game.
#[test]
fn a_diagram_after_analysis_shows_the_bold_line_and_the_game_goes_on() {
    let italian = "r1bqk1nr/pppp1ppp/2n5/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4";
    let p0 = page_text(vec![line(100.0, "*1.e4 *e5 *2.Nf3 *Nc6 *3.Bc4 *Bc5"), line(130.0, "3...Nf6 4.Ng5 d5"), line(370.0, "*4.c3 *Nf6 *5.d4")]);
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &[reading(0, 200.0, italian, true, false)], &[], &[]));
    let doc = b.finish();
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    let [game] = doc.games.as_slice() else { panic!("{} games", doc.games.len()) };
    assert_eq!(game.origin, GameOrigin::Initial);
    let main: Vec<String> = game.score.mainline().iter().filter_map(|&n| game.score.nodes.get(n).map(|m| m.san.clone())).collect();
    assert_eq!(main, ["e4", "e5", "Nf3", "Nc6", "Bc4", "Bc5", "c3", "Nf6", "d4"]);
    assert_eq!(game.shown, [DiagramAt::on(0, 0)], "the diagram reprints the game's position");
    let pgn = pgn::write_game(&game.score);
    assert!(pgn.contains("(3... Nf6 4. Ng5 d5)"), "the analysis stays a variation: {pgn}");
}

#[test]
fn puzzle_labels() {
    use crate::doc::build::puzzle_label;
    for (text, want) in [
        ("№185. Teichmann – Lasker", 185),
        ("N!!185. Teichmann", 185),
        ("N!! 186. Lasker – Marco", 186),
        ("N9191. Lasker", 191),
        ("No. 12 Smith", 12),
        ("Nr 7)", 7),
        ("#42:", 42),
        ("Exercício 12 ★△", 12),
        ("Exercicio 3", 3),
        ("Exercise 5: White to play", 5),
        ("Ex. 6–12", 12),
        ("Ex. 24-3", 3),
        ("Ex. 7", 7),
    ] {
        assert_eq!(puzzle_label(text, false), Some(want), "{text}");
    }
    // A bare number only in a caption, and only with its full stop.
    assert_eq!(puzzle_label("185. Teichmann – Lasker", true), Some(185));
    assert_eq!(puzzle_label("185. Teichmann – Lasker", false), None);
    assert_eq!(puzzle_label("1675 ", true), Some(1675));
    assert_eq!(puzzle_label("1675", false), None);
    assert_eq!(puzzle_label("2.2 Combinations #2 (451-3514)", true), None, "a section number");
    for text in [
        "1996 was a good year",
        "6.",
        "6. ±",
        "N9",
        "No way",
        "Nothing 12.",
        "№0.",
        "№123456.",
        "the №5 is",
        "",
        "Exercises 1.165-1.168",
        "Ex. 6–",
        "Ex. 6–0",
        "Ex. 6–12a",
        "Example 5",
        "Exercício",
    ] {
        assert_eq!(puzzle_label(text, true), None, "{text}");
    }
}

/// A puzzle book: the diagrams with their numbers, the solutions pages on, in another order.
/// Each solution is played from the diagram its number names.
#[test]
fn solutions_are_played_from_their_numbered_diagrams() {
    let rook = "8/8/4k3/8/8/4K3/r7/7R w - - 0 1";
    // Under each diagram, nearer than its `№` caption, a line that reads as a bare caption: the
    // `№` wins.
    let p0 = page_text(vec![
        line(45.0, "№1. Brown – Green"),
        line(211.0, "12. White to play"),
        line(245.0, "№2. Smith – Jones"),
        line(411.0, "13. Black to play"),
    ]);
    let d0 = [reading(0, 60.0, SCHOLAR, true, false), reading(1, 260.0, rook, true, false)];
    let p1 = page_text(vec![line(100.0, "Solutions follow on the next page.")]);
    let p2 = page_text(vec![
        line(100.0, "№2. Smith – Jones"),
        line(120.0, "1.Rh6+ Kd5 2.Rh5+"),
        line(160.0, "№1. Brown – Green"),
        line(180.0, "3.Qh5 Nf6 4.Qxf7#"),
    ]);
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &d0, &[], &[]));
    b.add_page(&input(1, &p1, &[], &[], &[]));
    b.add_page(&input(2, &p2, &[], &[], &[]));
    let doc = b.finish();
    let numbers: Vec<Option<u32>> =
        doc.pages[0].blocks.iter().filter_map(|b| if let Block::Diagram(d) = b { Some(d.puzzle) } else { None }).collect();
    assert_eq!(numbers, [Some(1), Some(2)]);
    assert!(moves(&doc.pages[2]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[2]));
    assert_eq!(doc.games.len(), 2);
    assert_eq!(doc.games[0].origin, GameOrigin::Diagram { page: 0, diagram: 1, accepted: true });
    assert_eq!(doc.games[1].origin, GameOrigin::Diagram { page: 0, diagram: 0, accepted: true });
    assert!(pgn::write_game(&doc.games[1].score).contains("[PdfPuzzle \"1\"]"));
}

/// Polgar's layout: the number alone above each diagram (`1675`), and solutions as the number
/// alone before the key move (`1675 1.Rd3+`), pages on.
#[test]
fn bare_numbers_link_solutions_to_diagrams() {
    let rook = "8/8/4k3/8/8/4K3/r7/7R w - - 0 1";
    let p0 = page_text(vec![line(20.0, "2.2 Combinations #2"), line(45.0, "1675"), line(245.0, "1676")]);
    let d0 = [reading(0, 60.0, SCHOLAR, true, false), reading(1, 260.0, rook, true, false)];
    let p1 = page_text(vec![line(100.0, "Solutions")]);
    // 1601 has no diagram here: its move is not read into the game before it.
    let p2 = page_text(vec![line(100.0, "1676 1.Rh6+ Kd5"), line(120.0, "1601 1.Re1"), line(140.0, "1675 1.Qh5 Nf6")]);
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &d0, &[], &[]));
    b.add_page(&input(1, &p1, &[], &[], &[]));
    b.add_page(&input(2, &p2, &[], &[], &[]));
    let doc = b.finish();
    let numbers: Vec<Option<u32>> =
        doc.pages[0].blocks.iter().filter_map(|b| if let Block::Diagram(d) = b { Some(d.puzzle) } else { None }).collect();
    assert_eq!(numbers, [Some(1675), Some(1676)]);
    let statuses: Vec<MoveStatus> = moves(&doc.pages[2]).iter().map(|(_, s)| *s).collect();
    assert_eq!(statuses, [MoveStatus::Valid, MoveStatus::Valid, MoveStatus::Unchecked, MoveStatus::Valid, MoveStatus::Valid]);
    assert_eq!(
        doc.games.iter().map(|g| g.origin).collect::<Vec<_>>(),
        [GameOrigin::Diagram { page: 0, diagram: 1, accepted: true }, GameOrigin::Diagram { page: 0, diagram: 0, accepted: true }]
    );
}

/// A workbook's chapter: "Exercício N" under each diagram, then the solutions, each headed by
/// the chapter and the exercise (`Ex. 6–2`) with the players and the event on the lines (and
/// headings) after it. Each solution is played from the exercise it names.
#[test]
fn exercise_labels_link_solutions_to_diagrams() {
    let rook = "8/8/4k3/8/8/4K3/r7/7R w - - 0 1";
    let p0 = page_text(vec![line(215.0, "Exercício 1 ★△"), line(415.0, "Exercício 2 ★★△")]);
    let d0 = [reading(0, 60.0, SCHOLAR, true, false), reading(1, 260.0, rook, true, false)];
    let p1 = page_text(vec![
        line(100.0, "Ex. 6–2"),
        line(120.0, "A. Smith — B. Jones"),
        line(140.0, "Wijk aan Zee 1999"),
        line(160.0, "1.Rh6+ Kd5 2.Rh5+"),
        line(200.0, "Ex. 6–1"),
        line(220.0, "C. Brown — D. Green"),
        line(240.0, "3.Qh5 Nf6 4.Qxf7#"),
    ]);
    let heading = |top: f32| BlockHint { kind: HintKind::Heading { level: 2 }, rect: user_box(30.0, top - 5.0, 300.0, top + 15.0) };
    let hints = [heading(100.0), heading(120.0), heading(200.0), heading(220.0)];
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &d0, &[], &[]));
    b.add_page(&input(1, &p1, &[], &hints, &[]));
    let doc = b.finish();
    assert_eq!(kinds(&doc.pages[1]).iter().filter(|k| k.starts_with("H:")).count(), 4, "{:?}", kinds(&doc.pages[1]));
    let numbers: Vec<Option<u32>> =
        doc.pages[0].blocks.iter().filter_map(|b| if let Block::Diagram(d) = b { Some(d.puzzle) } else { None }).collect();
    assert_eq!(numbers, [Some(1), Some(2)]);
    assert!(moves(&doc.pages[1]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[1]));
    assert_eq!(
        doc.games.iter().map(|g| g.origin).collect::<Vec<_>>(),
        [GameOrigin::Diagram { page: 0, diagram: 1, accepted: true }, GameOrigin::Diagram { page: 0, diagram: 0, accepted: true }]
    );
}

/// A translation sets `Exemplo 1-2` over a solution in place of `Ex. 1-2`: under the heading of the
/// solutions, with no diagram of their own, it names the exercise. Elsewhere an example is its own.
#[test]
fn an_examples_label_among_the_solutions_names_the_exercise() {
    use crate::doc::build::is_solutions;
    let rook = "8/8/4k3/8/8/4K3/r7/7R w - - 0 1";
    let p0 = page_text(vec![line(215.0, "Exercício 1 ★△"), line(415.0, "Exercício 2 ★★△")]);
    let d0 = [reading(0, 60.0, SCHOLAR, true, false), reading(1, 260.0, rook, true, false)];
    let read = |title: &str, hint: bool| {
        let p1 = page_text(vec![
            line(60.0, title),
            line(100.0, "Exemplo 1–2"),
            line(160.0, "1.Rh6+ Kd5 2.Rh5+"),
            line(200.0, "Exemplo 1"),
            line(240.0, "3.Qh5 Nf6 4.Qxf7#"),
        ]);
        let heading = |top: f32| BlockHint { kind: HintKind::Heading { level: 2 }, rect: user_box(30.0, top - 5.0, 300.0, top + 15.0) };
        let hints = if hint { vec![heading(60.0), heading(100.0)] } else { Vec::new() };
        let mut b = DocBuilder::new();
        b.add_page(&input(0, &p0, &d0, &[], &[]));
        b.add_page(&input(1, &p1, &[], &hints, &[]));
        let doc = b.finish();
        doc.games.iter().map(|g| g.origin).filter(|o| matches!(o, GameOrigin::Diagram { .. })).collect::<Vec<_>>()
    };
    let told = [GameOrigin::Diagram { page: 0, diagram: 1, accepted: true }, GameOrigin::Diagram { page: 0, diagram: 0, accepted: true }];
    assert_eq!(read("Soluções", true), told);
    assert_eq!(read("Soluções", false), told);
    assert_ne!(read("Ideias", true), told);
    for title in ["Solutions to Chapter 6", "SOLUÇÕES", "Lösungen:"] {
        assert!(is_solutions(title), "{title}");
    }
    for title in ["", "Resolutions", "The solutions", "Exercícios"] {
        assert!(!is_solutions(title), "{title}");
    }
}

/// An exercise's label names a solution only standing alone: prose that starts with the word and
/// a number does not, and the `№` labels keep their names after the number.
#[test]
fn solution_labels() {
    use crate::doc::build::solution_label;
    for (text, want) in [("Ex. 6–12", Some(12)), ("Exercício 3 ★△", Some(3)), ("Ex. 7.", Some(7)), ("№191. Lasker – Steinitz", Some(191))]
    {
        assert_eq!(solution_label(text), want, "{text}");
    }
    for text in ["Exercise 5 was difficult", "Ex. 6 is discussed below", "Ex. 5: examples from the previous chapter", "185. Teichmann"] {
        assert_eq!(solution_label(text), None, "{text}");
    }
}

/// Chess Evolution sets `Issue 45` as a heading atop every page of an issue. A heading the page
/// before set at the same height is a running head and the game goes on across it, also when
/// the page is read again from its JSON; the same words lower down, or another issue's head,
/// still end the game.
#[test]
fn a_running_head_does_not_end_the_game() {
    let head = [BlockHint { kind: HintKind::Heading { level: 1 }, rect: user_box(30.0, 15.0, 300.0, 35.0) }];
    let p0 = page_text(vec![line(20.0, "Issue 45"), line(100.0, "1.e4 e5 2.Nf3")]);
    let p1 = page_text(vec![line(20.0, "Issue 45"), line(100.0, "2...Nc6 3.Bb5 a6")]);
    let p2 = page_text(vec![line(20.0, "Issue 45"), line(100.0, "4.Ba4 Nf6")]);
    let mut b = DocBuilder::new();
    for (i, text) in [&p0, &p1, &p2].into_iter().enumerate() {
        b.add_page(&input(i as u32, text, &[], &head, &[]));
    }
    let doc = b.finish();
    for page in &doc.pages {
        assert_eq!(kinds(page).first().map(String::as_str), Some("H:Issue 45"), "the head stays a heading in the document");
        assert!(moves(page).iter().all(|(_, s)| *s == MoveStatus::Valid), "page {}: {:?}", page.index, moves(page));
    }
    assert_eq!(doc.games.len(), 1);

    // Read again from the document (`DocBuilder::add_read_page`), as walk_bench and the app do.
    let mut b = DocBuilder::new();
    for page in doc.pages.clone() {
        b.add_read_page(page);
    }
    let again = b.finish();
    assert!(again.pages.iter().all(|p| moves(p).iter().all(|(_, s)| *s == MoveStatus::Valid)));
    assert_eq!(again.games.len(), 1);

    // The next issue's head, and the same words set lower as a section's title, end the game.
    let lower = [BlockHint { kind: HintKind::Heading { level: 1 }, rect: user_box(30.0, 55.0, 300.0, 75.0) }];
    let p3 = page_text(vec![line(20.0, "Issue 46"), line(100.0, "4.Ba4 Nf6")]);
    let p4 = page_text(vec![line(60.0, "Issue 45"), line(100.0, "4.Ba4 Nf6")]);
    for (text, hints) in [(&p3, &head), (&p4, &lower)] {
        let mut b = DocBuilder::new();
        b.add_page(&input(0, &p0, &[], &head, &[]));
        b.add_page(&input(1, &p1, &[], &head, &[]));
        b.add_page(&input(2, text, &[], hints, &[]));
        let doc = b.finish();
        assert!(moves(&doc.pages[2]).iter().all(|(_, s)| *s == MoveStatus::Unchecked), "{:?}", moves(&doc.pages[2]));
    }
}

/// Two pages: a game, `foot` at the first one's foot over its number and again at the second's,
/// where the game goes on.
fn pages_with_foot(foot: [&str; 2], y: f32) -> ChessDoc {
    let p0 = page_text(vec![
        line(100.0, "1.d4 d5 2.c4 e6"),
        line(140.0, "Both sides develop."),
        line(300.0, "There is more to say."),
        line(500.0, "And more."),
        line(y, foot[0]),
        line(790.0, "61"),
    ]);
    let p1 = page_text(vec![
        line(100.0, "3.Nc3 Nf6"),
        line(140.0, "The main line."),
        line(300.0, "There is more to say."),
        line(500.0, "And more."),
        line(y, foot[0]),
        line(790.0, "62"),
    ]);
    let p2 = page_text(vec![
        line(100.0, "4.Bg5 Be7"),
        line(140.0, "Solid."),
        line(300.0, "There is more to say."),
        line(500.0, "And more."),
        line(y, foot[1]),
        line(790.0, "63"),
    ]);
    let p3 = page_text(vec![line(100.0, "5.e3 h6")]);
    let mut b = DocBuilder::new();
    for (i, text) in [&p0, &p1, &p2, &p3].into_iter().enumerate() {
        b.add_page(&input(i as u32, text, &[], &[], &[]));
    }
    b.finish()
}

#[test]
fn a_running_head_with_moves_begins_no_game() {
    // `Volume 8: 1.e4 e5` at the foot of every page of an opening book, read as a paragraph.
    let foot = "Volume 8: 1.e4 e5";
    let doc = pages_with_foot([foot, foot], 760.0);
    // The first is not known for a running head yet: it stands alone.
    let heads: Vec<usize> = doc.pages.iter().map(|p| p.running_heads.len()).collect();
    assert_eq!(heads, [0, 1, 1, 0]);
    let unchecked = |p: usize| moves(&doc.pages[p]).iter().filter(|(_, s)| *s == MoveStatus::Unchecked).count();
    assert_eq!([unchecked(1), unchecked(2)], [2, 2], "the head's own moves are not played");
    assert_eq!(doc.games.len(), 2);
    // Another text there, the same one in the middle of the page and a caption are the book's.
    assert!(pages_with_foot([foot, "Volume 9: 1.e4 c5"], 760.0).pages[2].running_heads.is_empty());
    assert!(pages_with_foot([foot, foot], 400.0).pages[2].running_heads.is_empty());
    let caption = "Position after: 2.c4";
    assert!(pages_with_foot([caption, caption], 760.0).pages[2].running_heads.is_empty());
}

#[test]
fn the_next_bold_moves_tell_the_line_over_a_comment() {
    // 3...a6 can be played after 3.Bc4, read last; the bold 4.Ba4 after its comment cannot.
    let read = |last: &str| {
        let lines = [
            (20.0, "*1.e4 *e5 *2.Nf3 *Nc6"),
            (34.0, "*3.Bb5"),
            (48.0, "*3.Bc4 is quieter."),
            (62.0, "*3...a6"),
            (76.0, "Black asks the bishop."),
            (90.0, last),
        ];
        let pgn = one_line_pgn(&read_around(&lines, &[]).games[0]);
        // The moves after 3.Bb5 and before the variation that 3.Bc4 is.
        pgn.split(['(', ')']).map(str::to_owned).collect::<Vec<_>>()
    };
    let of = |parts: Vec<String>, first: &str| parts.into_iter().find(|p| p.contains(first)).unwrap();
    assert!(!of(read("*4.Ba4 *Nf6"), "3. Bc4").contains("a6"));
    // A move both lines take says nothing: the line read last goes on.
    assert!(of(read("*4.d3 *Nf6"), "3. Bc4").contains("a6"));
}

/// Two pages of an issue, `Issue 47` atop both at the same height, each with its number at its
/// foot; a diagram on the first set in a font the catalogue does not know (its glyphs read as
/// text inside its box), and a game across the page break.
pub(super) fn issue_pages() -> ChessDoc {
    let head = [BlockHint { kind: HintKind::Heading { level: 1 }, rect: user_box(30.0, 15.0, 300.0, 35.0) }];
    let p0 = page_text(vec![line(20.0, "Issue 47"), line(150.0, "4*+*+p+*+5"), line(230.0, "3.Qh5 Nf6"), line(760.0, "15")]);
    let p1 = page_text(vec![line(20.0, "Issue 47"), line(100.0, "4.Qxf7#"), line(760.0, "16")]);
    let board = [reading(0, 60.0, SCHOLAR, true, false)];
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &board, &head, &[]));
    b.add_page(&input(1, &p1, &[], &head, &[]));
    b.finish()
}

/// The page's printed number, at its foot or its head, is no comment in the game the page break
/// cuts (Chess Evolution 2014 read `{10}` into its games). A number with text below and above it
/// stays one.
#[test]
fn a_page_number_is_no_comment() {
    let p0 = page_text(vec![line(100.0, "1.e4 e5 2.Nf3 Nc6"), line(400.0, "1999"), line(500.0, "3.Bb5 a6"), line(760.0, "10")]);
    let p1 = page_text(vec![line(20.0, "11"), line(100.0, "4.Ba4 Nf6")]);
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &[], &[], &[]));
    b.add_page(&input(1, &p1, &[], &[], &[]));
    let doc = b.finish();
    assert!(doc.pages.iter().all(|p| moves(p).iter().all(|(_, s)| *s == MoveStatus::Valid)));
    assert_eq!(kinds(&doc.pages[1]).first().map(String::as_str), Some("P:11"), "the number stays in the document");
    let [game] = doc.games.as_slice() else { panic!("{} games", doc.games.len()) };
    let pgn = pgn::write_game(&game.score);
    assert!(pgn.contains("{1999}"), "{pgn}");
    assert_eq!(pgn.matches('{').count(), 1, "{pgn}");
}

/// Plan A9-L3 (A2-05): the layout's hint says whether a line is a heading's or a paragraph's, and
/// the geometry whether a paragraph goes on. The layout cut Harikrishna's paragraphs mid-sentence
/// where a line's type or weight changed (`…even nicer to have a` | `knight on the kingside…`, 4 pt
/// apart): one paragraph now. Within one hint, lines a blank line apart are two paragraphs; two
/// hints with no gap between them stay two where the first ends its sentence.
#[test]
fn the_geometry_decides_where_a_paragraph_goes_on() {
    let hint = |top: f32, bottom: f32| BlockHint { kind: HintKind::Paragraph, rect: user_box(30.0, top, 400.0, bottom) };
    let paragraphs = |lines: Vec<ChessLine>, hints: &[BlockHint]| kinds(&build_page(&input(0, &page_text(lines), &[], hints, &[])).pages[0]);
    // Two hints, 4 pt apart, mid-sentence: one paragraph.
    let cut = [hint(98.0, 113.0), hint(115.0, 130.0)];
    assert_eq!(
        paragraphs(vec![line(100.0, "but it is even nicer to have a"), line(116.0, "knight on the kingside here")], &cut),
        ["P:but it is even nicer to have a knight on the kingside here"]
    );
    // The same, the sentence ended: two.
    assert_eq!(
        paragraphs(vec![line(100.0, "It is even nicer."), line(116.0, "Knights love outposts.")], &cut),
        ["P:It is even nicer.", "P:Knights love outposts."]
    );
    // One hint over two lines a blank line apart: two.
    assert_eq!(
        paragraphs(vec![line(100.0, "The first paragraph"), line(124.0, "the second one")], &[hint(98.0, 140.0)]),
        ["P:The first paragraph", "P:the second one"]
    );
}

/// Plan A9-L1a (A2-06): the lines inside a diagram's box are its text, whatever their font and
/// hint: a diagram set in a font the catalogue does not know (its glyphs extracted as `4*+*+p+`)
/// was read as a heading under the layout's hint, which ended the game and left the diagram's
/// moves with no position. They are a paragraph of [`BlockRole::DiagramText`] now, never joined
/// with the lines outside the box, and the walk passes over them.
#[test]
fn a_diagrams_own_text_is_no_heading_and_ends_no_game() {
    let text = page_text(vec![line(150.0, "4*+*+p+*+5"), line(165.0, "3+*+*+*+*4"), line(230.0, "3.Qh5 Nf6 4.Qxf7#")]);
    let hints = [BlockHint { kind: HintKind::Heading { level: 2 }, rect: user_box(30.0, 145.0, 200.0, 180.0) }];
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, SCHOLAR, true, false)], &hints, &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    assert_eq!(kinds(&doc.pages[0]), ["D0", "P:4*+*+p+*+5 3+*+*+*+*4", "P:3.Qh5 Nf6 4.Qxf7#"]);
    let roles: Vec<Option<BlockRole>> = doc.pages[0].blocks.iter().map(Block::role).collect();
    assert_eq!(roles, [None, Some(BlockRole::DiagramText), Some(BlockRole::Content)]);
    let [game] = doc.games.as_slice() else { panic!("{} games", doc.games.len()) };
    assert_eq!(game.origin, GameOrigin::Diagram { page: 0, diagram: 0, accepted: true });
    assert!(!pgn::write_game(&game.score).contains("4*+"), "the diagram's text is no comment");
}

/// Plan A9-L1a (A2-04): a text block's role, decided from its page alone, is in the document's
/// JSON: the page's number (`folio`), a game's header (`game_header`: the players' line and the
/// event's), a diagram's text (`diagram_text`); the book's text has none written. Walking the page
/// again from its JSON gives the same roles, and a page read before roles were kept (none in its
/// JSON) gets the page's own ones when walked again, so it walks as it did.
#[test]
fn a_blocks_role_is_kept_and_walking_again_gives_it_back() {
    let doc = compat::page_with_roles();
    let roles: Vec<Option<BlockRole>> = doc.pages[0].blocks.iter().map(Block::role).collect();
    use BlockRole::*;
    assert_eq!(
        roles,
        [Some(Content), None, Some(DiagramText), Some(GameHeader), Some(GameHeader), Some(Content), Some(Folio)],
        "{:?}",
        kinds(&doc.pages[0])
    );
    let json = doc.to_json().unwrap();
    for role in ["\"role\":\"folio\"", "\"role\":\"game_header\"", "\"role\":\"diagram_text\""] {
        assert!(json.contains(role), "{role}");
    }
    assert!(!json.contains("\"role\":\"content\""));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    assert_eq!(doc.games.len(), 2);
    // Walked again from its JSON: the same document.
    let again = walk(&ChessDoc::from_json(&json).unwrap().pages, WalkRules::BOOK);
    assert_eq!(again, doc);
    // Without its roles (an earlier build's JSON): the page's own roles come back, but the
    // diagram's text, which only the lines' grouping knows.
    let old = json.replace(",\"role\":\"folio\"", "").replace(",\"role\":\"game_header\"", "").replace(",\"role\":\"diagram_text\"", "");
    let again = walk(&ChessDoc::from_json(&old).unwrap().pages, WalkRules::BOOK);
    let roles: Vec<Option<BlockRole>> = again.pages[0].blocks.iter().map(Block::role).collect();
    assert_eq!(roles, [Some(Content), None, Some(Content), Some(GameHeader), Some(GameHeader), Some(Content), Some(Folio)]);
    assert_eq!(again.games, doc.games);
}

/// A word a hyphen cut at a line's end is one word in the document's text and in the game's
/// comments (Chess Evolution 2013: `{... a nice final cal- culation}`); a move before the hyphen
/// (`d4-`) is never joined.
#[test]
fn a_word_cut_at_a_lines_end_is_joined() {
    let p0 = page_text(vec![
        line(100.0, "1.e4 e5 a strong posi-"),
        line(114.0, "tion on the e-"),
        line(128.0, "file 2.Nf3 Nc6 3.d4-"),
        line(142.0, "d5 maybe"),
    ]);
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &[], &[], &[]));
    let doc = b.finish();
    let [game] = doc.games.as_slice() else { panic!("{} games", doc.games.len()) };
    let pgn = pgn::write_game(&game.score);
    assert!(pgn.contains("{a strong position on the e-file}"), "{pgn}");
    assert!(kinds(&doc.pages[0]).iter().any(|k| k.contains("a strong position on the e-file")), "{:?}", kinds(&doc.pages[0]));
    assert!(pgn.contains("d4- d5"), "{pgn}");
    // Cut at a column's foot, its word goes on in the next paragraph (`cor-` `rect`).
    let p0 = page_text(vec![line(100.0, "1.e4 e5 the cor-"), line(300.0, "rect reply 2.Nf3"), line(500.0, "re-"), line(700.0, "treat")]);
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &[], &[], &[]));
    let doc = b.finish();
    let pgn = pgn::write_game(&doc.games[0].score);
    assert!(pgn.contains("{the correct reply}") && pgn.contains("{retreat}"), "{pgn}");
    assert_eq!(kinds(&doc.pages[0]), ["P:1.e4 e5 the correct", "P:reply 2.Nf3", "P:retreat"], "a paragraph left empty goes");
}

/// A smiley in a variation's prose (`it usually works! :)`) closes no variation, and its `;`
/// separates none (Chess Evolution 2013); the separator itself is no comment.
#[test]
fn a_smiley_closes_no_variation() {
    let p0 = page_text(vec![line(100.0, "1.e4 e5 2.Nf3 [ 2.Bc4 it usually works! :) 2...Nf6 wink ;) 3.d3 ; 2.d4 exd4 ] 2...Nc6 3.Bb5")]);
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &[], &[], &[]));
    let doc = b.finish();
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    let [game] = doc.games.as_slice() else { panic!("{} games", doc.games.len()) };
    let pgn = pgn::write_game(&game.score).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(pgn.contains("(2. Bc4 {it usually works! :)} 2... Nf6 {wink ;)} 3. d3) (2. d4 exd4) 2... Nc6 3. Bb5"), "{pgn}");
    assert!(!pgn.contains("{;}"), "a separator alone is no comment: {pgn}");
}

/// A game's header as ChessBase prints it (Chess Evolution) ends the game before it, which no
/// longer takes its words as comments, and fills the next game's tags.
#[test]
fn a_games_header_fills_its_tags() {
    let p0 = page_text(vec![
        line(100.0, "1.e4 e5 2.Nf3 Nc6"),
        line(160.0, "(1) Carlsen,Magnus (2864)— Anand,Viswanathan (2786) [E46]"),
        line(220.0, "Tal Memorial Moscow RUS (5.2), 2013[Arkadij Naiditsch]"),
        line(280.0, "1.d4 Nf6 2.c4 e6"),
    ]);
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &[], &[], &[]));
    let doc = b.finish();
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    let [first, game] = doc.games.as_slice() else { panic!("{} games", doc.games.len()) };
    let before = pgn::write_game(&first.score);
    assert!(!before.contains("Carlsen") && !before.contains("Moscow"), "{before}");
    let pgn = pgn::write_game(&game.score);
    for tag in [
        "[Event \"Tal Memorial Moscow RUS\"]",
        "[Date \"2013.??.??\"]",
        "[Round \"5.2\"]",
        "[White \"Carlsen, Magnus\"]",
        "[Black \"Anand, Viswanathan\"]",
        "[WhiteElo \"2864\"]",
        "[BlackElo \"2786\"]",
        "[ECO \"E46\"]",
        "[Annotator \"Arkadij Naiditsch\"]",
    ] {
        assert!(pgn.contains(tag), "{tag}: {pgn}");
    }
    assert!(!pgn.contains("Carlsen,Magnus") && pgn.contains("1. d4 Nf6 2. c4 e6"), "{pgn}");
    // The header stays in the document's text.
    assert!(kinds(&doc.pages[0]).iter().any(|k| k.contains("Carlsen,Magnus")), "{:?}", kinds(&doc.pages[0]));
}

/// A collection of one match's games numbers each in a label over its players' line, which has no
/// number of its own (Huschenbeth, *Carlsen vs. Caruana*): `Game 2`, then the players with their
/// ratings and the event's line under them, in one block or two. The header ends the game before
/// it, whose comments no longer take its words or its label, and fills the next game's tags.
/// Without the event's line under it, a name, a dash and a name are no header.
#[test]
fn a_games_label_and_players_without_a_number_fill_its_tags() {
    for (players, event) in [(170.0, 184.0), (170.0, 240.0)] {
        let p0 = page_text(vec![
            line(100.0, "1.e4 e5 2.Nf3 Nc6"),
            line(140.0, "Game 2"),
            line(players, "Caruana (2709) - Carlsen (2802)"),
            line(event, "5th Wch Blitz, Moscow (7), 2010"),
            line(300.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6"),
        ]);
        let mut b = DocBuilder::new();
        b.add_page(&input(0, &p0, &[], &[], &[]));
        let doc = b.finish();
        assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
        let [first, game] = doc.games.as_slice() else { panic!("{} games: {:?}", doc.games.len(), kinds(&doc.pages[0])) };
        let before = pgn::write_game(&first.score);
        assert!(!before.contains("Game 2") && !before.contains("Carlsen") && !before.contains("Moscow"), "{before}");
        assert_eq!(game.origin, GameOrigin::Initial);
        let pgn = pgn::write_game(&game.score);
        for tag in [
            "[Event \"5th Wch Blitz, Moscow\"]",
            "[Date \"2010.??.??\"]",
            "[Round \"7\"]",
            "[White \"Caruana\"]",
            "[Black \"Carlsen\"]",
            "[WhiteElo \"2709\"]",
            "[BlackElo \"2802\"]",
        ] {
            assert!(pgn.contains(tag), "{tag}: {pgn}");
        }
        // The label and the header stay in the document's text, as the header's.
        let roles: Vec<Option<BlockRole>> = doc.pages[0].blocks.iter().map(Block::role).collect();
        assert_eq!(
            roles.iter().filter(|r| **r == Some(BlockRole::GameHeader)).count(),
            if event > 200.0 { 3 } else { 2 },
            "{:?}",
            kinds(&doc.pages[0])
        );
        assert!(kinds(&doc.pages[0]).iter().any(|k| k.contains("Game 2")), "{:?}", kinds(&doc.pages[0]));
    }
    // A name, a dash and a name with no event's line under them: prose, a comment.
    let p0 = page_text(vec![line(100.0, "1.e4 e5 2.Nf3 Nc6"), line(160.0, "Caruana (2709) - Carlsen (2802)"), line(220.0, "A fine game.")]);
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &[], &[], &[]));
    let doc = b.finish();
    let [game] = doc.games.as_slice() else { panic!("{} games", doc.games.len()) };
    assert!(pgn::write_game(&game.score).contains("Caruana (2709) - Carlsen (2802)"));
    assert_eq!(game.score.roster.white, "?");
}

/// A page of puzzles read across its two columns (Chess Evolution's solutions): each game takes
/// the header over its own column, whichever column's game starts first, and a newer header in a
/// column takes the place of one whose game never started. With one header waiting, a game in
/// the other column takes it (a header at a column's foot).
#[test]
fn a_header_waits_for_its_own_columns_game() {
    use super::games::{Loc, Walker};
    use super::header::GameHeader;
    let left = |y: f32| Some(UserRect { x0: 40.0, y0: y, x1: 280.0, y1: y + 12.0 });
    let right = |y: f32| Some(UserRect { x0: 330.0, y0: y, x1: 570.0, y1: y + 12.0 });
    let header = |white: &str| GameHeader { white: white.to_owned(), black: "Black".to_owned(), ..GameHeader::default() };
    let first = Some(MoveNumber { number: 1, black: false });
    let play = |w: &mut Walker, number, san: &str, rect| {
        let status = w.play(number, &San::read(san, Lang::En).unwrap(), san, false, Loc { page: 0, rect }).status;
        assert_eq!(status, MoveStatus::Valid, "{san}");
    };
    let mut w = Walker::default();
    w.header(header("Stale"), 0, left(700.0));
    w.header(header("Left"), 0, left(600.0));
    w.header(header("Right"), 0, right(600.0));
    play(&mut w, first, "d4", right(500.0));
    play(&mut w, None, "d5", right(500.0));
    play(&mut w, first, "e4", left(500.0));
    play(&mut w, None, "e5", left(500.0));
    w.header(header("Foot"), 0, left(50.0));
    play(&mut w, first, "c4", right(700.0));
    let whites: Vec<String> = w.finish().games.iter().map(|g| g.score.roster.white.clone()).collect();
    assert_eq!(whites, ["Right", "Left", "Foot"]);
}

/// The headings a solution's label keeps its diagram through are the players' and the event's:
/// a third heading is a new section's, and moves after it are not read from the exercise.
#[test]
fn a_section_heading_after_an_exercise_label_lets_it_go() {
    let rook = "8/8/4k3/8/8/4K3/r7/7R w - - 0 1";
    let p0 = page_text(vec![line(215.0, "Exercício 1 ★△")]);
    let p1 = page_text(vec![
        line(100.0, "Ex. 6–1"),
        line(120.0, "A. Smith — B. Jones"),
        line(140.0, "Wijk aan Zee 1999"),
        line(160.0, "Chapter 7"),
        line(180.0, "1.e4 e5 2.Nf3"),
    ]);
    let heading = |top: f32| BlockHint { kind: HintKind::Heading { level: 2 }, rect: user_box(30.0, top - 5.0, 300.0, top + 15.0) };
    let hints = [heading(100.0), heading(120.0), heading(140.0), heading(160.0)];
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &[reading(0, 60.0, rook, true, false)], &[], &[]));
    b.add_page(&input(1, &p1, &[], &hints, &[]));
    let doc = b.finish();
    assert!(moves(&doc.pages[1]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[1]));
    assert_eq!(doc.games.last().map(|g| g.origin), Some(GameOrigin::Initial));
}

/// Construa Seu Xadrez sets each exercise's caption above its diagram, and the last caption of a
/// page at its foot, with the diagram at the top of the next page: that diagram takes it, and the
/// solution naming it is played from it. Only the very next page takes it.
#[test]
fn a_caption_at_the_foot_of_a_page_numbers_the_next_pages_first_diagram() {
    let rook = "8/8/4k3/8/8/4K3/r7/7R w - - 0 1";
    let p0 = page_text(vec![line(45.0, "Exercício 1 ★△"), line(700.0, "Exercício 2 ★★△")]);
    let p1 = page_text(vec![line(300.0, "Ex. 6–2"), line(320.0, "1.Rh6+ Kd5 2.Rh5+")]);
    let heading = [BlockHint { kind: HintKind::Heading { level: 2 }, rect: user_box(30.0, 295.0, 300.0, 315.0) }];
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &[reading(0, 60.0, SCHOLAR, true, false)], &[], &[]));
    b.add_page(&input(1, &p1, &[reading(0, 60.0, rook, true, false)], &heading, &[]));
    let doc = b.finish();
    let numbers: Vec<Option<u32>> =
        doc.pages.iter().flat_map(|p| p.blocks.iter()).filter_map(|b| if let Block::Diagram(d) = b { Some(d.puzzle) } else { None }).collect();
    assert_eq!(numbers, [Some(1), Some(2)]);
    assert!(moves(&doc.pages[1]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[1]));
    // Page 0, then page 2: the caption is not carried past the page after it.
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &[reading(0, 60.0, SCHOLAR, true, false)], &[], &[]));
    b.add_page(&input(2, &p1, &[reading(0, 60.0, rook, true, false)], &heading, &[]));
    let doc = b.finish();
    let numbers: Vec<Option<u32>> =
        doc.pages.iter().flat_map(|p| p.blocks.iter()).filter_map(|b| if let Block::Diagram(d) = b { Some(d.puzzle) } else { None }).collect();
    assert_eq!(numbers, [Some(1), None]);
    // A label followed by more text is not the page's last line: it is not carried. The page's
    // number under it does not count.
    let prose =
        page_text(vec![line(45.0, "Exercício 1 ★△"), line(700.0, "Exercício 2 ★★△"), line(720.0, "Exercício 2 mostra o mate."), line(790.0, "36")]);
    let numbered = page_text(vec![line(45.0, "Exercício 1 ★△"), line(700.0, "Exercício 2 ★★△"), line(790.0, "36")]);
    for (p0, want) in [(prose, None), (numbered, Some(2))] {
        let mut b = DocBuilder::new();
        b.add_page(&input(0, &p0, &[reading(0, 60.0, SCHOLAR, true, false)], &[], &[]));
        b.add_page(&input(1, &p1, &[reading(0, 60.0, rook, true, false)], &heading, &[]));
        let doc = b.finish();
        let numbers: Vec<Option<u32>> =
            doc.pages.iter().flat_map(|p| p.blocks.iter()).filter_map(|b| if let Block::Diagram(d) = b { Some(d.puzzle) } else { None }).collect();
        assert_eq!(numbers, [Some(1), want]);
    }
}

/// The same book read a page at a time (the Text tab, and a game read across the pages around a
/// move): page 1 read alone does not know the caption at the foot of page 0. Walked again after
/// page 0 ([`DocBuilder::add_read_page`]), or told it by a look at page 0
/// ([`DocBuilder::carry_caption`], [`trailing_label`]), its first diagram takes it, and the
/// solution naming it is played from it, as when the whole book is read.
#[test]
fn a_page_read_alone_takes_the_caption_at_the_foot_of_the_page_before() {
    let rook = "8/8/4k3/8/8/4K3/r7/7R w - - 0 1";
    let p0 = page_text(vec![line(45.0, "Exercício 1 ★△"), line(700.0, "Exercício 2 ★★△")]);
    let p1 = page_text(vec![line(300.0, "Ex. 6–2"), line(320.0, "1.Rh6+ Kd5 2.Rh5+")]);
    let heading = [BlockHint { kind: HintKind::Heading { level: 2 }, rect: user_box(30.0, 295.0, 300.0, 315.0) }];
    let d0 = [reading(0, 60.0, SCHOLAR, true, false)];
    let d1 = [reading(0, 60.0, rook, true, false)];
    let numbers = |doc: &ChessDoc| -> Vec<Option<u32>> {
        doc.pages.iter().flat_map(|p| p.blocks.iter()).filter_map(|b| if let Block::Diagram(d) = b { Some(d.puzzle) } else { None }).collect()
    };
    let alone0 = build_page(&input(0, &p0, &d0, &[], &[]));
    let alone1 = build_page(&input(1, &p1, &d1, &heading, &[]));
    assert_eq!(numbers(&alone1), [None], "alone, page 1 cannot know");
    assert_eq!(alone0.pages[0].trailing, Some(2));
    let json = alone0.to_json().unwrap();
    assert_eq!(json.matches("\"trailing\":2").count(), 1, "{json}");
    assert_eq!(ChessDoc::from_json(&json).unwrap(), alone0);
    assert!(!alone1.to_json().unwrap().contains("trailing"));
    // Walked again in order: page 1's diagram is exercise 2, and its solution is played from it.
    let mut b = DocBuilder::new();
    b.add_read_page(ChessDoc::from_json(&json).unwrap().pages.remove(0));
    b.add_read_page(alone1.pages[0].clone());
    let doc = b.finish();
    assert_eq!(numbers(&doc), [Some(1), Some(2)]);
    assert!(moves(&doc.pages[1]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[1]));
    // Not past the page after it.
    let mut later = alone1.pages[0].clone();
    later.index = 2;
    let mut b = DocBuilder::new();
    b.add_read_page(alone0.pages[0].clone());
    b.add_read_page(later);
    assert_eq!(numbers(&b.finish()), [Some(1), None]);
    // A look at page 0 alone gives the same label to page 1 read on its own.
    let boxes: Vec<PageRect> = d0.iter().map(|d| d.bbox_user).collect();
    assert_eq!(trailing_label(&p0, &geometry(), &boxes), Some(2));
    let mut b = DocBuilder::new();
    b.carry_caption(0, 2);
    b.add_page(&input(1, &p1, &d1, &heading, &[]));
    assert_eq!(numbers(&b.finish()), [Some(2)]);
    let mut b = DocBuilder::new();
    b.carry_caption(0, 2);
    b.add_page(&input(3, &p1, &d1, &heading, &[]));
    assert_eq!(numbers(&b.finish()), [None], "only the very next page takes it");
    // The whole book read, then walked again page by page, is the same document.
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &d0, &[], &[]));
    b.add_page(&input(1, &p1, &d1, &heading, &[]));
    let whole = b.finish();
    let mut b = DocBuilder::new();
    for page in whole.pages.clone() {
        b.add_read_page(page);
    }
    assert_eq!(b.finish(), whole);
}

/// A solution that prints its game from move 1 before it reaches the exercise's position: its
/// first move does not start from the exercise, so it is read from the initial position, as
/// without the label.
#[test]
fn a_solution_from_move_one_is_not_read_from_its_exercise() {
    let rook = "8/8/4k3/8/8/4K3/r7/7R w - - 0 1";
    let p0 = page_text(vec![line(45.0, "Exercício 1 ★△")]);
    let p1 = page_text(vec![line(100.0, "Ex. 6–1"), line(120.0, "1.e4 e5 2.Nf3 Nc6")]);
    let hints = [BlockHint { kind: HintKind::Heading { level: 2 }, rect: user_box(30.0, 95.0, 300.0, 115.0) }];
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &[reading(0, 60.0, rook, true, false)], &[], &[]));
    b.add_page(&input(1, &p1, &[], &hints, &[]));
    let doc = b.finish();
    assert!(moves(&doc.pages[1]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[1]));
    assert_eq!(doc.games.last().map(|g| g.origin), Some(GameOrigin::Initial));
}

/// A page of a workbook ([`workbook`]): two exercises numbered 1 and 2 under a chapter's heading
/// (when there is one), or solutions, one line each, those starting with `#` set as headings.
enum WorkbookPage<'a> {
    Exercises(Option<&'a str>, [&'a str; 2]),
    Solutions(&'a [&'a str]),
}

const ROOK: &str = "8/8/4k3/8/8/4K3/r7/7R w - - 0 1";
/// The solutions of the Scholar's position and of the rook's: each fails from the other.
const SCHOLAR_MATE: &str = "3.Qh5 Nf6 4.Qxf7#";
const ROOK_CHECKS: &str = "1.Rh6+ Kd5 2.Rh5+";

fn workbook(pages: &[WorkbookPage<'_>]) -> ChessDoc {
    let heading = |top: f32| BlockHint { kind: HintKind::Heading { level: 1 }, rect: user_box(30.0, top - 5.0, 300.0, top + 15.0) };
    let mut b = DocBuilder::new();
    for (index, page) in pages.iter().enumerate() {
        let (mut lines, mut hints, mut diagrams) = (Vec::new(), Vec::new(), Vec::new());
        match page {
            WorkbookPage::Exercises(title, fens) => {
                if let Some(t) = title {
                    lines.push(line(20.0, t));
                    hints.push(heading(20.0));
                }
                lines.extend([line(215.0, "Exercise 1"), line(415.0, "Exercise 2")]);
                diagrams = vec![reading(0, 60.0, fens[0], true, false), reading(1, 260.0, fens[1], true, false)];
            }
            WorkbookPage::Solutions(texts) => {
                for (k, t) in texts.iter().enumerate() {
                    let y = 40.0 + 20.0 * k as f32;
                    match t.strip_prefix('#') {
                        Some(h) => {
                            lines.push(line(y, h));
                            hints.push(heading(y));
                        }
                        None => lines.push(line(y, t)),
                    }
                }
            }
        }
        let text = page_text(lines);
        b.add_page(&input(index as u32, &text, &diagrams, &hints, &[]));
    }
    b.finish()
}

/// Every move of the document's solution pages is valid, and the games start from these
/// diagrams (page, diagram), in order.
fn assert_solved(doc: &ChessDoc, solution_pages: &[usize], origins: &[(u32, usize)]) {
    for &p in solution_pages {
        assert!(moves(&doc.pages[p]).iter().all(|(_, s)| *s == MoveStatus::Valid), "page {p}: {:?}", moves(&doc.pages[p]));
    }
    let want: Vec<GameOrigin> = origins.iter().map(|&(page, diagram)| GameOrigin::Diagram { page, diagram, accepted: true }).collect();
    assert_eq!(doc.games.iter().map(|g| g.origin).collect::<Vec<_>>(), want);
}

/// A workbook read in the chapters' order, whose second chapter's last caption (`Exercise 2`)
/// is set at the foot of a page, with its board on the next. That caption is not a solution: it
/// does not mark the first chapter solved, so the solutions still go to the chapters in order,
/// both when the book is read and when its pages are walked again ([`DocBuilder::add_read_page`]).
#[test]
fn a_caption_at_the_foot_is_not_a_solution_when_the_pages_are_walked_again() {
    let p0 = page_text(vec![line(215.0, "Exercise 1"), line(415.0, "Exercise 2")]);
    let d0 = [reading(0, 60.0, SCHOLAR, true, false), reading(1, 260.0, ROOK, true, false)];
    let p1 = page_text(vec![line(215.0, "Exercise 1"), line(760.0, "Exercise 2")]);
    let d1 = [reading(0, 60.0, ROOK, true, false)];
    let p2 = page_text(Vec::new());
    let d2 = [reading(0, 60.0, SCHOLAR, true, false)];
    let solutions = ["Exercise 1", SCHOLAR_MATE, "Exercise 2", ROOK_CHECKS, "Exercise 1", ROOK_CHECKS, "Exercise 2", SCHOLAR_MATE];
    let p3 = page_text(solutions.iter().enumerate().map(|(k, t)| line(40.0 + 20.0 * k as f32, t)).collect());
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &d0, &[], &[]));
    b.add_page(&input(1, &p1, &d1, &[], &[]));
    b.add_page(&input(2, &p2, &d2, &[], &[]));
    b.add_page(&input(3, &p3, &[], &[], &[]));
    let doc = b.finish();
    assert_solved(&doc, &[3], &[(0, 0), (0, 1), (1, 0), (2, 0)]);
    let mut b = DocBuilder::new();
    for page in doc.pages.clone() {
        b.add_read_page(page);
    }
    assert_eq!(b.finish(), doc);
}

/// A workbook that numbers each chapter's exercises from 1 and prints all the solutions after
/// them: each solution is played from the exercise of its own chapter, found from the structure.
/// The two chapters set their positions the other way round, so a solution read from the other
/// chapter's exercise fails.
#[test]
fn solutions_after_every_chapter_link_to_their_own_chapters_exercises() {
    use WorkbookPage::{Exercises, Solutions};
    let chapters = |a: &'static str, b: &'static str| [Exercises(Some(a), [SCHOLAR, ROOK]), Exercises(Some(b), [ROOK, SCHOLAR])];
    // The label gives the chapter (`Ex. 2–1`); the solutions are printed last chapter first.
    let [c1, c2] = chapters("Chapter 1", "Chapter 2");
    let doc = workbook(&[c1, c2, Solutions(&["#Ex. 2–1", ROOK_CHECKS, "#Ex. 2–2", SCHOLAR_MATE, "#Ex. 1–1", SCHOLAR_MATE, "#Ex. 1–2", ROOK_CHECKS])]);
    assert_solved(&doc, &[2], &[(1, 0), (1, 1), (0, 0), (0, 1)]);
    // Each chapter's solutions under a heading that numbers it (in another language, or in
    // Roman numerals), last chapter first.
    let [c1, c2] = chapters("CAPÍTULO 1", "Capítulo 2 – Garfos");
    let doc = workbook(&[
        c1,
        c2,
        Solutions(&[
            "#Solutions",
            "#Solutions to Chapter II",
            "Exercise 1",
            ROOK_CHECKS,
            "Exercise 2",
            SCHOLAR_MATE,
            "#Chapter 1",
            "Exercise 1",
            SCHOLAR_MATE,
            "Exercise 2",
            ROOK_CHECKS,
        ]),
    ]);
    assert_solved(&doc, &[2], &[(1, 0), (1, 1), (0, 0), (0, 1)]);
    // Under a heading that names the chapter: its title, repeated.
    let [c1, c2] = chapters("Pins", "Forks");
    let doc = workbook(&[
        c1,
        c2,
        Solutions(&["#Solutions", "#Forks", "Exercise 1", ROOK_CHECKS, "Exercise 2", SCHOLAR_MATE, "#Pins", "Exercise 1", SCHOLAR_MATE]),
    ]);
    assert_solved(&doc, &[2], &[(1, 0), (1, 1), (0, 0)]);
    // In the chapters' order, with no heading to tell them apart: the solutions number again
    // for each chapter.
    let doc = workbook(&[
        Exercises(None, [SCHOLAR, ROOK]),
        Exercises(None, [ROOK, SCHOLAR]),
        Solutions(&["#Solutions", "Exercise 1", SCHOLAR_MATE, "Exercise 2", ROOK_CHECKS, "Exercise 1", ROOK_CHECKS, "Exercise 2", SCHOLAR_MATE]),
    ]);
    assert_solved(&doc, &[2], &[(0, 0), (0, 1), (1, 0), (1, 1)]);
}

/// Solutions printed after each chapter's own exercises still link to them, with or without
/// the chapter in their labels.
#[test]
fn solutions_after_their_own_chapter_link_to_it() {
    use WorkbookPage::{Exercises, Solutions};
    for labels in [["Exercise 1", "Exercise 2", "Exercise 1", "Exercise 2"], ["Ex. 1–1", "Ex. 1–2", "Ex. 2–1", "Ex. 2–2"]] {
        let doc = workbook(&[
            Exercises(Some("Chapter 1"), [SCHOLAR, ROOK]),
            Solutions(&[labels[0], SCHOLAR_MATE, labels[1], ROOK_CHECKS]),
            Exercises(Some("Chapter 2"), [ROOK, SCHOLAR]),
            Solutions(&[labels[2], ROOK_CHECKS, labels[3], SCHOLAR_MATE]),
        ]);
        assert_solved(&doc, &[1, 3], &[(0, 0), (0, 1), (2, 0), (2, 1)]);
    }
}

#[test]
fn chapter_headings() {
    use crate::doc::build::{chapter_number, heading_keys};
    use crate::doc::games::Key;
    for (text, want) in [
        ("Chapter 6", Some(6)),
        ("CAPÍTULO 7", Some(7)),
        ("Solutions to Chapter IV", Some(4)),
        ("Soluções do capítulo 12.", Some(12)),
        ("Kapitel XL: Endspiele", Some(40)),
        ("Chapter", None),
        ("Chapter one", None),
        ("Chapter 0", None),
        ("Chapter 1234", None),
        ("Chapter IIII", None),
        ("The chapter on pins", None),
        ("6 Pins", None),
    ] {
        assert_eq!(chapter_number(text), want, "{text}");
    }
    assert_eq!(heading_keys("Capítulo 2 – Garfos"), [Key::Chapter(2), Key::Title("capítulo 2 garfos".to_owned())]);
    assert!(heading_keys("Ex. 6–12").is_empty(), "a solution's label");
    assert!(heading_keys(&"Long ".repeat(40)).iter().all(|k| !matches!(k, Key::Title(_))));
}

/// A heading that names no puzzle still ends the game and lets go of the diagram waiting.
#[test]
fn a_heading_after_a_diagram_still_lets_it_go() {
    let rook = "8/8/4k3/8/8/4K3/r7/7R w - - 0 1";
    let p0 = page_text(vec![line(215.0, "Chapter 7"), line(240.0, "1.Rh6+ Kd5")]);
    let hints = [BlockHint { kind: HintKind::Heading { level: 1 }, rect: user_box(30.0, 210.0, 300.0, 230.0) }];
    let doc = build_page(&input(0, &p0, &[reading(0, 60.0, rook, true, false)], &hints, &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s != MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
}

/// A book's page number under a diagram at the foot of the page is not its caption: a bare
/// number alone at the head or foot of the page, as far from the page's index as the page
/// numbers of the pages before it, is the page's number. Another bare number there still numbers
/// the diagram, and so does that number with a line below it, or the page's number on a book's
/// first page read, with none before it.
#[test]
fn a_page_number_under_a_diagram_does_not_number_it() {
    let numbers = |doc: &ChessDoc| -> Vec<Option<u32>> {
        doc.pages.iter().flat_map(|p| p.blocks.iter()).filter_map(|b| if let Block::Diagram(d) = b { Some(d.puzzle) } else { None }).collect()
    };
    let p0 = page_text(vec![line(100.0, "Some prose."), line(780.0, "36")]);
    let at_foot = |n: &str| page_text(vec![line(100.0, "More prose."), line(780.0, n)]);
    let diagram = [reading(0, 620.0, SCHOLAR, true, false)];
    let not_at_foot = page_text(vec![line(100.0, "More prose."), line(780.0, "37"), line(795.0, "A note.")]);
    for (p1, want) in [(at_foot("37"), None), (at_foot("52"), Some(52)), (not_at_foot, Some(37))] {
        let mut b = DocBuilder::new();
        b.add_page(&input(0, &p0, &[], &[], &[]));
        b.add_page(&input(1, &p1, &diagram, &[], &[]));
        assert_eq!(numbers(&b.finish()), [want], "{:?}", p1.lines.len());
    }
    let p1 = at_foot("37");
    assert_eq!(numbers(&build_page(&input(1, &p1, &diagram, &[], &[]))), [Some(37)]);
}

/// A caption under the diagram gives its number too; one with no number gives none.
#[test]
fn a_caption_below_gives_the_puzzle_number() {
    let text = page_text(vec![line(215.0, "No. 7 White to play"), line(420.0, "A quiet position.")]);
    let diagrams = [reading(0, 60.0, SCHOLAR, true, false), reading(1, 260.0, SCHOLAR, true, false)];
    let doc = build_page(&input(0, &text, &diagrams, &[], &[]));
    let numbers: Vec<Option<u32>> =
        doc.pages[0].blocks.iter().filter_map(|b| if let Block::Diagram(d) = b { Some(d.puzzle) } else { None }).collect();
    assert_eq!(numbers, [Some(7), None]);
}

/// On a page read by OCR, castling that lost a zero is the one that can be played.
#[test]
fn castling_that_lost_a_zero_is_the_one_that_plays() {
    let text = "1.d4 d5 2.Nc3 Nc6 3.Bf4 Bf5 4.Qd2 Qd7 5.O-O e6 6.e3";
    let (_, statuses) = read_line(text, true);
    assert!(statuses.iter().all(|s| *s == MoveStatus::Valid), "{statuses:?}");
    let (_, statuses) = read_line(text, false);
    assert_eq!(statuses[8], MoveStatus::Illegal);
}

/// The puzzle number each diagram of a page took.
fn puzzles(lines: Vec<ChessLine>, tops: &[f32]) -> Vec<Option<u32>> {
    let text = page_text(lines);
    let diagrams: Vec<BoardReading> = tops.iter().enumerate().map(|(k, y)| reading(k, *y, SCHOLAR, true, false)).collect();
    let doc = build_page(&input(0, &text, &diagrams, &[], &[]));
    doc.pages[0].blocks.iter().filter_map(|b| if let Block::Diagram(d) = b { Some(d.puzzle) } else { None }).collect()
}

/// `Exercise 22`, the players and the event under it, stands nearer the diagram over it, which has
/// its own label; it goes to the one under it. The year that ends the event is no number.
#[test]
fn a_label_over_the_players_names_the_diagram_below_them() {
    let header = |y: f32, label: &str| [line(y, label), line(y + 12.0, "Shankland – Munuz"), line(y + 24.0, "Miami"), line(y + 36.0, "2009")];
    let lines = || header(12.0, "Exercise 21").into_iter().chain(header(212.0, "Exercise 22")).collect::<Vec<_>>();
    assert_eq!(puzzles(lines(), &[60.0, 265.0]), [Some(21), Some(22)]);
    assert_eq!(puzzles(vec![line(36.0, "Miami"), line(48.0, "2009")], &[60.0]), [None], "a year");
    assert_eq!(puzzles(vec![line(48.0, "2009")], &[60.0]), [Some(2009)], "a number alone");
    let long = [line(8.0, "Exercise 40"), line(24.0, "Andrey Sokolov"), line(40.0, "Anatoly Karpov"), line(56.0, "Linares 1987")];
    assert_eq!(puzzles(long.to_vec(), &[82.0]), [Some(40)], "four lines over the diagram");
}

/// The diagram without a caption between 21 and 23 is 22, unless 22 is printed elsewhere.
#[test]
fn a_diagram_between_two_numbers_takes_the_one_left_out() {
    let lines = |last: &str| vec![line(45.0, "Exercise 21"), line(445.0, last)];
    assert_eq!(puzzles(lines("Exercise 23"), &[60.0, 260.0, 460.0]), [Some(21), Some(22), Some(23)]);
    assert_eq!(puzzles(lines("Exercise 24"), &[60.0, 260.0, 460.0]), [Some(21), None, Some(24)]);
    let mut printed = lines("Exercise 23");
    printed.push(line(700.0, "Exercise 22"));
    assert_eq!(puzzles(printed, &[60.0, 260.0, 460.0]), [Some(21), None, Some(23)]);
}

/// A label that ends its column, the players and the event under it, names the diagram at the head
/// of the next column; in the last column, the next page's.
#[test]
fn a_label_at_the_foot_of_a_column_names_the_next_columns_diagram() {
    let header =
        |x: f32, y: f32, label: &str| [line_at(x, y, label), line_at(x, y + 14.0, "Carlsen – Morozevich"), line_at(x, y + 28.0, "Morelia 2007")];
    let page = |lines: Vec<ChessLine>| {
        let text = page_text(lines);
        let mut right = reading(1, 60.0, SCHOLAR, true, false);
        right.bbox_user = user_box(330.0, 60.0, 480.0, 210.0);
        let doc = build_page(&input(0, &text, &[reading(0, 100.0, SCHOLAR, true, false), right], &[], &[]));
        let numbers: Vec<Option<u32>> =
            doc.pages[0].blocks.iter().filter_map(|b| if let Block::Diagram(d) = b { Some(d.puzzle) } else { None }).collect();
        numbers
    };
    let left = || header(40.0, 50.0, "Exercise 3").into_iter().chain([line(330.0, "You can see the answer here")]);
    let lines: Vec<ChessLine> = left().chain(header(40.0, 600.0, "Exercise 4")).collect();
    assert_eq!(page(lines), [Some(3), Some(4)]);
    // Text after the label, or over the diagram: it is not its caption.
    let lines = left().chain([line(600.0, "Exercise 4"), line(614.0, "was hard for many.")]).collect();
    assert_eq!(page(lines), [Some(3), None]);
    let lines = left().chain(header(40.0, 600.0, "Exercise 4")).chain([line_at(330.0, 30.0, "Here White won.")]).collect();
    assert_eq!(page(lines), [Some(3), None]);
}

/// A label at the page's foot, far under its last diagram, is the next page's.
#[test]
fn a_label_far_under_the_last_diagram_is_the_next_pages() {
    let last = |gap: f32| {
        let bottom = 60.0 + 150.0;
        puzzles(vec![line(bottom + gap, "Exercise 2"), line(780.0, "16")], &[60.0])
    };
    assert_eq!(last(10.0), [Some(2)]);
    assert_eq!(last(45.0), [Some(1)], "before exercise 2");
}

#[test]
fn node_references_follow_the_canonical_order() {
    // The variation is read before the main move it is an alternative to is written: nodes are
    // reordered when the game closes, and the inlines must still point at their own moves.
    let text = page_text(vec![line(230.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5 . Instead 1...c5 2.Nf3 d6")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    for m in doc.pages[0].blocks.iter().flat_map(|b| b.inlines()).filter_map(|i| if let Inline::Move(m) = i { Some(m) } else { None }) {
        let r = m.game.unwrap();
        assert_eq!(doc.games[r.game].score.nodes[r.node].fen, *m.fen.as_ref().unwrap());
    }
    assert_eq!(doc.games[0].score.canonical_order(), (0..doc.games[0].score.nodes.len()).collect::<Vec<_>>());
}

#[test]
fn diagrams_interleave_by_column_and_keep_their_numbers() {
    // Two columns: left text at x 40, right column diagrams at x 320.
    let mut d0 = reading(0, 60.0, SCHOLAR, true, false);
    d0.bbox_user = user_box(320.0, 40.0, 470.0, 190.0);
    let mut d1 = reading(1, 60.0, SCHOLAR, true, false);
    d1.bbox_user = user_box(320.0, 400.0, 550.0, 550.0);
    let text = page_text(vec![
        line_at(40.0, 40.0, "left column one"),
        line_at(40.0, 400.0, "left column two"),
        line_at(320.0, 200.0, "under diagram one"),
        line_at(320.0, 560.0, "under diagram two"),
    ]);
    let doc = build_page(&input(0, &text, &[d0, d1], &[], &[]));
    assert_eq!(kinds(&doc.pages[0]), vec!["P:left column one", "P:left column two", "D0", "P:under diagram one", "D1", "P:under diagram two"]);
    // A diagram no line comes after goes last.
    let text = page_text(vec![line(20.0, "only text above")]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, SCHOLAR, true, false)], &[], &[]));
    assert_eq!(kinds(&doc.pages[0]), vec!["P:only text above", "D0"]);
}

/// A two-column scan (Pinski): the left column's first row is cut at a word gap into two pieces,
/// the second right of the board below, which is narrower than its column. That piece is in the
/// board's column and above it: the board comes after both pieces, not between them.
#[test]
fn a_piece_of_a_row_beside_a_narrow_board_is_read_before_it() {
    let mut d0 = reading(0, 60.0, SCHOLAR, true, false);
    d0.bbox_user = user_box(60.0, 80.0, 180.0, 200.0);
    let mut lines = vec![line_at(40.0, 40.0, "first piece"), line_at(185.0, 40.0, "second")];
    for (k, y) in [60.0, 220.0, 240.0, 260.0].into_iter().enumerate() {
        lines.push(line_at(40.0, y, &format!("left column line {k} with more words")));
    }
    for (k, y) in [40.0, 60.0, 220.0, 240.0, 260.0].into_iter().enumerate() {
        lines.push(line_at(320.0, y, &format!("right column line {k}")));
    }
    let doc = build_page(&input(0, &page_text(lines.clone()), &[d0.clone()], &[], &[]));
    let cut = kinds(&doc.pages[0]);
    let at = |s: &str| cut.iter().position(|k| k.contains(s)).unwrap_or_else(|| panic!("{s} in {cut:?}"));
    assert!(at("second") < at("D0"), "{cut:?}");
    assert!(at("left column line 0") < at("D0") && at("D0") < at("left column line 1"), "{cut:?}");
    // Text beside the board, level with its top, with nothing of its row over the board, is the
    // board's text on the same page with columns: read after it.
    lines.retain(|l| l.rect.y0 != 40.0 || l.rect.x0 > 300.0);
    lines.push(line_at(185.0, 85.0, "beside"));
    let doc = build_page(&input(0, &page_text(lines), &[d0], &[], &[]));
    let beside = kinds(&doc.pages[0]);
    let at = |s: &str| beside.iter().position(|k| k.contains(s)).unwrap_or_else(|| panic!("{s} in {beside:?}"));
    assert!(at("D0") < at("beside"), "{beside:?}");
}

/// Chess Tactics' solutions: the board on the left, its solution beside it on the right, on a
/// page with no gutter. A short line right of the board, level with its top, is the board's text
/// and is read after it.
#[test]
fn a_solution_beside_its_board_is_read_after_it() {
    let mut d0 = reading(0, 60.0, SCHOLAR, true, false);
    d0.bbox_user = user_box(40.0, 60.0, 180.0, 200.0);
    let text = page_text(vec![line_at(40.0, 40.0, "Exercise solution"), line_at(200.0, 60.0, "Solution")]);
    let doc = build_page(&input(0, &text, &[d0], &[], &[]));
    assert_eq!(kinds(&doc.pages[0]), vec!["P:Exercise solution", "D0", "P:Solution"]);
}

/// Chess Tactics' page: the label and the board on the left, the solutions on the right, no
/// gutter. The text at the top right, well above the board, ends the previous solution and is
/// read before the board; the solution starting level with the label, just above the board, is
/// the board's and is read after it.
#[test]
fn text_well_above_a_board_beside_it_is_read_before_it() {
    let mut d0 = reading(0, 60.0, SCHOLAR, true, false);
    d0.bbox_user = user_box(40.0, 200.0, 140.0, 300.0);
    let text = page_text(vec![
        line_at(160.0, 60.0, "Previous"),
        line_at(40.0, 175.0, "Label"),
        line_at(160.0, 175.0, "Solution"),
        line_at(160.0, 230.0, "More"),
    ]);
    let doc = build_page(&input(0, &text, &[d0], &[], &[]));
    assert_eq!(kinds(&doc.pages[0]), vec!["P:Previous", "P:Label", "D0", "P:Solution", "P:More"]);
}

/// Two boards stacked in the left column, no gutter, a line right of them between the two: the
/// board above it is in another column, so it does not count as the line's own board; the line
/// is read after the first board and before the second, as it lies (Codex's case).
#[test]
fn a_line_between_two_stacked_boards_beside_them_is_read_between() {
    let board = |k: usize, top: f32| {
        let mut d = reading(k, 60.0, SCHOLAR, true, false);
        d.bbox_user = user_box(40.0, top, 140.0, top + 100.0);
        d
    };
    let text = page_text(vec![line_at(160.0, 250.0, "Between")]);
    let doc = build_page(&input(0, &text, &[board(0, 100.0), board(1, 300.0)], &[], &[]));
    assert_eq!(kinds(&doc.pages[0]), vec!["D0", "P:Between", "D1"]);
}

/// A Workbook's exercise page: four boards in a 2 × 2 grid, found column by column (top left,
/// bottom left, top right, bottom right; the blocks keep that order), a question under the
/// top-right board, and too few lines for a gutter. The question, right of the bottom-left board
/// and well above it, is under the top-right board in its own column: it is read after that
/// board, not before the bottom-left one.
#[test]
fn a_question_under_a_board_in_a_grid_waits_for_it() {
    let board = |k: usize, x: f32, top: f32| {
        let mut d = reading(k, 60.0, SCHOLAR, true, false);
        d.bbox_user = user_box(x, top, x + 180.0, top + 180.0);
        d
    };
    let boards = [board(0, 60.0, 60.0), board(1, 60.0, 340.0), board(2, 300.0, 60.0), board(3, 300.0, 340.0)];
    let text = page_text(vec![line_at(300.0, 260.0, "Question for the top right")]);
    let doc = build_page(&input(0, &text, &boards, &[], &[]));
    assert_eq!(kinds(&doc.pages[0]), vec!["D0", "D1", "D2", "P:Question for the top right", "D3"]);
}

/// A diagram centred on the page goes before a short line below it, even one that lies entirely
/// to its left (Fischer pt-BR p.47: `19 … ♗xd5` under a centred diagram).
#[test]
fn a_centred_diagram_goes_before_a_short_line_below_it() {
    let mut d0 = reading(0, 100.0, SCHOLAR, true, false);
    d0.bbox_user = user_box(200.0, 100.0, 400.0, 250.0);
    let text = page_text(vec![line(60.0, "text above the diagram"), line(270.0, "short"), line(290.0, "and on")]);
    let doc = build_page(&input(0, &text, &[d0], &[], &[]));
    assert_eq!(kinds(&doc.pages[0]), vec!["P:text above the diagram", "D0", "P:short and on"]);
}

/// On a two-column page, a diagram in the right column still goes after a left-column line below
/// it: the left column is read first.
#[test]
fn a_diagram_in_the_right_column_waits_for_the_left_one() {
    let mut d0 = reading(0, 100.0, SCHOLAR, true, false);
    d0.bbox_user = user_box(330.0, 100.0, 480.0, 250.0);
    let mut lines = Vec::new();
    for k in 0..6 {
        lines.push(line_at(30.0, 100.0 + 40.0 * k as f32, &format!("Left {k}, a fairly long line.")));
    }
    for k in 0..3 {
        lines.push(line_at(330.0, 270.0 + 40.0 * k as f32, &format!("Right {k}, a fairly long line.")));
    }
    let refs: Vec<&ChessLine> = lines.iter().collect();
    assert!(crate::doc::build::columns(&refs, 600.0).gutters().first().copied().is_some(), "two columns");
    let doc = build_page(&input(0, &page_text(lines), &[d0], &[], &[]));
    let kinds = kinds(&doc.pages[0]);
    let at = kinds.iter().position(|k| k == "D0").unwrap();
    assert!(kinds[..at].iter().any(|k| k.contains("Left 5")), "{kinds:?}");
    assert!(kinds[at + 1..].iter().all(|k| k.contains("Right")), "{kinds:?}");
}

/// A page with no gutter: a diagram set wholly on the right half of the page, and a short line
/// below it wholly on the left half (a move at the margin under a diagram set to the right). The
/// page is read top down, so the diagram comes before the line. On a page of short lines, which
/// may be two columns too short for a gutter, the line still comes first
/// (`diagrams_interleave_by_column_and_keep_their_numbers`).
#[test]
fn a_diagram_on_one_side_of_a_one_column_page_goes_before_a_line_below_it() {
    let mut d0 = reading(0, 100.0, SCHOLAR, true, false);
    d0.bbox_user = user_box(330.0, 100.0, 480.0, 250.0);
    let above = "A line of text set across the whole page, as the body is";
    let text = page_text(vec![line(40.0, above), line(60.0, above), line(270.0, "short"), line(290.0, "and on")]);
    let doc = build_page(&input(0, &text, &[d0.clone()], &[], &[]));
    assert_eq!(kinds(&doc.pages[0]), vec![format!("P:{above} {above}"), "D0".into(), "P:short and on".into()]);
    // The game goes on from the diagram, not from before it.
    let text = page_text(vec![line(40.0, above), line(60.0, "White to play, a line across the page here."), line(270.0, "3.Qh5 Nf6 4.Qxf7#")]);
    let doc = build_page(&input(0, &text, &[d0], &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
}

/// Two boards side by side on a page with no gutter, a caption under the left one: the right
/// board does not jump before the left board's caption, which is under a board in its own column.
#[test]
fn a_caption_under_the_left_board_of_a_row_is_read_before_the_right_board() {
    let board = |k: usize, x: f32| {
        let mut d = reading(k, 60.0, SCHOLAR, true, false);
        d.bbox_user = user_box(x, 60.0, x + 180.0, 240.0);
        d
    };
    let text = page_text(vec![line_at(60.0, 250.0, "Left caption"), line_at(330.0, 250.0, "Right caption")]);
    let doc = build_page(&input(0, &text, &[board(0, 60.0), board(1, 330.0)], &[], &[]));
    assert_eq!(kinds(&doc.pages[0]), vec!["D0", "P:Left caption", "D1", "P:Right caption"]);
}

#[test]
fn text_reviews_go_to_the_word_they_cover() {
    let text = page_text(vec![line(100.0, "1.e4 e5 2.Nf3")]);
    let span = text.lines[0].spans[2].rect; // e5
    let flag = ReviewFlag::TextRepaired { from: "e8".into(), to: "e5".into(), why: "legality".into(), confidence: 0.92 };
    let reviews = vec![
        TextReview { rect: span, flag: flag.clone() },
        TextReview { rect: ViewRect::new(500.0, 700.0, 510.0, 710.0), flag: ReviewFlag::SideAssumed },
    ];
    let doc = build_page(&input(0, &text, &[], &[], &reviews));
    let e5 = &doc.pages[0].blocks[0].inlines()[1];
    assert_eq!(e5.review(), &[flag]);
    assert_eq!(doc.pages[0].review, vec![ReviewFlag::SideAssumed]);
}

#[test]
fn a_poor_layer_and_unknown_fonts_are_page_flags() {
    let mut text = page_text(vec![line(100.0, "words")]);
    text.quality = TextQuality::Poor { reason: crate::chess_text::PoorReason::UnresolvedChessCodes { glyphs: 4 } };
    text.unknown_chess_fonts = vec!["ChessAlpha".into()];
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    assert_eq!(doc.pages[0].text_layer, TextLayer::Poor);
    assert_eq!(doc.pages[0].review[0], ReviewFlag::UnknownChessFont { font: "ChessAlpha".into() });
    assert!(matches!(&doc.pages[0].review[1], ReviewFlag::PoorTextLayer { .. }));
}

#[test]
fn deep_brackets_and_long_comments_are_bounded() {
    let deep = format!("1.e4 e5 {} 2.Nf3 {}", "( ".repeat(500), ") ".repeat(500));
    let long = format!("1.e4 {}", "word ".repeat(14_000));
    let text = page_text(vec![line(100.0, &deep), line(112.0, &long)]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    for g in &doc.games {
        assert!(g.score.nodes.iter().all(|n| n.comment.len() <= games::MAX_COMMENT_BYTES));
    }
    assert!(doc.games.iter().any(|g| g.flags.iter().any(|f| f.flag == ReviewFlag::CommentTruncated)));
    let scores: Vec<GameScore> = doc.games.iter().map(|g| g.score.clone()).collect();
    pgn::tests::assert_reads_back(&scores, &doc.pgn());
    // Text held after a diagram has the comments' cap (plan A9-L2): kept up to it, and said.
    let long = format!("{} 3.Qh5 Nf6", "word ".repeat(14_000));
    let doc = build_page(&input(0, &page_text(vec![line(230.0, &long)]), &[reading(0, 60.0, SCHOLAR, true, false)], &[], &[]));
    let [game] = doc.games.as_slice() else { panic!("{} games", doc.games.len()) };
    assert!(game.score.comment.len() <= games::MAX_COMMENT_BYTES && game.score.comment.len() > games::MAX_COMMENT_BYTES - 10);
    assert!(game.flags.iter().any(|f| f.flag == ReviewFlag::CommentTruncated), "{:?}", game.flags);
    assert_eq!(game.score.mainline().len(), 2);
}

/// Tokens a generated page is made of.
const VOCAB: &[&str] = &[
    "1.e4",
    "e5",
    "2.Nf3",
    "Nc6",
    "3.Bb5",
    "a6",
    "1...c5",
    "d6",
    "Nf6",
    "O-O",
    "Qxf7#",
    "4.Bd7",
    "(",
    ")",
    "[",
    "]",
    "!",
    "±",
    "1-0",
    "½-½",
    "and",
    "then",
    "12.Kh9",
    "e8=Q",
    "Kd7",
    "1.",
    "2...",
    "www.x.org",
    "Rd8+",
    "Bxe5",
    // Plan A9-Q3b (A7-11): the walker's other rules. Separators and labels between sibling
    // variations, a lone ellipsis before Black's move, the main line in bold (`*`), a figurine, a
    // caption that names the move a diagram shows, an exercise's label.
    ";",
    "a)",
    "b)",
    "(c)",
    "B2)",
    "…",
    "...",
    "*12.Nf3",
    "*Nc6",
    "*e4",
    "♘f3",
    "♞c6",
    "Position after 3...a6",
    "Exercise 4",
    "1:0",
];

fn arb_line() -> impl Strategy<Value = (f32, f32, Vec<usize>)> {
    (0.0f32..600.0, -50.0f32..900.0, proptest::collection::vec(0..VOCAB.len(), 0..30))
}

fn arb_diagram() -> impl Strategy<Value = (usize, f32, f32, bool, bool, u8)> {
    (0usize..3, -100.0f32..900.0, 0.0f32..600.0, any::<bool>(), any::<bool>(), 0u8..4)
}

const FENS: &[&str] =
    &[SCHOLAR, "8/8/4k3/8/8/4K3/r7/7R w - - 0 1", "8/8/8/8/8/8/8/8 w - - 0 1", "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"];

/// The moves of a game as a tree, depth first: each move's SAN, `(` and `)` around each
/// variation. Comments are left out.
fn tree(score: &GameScore) -> String {
    fn walk(score: &GameScore, at: Option<usize>, out: &mut String) {
        let children = score.children(at);
        let Some((&first, rest)) = children.split_first() else { return };
        out.push_str(&score.nodes[first].san);
        out.push(' ');
        for &v in rest {
            out.push_str("( ");
            out.push_str(&score.nodes[v].san);
            out.push(' ');
            walk(score, Some(v), out);
            out.push_str(") ");
        }
        walk(score, Some(first), out);
    }
    let mut out = String::new();
    walk(score, None, &mut out);
    out
}

/// `moves` (indices into each position's legal moves) played from `game`, numbered as books do:
/// every move with its number (`3.Bb5`, `3...a6`). The moves played are left in `game`.
fn numbered_line(game: &mut pdfcraft_chess::game::Game, picks: &[usize]) -> Vec<String> {
    let mut out = Vec::new();
    for &pick in picks {
        let legal = game.legal_moves();
        let Some(san) = legal.get(pick % legal.len().max(1)).cloned() else { break };
        let Some(fen) = game.fen_at(game.current()) else { break };
        let number = fen.fullmove_number();
        let white = fen.side() != Some(pdfcraft_chess::placement::Color::Black);
        let text = if white { format!("{number}.{san}") } else { format!("{number}...{san}") };
        if game.play_san(&san).is_err() {
            break;
        }
        out.push(text);
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Plan A9-Q3b (A7-11): sibling variations written with separators inside one bracket
    /// (`(a) 3.Bc4 Bc5 b) 3.d4 exd4)`, `(3.Bc4 Bc5 (b) 3.d4 exd4)`, `(3.Bc4 Bc5; 3.d4 exd4)`) are
    /// read as the same tree as when each has its own brackets (`(3.Bc4 Bc5) (3.d4 exd4)`): the
    /// walker's `separators` rule, on random legal lines. (Brackets stand apart, as the test pages
    /// write them.)
    #[test]
    fn separated_variations_read_as_bracketed_ones(
        main in proptest::collection::vec(0usize..64, 4..10),
        first in proptest::collection::vec(0usize..64, 1..4),
        second in proptest::collection::vec(0usize..64, 1..4),
        at in 1usize..4,
        kind in 0usize..3,
    ) {
        use pdfcraft_chess::game::Game;
        let at = at.min(main.len() - 1);
        let mut game = Game::standard();
        let main_moves = numbered_line(&mut game, &main);
        prop_assume!(main_moves.len() > at);
        // The variations replace main move `at`: from the position before it.
        let line_from = |picks: &[usize]| {
            let mut g = Game::standard();
            for m in main_moves.iter().take(at) {
                let san = m.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
                g.play_san(san).unwrap();
            }
            numbered_line(&mut g, picks)
        };
        let (v1, v2) = (line_from(&first), line_from(&second));
        prop_assume!(!v1.is_empty() && !v2.is_empty() && v1[0] != v2[0] && v1[0] != main_moves[at] && v2[0] != main_moves[at]);
        let head = main_moves[..=at].join(" ");
        let tail = main_moves[at + 1..].join(" ");
        let (v1, v2) = (v1.join(" "), v2.join(" "));
        let bracketed = format!("{head} ( {v1} ) ( {v2} ) {tail}");
        let separated = match kind {
            0 => format!("{head} ( a) {v1} b) {v2} ) {tail}"),
            1 => format!("{head} ( {v1} (b) {v2} ) {tail}"),
            _ => format!("{head} ( {v1} ; {v2} ) {tail}"),
        };
        let read = |text: &str| {
            let text = page_text(vec![line(230.0, text)]);
            build_page(&input(0, &text, &[], &[], &[]))
        };
        let (want, got) = (read(&bracketed), read(&separated));
        prop_assume!(moves(&want.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid) && want.games.len() == 1);
        prop_assert_eq!(got.games.len(), 1, "{}", separated);
        prop_assert_eq!(tree(&got.games[0].score), tree(&want.games[0].score), "{} / {}", separated, bracketed);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn arbitrary_pages_never_panic_and_their_games_round_trip(
        lines in proptest::collection::vec(arb_line(), 0..12),
        diagrams in proptest::collection::vec(arb_diagram(), 0..4),
        hint in proptest::option::of((-100.0f32..700.0, -100.0f32..900.0)),
        pages in 1u32..3,
        ocr in any::<bool>(),
    ) {
        let text = page_text(lines.iter().map(|(x, y, toks)| {
            let words: Vec<&str> = toks.iter().map(|&t| VOCAB[t]).collect();
            line_at(*x, *y, &words.join(" "))
        }).collect());
        let readings: Vec<BoardReading> = diagrams.iter().enumerate().map(|(i, (f, top, x, accepted, assumed, kind))| {
            let mut r = reading(i, *top, FENS[*f % FENS.len()], *accepted, *assumed);
            r.bbox_user = user_box(*x, *top, *x + 150.0, *top + 150.0);
            match kind {
                0 => r.outcome = Err(Unreadable::BadGeometry),
                1 => r.bbox_user = PageRect { x0: f32::NAN, y0: 0.0, x1: f32::INFINITY, y1: 1.0 },
                _ => {}
            }
            r
        }).collect();
        let hints: Vec<BlockHint> = hint.iter().map(|(x, y)| BlockHint { kind: HintKind::Heading { level: 2 }, rect: user_box(*x, *y, *x + 200.0, *y + 30.0) }).collect();
        let mut b = DocBuilder::new();
        for p in 0..pages {
            // A page read by OCR turns on the walker's misread-file repair.
            b.add_page(&PageInput { ocr, ..input(p, &text, &readings, &hints, &[]) });
        }
        let doc = b.finish();
        // Every diagram, in order, exactly once per page.
        for page in &doc.pages {
            let numbers: Vec<usize> = page.blocks.iter().filter_map(|b| if let Block::Diagram(d) = b { Some(d.number) } else { None }).collect();
            prop_assert_eq!(numbers, (0..readings.len()).collect::<Vec<_>>());
            for m in page.blocks.iter().flat_map(|b| b.inlines()).filter_map(|i| if let Inline::Move(m) = i { Some(m) } else { None }) {
                if let Some(r) = m.game {
                    let node = doc.games.get(r.game).and_then(|g| g.score.nodes.get(r.node));
                    prop_assert_eq!(node.map(|n| &n.fen), m.fen.as_ref());
                }
            }
        }
        let json = doc.to_json().unwrap();
        prop_assert_eq!(ChessDoc::from_json(&json).unwrap(), doc.clone());
        let scores: Vec<GameScore> = doc.games.iter().map(|g| g.score.clone()).collect();
        pgn::tests::assert_reads_back(&scores, &doc.pgn());
    }

    #[test]
    fn columns_are_capped_and_their_order_keeps_every_line(
        lines in proptest::collection::vec((-50.0f32..2050.0, -50.0f32..900.0, 1usize..60), 0..80),
        width in prop_oneof![Just(600.0f32), Just(2000.0f32), Just(f32::NAN), Just(0.0f32)],
    ) {
        let lines: Vec<ChessLine> = lines.iter().map(|(x, y, n)| line_at(*x, *y, &"w".repeat(*n))).collect();
        let refs: Vec<&ChessLine> = lines.iter().collect();
        let columns = crate::doc::build::columns(&refs, width);
        let gutters = columns.gutters();
        prop_assert!(gutters.len() < crate::doc::build::MAX_COLUMNS);
        prop_assert!(gutters.windows(2).all(|w| w[0] < w[1]), "{:?}", gutters);
        let order = crate::doc::build::column_order(&refs, &columns);
        let mut got: Vec<*const ChessLine> = order.iter().map(|l| std::ptr::from_ref::<ChessLine>(l)).collect();
        let mut want: Vec<*const ChessLine> = refs.iter().map(|l| std::ptr::from_ref::<ChessLine>(l)).collect();
        got.sort();
        want.sort();
        prop_assert_eq!(got, want);
    }

    #[test]
    fn hostile_json_never_panics(text in "\\PC{0,300}") {
        if let Ok(doc) = ChessDoc::from_json(&text) {
            let _ = doc.pgn();
        }
    }
}

#[test]
fn a_hostile_doc_writes_pgn_without_panicking() {
    let json = r#"{"format":1,"pages":[],"games":[{"origin":{"kind":"initial"},"trusted":true,"page":0,
        "score":{"roster":{"event":"?","site":"?","date":"?","round":"?","white":"?","black":"?"},
        "start_fen":"not a fen","nodes":[{"san":"e4 }{","ply":4294967295,"fen":"x","parent":5,"children":[0,0,9]}],
        "roots":[0,3],"result":"*"}}]}"#;
    let doc = ChessDoc::from_json(json).unwrap();
    // No game can start there: left out of the PGN, and said (plan A9-F4).
    assert_eq!(doc.pgn(), "");
    let made = pgn::write_report(doc.games.iter().map(|g| &g.score), pdfcraft_chess::pgn_style::PgnStyle::FULL);
    assert_eq!(made.warnings.iter().map(|w| (w.game, w.warning.kind)).collect::<Vec<_>>(), [(0, pdfcraft_chess::game::PgnWarningKind::GameLeftOut)]);
    // With a start, the move that is no move is left out, and said.
    let json = json.replace("\"start_fen\":\"not a fen\"", "\"start_fen\":null");
    let doc = ChessDoc::from_json(&json).unwrap();
    let made = pgn::write_report(doc.games.iter().map(|g| &g.score), pdfcraft_chess::pgn_style::PgnStyle::FULL);
    assert!(made.pgn.ends_with("\n\n*\n"), "{}", made.pgn);
    assert_eq!(made.warnings.iter().map(|w| w.warning.kind).collect::<Vec<_>>(), [pdfcraft_chess::game::PgnWarningKind::MovesLeftOut]);
}

/// A game in long algebraic replays like any other.
#[test]
fn a_long_algebraic_game_replays() {
    let text = page_text(vec![line(100.0, "1.e2-e4 e7-e5 2.Ng1-f3 Nb8-c6 3.Bf1-b5 a7-a6 4.Bb5:c6 d7:c6")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    let got = moves(&doc.pages[0]);
    assert_eq!(got.len(), 8, "{got:?}");
    assert!(got.iter().all(|(_, s)| *s == MoveStatus::Valid), "{got:?}");
    let pgn = doc.pgn();
    assert!(pgn.contains("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Bxc6 dxc6"), "written back in short algebraic: {pgn}");
}

/// A two-column page whose lines come interleaved (the layout reads across): each column's game
/// replays in its own order.
#[test]
fn a_two_column_page_is_read_column_by_column() {
    let left = ["The open game in this column.", "1.e4 e5 2.Nf3 Nc6 a classical start", "3.Bb5 a6 and White keeps the bishop."];
    let right = ["The closed game in this column.", "1.d4 d5 2.c4 e6 is the Queen's Gambit", "3.Nc3 Nf6 and Black develops calmly."];
    let mut lines = Vec::new();
    for (k, (l, r)) in left.iter().zip(&right).enumerate() {
        let y = 100.0 + 20.0 * k as f32;
        lines.push(line_at(30.0, y, l));
        lines.push(line_at(320.0, y, r));
    }
    let doc = build_page(&input(0, &page_text(lines), &[], &[], &[]));
    use MoveStatus::*;
    let got = moves(&doc.pages[0]);
    assert_eq!(
        got.iter().map(|(m, _)| m.as_str()).collect::<Vec<_>>(),
        ["1.e4", "e5", "2.Nf3", "Nc6", "3.Bb5", "a6", "1.d4", "d5", "2.c4", "e6", "3.Nc3", "Nf6"],
        "left column first, then the right"
    );
    assert!(got.iter().all(|(_, s)| *s == Valid), "{got:?}");
    assert_eq!(doc.games.len(), 2);
}

/// A page with one column keeps its order, whatever the line widths; full-width lines cut the
/// columns into bands read in turn.
/// A two-column page whose right column holds a game score's table (`2 f4 ef`, cut at its wide
/// gaps into narrow pieces) beside its prose: the pieces bring the column's average width down,
/// but its prose lines still make it a column.
#[test]
fn a_column_with_a_score_table_is_still_a_column() {
    let prose = "the text runs on in its column here";
    let mut lines = Vec::new();
    for k in 0..8 {
        lines.push(line_at(30.0, 100.0 + 20.0 * k as f32, prose));
    }
    for k in 0..5 {
        lines.push(line_at(330.0, 100.0 + 20.0 * k as f32, prose));
    }
    for k in 0..6 {
        let y = 200.0 + 20.0 * k as f32;
        lines.push(line_at(330.0, y, &format!("{}.", k + 2)));
        lines.push(line_at(380.0, y, "f4"));
        lines.push(line_at(460.0, y, "ef"));
    }
    let refs: Vec<&ChessLine> = lines.iter().collect();
    let x = crate::doc::build::columns(&refs, 600.0).gutters().first().copied().expect("a gutter between the columns");
    assert!((290.0..330.0).contains(&x), "{x}");
    let order = crate::doc::build::column_order(&refs, &crate::doc::build::columns(&refs, 600.0));
    assert!(order[..8].iter().all(|l| l.rect.x0 < 100.0), "the left column first");
}

#[test]
fn columns_need_a_real_gutter_and_full_width_lines_cut_bands() {
    let one = [line_at(30.0, 100.0, "1.e4 e5 2.Nf3 Nc6"), line_at(30.0, 120.0, "3.Bb5 a6 4.Ba4 Nf6"), line_at(30.0, 140.0, "5.O-O Be7")];
    let refs: Vec<&ChessLine> = one.iter().collect();
    assert!(crate::doc::build::columns(&refs, 600.0).gutters().first().copied().is_none(), "one column, all on the left");
    // Band 1: two columns; a full-width line; band 2: two columns.
    let rows = [
        (100.0, "Left one, a fairly long line.", "Right one, a fairly long line."),
        (120.0, "Left two, a fairly long line.", "Right two, a fairly long line."),
        (140.0, "Left three, a fairly long line.", "Right three, a fairly long line."),
    ];
    let mut lines = Vec::new();
    for (y, l, r) in rows {
        lines.push(line_at(30.0, y, l));
        lines.push(line_at(320.0, y, r));
    }
    lines.push(line_at(30.0, 170.0, "A heading set across the whole page, from one margin to the other one"));
    for (y, l, r) in rows {
        lines.push(line_at(30.0, y + 100.0, &l.replace("one", "four").replace("two", "five").replace("three", "six")));
        lines.push(line_at(320.0, y + 100.0, &r.replace("one", "four").replace("two", "five").replace("three", "six")));
    }
    let refs: Vec<&ChessLine> = lines.iter().collect();
    let order: Vec<String> = crate::doc::build::column_order(&refs, &crate::doc::build::columns(&refs, 600.0))
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| {
                    if let ChessRun::Text(t) = &s.run {
                        t.split(' ').next().unwrap_or("").to_owned() + &t.split(' ').nth(1).unwrap_or("").replace(',', "")
                    } else {
                        String::new()
                    }
                })
                .collect()
        })
        .collect();
    assert_eq!(
        order,
        [
            "Leftone",
            "Lefttwo",
            "Leftthree",
            "Rightone",
            "Righttwo",
            "Rightthree",
            "Aheading",
            "Leftfour",
            "Leftfive",
            "Leftsix",
            "Rightfour",
            "Rightfive",
            "Rightsix"
        ]
    );
}

/// The first word of each line, for checking an order.
fn first_words(lines: &[&ChessLine]) -> Vec<String> {
    lines
        .iter()
        .map(|l| match l.spans.first().map(|s| &s.run) {
            Some(ChessRun::Text(t)) => t.split(' ').next().unwrap_or("").to_owned(),
            Some(ChessRun::MoveNumber { number, .. }) => format!("{number}."),
            _ => String::new(),
        })
        .collect()
}

/// A three-column page whose lines come interleaved (the layout reads across): each column is
/// read down in turn, left to right, and each column's game replays in its own order.
#[test]
fn a_three_column_page_is_read_column_by_column() {
    let cols = [
        ["The open game here.", "1.e4 e5 2.Nf3 Nc6", "3.Bb5 a6 and so on."],
        ["The closed game here.", "1.d4 d5 2.c4 e6", "3.Nc3 Nf6 is calm."],
        ["The flank game here.", "1.c4 e5 2.Nc3 Nf6", "3.g3 d5 is sharp."],
    ];
    let mut lines = Vec::new();
    for row in 0..3 {
        for (c, col) in cols.iter().enumerate() {
            lines.push(line_at(30.0 + 190.0 * c as f32, 100.0 + 20.0 * row as f32, col[row]));
        }
    }
    let refs: Vec<&ChessLine> = lines.iter().collect();
    let columns = crate::doc::build::columns(&refs, 600.0);
    assert_eq!(columns.gutters().len(), 2, "{columns:?}");
    let doc = build_page(&input(0, &page_text(lines), &[], &[], &[]));
    use MoveStatus::*;
    let got = moves(&doc.pages[0]);
    assert_eq!(
        got.iter().map(|(m, _)| m.as_str()).collect::<Vec<_>>(),
        ["1.e4", "e5", "2.Nf3", "Nc6", "3.Bb5", "a6", "1.d4", "d5", "2.c4", "e6", "3.Nc3", "Nf6", "1.c4", "e5", "2.Nc3", "Nf6", "3.g3", "d5"],
        "left column first, then the middle, then the right"
    );
    assert!(got.iter().all(|(_, s)| *s == Valid), "{got:?}");
    assert_eq!(doc.games.len(), 3);
}

/// On a three-column page, a line across the whole page cuts every column into bands, and a line
/// across the two right columns only cuts those two: the left column reads on past it.
#[test]
fn lines_across_some_of_three_columns_cut_only_those_into_bands() {
    let mut lines = Vec::new();
    for (k, y) in [100.0, 120.0, 140.0, 200.0, 220.0, 240.0].into_iter().enumerate() {
        lines.push(line_at(30.0, y, &format!("L{k} in the left column")));
        lines.push(line_at(220.0, y, &format!("M{k} in the mid column")));
        lines.push(line_at(410.0, y, &format!("R{k} in the right col")));
    }
    // Across the middle and right columns, between their two bands.
    lines.push(line_at(220.0, 170.0, "Across the middle and the right columns here"));
    // Across the whole page, under everything.
    lines.push(line_at(30.0, 300.0, "Across the whole page from one margin to the other margin of it"));
    for (k, y) in [320.0, 340.0, 360.0].into_iter().enumerate() {
        lines.push(line_at(30.0, y, &format!("l{k} in the left column")));
        lines.push(line_at(220.0, y, &format!("m{k} in the mid column")));
        lines.push(line_at(410.0, y, &format!("r{k} in the right col")));
    }
    let refs: Vec<&ChessLine> = lines.iter().collect();
    let columns = crate::doc::build::columns(&refs, 600.0);
    assert_eq!(columns.gutters().len(), 2, "{columns:?}");
    let order = first_words(&crate::doc::build::column_order(&refs, &columns));
    assert_eq!(
        order,
        [
            "L0", "L1", "L2", "L3", "L4", "L5", "M0", "M1", "M2", "R0", "R1", "R2", "Across", "M3", "M4", "M5", "R3", "R4", "R5", "Across", "l0",
            "l1", "l2", "m0", "m1", "m2", "r0", "r1", "r2"
        ]
    );
}

/// A diagram in the middle column of three goes after the left column's lines below it and before
/// the middle column's lines under it; the right column's lines come after.
#[test]
fn a_diagram_in_the_middle_of_three_columns_waits_for_the_left_one() {
    let mut d0 = reading(0, 100.0, SCHOLAR, true, false);
    d0.bbox_user = user_box(220.0, 100.0, 370.0, 250.0);
    let mut lines = Vec::new();
    for k in 0..8 {
        let y = 100.0 + 25.0 * k as f32;
        lines.push(line_at(30.0, y, &format!("Left {k}, a line in it.")));
        lines.push(line_at(410.0, y, &format!("Right {k}, a line in it.")));
    }
    for k in 0..3 {
        lines.push(line_at(220.0, 270.0 + 25.0 * k as f32, &format!("Mid {k}, a line in it.")));
    }
    let doc = build_page(&input(0, &page_text(lines), &[d0], &[], &[]));
    let kinds = kinds(&doc.pages[0]);
    let at = |s: &str| kinds.iter().position(|k| k.contains(s)).unwrap_or_else(|| panic!("{s} in {kinds:?}"));
    assert!(at("Left 7") < at("D0") && at("D0") < at("Mid 0") && at("Mid 2") < at("Right 0"), "{kinds:?}");
}

/// The coordinates printed around a diagram are left out; the same letters elsewhere stay.
#[test]
fn a_diagrams_printed_coordinates_are_not_text() {
    let text = page_text(vec![
        line_at(40.0, 212.0, "a b c d e f g h"),
        line_at(28.0, 62.0, "8"),
        line(230.0, "3.Qh5 Nf6 4.Qxf7#"),
        line_at(300.0, 600.0, "a b c"),
    ]);
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, SCHOLAR, true, false)], &[], &[]));
    let k = kinds(&doc.pages[0]);
    assert_eq!(k, ["D0", "P:3.Qh5 Nf6 4.Qxf7#", "P:a b c"], "{k:?}");
}

/// A diagram with White to move whose text first gives the alternative to Black's move before it
/// (Catastrophes & Tactics: `A dreadful blunder.`, then `the correct way: 7...d3`, then the bold
/// game `8.Nxe4 fxe4`). That move is Black's and cannot be played from the diagram, but its
/// number still says which White move comes next: the bold line is played from the diagram.
#[test]
fn a_move_before_the_diagram_numbers_the_moves_after_it() {
    let text = page_text(vec![line(230.0, "Better was 2...Nf6 3.d3 Bc5 with equality."), line(250.0, "*3.Qh5 *Nf6"), line(270.0, "*4.Qxf7#")]);
    let diagrams = [reading(0, 60.0, SCHOLAR, true, false)];
    let doc = build_page(&input(0, &text, &diagrams, &[], &[]));
    let statuses: Vec<MoveStatus> = moves(&doc.pages[0]).into_iter().map(|(_, s)| s).collect();
    assert_eq!(statuses[0], MoveStatus::Illegal);
    assert!(statuses[3..].iter().all(|s| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    assert_eq!(mainline(&doc), ["Qh5", "Nf6", "Qxf7#"]);
    assert_eq!(doc.games[0].score.start_fen.as_deref(), Some("r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/8/PPPP1PPP/RNBQK1NR w KQkq - 2 3"));
}

/// A bracket between two small letters is part of a word: an OCR's broken `o` (`m(nre` for
/// `move`) opens no variation, a broken `e` (`ourc)d`) closes none, and `move(s)` is a word.
/// (Fails with the rule off: Pinski 2005's stray brackets put a variation's moves on the main
/// line.)
#[test]
fn a_bracket_inside_a_word_is_no_variation() {
    let pgn = |t: &str| {
        let text = page_text(vec![line(230.0, t)]);
        let doc = build_page(&PageInput { ocr: true, ..input(0, &text, &[], &[], &[]) });
        assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{t}: {:?}", moves(&doc.pages[0]));
        assert!(doc.games[0].flags.is_empty(), "{t}: {:?}", doc.games[0].flags);
        pgn::write_game(&doc.games[0].score).split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let got = pgn("1.e4 e5 2.Nf3 Nc6 3.Bc4 a simple m(nre with no plan. 3...Bc5 4.c3");
    assert!(got.contains("3. Bc4 {a simple m(nre with no plan.} 3... Bc5 4. c3"), "{got}");
    let got = pgn("1.e4 e5 2.Nf3 ( 2.Bc4 Nf6 3.d3 with ourc)d bishops 3...Bc5 ) 2...Nc6 3.Bb5");
    assert!(got.contains("2. Nf3 (2. Bc4 Nf6 3. d3 {with ourc)d bishops} 3... Bc5) 2... Nc6 3. Bb5"), "{got}");
    let got = pgn("1.e4 e5 2.Nf3 the best move(s) here 2...Nc6 3.Bb5");
    assert!(got.contains("2. Nf3 {the best move(s) here} 2... Nc6 3. Bb5"), "{got}");
    // Pinski's case: a stray bracket left open made the labels below separators inside it.
    let got = pgn("1.e4 e5 2.Nf3 Nc6 3.Bc4 a m(nre. Instead: a) 3.Bb5 a6 b) 3.d4 exd4 4.Nxd4");
    assert!(got.contains("3. Bc4 {a m(nre. Instead: a)} (3. Bb5 a6 {b)}) (3. d4 exd4 4. Nxd4)"), "{got}");
    // A variation's bracket after a word is one.
    let got = pgn("1.e4 e5 2.Nf3 better ( 2.Bc4 Nf6 ) 2...Nc6");
    assert!(got.contains("2. Nf3 {better} (2. Bc4 Nf6) 2... Nc6"), "{got}");
}

/// Plan A9-L5 (A2-10): a move whose word the reader read again from a misreading (`6.Rel`) has the
/// reader's flag saying so, with what was printed, kept by every walk.
#[test]
fn a_move_read_again_is_flagged_with_what_was_printed() {
    // The reader read `6.Rel` as the move `Re1` (`chess_text`): here `Nc6`, printed `Nc0`.
    let mut text = page_text(vec![line(230.0, "1.e4 e5 2.Nf3 Nc6")]);
    for span in &mut text.lines[0].spans {
        if let ChessRun::Move { text: printed, repaired, .. } = &mut span.run
            && printed == "Nc6"
        {
            *repaired = Some(("Nc0".into(), "Nc6".into()));
        }
    }
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    let flagged: Vec<(String, Vec<ReviewFlag>)> = doc.pages[0]
        .blocks
        .iter()
        .flat_map(|b| b.inlines())
        .filter_map(|i| if let Inline::Move(m) = i { Some((m.text.clone(), m.review.clone())) } else { None })
        .filter(|(_, r)| !r.is_empty())
        .collect();
    let repaired = |from: &str, to: &str| ReviewFlag::TextRepaired {
        from: from.into(),
        to: to.into(),
        why: crate::doc::build::OLD_LAYER_REPAIR.into(),
        confidence: pdfcraft_chess::repair::CONFIDENCE_ONE_SWAP,
    };
    assert_eq!(flagged, [("Nc6".to_owned(), vec![repaired("Nc0", "Nc6")])]);
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid));
    // Walked again, the flag stays: it is the reading's.
    let again = walk(&doc.pages, WalkRules::BOOK);
    assert_eq!(again.pages, doc.pages);
}

/// Plan A9-L5 (R6-02): a move played whose printed marks the position does not bear out is
/// flagged (`2.Nxf3`, taking nothing; `3.Bb5+`, no check), and a mark left out is not; such a move
/// is weak evidence for a diagram: a first move that fits the diagram before it only with a wrong
/// capture mark, and another diagram nearby cleanly, starts from that one.
#[test]
fn printed_marks_the_position_does_not_bear_out_are_flagged() {
    let text = page_text(vec![line(230.0, "1.e4 e5 2.Nxf3 Nc6 3.Bb5+ a6 4.Ba4")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    let flags: Vec<(String, Vec<ReviewFlag>)> = doc.pages[0]
        .blocks
        .iter()
        .flat_map(|b| b.inlines())
        .filter_map(|i| if let Inline::Move(m) = i { Some((m.text.clone(), m.review.clone())) } else { None })
        .filter(|(_, r)| !r.is_empty())
        .collect();
    let mismatch = |text: &str, capture, check| ReviewFlag::NotationMismatch { text: text.into(), capture, check, mate: false };
    assert_eq!(flags, [("Nxf3".to_owned(), vec![mismatch("2.Nxf3", true, false)]), ("Bb5+".to_owned(), vec![mismatch("3.Bb5+", false, true)])]);
    // `1.Kxd2` takes on d2 in the first diagram and nothing in the second, just before it.
    let pawn = "4k3/8/8/8/8/8/3p4/4K3 w - - 0 1";
    let bare = "4k3/8/8/8/8/8/8/4K3 w - - 0 1";
    let diagrams = [reading(0, 60.0, pawn, true, false), reading(1, 220.0, bare, true, false)];
    let doc = build_page(&input(0, &page_text(vec![line(380.0, "1.Kxd2 Ke7")]), &diagrams, &[], &[]));
    let [game] = doc.games.as_slice() else { panic!("{} games", doc.games.len()) };
    assert_eq!(game.origin, GameOrigin::Diagram { page: 0, diagram: 0, accepted: true });
    assert!(game.flags.iter().any(|f| f.flag == ReviewFlag::DiagramMatchedByMove));
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid));
}

/// On a page read by OCR, an illegal move that one misread file letter explains is played as that
/// reading, and the move says so (a scan loses the bar of an `e`: `cxd4` for `exd4`), and so does
/// its printed check, which the move does not give (plan A9-L5); a text layer's move stays
/// illegal, and so does one whose reading two moves fit.
#[test]
fn a_misread_file_letter_is_read_again_on_a_page_read_by_ocr() {
    fn played(doc: &ChessDoc) -> Vec<&MoveInline> {
        doc.pages
            .iter()
            .flat_map(|p| &p.blocks)
            .flat_map(|b| b.inlines())
            .filter_map(|i| if let Inline::Move(m) = i { Some(m) } else { None })
            .collect()
    }
    let text = page_text(vec![line(230.0, "1.e4 e5 2.d4 cxd4+ 3.Qxd4 Nc6 4.Qe3")]);
    let read = |ocr: bool| build_page(&PageInput { ocr, ..input(0, &text, &[], &[], &[]) });
    let doc = read(true);
    assert!(moves(&doc.pages[0]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    assert_eq!(mainline(&doc), ["e4", "e5", "d4", "exd4", "Qxd4", "Nc6", "Qe3"]);
    let flags: Vec<(&str, &ReviewFlag)> = played(&doc).into_iter().flat_map(|m| m.review.iter().map(|f| (m.san.as_str(), f))).collect();
    assert!(
        matches!(flags.as_slice(), [("exd4", ReviewFlag::TextRepaired { from, to, .. }), ("exd4", ReviewFlag::NotationMismatch { check: true, capture: false, .. })] if from == "cxd4+" && to == "exd4"),
        "{flags:?}"
    );
    assert!(doc.pages[0].ocr);
    // Judged again from its JSON, the move keeps its reading and its flag.
    let mut builder = DocBuilder::new();
    for page in doc.pages.clone() {
        builder.add_read_page(page);
    }
    assert_eq!(builder.finish(), doc);
    // The book's own text layer printed what it meant.
    let layer = read(false);
    let statuses: Vec<MoveStatus> = moves(&layer.pages[0]).into_iter().map(|(_, s)| s).collect();
    assert_eq!(statuses[3], MoveStatus::Illegal);
    assert!(played(&layer).iter().all(|m| m.review.is_empty()));
    // `Ne4` is the only reading, but both knights reach e4.
    let text = page_text(vec![line(230.0, "1.Nc3 a6 2.Nf3 a5 3.Ng5 a4 4.Nc4")]);
    let doc = build_page(&PageInput { ocr: true, ..input(0, &text, &[], &[], &[]) });
    assert_eq!(moves(&doc.pages[0]).last().map(|(_, s)| *s), Some(MoveStatus::Illegal));
    // Black's queens on e7 and c1: `Qee5` and `Qcc5` are both legal readings of `Qce5`.
    let text = page_text(vec![line(230.0, "40...Qce5")]);
    let diagrams = [reading(0, 60.0, "5br1/3kqpp1/1p6/1b1P3p/1P1P3P/5N1R/5K2/r1q4R b - - 4 40", true, false)];
    let doc = build_page(&PageInput { ocr: true, ..input(0, &text, &diagrams, &[], &[]) });
    assert_eq!(moves(&doc.pages[0]), [("40...Qce5".to_owned(), MoveStatus::Illegal)]);
}

/// Plan A9-T2a (R3-09): one address for a move. It finds the move it names, and the alignment
/// with the book's PGN writes it as it always wrote its own (`{"page", "block", "inline"}`).
#[test]
fn a_moves_address_finds_it_and_is_written_as_before() {
    let text = page_text(vec![line(40.0, "White to play."), line(230.0, "1.e4 e5 2.Nf3")]);
    let doc = build_page(&input(3, &text, &[], &[], &[]));
    let (b, i) = doc.pages[0]
        .blocks
        .iter()
        .enumerate()
        .find_map(|(b, block)| block.inlines().iter().position(|x| matches!(x, Inline::Move(m) if m.text == "e5")).map(|i| (b, i)))
        .unwrap();
    let at = MoveAt::new(3, b, i);
    assert_eq!(at.find(&doc).map(|m| m.text.as_str()), Some("e5"));
    assert_eq!(MoveAt { page: 2, ..at }.find(&doc), None, "another page");
    assert_eq!(MoveAt::new(3, b, usize::MAX).find(&doc), None, "a place no page holds");
    let link = reference::MoveLink { at: MoveAt::new(3, 1, 2), kind: reference::LinkKind::Confirmed, node: None };
    let json = serde_json::to_string(&link).unwrap();
    assert!(json.starts_with(r#"{"at":{"page":3,"block":1,"inline":2},"#), "{json}");
    assert_eq!(serde_json::from_str::<reference::MoveLink>(&json).unwrap(), link);
}

/// Plan A9-T2a (R3-08): one rule says a page as the book numbers it.
#[test]
fn a_page_is_said_by_its_printed_label_else_its_number() {
    let labels: Vec<String> = ["i", " ", "3", " 13 \n"].map(String::from).to_vec();
    let said = |p: u32| (PageLabel::of(&labels, p).printed, PageLabel::of(&labels, p).to_string());
    assert_eq!(said(0), (Some("i".to_owned()), "i".to_owned()));
    assert_eq!(said(1), (None, "2".to_owned()), "a blank label is none");
    assert_eq!(said(2), (None, "3".to_owned()), "a page's own number is no printed label");
    assert_eq!(said(3), (Some("13".to_owned()), "13".to_owned()));
    assert_eq!(said(4), (None, "5".to_owned()), "past the labels");
    assert_eq!(PageLabel::new(None, u32::MAX).to_string(), "4294967296");
}

/// Plan A9-L0a (R3-01): Black pawn e5, White pawn d4. `1...cxd4` read by OCR is played as `exd4`
/// (a c read for an e), flagged `cxd4→exd4`.
const R3_F1: &str = "4k3/8/8/4p3/3P4/8/8/4K3 b - - 0 1";
/// The same diagram corrected: the pawn is on c5, and `1...cxd4` as printed is legal.
const R3_F2: &str = "4k3/8/8/2p5/3P4/8/8/4K3 b - - 0 1";
/// Neither `cxd4` nor `exd4` is legal.
const R3_F3: &str = "4k3/8/2p1p3/8/3P4/8/8/4K3 b - - 0 1";

/// Each move of `doc`: its text, its SAN, its status and its flags.
fn walked(doc: &ChessDoc) -> Vec<(String, String, MoveStatus, Vec<ReviewFlag>)> {
    doc.pages
        .iter()
        .flat_map(|p| &p.blocks)
        .flat_map(|b| b.inlines())
        .filter_map(|i| if let Inline::Move(m) = i { Some((m.text.clone(), m.san.clone(), m.status, m.review.clone())) } else { None })
        .collect()
}

/// Plan A9-L0a (R3-01): a page walked again after its diagram's position changed (a correction,
/// the book's PGN) is what a new reading of it gives. The walk wrote over the reading (the SAN it
/// repaired, its flags beside the reader's), so walking again started from the last walk: under
/// F2 `cxd4` came back valid with two false flags (`cxd4→exd4`, `cxd4→cxd4`), and under F3 the SAN
/// stayed the `exd4` F1 had repaired.
#[test]
fn a_page_walked_again_after_its_diagram_changed_is_a_new_reading() {
    let text = page_text(vec![line(230.0, "1...cxd4 2.Ke2")]);
    let read = |fen: &str| {
        let diagrams = [reading(0, 60.0, fen, true, false)];
        build_page(&PageInput { ocr: true, ..input(0, &text, &diagrams, &[], &[]) })
    };
    let first = read(R3_F1);
    let flags: Vec<ReviewFlag> = walked(&first).first().map(|m| m.3.clone()).unwrap_or_default();
    assert!(
        matches!(flags.as_slice(), [ReviewFlag::TextRepaired { from, to, .. }] if from == "1...cxd4" && to == "1...exd4"),
        "under F1 the reader's c is played as an e: {flags:?}"
    );
    for fen in [R3_F2, R3_F3] {
        let mut page = first.pages[0].clone();
        for block in &mut page.blocks {
            if let Block::Diagram(d) = block {
                d.reading.as_mut().unwrap().fen = fen.to_owned();
            }
        }
        let again = walk(&[page], WalkRules::BOOK);
        assert_eq!(walked(&again), walked(&read(fen)), "walked again under {fen}");
        assert_eq!(again.games, read(fen).games, "under {fen}");
    }
}

/// Plan A9-L0a: the reading is kept beside the walk's part. A move's SAN as read and the reader's
/// flags are in the JSON, and a document written before they were (no `san_read`) walks again as
/// it did: from its SAN and its flags.
#[test]
fn the_reading_is_kept_and_an_older_document_walks_as_before() {
    let text = page_text(vec![line(230.0, "1...cxd4 2.Ke2")]);
    let diagrams = [reading(0, 60.0, R3_F1, true, false)];
    let doc = build_page(&PageInput { ocr: true, ..input(0, &text, &diagrams, &[], &[]) });
    let Some(Inline::Move(m)) = doc.pages[0].blocks.iter().flat_map(|b| b.inlines()).find(|i| matches!(i, Inline::Move(_))) else { panic!("a move") };
    assert_eq!((m.san_read.as_str(), m.san.as_str(), m.read_review.len(), m.review.len()), ("cxd4", "exd4", 0, 1));
    let json = doc.to_json().unwrap();
    assert!(json.contains(r#""san_read":"cxd4""#), "{json}");
    // Written before L0a: no reading apart.
    let mut old: serde_json::Value = serde_json::from_str(&json).unwrap();
    fn strip(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(map) => {
                map.remove("san_read");
                map.remove("read_review");
                map.values_mut().for_each(strip);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut old);
    let old = ChessDoc::from_json(&old.to_string()).unwrap();
    let again = walk(&old.pages, WalkRules::BOOK);
    assert_eq!(walked(&again), walked(&doc), "walked from its SAN `exd4` and its flag, as before");
    assert_eq!(READER_VERSION, 17, "a caption under the file letters says the side");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Plan A9-L0a: walking a document again from its reading gives it back, games and all.
    #[test]
    fn walking_a_document_again_gives_it_back(
        lines in proptest::collection::vec(arb_line(), 0..10),
        diagrams in proptest::collection::vec(arb_diagram(), 0..3),
        pages in 1u32..3,
        ocr in any::<bool>(),
    ) {
        let text = page_text(lines.iter().map(|(x, y, toks)| {
            let words: Vec<&str> = toks.iter().map(|&t| VOCAB[t]).collect();
            line_at(*x, *y, &words.join(" "))
        }).collect());
        let readings: Vec<BoardReading> = diagrams.iter().enumerate().map(|(i, (f, top, x, accepted, assumed, kind))| {
            let mut r = reading(i, *top, FENS[*f % FENS.len()], *accepted, *assumed);
            r.bbox_user = user_box(*x, *top, *x + 150.0, *top + 150.0);
            if *kind == 0 {
                r.outcome = Err(Unreadable::BadGeometry);
            }
            r
        }).collect();
        let mut b = DocBuilder::new();
        for p in 0..pages {
            b.add_page(&PageInput { ocr, ..input(p, &text, &readings, &[], &[]) });
        }
        let doc = b.finish();
        let again = walk(&doc.pages, WalkRules::BOOK);
        prop_assert_eq!(&again, &doc);
        prop_assert_eq!(walk(&again.pages, WalkRules::BOOK), doc);
    }
}

/// Plan A9-L7 (A2-07): a document holds 20,000 games (it held 4,096: the Polgár would have lost
/// about 1,200 solutions, unsaid). Past them no game starts, and the first page that loses one
/// says so, once; the moves stay in the text, unchecked.
#[test]
fn past_the_most_games_a_page_says_so() {
    // 10 games a line, 80 lines a page: 800 games a page, 26 pages.
    let row = "1.e4 e5 1-0 ".repeat(10);
    let text = page_text((0..80).map(|i| line(5.0 + i as f32 * 9.8, &row)).collect());
    let mut b = DocBuilder::new();
    for p in 0..26u32 {
        b.add_page(&input(p, &text, &[], &[], &[]));
    }
    let doc = b.finish();
    assert_eq!(doc.games.len(), games::MAX_GAMES);
    let flagged: Vec<u32> = doc
        .pages
        .iter()
        .filter(|p| p.review.iter().any(|f| matches!(f, ReviewFlag::TooManyGames { max } if *max == games::MAX_GAMES)))
        .map(|p| p.index)
        .collect();
    assert_eq!(flagged, [25], "the page where the 20,001st game would start");
    assert!(moves(&doc.pages[25]).iter().any(|(_, s)| *s == MoveStatus::Unchecked));
    assert!(moves(&doc.pages[24]).iter().all(|(_, s)| *s == MoveStatus::Valid));
}

/// Plan A9-L7 (A2-12): a label in capitals, numbered or not (`A)`, `B2.1)`), separates the lines
/// it numbers, as `a)` does; a `)` after it closed the variation it stood in. A variation with no
/// move goes back to the text in its own brackets (`[brackets]` was written `(brackets)`), and a
/// row of signs (`=====`) is a word, not three assessments.
#[test]
fn labels_in_capitals_brackets_and_rows_of_signs_read_as_printed() {
    let pgn = |t: &str| {
        let text = page_text(vec![line(230.0, t)]);
        let doc = build_page(&input(0, &text, &[], &[], &[]));
        pgn::write_game(&doc.games[0].score).split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let got = pgn("1.e4 e5 2.Nf3 Nc6 3.Bc4 Instead: A) 3.Bb5 a6 B) 3.d4 exd4 4.Nxd4");
    assert!(got.contains("3. Bc4 {Instead: A)} (3. Bb5 a6 {B)}) (3. d4 exd4 4. Nxd4)"), "{got}");
    let got = pgn("1.e4 e5 2.Nf3 Nc6 3.Bc4 Instead: B2.1) 3.Bb5 a6 B2.2) 3.d4 exd4 4.Nxd4");
    assert!(got.contains("3. Bc4 {Instead: B2.1)} (3. Bb5 a6 {B2.2)}) (3. d4 exd4 4. Nxd4)"), "{got}");
    // A capital label in brackets opens no variation, as `(a)` does not (Kotronias: `disposal:
    // (A)`, its `)` read as a label, left a variation open).
    let text = page_text(vec![line(230.0, "1.e4 e5 2.Nf3 White has: (A) 2...Nc6 3.Bb5 and (B2) 3.Bc4")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    assert_eq!(mainline(&doc), ["e4", "e5", "Nf3", "Nc6", "Bb5"], "{:?}", moves(&doc.pages[0]));
    let got = pgn::write_game(&doc.games[0].score).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(got.contains("2. Nf3 {White has: (A)} 2... Nc6 3. Bb5 {and (B2)} (3. Bc4)"), "{got}");
    // A word with a capital is no label: `Kasparov)` closes its variation.
    let got = pgn("1.e4 e5 2.Nf3 ( 2.Bc4 Nf6 as played by Kasparov) 2...Nc6");
    assert!(got.contains("(2. Bc4 Nf6 {as played by Kasparov}) 2... Nc6"), "{got}");
    let got = pgn("1.e4 e5 2.Nf3 [brackets], 2...Nc6");
    assert!(got.contains("{[brackets] ,}") || got.contains("{[brackets],}"), "{got}");
}

/// Plan A9-L7 (R6-07): a page in descriptive notation (`P-K4`, `N-KB3`) gave no game and said
/// nothing. It says so now (the notation is not converted: decision D27), and a page of algebraic
/// notation that quotes a descriptive move or two does not.
#[test]
fn a_page_in_descriptive_notation_says_so() {
    let text = page_text(vec![line(100.0, "1.P-K4 P-K4 2.N-KB3 N-QB3 3.B-N5 P-QR3 4.BxN QPxB")]);
    let doc = build_page(&input(0, &text, &[], &[], &[]));
    assert!(doc.games.is_empty());
    let flag = doc.pages[0].review.iter().find_map(|f| match f {
        ReviewFlag::DescriptiveNotation { words, examples } => Some((*words, examples.clone())),
        _ => None,
    });
    assert_eq!(flag, Some((8, vec!["P-K4".to_owned(), "P-K4".to_owned(), "N-KB3".to_owned()])));
    let spanish = page_text(vec![line(100.0, "1.P4R P4R 2.C3AR C3AD 3.A5C P3TD")]);
    assert!(build_page(&input(0, &spanish, &[], &[], &[])).pages[0].review.iter().any(|f| matches!(f, ReviewFlag::DescriptiveNotation { .. })));
    let algebraic = page_text(vec![line(100.0, "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6, the old P-K4 P-K4 N-KB3 N-QB3")]);
    assert!(!build_page(&input(0, &algebraic, &[], &[], &[])).pages[0].review.iter().any(|f| matches!(f, ReviewFlag::DescriptiveNotation { .. })));
}

/// Plan A9-G7b (A2-16): the pages a reading takes are a `PageSet`, in the book's order, each once,
/// and a game goes on only onto the next page read: pages 0 and 2 read without page 1 start page
/// 2 with no game open (its `2...Nc6` went on from page 0's `2.Nf3`).
#[test]
fn the_pages_read_are_in_order_once_and_no_game_crosses_a_gap() {
    assert_eq!(PageSet::new(&[2, 1, 2, 0], 3).unwrap().pages(), [0, 1, 2]);
    assert_eq!(PageSet::new(&[], 3).unwrap().pages(), [0, 1, 2]);
    assert!(PageSet::new(&[1, 3], 3).unwrap_err().contains("page 4 is out of range"));
    let p0 = page_text(vec![line(100.0, "1.e4 e5 2.Nf3")]);
    let p2 = page_text(vec![line(100.0, "2...Nc6 3.Bb5")]);
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &[], &[], &[]));
    b.add_page(&input(2, &p2, &[], &[], &[]));
    let doc = b.finish();
    assert!(moves(&doc.pages[1]).iter().all(|(_, s)| *s != MoveStatus::Valid), "{:?}", moves(&doc.pages[1]));
    // The same pages as neighbours: the game goes on.
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &p0, &[], &[], &[]));
    b.add_page(&input(1, &p2, &[], &[], &[]));
    let doc = b.finish();
    assert!(moves(&doc.pages[1]).iter().all(|(_, s)| *s == MoveStatus::Valid), "{:?}", moves(&doc.pages[1]));
}

/// Plan A9-L9 (A7-10): each rule of the walker on a few texts, pinned before the rules became
/// functions of their own and after: the games as trees (`game_tree`), and for a rule [`WalkRules`]
/// can turn off, that the text needs it (read without it, it gives another tree).
mod rules {
    use super::*;

    /// A game's moves as a tree: each move's SAN, `(` and `)` around each variation.
    fn game_tree(score: &GameScore) -> String {
        fn walk_tree(score: &GameScore, at: Option<usize>, out: &mut String) {
            let children = score.children(at);
            let Some((&first, rest)) = children.split_first() else { return };
            out.push_str(&score.nodes[first].san);
            out.push(' ');
            for &v in rest {
                out.push_str("( ");
                out.push_str(&score.nodes[v].san);
                out.push(' ');
                walk_tree(score, Some(v), out);
                out.push_str(") ");
            }
            walk_tree(score, Some(first), out);
        }
        let mut out = String::new();
        walk_tree(score, None, &mut out);
        out
    }

    /// The page's text walked with `rules`: each game as a tree, `|` between games.
    fn trees(lines: &[&str], rules: WalkRules) -> String {
        let text = page_text(lines.iter().enumerate().map(|(i, l)| line(100.0 + 20.0 * i as f32, l)).collect());
        let doc = build_page(&input(0, &text, &[], &[], &[]));
        let doc = walk(&doc.pages, rules);
        doc.games.iter().map(|g| game_tree(&g.score).trim().to_owned()).collect::<Vec<_>>().join(" | ")
    }

    /// Each text, walked with the book's rules, gives its tree; without `off`, another.
    fn pinned(off: Option<fn(&mut WalkRules)>, cases: &[(&[&str], &str)]) {
        pinned_with(WalkRules::BOOK, off, cases);
    }

    /// [`pinned`] with `base` for the book's rules.
    fn pinned_with(base: WalkRules, off: Option<fn(&mut WalkRules)>, cases: &[(&[&str], &str)]) {
        for (lines, want) in cases {
            assert_eq!(trees(lines, base), *want, "{lines:?}");
            if let Some(off) = off {
                let mut rules = base;
                off(&mut rules);
                assert_ne!(trees(lines, rules), *want, "the rule is not needed by {lines:?}");
            }
        }
    }

    #[test]
    fn a_move_in_prose_stays_in_the_comment() {
        pinned(
            Some(|r| r.prose_squares = false),
            &[
                (&["1.e4 e5 2.Nf3 and Black guards the pawn by moving the d-pawn to d6 or 2...Nc6 3.Bb5"], "e4 e5 Nf3 Nc6 Bb5"),
                (&["1.e4 e5 2.Nf3 Nc6 3.Bb5 a6 and the bishop goes back to a4 4.Ba4"], "e4 e5 Nf3 Nc6 Bb5 a6 Ba4"),
                (&["1.d4 d5 2.c4 e6 White would like to play on e4 3.Nc3 Nf6"], "d4 d5 c4 e6 Nc3 Nf6"),
            ],
        );
        // A whole book reads a piece's move after prose as a move (`WalkRules::BOOK`): fragments.
        pinned_with(
            WalkRules { prose_pieces: true, ..WalkRules::BOOK },
            Some(|r| r.prose_pieces = false),
            &[
                (&["1.e4 e5 2.Nf3 Nc6 and White threatens any Nxe5 at once 3.Bb5 a6"], "e4 e5 Nf3 Nc6 Bb5 a6"),
                (&["1.e4 e5 2.Nf3 Nc6 3.Bb5 a6 White can keep the Bc4 retreat in mind 4.Ba4 Nf6"], "e4 e5 Nf3 Nc6 Bb5 a6 Ba4 Nf6"),
                (&["1.d4 Nf6 2.c4 e6 3.Nc3 and Black can pin it with the Bb4 of the Nimzo 3...d5 4.cxd5"], "d4 Nf6 c4 e6 Nc3 d5 cxd5"),
            ],
        );
    }

    #[test]
    fn a_move_after_a_lone_ellipsis_is_blacks() {
        pinned(
            Some(|r| r.ellipsis = false),
            &[
                (&["1.e4 e5 2.Nf3 ( … d6 3.d4 ) 2...Nc6 3.Bb5"], "e4 e5 Nf3 Nc6 ( d6 d4 ) Bb5"),
                (&["1.d4 d5 2.c4 ( … e6 3.Nc3 ) 2...c6 3.Nf3"], "d4 d5 c4 c6 ( e6 Nc3 ) Nf3"),
                (&["1.e4 c5 2.Nf3 ( … Nc6 3.d4 ) 2...d6 3.d4"], "e4 c5 Nf3 d6 ( Nc6 d4 ) d4"),
            ],
        );
    }

    #[test]
    fn a_separator_starts_a_sibling_variation() {
        pinned(
            Some(|r| r.separators = false),
            &[
                (&["1.e4 e5 2.Nf3 ( 2.Nc3 Nf6 ; Bc4 Nc6 ) 2...Nc6 3.Bb5"], "e4 e5 Nf3 ( Nc3 Nf6 ) ( Bc4 Nc6 ) Nc6 Bb5"),
                (&["1.e4 e5 2.Nf3 ( a) 2.Nc3 Nf6 b) Bc4 Nc6 ) 2...Nc6 3.Bb5"], "e4 e5 Nf3 ( Nc3 Nf6 ) ( Bc4 Nc6 ) Nc6 Bb5"),
                (&["1.e4 e5 2.Nf3 ( 2.Nc3 Nf6 (b) Bc4 Nc6 ) 2...Nc6 3.Bb5"], "e4 e5 Nf3 ( Nc3 Nf6 ) ( Bc4 Nc6 ) Nc6 Bb5"),
            ],
        );
    }

    #[test]
    fn a_bold_move_goes_on_the_bold_line() {
        pinned(
            None,
            &[
                (&["*1.e4 *e5 *2.Nf3 *Nc6 Black can also play 2...d6 3.d4 *3.Bb5 *a6"], "e4 e5 Nf3 Nc6 ( d6 d4 ) Bb5 a6"),
                (&["*1.d4 *d5 *2.c4 2...dxc4 3.e3 b5 is risky *2...e6 *3.Nc3"], "d4 d5 c4 e6 ( dxc4 e3 b5 ) Nc3"),
                (&["*1.e4 *c5 2.Nc3 Nc6 3.g3 *2.Nf3 *d6"], "e4 c5 Nf3 ( Nc3 Nc6 g3 ) d6"),
            ],
        );
    }

    #[test]
    fn a_move_the_main_line_takes_goes_back_to_it() {
        pinned(
            None,
            &[
                (&["1.e4 e5 2.Nf3 Nc6 . Instead 2.Bc4 Nf6 is calmer. 3.Nxe5 Nxe5"], "e4 e5 Nf3 ( Bc4 Nf6 ) Nc6 Nxe5 Nxe5"),
                (
                    &["1.e4 e5 2.Nf3 Nc6! If 2...d6? 3.d4 Nd7 4.Bc4 c6 is passive. 3.Bb5 a6 4.Ba4 Nf6"],
                    "e4 e5 Nf3 Nc6 ( d6 d4 Nd7 Bc4 c6 ) Bb5 a6 Ba4 Nf6",
                ),
                (&["1.d4 d5 2.c4 e6 3.Nc3 . The exchange 3.cxd5 exd5 is quieter. 3...Nf6 4.Bg5"], "d4 d5 c4 e6 Nc3 ( cxd5 exd5 ) Nf6 Bg5"),
            ],
        );
    }

    #[test]
    fn a_bracket_after_a_move_can_hold_its_replies() {
        pinned(
            None,
            &[
                (&["1.e4 e5 2.Nf3 ( 2...Nc6 3.Bb5 ; 2...d6 3.d4 ) 2...Nf6 3.Nxe5"], "e4 e5 Nf3 Nf6 ( Nc6 Bb5 ) ( d6 d4 ) Nxe5"),
                (&["1.d4 ( 1...d5 2.c4 ) 1...Nf6 2.c4"], "d4 Nf6 ( d5 c4 ) c4"),
                (&["1.e4 c5 2.Nf3 ( 2...Nc6 3.d4 ) 2...d6 3.d4"], "e4 c5 Nf3 d6 ( Nc6 d4 ) d4"),
            ],
        );
    }

    #[test]
    fn a_numbered_move_outside_the_variation_closes_it() {
        let cases: [(&[&str], &str); 3] = [
            (&["1.e4 d5 ( 1...e5 2.Nf3 Nc6 2.exd5 Qxd5 3.Nc3"], "e4 d5 ( e5 Nf3 Nc6 ) exd5 Qxd5 Nc3"),
            (&["1.e4 c5 2.Nf3 d6 3.d4 cxd4 ( 3...Nf6 4.dxc5 4.Nxd4 Nf6"], "e4 c5 Nf3 d6 d4 cxd4 ( Nf6 dxc5 ) Nxd4 Nf6"),
            (&["1.e4 e5 2.Nf3 d6 3.d4 exd4 ( 3...Nd7 4.Bc4 c6 4.Nxd4 Nf6"], "e4 e5 Nf3 d6 d4 exd4 ( Nd7 Bc4 c6 ) Nxd4 Nf6"),
        ];
        pinned(None, &cases);
        // Without the rule the moves that follow still find the line, but nobody is told that a
        // bracket was lost.
        let said = |lines: &[&str], rules: WalkRules| {
            let text = page_text(lines.iter().map(|l| line(100.0, l)).collect());
            let doc = walk(&build_page(&input(0, &text, &[], &[], &[])).pages, rules);
            doc.games[0].flags.iter().any(|f| matches!(f.flag, ReviewFlag::ImpliedClose { .. }))
        };
        for (lines, _) in cases {
            assert!(said(lines, WalkRules::BOOK), "{lines:?}");
            assert!(!said(lines, WalkRules { implied_close: false, ..WalkRules::BOOK }), "{lines:?}");
        }
    }
}

#[test]
fn a_move_its_line_already_has_answers_the_move_before_the_alternative() {
    // The game's `10...Qf6` after an alternative that has the same reply, all in bold.
    let lines = [
        (20.0, "*1.e4 *e5 *2.Nf3 *Nc6 *3.Bc4 *Bc5 *4.c3 *Nf6 *5.d3 *d6 *6.O-O *O-O *7.Nbd2 *a6 *8.Bb3 *Ba7 *9.h3 *Nh5"),
        (34.0, "*10.Nc4"),
        (48.0, "An important point, as *10.Re1 *Qf6 *11.Nf1 (11.d4 exd4) *11...Qg6 *12.Nh4 *Qf6 *13.Nf3 equalises."),
        (62.0, "*10...Qf6"),
        (76.0, "*10...Nf4 *11.Bxf4 *exf4 *12.d4 is better for White."),
        (90.0, "*11.Ne3 *Nf4 *12.Nd5 *Nxd5 *13.exd5"),
    ];
    let doc = build_page(&input(0, &page_text(lines.iter().map(|(y, l)| line(*y, l)).collect()), &[], &[], &[]));
    assert!(moves(&doc.pages[0]).iter().all(|m| m.1 == MoveStatus::Valid), "{:?}", moves(&doc.pages[0]));
    let pgn = bare(&doc, 0);
    assert!(pgn.contains("9. h3 Nh5 10. Nc4 ("), "{pgn}");
    assert!(pgn.ends_with("11. Ne3 Nf4 12. Nd5 Nxd5 13. exd5 *"), "{pgn}");
    // `4.Bc4` answers `3...Nf6`, not the `3...Nd7` read after it, where its next move plays too.
    let lines =
        [(20.0, "1.e4 e5 2.Nf3 Nc6"), (34.0, "2...d6 3.d4 Nf6"), (48.0, "3...Nd7 4.Bc4 c6 5.O-O"), (62.0, "4.Bc4 a6"), (76.0, "4...h6 5.Nc3")];
    let doc = build_page(&input(0, &page_text(lines.iter().map(|(y, l)| line(*y, l)).collect()), &[], &[], &[]));
    assert_eq!(bare(&doc, 0), "1. e4 e5 2. Nf3 Nc6 (2... d6 3. d4 Nf6 (3... Nd7 4. Bc4 c6 5. O-O) 4. Bc4 a6 ( 4... h6 5. Nc3)) *");
    // Spoken of in a sentence, it is the move the line has, and answers nothing else.
    let lines = [
        (20.0, "1.e4 e6 2.d4 d5 3.Nc3"),
        (34.0, "3.Nd2 is another way."),
        (41.0, "3.Nc3 Bb4 4.e5 c5"),
        (48.0, "Few feel at ease against the 3...Bb4 set-up in practice."),
    ];
    let doc = build_page(&input(0, &page_text(lines.iter().map(|(y, l)| line(*y, l)).collect()), &[], &[], &[]));
    assert_eq!(bare(&doc, 0), "1. e4 e6 2. d4 d5 3. Nc3 (3. Nd2) 3... Bb4 4. e5 c5 *");
    // The line's last move printed again is that move.
    let lines = [
        (20.0, "*1.e4 *e6 *2.d4 *d5 *3.Nc3"),
        (34.0, "3.Nd2 is another way."),
        (48.0, "*3...Bb4"),
        (62.0, "The main line."),
        (76.0, "*3...Bb4 *4.e5 *c5"),
    ];
    let doc = build_page(&input(0, &page_text(lines.iter().map(|(y, l)| line(*y, l)).collect()), &[], &[], &[]));
    assert_eq!(bare(&doc, 0), "1. e4 e6 2. d4 d5 3. Nc3 (3. Nd2) 3... Bb4 4. e5 c5 *");
}

#[test]
fn a_paragraph_after_an_alternative_only_spoken_of_goes_on_from_the_line_it_left() {
    let read = |lines: &[&str]| {
        let lines = lines.iter().enumerate().map(|(i, l)| line(20.0 + 30.0 * i as f32, l)).collect();
        bare(&build_page(&input(0, &page_text(lines), &[], &[], &[])), 0)
    };
    let game = "1.e4 e5 2.Nf3 Nc6 3.Bc4 Bc5 4.O-O Nf6 5.Re1";
    // `5...O-O` plays after both; `6...Nxe4 7.Rxe4` only after the game's own move.
    let pgn = read(&[game, "5.d3 is safer.", "5...O-O 6.c3 Qe7", "6...Nxe4 7.Rxe4 is stronger."]);
    assert_eq!(pgn, "1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. O-O Nf6 5. Re1 (5. d3) 5... O-O 6. c3 Qe7 (6... Nxe4 7. Rxe4) *");
    // The next paragraph is the alternative's: a colon leads to it, its sentence does not end, or the
    // moves after it play only there.
    for (said, then) in [
        ("5.d3 is what I chose:", "5...O-O 6.c3"),
        ("5.d3 is safer, e.g.", "5...O-O 6.c3"),
        ("5.d3 is safer.", "5...O-O ( 5...d6 is passive ) 6.Re1 d6"),
    ] {
        let pgn = read(&[game, said, then]);
        assert!(pgn.contains("(5. d3 5... O-O"), "{said} {pgn}");
    }
    // So is it after a line the book labels.
    let pgn = read(&["1.e4 e5 2.Nf3 Nc6 3.Bc4 Bc5", "A) 3...Nf6 Now White takes the centre.", "4.d4 exd4", "B) 3...Be7 is solid."]);
    assert!(pgn.contains("3... Nf6 4. d4 exd4"), "{pgn}");
}

#[test]
fn an_opening_quoted_in_brackets_starts_a_game_and_ends_with_them() {
    let board = "r1bqkbnr/p4ppp/2p1p3/2pp4/4P3/2NP4/PPP2PPP/R1BQK1NR w KQkq - 0 1";
    let lines = [(230.0, "6.b3"), (260.0, "A Nimzo with colours reversed ( 1.d4 Nf6 2.c4 e6 3.Nc3 Bb4 ) and more."), (290.0, "6...e5 7.Nge2 Nf6")];
    let text = page_text(lines.iter().map(|(y, l)| line(*y, l)).collect());
    let doc = build_page(&input(0, &text, &[reading(0, 60.0, board, true, true)], &[], &[]));
    assert!(walked(&doc).iter().all(|(_, _, s, _)| *s == MoveStatus::Valid), "{:?}", doc.pages[0].blocks);
    assert_eq!(bare(&doc, 0), "6. b3 6... e5 7. Nge2 Nf6 *");
    assert_eq!(bare(&doc, 1), "1. d4 Nf6 2. c4 e6 3. Nc3 Bb4 *");
}

#[test]
fn a_diagram_printed_again_over_its_solution_is_no_other_example() {
    // The exercise's page prints the diagram, the solution's page prints it again: `1...Kh2` is another
    // choice in the same game, and the line in bold goes on after it.
    let ending = "7r/8/1R6/8/1P6/6pk/4K3/8 b - - 0 1";
    let asked = page_text(vec![line(230.0, "How would you play?")]);
    let lines = [(230.0, "*1...g2 is a mistake."), (244.0, "1...Kh2 is bad too, 1...Kg2 would have won."), (258.0, "*2.Rg6 *Kh2 *3.Kf2")];
    let solved = page_text(lines.iter().map(|(y, l)| line(*y, l)).collect());
    let board = [reading(0, 60.0, ending, true, true)];
    let mut b = DocBuilder::new();
    b.add_page(&input(0, &asked, &board, &[], &[]));
    b.add_page(&input(1, &solved, &board, &[], &[]));
    let doc = b.finish();
    let moves: Vec<_> = walked(&doc);
    assert!(moves.iter().all(|(_, _, s, _)| *s == MoveStatus::Valid), "{moves:?}");
    assert_eq!(doc.games.len(), 1);
    assert!(bare(&doc, 0).ends_with("2. Rg6 Kh2 3. Kf2 *"), "{}", bare(&doc, 0));
}

#[test]
fn a_position_in_words_starts_the_moves_after_it() {
    let read = |lines: &[&str]| {
        let lines = lines.iter().enumerate().map(|(i, l)| line(20.0 + 14.0 * i as f32, l)).collect();
        build_page(&input(0, &page_text(lines), &[], &[], &[]))
    };
    let position = "In the position White: Ke4 , a4 , c4 , h2 ; Black: Kd6 , a5 , e5 , g7 ,";
    let doc = read(&[position, "pushing at once is a mistake: 1.c5+ Kxc5 2.Kxe5 and the king is late."]);
    assert_eq!(doc.games.len(), 1);
    assert_eq!(doc.games[0].origin, GameOrigin::Words { page: 0 });
    assert_eq!(doc.games[0].score.start_fen.as_deref(), Some("8/6p1/3k4/p3p3/P1P1K3/8/7P/8 w - - 0 1"));
    assert_eq!(bare(&doc, 0), "1. c5+ Kxc5 2. Kxe5 *");
    // The squares listed are no moves.
    assert_eq!(moves(&doc.pages[0]).iter().filter(|(_, s)| *s == MoveStatus::Unchecked).count(), 8);
    // Black's move, by its number; a game being read goes on past a position it does not take.
    let doc = read(&[position, "Black plays 1...Kc5 2.Kxe5"]);
    assert_eq!(bare(&doc, 0), "1... Kc5 2. Kxe5 *");
    let doc = read(&["1.e4 e5 2.Nf3 Nc6", position, "3.Bb5 a6 4.Ba4"]);
    assert_eq!(doc.games.len(), 1);
    assert_eq!(bare(&doc, 0), "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 *");
    // No king, or two pieces on a square: no position.
    for list in ["White: a4 , b4 , c4 ; Black: a5 , b5 , c5 ,", "White: Ke4 , a4 ; Black: Kd6 , a4 ,"] {
        assert!(read(&[list, "1.c5 wins"]).games.iter().all(|g| !matches!(g.origin, GameOrigin::Words { .. })), "{list}");
    }
}

#[test]
fn a_king_out_of_its_reach_is_the_one_piece_that_can_go_there() {
    let read = |ocr: bool, text: &str| {
        let text = page_text(vec![line(20.0, text)]);
        build_page(&PageInput { ocr, ..input(0, &text, &[], &[], &[]) })
    };
    // No king goes from e8 to c5; of the other pieces only the bishop does, and the next move follows.
    let doc = read(true, "1.e4 e5 2.Nf3 Nc6 3.Bc4 Kc5 4.b4 and White offers a pawn.");
    assert_eq!(mainline(&doc), ["e4", "e5", "Nf3", "Nc6", "Bc4", "Bc5", "b4"]);
    // Nothing after it says the line is the right one; two pieces can go there; a move after it
    // does not play; a book's own text layer printed what it meant.
    for (ocr, text) in [
        (true, "1.e4 e5 2.Nf3 Nc6 3.Bc4 Kc5 wins."),
        (true, "1.e4 e5 2.Nf3 Nc6 3.Nc3 d6 4.Kb5 a6"),
        (true, "1.e4 e5 2.Nf3 Nc6 3.Bc4 Kc5 4.b4 Ke4"),
        (false, "1.e4 e5 2.Nf3 Nc6 3.Bc4 Kc5 4.b4"),
    ] {
        let doc = read(ocr, text);
        let illegal = moves(&doc.pages[0]).iter().filter(|m| m.1 == MoveStatus::Illegal).count();
        assert_eq!(illegal, 1, "{text}");
    }
}
