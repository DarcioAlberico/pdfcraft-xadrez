//! The control channel and the app's own chess window: input goes to the window it names, and the
//! channel reaches the chess keyboard (plans T12 and A9-Q5).
use egui_kittest::Harness;
use pdfcraft_ui_egui::PdfCraftApp;
use serde_json::{Value, json};

use crate::control::{ControlClient, answer, call, harness, ok, reply, send};

/// The backend lists the chess window among its viewports (kittest draws no second window, so
/// this is the open-and-not-yet-drawn state), with this focus.
fn chess_window(h: &mut Harness<'static, PdfCraftApp>, focused: Option<bool>) {
    let info = egui::ViewportInfo { parent: Some(egui::ViewportId::ROOT), focused, ..Default::default() };
    h.input_mut().viewports.insert(pdfcraft_ui_egui::viewports::chess(), info);
}

/// T12: input addressed to a separate window goes into that window's passes only: the main
/// window's passes never take it, and the request fails once the window closes.
#[test]
fn input_for_the_chess_window_is_not_taken_by_the_main_window() {
    let (mut h, c) = harness();
    let mode = ok(&mut h, &c, "ui.state", json!({}))["mode"].clone();
    let found = ok(&mut h, &c, "ui.inspect", json!({ "query": "Convert", "role": "Tab" }));
    let tab = found["widgets"][0].clone();
    let r: Vec<f32> = tab["rect"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
    let convert = egui::pos2((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
    // Not open: refused at once, as is a window the app doesn't know.
    let err = call(&mut h, &c, "ui.click", json!({ "x": convert.x, "y": convert.y, "viewport": "chess" })).unwrap_err();
    assert!(err.contains("the chess window is not open"), "{err}");
    let err = call(&mut h, &c, "ui.inspect", json!({ "viewport": "board" })).unwrap_err();
    assert!(err.contains("unknown viewport \"board\""), "{err}");
    chess_window(&mut h, Some(false));
    let rx = send(&c, "ui.click", json!({ "x": convert.x, "y": convert.y, "viewport": "chess" }));
    h.run_steps(10);
    assert!(rx.try_recv().is_err(), "waits for the chess window's own passes");
    assert_eq!(ok(&mut h, &c, "ui.state", json!({}))["mode"], mode, "the main window was not clicked");
    h.input_mut().viewports.remove(&pdfcraft_ui_egui::viewports::chess());
    h.step();
    let err = answer(&rx).unwrap_err();
    assert!(err.contains("chess window closed"), "{err}");
    // The same click for the main window lands.
    ok(&mut h, &c, "ui.click", json!({ "x": convert.x, "y": convert.y, "viewport": "root" }));
    assert_ne!(ok(&mut h, &c, "ui.state", json!({}))["mode"], mode);
}

/// T12: moving the focus into the app's own chess window is not losing it, so the page tools'
/// gestures are not held off; leaving the app still holds them off. The window reports its
/// focus a pass late, so the first pass where neither window has it is waited out.
#[test]
fn focus_moving_into_the_chess_window_is_not_losing_it() {
    let (mut h, _c) = harness();
    let blocked = |h: &Harness<'static, PdfCraftApp>| h.state().views[0].page_input_blocked();
    assert!(!blocked(&h));
    chess_window(&mut h, Some(false));
    h.input_mut().focused = false;
    h.step();
    assert!(!blocked(&h), "the chess window may not have reported the focus yet");
    chess_window(&mut h, Some(true));
    h.run_steps(3);
    assert!(!blocked(&h), "the focus is in the app's chess window");
    // Now another application has it.
    chess_window(&mut h, Some(false));
    h.run_steps(2);
    assert!(blocked(&h));
    // With no separate window, losing the focus holds them off at once, as before.
    h.input_mut().viewports.remove(&pdfcraft_ui_egui::viewports::chess());
    h.input_mut().focused = true;
    h.step();
    assert!(!blocked(&h));
    h.input_mut().focused = false;
    h.step();
    assert!(blocked(&h));
}

/// Wave 10 U5: `ui.state` reports the chess window's geometry, so a check across monitors can be
/// recorded by script (`pdfcraft-cli ui --control FILE state`): docked, nothing shown; out (drawn
/// inside the main window here, as on the web), its inner size, outer rectangle and pixels per
/// point; docked again, nothing shown.
#[test]
fn ui_state_reports_the_chess_windows_geometry() {
    let (mut h, c) = harness();
    let w = ok(&mut h, &c, "ui.state", json!({}))["chess_window"].clone();
    assert_eq!(w["detached"], false, "{w}");
    assert_eq!(w["embedded"], true, "{w}");
    assert_eq!(w["shown"], Value::Null, "{w}");
    assert_eq!(w["size"], json!([960.0, 760.0]), "{w}");
    h.state_mut().set_chess_window_detached(true);
    h.run_steps(6);
    let w = ok(&mut h, &c, "ui.state", json!({}))["chess_window"].clone();
    assert_eq!(w["detached"], true, "{w}");
    let shown = &w["shown"];
    assert_eq!(shown["native"], false, "{w}");
    assert_eq!(shown["pixels_per_point"], 1.0, "{w}");
    assert_eq!(shown["inner_size"], w["size"], "the size kept is what the contents get: {w}");
    let number = |v: &Value| v.as_f64().unwrap_or(f64::NAN);
    let outer: Vec<f64> = shown["outer_rect"].as_array().map(|a| a.iter().map(number).collect()).unwrap_or_default();
    let inner: Vec<f64> = shown["inner_size"].as_array().map(|a| a.iter().map(number).collect()).unwrap_or_default();
    assert!(outer.len() == 4 && inner.len() == 2, "{w}");
    assert!(outer[2] - outer[0] > inner[0] && outer[3] - outer[1] > inner[1], "the outer rectangle holds the inner size: {w}");
    // Only a native window has a place on the desktop and monitors to go by.
    assert_eq!((&w["place"], &w["opened_at"], &shown["outer_px"]), (&Value::Null, &Value::Null, &Value::Null), "{w}");
    assert_eq!(w["monitors"], json!([]), "{w}");
    h.state_mut().set_chess_window_detached(false);
    h.run_steps(3);
    let w = ok(&mut h, &c, "ui.state", json!({}))["chess_window"].clone();
    assert_eq!((&w["detached"], &w["shown"]), (&json!(false), &Value::Null), "{w}");
}

// ─── Plan A9-Q5: the control channel reaches the chess keyboard ───────────────────────────────

/// A 600 × 800 pt page with the start position set in the Chess Merida font, top left.
fn chess_fixture() -> Vec<u8> {
    const ROWS: [&str; 8] = ["tMvWlVmT", "OoOoOoOo", " + + + +", "+ + + + ", " + + + +", "+ + + + ", "pPpPpPpP", "RnBqKbNr"];
    let mut content = String::from("BT /F1 20 Tf 60 724 Td ");
    for (i, line) in ROWS.iter().enumerate() {
        if i > 0 {
            content.push_str("0 -20 Td ");
        }
        content.push_str(&format!("({line}) Tj "));
    }
    content.push_str("ET\n");
    let widths = vec!["1000"; 95].join(" ");
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 600 800] >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        format!("<< /Type /Font /Subtype /Type1 /BaseFont /ChessMerida /FirstChar 32 /LastChar 126 /Widths [{widths}] >>"),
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

/// The app on [`chess_fixture`] with the control channel, its jobs inline and no piece model.
fn chess_harness() -> (Harness<'static, PdfCraftApp>, ControlClient) {
    let (none, _) = pdfcraft_engine::chess::pdfcraft_chessvision::models::ChessModels::from_files(Vec::new());
    pdfcraft_engine::chess::install_models(Some(none));
    let (client, requests) = std::sync::mpsc::channel();
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::support::inline_chess_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        craft::ui::runtime::windows::WindowHost::of(&cc.egui_ctx).keep_access_tree();
        app.attach_control(craft::automation::ControlChannel::new(requests), None);
        app.open_bytes(&egui::Context::default(), "chess.pdf", None, chess_fixture()).unwrap();
        app
    });
    for _ in 0..4 {
        host_step(&mut h);
    }
    (h, client)
}

/// One frame as the desktop app runs it: the frame's raw input goes through `raw_input_hook`
/// first, where the control channel's injected events join it and the chess key scope takes its
/// keys.
fn host_step(h: &mut Harness<'static, PdfCraftApp>) {
    h.step();
}

/// [`ok`], each frame run as the desktop app runs it ([`host_step`]).
fn host_ok(h: &mut Harness<'static, PdfCraftApp>, c: &ControlClient, method: &str, params: Value) -> Value {
    let rx = send(c, method, params);
    for _ in 0..30 {
        host_step(h);
        if let Ok(reply_sent) = rx.try_recv() {
            return reply(&reply_sent).unwrap_or_else(|e| panic!("{method}: {e}"));
        }
    }
    panic!("{method}: no reply after 30 frames");
}

/// The first widget `ui.inspect` finds for `params`.
fn first(h: &mut Harness<'static, PdfCraftApp>, c: &ControlClient, params: Value) -> Value {
    host_ok(h, c, "ui.inspect", params)["widgets"][0].clone()
}

/// Plan A9-Q5 (finding A6-19): a key the control channel injects reaches the chess keyboard as a
/// pressed one does, so an agent can walk the keyboard journeys of the installed app. The Diagram
/// tab: → moves the board's cursor (what `ui.inspect` now says as the board's
/// `active_descendant`), a piece's letter puts it there, Ctrl+Z takes it back, Esc gives the
/// keyboard back to the diagram's row. The board: → steps the game. `ui.inspect` also says `live`
/// and `modal`.
#[test]
fn the_control_channel_reaches_the_chess_keyboard() {
    let (mut h, c) = chess_harness();
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.scan"));
    for _ in 0..4 {
        host_step(&mut h);
    }
    h.state_mut().edit_chess_diagram(0, 0, true);
    for _ in 0..4 {
        host_step(&mut h);
    }
    let start = h.state().chess.editor.as_ref().expect("the editor opened").fen();
    let grid = first(&mut h, &c, json!({ "role": "Grid" }));
    let before = grid["active_descendant"].as_str().expect("the board names its cursor's square").to_owned();
    host_ok(&mut h, &c, "ui.key", json!({ "key": "ArrowRight" }));
    let after = first(&mut h, &c, json!({ "role": "Grid" }))["active_descendant"].as_str().unwrap_or_default().to_owned();
    assert_ne!(before, after, "→ moved the cursor");
    host_ok(&mut h, &c, "ui.key", json!({ "key": "Q" }));
    let queened = h.state().chess.editor.as_ref().unwrap().fen();
    assert_ne!(queened, start, "Q put a queen under the cursor");
    host_ok(&mut h, &c, "ui.key", json!({ "key": "Z", "modifiers": { "command": true } }));
    assert_eq!(h.state().chess.editor.as_ref().unwrap().fen(), start, "Ctrl+Z took it back");
    // What a screen reader is told: the tab's announcement is live (while the tab is shown: since
    // plan A9-I0a, Esc goes back to the list in the same column).
    let all = host_ok(&mut h, &c, "ui.inspect", json!({ "limit": 2000 }));
    assert!(all["widgets"].as_array().unwrap().iter().any(|w| w["live"] == "polite"), "a polite live region");
    host_ok(&mut h, &c, "ui.key", json!({ "key": "Escape" }));
    let row = first(&mut h, &c, json!({ "focused": true }));
    assert!(row["label"].as_str().is_some_and(|l| l.starts_with("Diagram 1")), "Esc: the row has the keyboard: {row}");
    // A draft asked about before closing: the dialog is modal.
    h.state_mut().chess.editor.as_mut().unwrap().position =
        pdfcraft_engine::chess::pdfcraft_chess::fen::parse("4k3/8/8/8/8/8/8/R3K3 w Q - 0 1").unwrap();
    host_step(&mut h);
    h.state_mut().request_close_tab(&egui::Context::default(), 0);
    for _ in 0..4 {
        host_step(&mut h);
    }
    let dialog = first(&mut h, &c, json!({ "role": "Dialog" }));
    assert_eq!(dialog["modal"], true, "{dialog}");
}

/// Plan A9-Q5: → injected by the control channel steps the board's game once the chess scope is
/// on (a click on the panel), as the keyboard's does.
#[test]
fn the_control_channel_steps_the_board() {
    use pdfcraft_engine::chess::pdfcraft_chess::game::Game;
    let (mut h, c) = chess_harness();
    h.state_mut().show_chess_board();
    for _ in 0..3 {
        host_step(&mut h);
    }
    let (mut game, _) = Game::from_pgn("1. e4 e5 2. Nf3 *").unwrap();
    game.go_to_node(0);
    h.state_mut().chess.board_mut().set_game(game);
    for _ in 0..2 {
        host_step(&mut h);
    }
    // The Board tab's header says whose move it is (plan A9-I0b).
    let title = first(&mut h, &c, json!({ "query": "White to move", "role": "Label" }));
    let r = title["rect"].as_array().expect("the label's rect").iter().map(|v| v.as_f64().unwrap_or(0.0)).collect::<Vec<_>>();
    host_ok(&mut h, &c, "ui.click", json!({ "x": (r[0] + r[2]) / 2.0, "y": (r[1] + r[3]) / 2.0 }));
    assert!(h.state().chess.in_scope(), "the click put the chess scope on");
    host_ok(&mut h, &c, "ui.key", json!({ "key": "ArrowRight" }));
    let game = h.state().chess.board().game();
    assert_eq!(game.san(game.current()), "e4", "→ stepped the game");
}
