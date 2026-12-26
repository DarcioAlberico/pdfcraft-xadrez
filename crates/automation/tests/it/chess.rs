//! End-to-end tests of the chess tools (`chess_detect`, `chess_read`, `chess_status`) on a
//! synthetic page with a board in a chess diagram font, a board drawn as filled squares and a
//! checkerboard image, under `--root`. No chess model ships, so reading with one is covered in the
//! engine with a stand-in; here the model is always missing or broken.

use std::path::{Path, PathBuf};

use pdfcraft_automation::{Automation, Content, ToolError};
use serde_json::{Value, json};

/// The start position in the Chess Merida layout, top rank first.
const MERIDA_START: [&str; 8] = ["tMvWlVmT", "OoOoOoOo", " + + + +", "+ + + + ", " + + + +", "+ + + + ", "pPpPpPpP", "RnBqKbNr"];

/// A 600 × 800 pt page: a Merida diagram at (60, 60) from the top left, 32 filled squares at
/// (60, 400) and a 320 px checkerboard image at (360, 60), each 160 pt wide.
pub fn chess_pdf() -> Vec<u8> {
    chess_pdf_with(&MERIDA_START, None)
}

/// [`chess_pdf`] with the Merida diagram's lines `merida`, and `text` in 14 pt Helvetica 640 pt
/// from the top, under the drawn board.
fn chess_pdf_with(merida: &[&str; 8], text: Option<&str>) -> Vec<u8> {
    let mut content = String::from("BT /F1 20 Tf 60 724 Td ");
    for (i, line) in merida.iter().enumerate() {
        if i > 0 {
            content.push_str("0 -20 Td ");
        }
        content.push_str(&format!("({line}) Tj "));
    }
    content.push_str("ET\n0.45 g\n");
    for rank in 0..8 {
        for file in 0..8 {
            if (rank + file) % 2 == 0 {
                content.push_str(&format!("{} {} 20 20 re\n", 60 + file * 20, 240 + rank * 20));
            }
        }
    }
    content.push_str("f\nq 160 0 0 160 360 580 cm /Im1 Do Q\n");
    if let Some(text) = text {
        content.push_str(&format!("BT /F2 14 Tf 60 160 Td ({text}) Tj ET\n"));
    }
    let px = 320usize;
    let image: Vec<u8> = (0..px * px).map(|i| if ((i % px) / 40 + (i / px) / 40).is_multiple_of(2) { 235 } else { 120 }).collect();
    let widths = vec!["1000"; 95].join(" ");
    let helvetica = if text.is_some() { " /F2 7 0 R" } else { "" };
    let mut objs: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 600 800] >>".to_vec(),
        format!("<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 5 0 R{helvetica} >> /XObject << /Im1 6 0 R >> >> >>")
            .into_bytes(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()).into_bytes(),
        format!("<< /Type /Font /Subtype /Type1 /BaseFont /ChessMerida /FirstChar 32 /LastChar 126 /Widths [{widths}] >>").into_bytes(),
    ];
    let mut im = format!(
        "<< /Type /XObject /Subtype /Image /Width {px} /Height {px} /ColorSpace /DeviceGray /BitsPerComponent 8 /Length {} >>\nstream\n",
        image.len()
    )
    .into_bytes();
    im.extend_from_slice(&image);
    im.extend_from_slice(b"\nendstream");
    objs.push(im);
    if text.is_some() {
        objs.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
    }
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    out
}

/// A fresh folder holding `root/` (with `board.pdf` and an empty `models/`) and `outside/` (a
/// models folder beside the root, out of its reach).
#[track_caller]
fn workdir(test: &str) -> (PathBuf, PathBuf) {
    let line = std::panic::Location::caller().line();
    let base = std::env::temp_dir().join(format!("pdfcraft-chess-{test}-{}-{line}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join("root");
    std::fs::create_dir_all(root.join("models")).unwrap();
    std::fs::create_dir_all(base.join("outside")).unwrap();
    std::fs::write(root.join("board.pdf"), chess_pdf()).unwrap();
    (base, root)
}

fn json_of(content: Vec<Content>) -> Value {
    content
        .into_iter()
        .find_map(|c| match c {
            Content::Json(v) => Some(v),
            Content::Png { .. } => None,
        })
        .unwrap()
}

fn ok(a: &mut Automation, tool: &str, args: Value) -> Value {
    json_of(a.call(tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}")))
}

fn opened(root: &Path) -> (Automation, u64) {
    let mut a = Automation::new().with_root(root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "board.pdf" }))["doc"].as_u64().unwrap();
    (a, doc)
}

#[test]
fn chess_detect_lists_the_diagrams_in_reading_order() {
    let (base, root) = workdir("detect");
    let (mut a, doc) = opened(&root);
    let found = ok(&mut a, "chess_detect", json!({ "doc": doc }));
    assert_eq!(found["diagrams"], 3, "{found:#}");
    let page = &found["pages"][0];
    assert_eq!(page["page"], 1);
    assert!(page.get("readings").is_none(), "detection does not read: {page:#}");
    let diagrams = page["diagrams"].as_array().unwrap();
    let placed: Vec<&str> = diagrams.iter().map(|d| d["source"].as_str().unwrap()).collect();
    assert_eq!(placed, ["font", "vector", "image"], "{page:#}");
    assert_eq!(diagrams.iter().map(|d| d["index"].as_u64().unwrap()).collect::<Vec<_>>(), [1, 2, 3]);
    // The font diagram: 160 pt from (60, 60) on the displayed page; y up in user space.
    let rect: Vec<f64> = diagrams[0]["rect"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert!((rect[0] - 60.0).abs() < 1.5 && (rect[2] - rect[0] - 160.0).abs() < 1.5, "{rect:?}");
    let user: Vec<f64> = diagrams[0]["bbox_user"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert!((user[3] - (800.0 - rect[1])).abs() < 1.5, "{user:?} vs {rect:?}");
    assert_eq!(diagrams[0]["position_in_text"], true);
    assert!(diagrams[2]["sources"].as_array().unwrap().contains(&json!("image")));
    // Detection with dpi and order.
    let rows = ok(&mut a, "chess_detect", json!({ "doc": doc, "pages": [1], "dpi": 150, "order": "row", "max_per_page": 2 }));
    let placed: Vec<&str> = rows["pages"][0]["diagrams"].as_array().unwrap().iter().map(|d| d["source"].as_str().unwrap()).collect();
    assert_eq!(placed, ["font", "image"], "row order reads across first: {rows:#}");
    assert_eq!(rows["pages"][0]["truncated"], true);
    assert!((rows["pages"][0]["dpi"].as_f64().unwrap() - 150.0).abs() < 1.0);
    let _ = std::fs::remove_dir_all(base);
}

/// The PNG of `content`, decoded to gray: its width, height and pixels.
fn gray_png(content: &[Content]) -> (u32, u32, Vec<u8>) {
    let data = content.iter().find_map(|c| if let Content::Png { data, .. } = c { Some(data) } else { None }).expect("a PNG");
    let img = craft_image_codecs::decode(data).unwrap();
    let gray = img.to_rgba8().chunks(4).map(|px| px[0]).collect();
    (img.width(), img.height(), gray)
}

/// Plan A9-I13: `chess_diagram_crop` renders a diagram's place on its page, alone: inline, or
/// written to a file inside the root; a file outside the root is refused before anything is
/// rendered, and nothing is written there. The document is not changed.
#[test]
fn chess_diagram_crop_renders_a_diagram_and_writes_only_inside_the_root() {
    let (base, root) = workdir("crop");
    let (mut a, doc) = opened(&root);
    // Diagram 2 is the board drawn as squares: 160 pt a side, half of it dark (0.45 gray).
    let got = a.call("chess_diagram_crop", &json!({ "doc": doc, "page": 1, "index": 2, "image_dpi": 72 })).unwrap();
    let reply = json_of(got.clone());
    let (w, h, gray) = gray_png(&got);
    assert_eq!((reply["width"].as_u64(), reply["height"].as_u64()), (Some(u64::from(w)), Some(u64::from(h))), "{reply:#}");
    assert!((159..=162).contains(&w) && (159..=162).contains(&h), "{w} x {h}: {reply:#}");
    let dark = gray.iter().filter(|g| (100..=130).contains(*g)).count() as f64 / gray.len() as f64;
    assert!((0.4..=0.6).contains(&dark), "the board's dark squares, half the picture: {dark}");
    assert_eq!(reply["written"], Value::Null);
    assert_eq!((reply["page"].as_u64(), reply["index"].as_u64(), reply["dpi"].as_f64()), (Some(1), Some(2), Some(72.0)));
    // At 144 dpi with 10 pt of the page around it: twice the pixels, and 20 pt more each way.
    let wide = a.call("chess_diagram_crop", &json!({ "doc": doc, "page": 1, "index": 2, "image_dpi": 144, "margin": 10 })).unwrap();
    let (ww, wh, _) = gray_png(&wide);
    assert!((ww as i64 - 2 * (w as i64 + 20)).abs() <= 3 && (wh as i64 - 2 * (h as i64 + 20)).abs() <= 3, "{ww} x {wh}");
    // Written inside the root: the same picture.
    let written = ok(&mut a, "chess_diagram_crop", json!({ "doc": doc, "page": 1, "index": 2, "image_dpi": 72, "out": "board.png" }));
    assert_eq!(written["written"], "board.png", "{written:#}");
    let on_disk = std::fs::read(root.join("board.png")).unwrap();
    assert_eq!(gray_png(&[Content::Png { data: on_disk, width: w, height: h }]), (w, h, gray));
    // Outside the root: refused, and nothing is written there.
    for out in ["../outside/x.png".to_string(), base.join("outside").join("y.png").to_string_lossy().into_owned()] {
        match a.call("chess_diagram_crop", &json!({ "doc": doc, "page": 1, "index": 2, "out": out })) {
            Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{out}: {m}"),
            other => panic!("{out} accepted: {other:?}"),
        }
    }
    assert_eq!(std::fs::read_dir(base.join("outside")).unwrap().count(), 0, "nothing was written outside");
    // Over the open document's own file: refused unless overwrite.
    let e = a.call("chess_diagram_crop", &json!({ "doc": doc, "page": 1, "index": 1, "out": "board.pdf" })).unwrap_err();
    assert!(e.to_string().contains("overwrite"), "{e}");
    assert_eq!(std::fs::read(root.join("board.pdf")).unwrap(), chess_pdf(), "the document's file is as it was");
    // Out of range.
    for (args, says) in [
        (json!({ "doc": doc, "page": 1, "index": 4 }), "page 1 has 3 diagrams"),
        (json!({ "doc": doc, "page": 1, "index": 1, "image_dpi": 1000 }), "image_dpi"),
        (json!({ "doc": doc, "page": 1, "index": 1, "margin": -1 }), "margin"),
    ] {
        let e = a.call("chess_diagram_crop", &args).unwrap_err();
        assert!(e.to_string().contains(says), "{args}: {e}");
    }
    assert_eq!(ok(&mut a, "doc_list", json!({}))["documents"][0]["dirty"], false, "the document is not changed");
    let _ = std::fs::remove_dir_all(base);
}

/// Without a model, the font diagram is read exactly, with its lichess link; the other two are
/// found and say why they were not read. The document is not changed.
#[test]
fn chess_read_reads_font_diagrams_without_a_model_and_says_why_the_others_are_not() {
    let (base, root) = workdir("read");
    let (mut a, doc) = opened(&root);
    let read = ok(&mut a, "chess_read", json!({ "doc": doc, "models_dir": "models" }));
    assert_eq!(read["model"]["state"], "missing", "{read:#}");
    assert_eq!((read["diagrams"].as_u64(), read["read"].as_u64(), read["accepted"].as_u64()), (Some(3), Some(1), Some(1)), "{read:#}");
    let readings = read["pages"][0]["readings"].as_array().unwrap();
    let font = &readings[0];
    assert_eq!(font["read_by"], "font");
    assert_eq!(font["fen"], "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
    assert_eq!((font["legal"].as_bool(), font["legality"].as_str(), font["accepted"].as_bool()), (Some(true), Some("legal"), Some(true)));
    assert_eq!(font["min_confidence"], 1.0);
    assert_eq!(font["repaired"], false);
    assert_eq!(font["lichess_url"], "https://lichess.org/analysis/rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR%20w%20KQkq%20-%200%201");
    for r in &readings[1..] {
        assert_eq!(r["unreadable"], "no_model", "{r:#}");
        assert_eq!(r["reason"], "no piece model is loaded");
        assert!(r.get("lichess_url").is_none(), "{r:#}");
        assert!(r["dpi"].as_f64().unwrap() > 200.0, "{r:#}");
    }
    let info = ok(&mut a, "doc_list", json!({}))["documents"][0].clone();
    assert_eq!(info["dirty"], false, "reading is read-only");
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn chess_status_says_whether_models_are_missing_or_invalid_and_why() {
    let (base, root) = workdir("status");
    let mut a = Automation::new().with_root(&root).unwrap();
    let missing = ok(&mut a, "chess_status", json!({ "models_dir": "models" }));
    assert_eq!((missing["pieces"]["state"].as_str(), missing["glyphs"]["state"].as_str()), (Some("missing"), Some("missing")), "{missing:#}");
    assert!(missing["pieces"]["reason"].is_null());
    assert_eq!(missing["looked_in"], "models_dir");
    assert!(["font", "geometric"].contains(&missing["piece_set"]["source"].as_str().unwrap()), "{missing:#}");
    // Which build answers (plan A9-V): the chess edition's number, upstream's version, the build.
    assert_eq!(missing["edition"], pdfcraft_engine::build_info::EDITION, "{missing:#}");
    assert_eq!(missing["version"], pdfcraft_engine::build_info::VERSION, "{missing:#}");
    assert_eq!(missing["build"], pdfcraft_engine::build_info::BUILD, "{missing:#}");
    // A model file that is not a model: invalid, with the reason, both here and when reading.
    std::fs::write(root.join("models").join("chess-pieces.onnx"), b"not a model").unwrap();
    std::fs::write(root.join("models").join("chess-pieces.json"), b"{\"kind\": \"pieces\"}").unwrap();
    let invalid = ok(&mut a, "chess_status", json!({ "models_dir": "models" }));
    assert_eq!(invalid["pieces"]["state"], "invalid", "{invalid:#}");
    assert!(!invalid["pieces"]["reason"].as_str().unwrap().is_empty());
    let doc = ok(&mut a, "doc_open", json!({ "path": "board.pdf" }))["doc"].as_u64().unwrap();
    let read = ok(&mut a, "chess_read", json!({ "doc": doc, "models_dir": "models" }));
    assert_eq!(read["model"]["state"], "invalid", "{read:#}");
    assert_eq!(read["model"]["reason"], invalid["pieces"]["reason"]);
    assert_eq!(read["pages"][0]["readings"][1]["unreadable"], "no_model");
    // A file is not a models folder.
    let not_dir = a.call("chess_status", &json!({ "models_dir": "board.pdf" })).unwrap_err();
    assert!(not_dir.to_string().contains("not a folder"), "{not_dir}");
    let _ = std::fs::remove_dir_all(base);
}

/// `models_dir` is confined to `--root`. The document is real and the same call with a folder
/// inside the root succeeds, so the refusal can only come from resolving the path.
#[test]
fn a_models_dir_outside_the_root_is_refused() {
    let (base, root) = workdir("confined");
    let (mut a, doc) = opened(&root);
    let outside = base.join("outside");
    for dir in ["../outside".to_string(), outside.to_string_lossy().into_owned()] {
        for (tool, args) in [("chess_read", json!({ "doc": doc, "models_dir": dir })), ("chess_status", json!({ "models_dir": dir }))] {
            match a.call(tool, &args) {
                Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{tool} {dir}: {m}"),
                other => panic!("{tool} accepted models_dir {dir}: {other:?}"),
            }
        }
    }
    // The control: the same calls, with the folder inside the root.
    ok(&mut a, "chess_read", json!({ "doc": doc, "models_dir": "models" }));
    ok(&mut a, "chess_status", json!({ "models_dir": "models" }));
    let _ = std::fs::remove_dir_all(base);
}

/// After 1. e4 c5 2. Nf3 d6: not symmetric, so a board drawn turned or mirrored would show.
const SICILIAN: &str = "rnbqkbnr/pp2pppp/3p4/2p5/4P3/5N2/PPPP1PPP/RNBQKB1R";

fn nums(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(|n| n.as_f64().unwrap()).collect()
}

/// The font diagram is replaced by a vector board in its place: a dry run says what would be
/// done and changes nothing; the real one removes the font text, covers its box, and the scan
/// afterwards finds a board where the font board was. Undo brings the font board back.
#[test]
fn chess_replace_diagram_draws_a_vector_board_where_the_font_diagram_was() {
    let (base, root) = workdir("replace");
    let (mut a, doc) = opened(&root);
    let found = ok(&mut a, "chess_detect", json!({ "doc": doc }));
    let generation = found["generation"].as_u64().unwrap();
    let before = nums(&found["pages"][0]["diagrams"][0]["bbox_user"]);
    let args = json!({ "doc": doc, "page": 1, "index": 1, "generation": generation, "placement": SICILIAN, "pieces": "geometric", "dry_run": true });
    let dry = ok(&mut a, "chess_replace_diagram", args.clone());
    assert_eq!(
        (dry["dry_run"].as_bool(), dry["source"].as_str(), dry["old_diagram"].as_str()),
        (Some(true), Some("font"), Some("text_removed_and_covered")),
        "{dry:#}"
    );
    assert_eq!(dry["removed_text_lines"], 8, "{dry:#}");
    assert_eq!(dry["fen"], SICILIAN);
    assert_eq!(dry["pieces"]["source"], "geometric");
    assert_eq!(ok(&mut a, "doc_list", json!({}))["documents"][0]["dirty"], false, "a dry run changes nothing");
    let mut real = args;
    real["dry_run"] = json!(false);
    let done = ok(&mut a, "chess_replace_diagram", real.clone());
    assert_eq!(done["dry_run"], false);
    let board = nums(&done["board_user"]);
    // The new board sits inside the old diagram's box.
    assert!(
        board[0] >= before[0] - 0.5 && board[2] <= before[2] + 0.5 && board[1] >= before[1] - 0.5 && board[3] <= before[3] + 0.5,
        "{board:?} in {before:?}"
    );
    let after = ok(&mut a, "chess_detect", json!({ "doc": doc }));
    let sources: Vec<&str> = after["pages"][0]["diagrams"].as_array().unwrap().iter().map(|d| d["source"].as_str().unwrap()).collect();
    assert!(!sources.contains(&"font"), "the font diagram is gone: {after:#}");
    assert_eq!(after["diagrams"], 3, "{after:#}");
    let same_place = after["pages"][0]["diagrams"].as_array().unwrap().iter().any(|d| {
        let r = nums(&d["bbox_user"]);
        d["source"] != "font" && (0..4).all(|i| (r[i] - board[i]).abs() < 3.0)
    });
    // The redrawn board is one path per colour, so the page contour finds it, not the vector detector.
    assert!(same_place, "a board where the new one was drawn: {after:#}");
    // The generation it was numbered under is stale now.
    let stale = a.call("chess_replace_diagram", &real).unwrap_err();
    assert!(stale.to_string().contains("generation") || stale.to_string().contains("changed"), "{stale}");
    ok(&mut a, "edit_undo", json!({ "doc": doc }));
    let undone = ok(&mut a, "chess_detect", json!({ "doc": doc }));
    assert_eq!(undone["pages"][0]["diagrams"][0]["source"], "font", "{undone:#}");
    let _ = std::fs::remove_dir_all(base);
}

/// Redraw in the PDF without the interface (plan A8, P3b4): with neither fen nor placement the
/// position kept for the diagram is drawn, and keep_correction keeps it with the page as it is
/// after the drawing, so the correction is on its page unchanged rather than on a changed page.
#[test]
fn chess_replace_diagram_redraws_the_kept_correction() {
    const CORRECTED: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    let (base, root) = workdir("redraw");
    let (mut a, doc) = opened(&root);
    let set = ok(&mut a, "chess_correction_set", json!({ "doc": doc, "page": 1, "index": 1, "fen": CORRECTED, "models_dir": "models" }));
    let generation = ok(&mut a, "chess_detect", json!({ "doc": doc }))["generation"].as_u64().unwrap();
    let args = json!({ "doc": doc, "page": 1, "index": 1, "generation": generation, "pieces": "geometric", "models_dir": "models" });
    let mut dry = args.clone();
    dry["dry_run"] = json!(true);
    let dry = ok(&mut a, "chess_replace_diagram", dry);
    assert_eq!(
        (dry["from_correction"].as_str(), dry["fen"].as_str()),
        (set["uid"].as_str(), Some("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR")),
        "{dry:#}"
    );
    assert_eq!(dry["correction"], Value::Null, "a dry run keeps nothing");
    let mut keep = args;
    keep["keep_correction"] = json!(true);
    let done = ok(&mut a, "chess_replace_diagram", keep);
    assert_eq!(done["from_correction"], set["uid"], "{done:#}");
    assert_eq!(
        (done["correction"]["uid"].as_str(), done["correction"]["kind"].as_str(), done["correction"]["rev"].as_u64()),
        (set["uid"].as_str(), Some("corrected"), Some(2)),
        "{done:#}"
    );
    let listed = ok(&mut a, "chess_correction_list", json!({ "doc": doc }));
    let c = &listed["corrections"][0];
    assert_eq!((listed["count"].as_u64(), c["located"].as_str(), c["fen"].as_str()), (Some(1), Some("same"), Some(CORRECTED)), "{listed:#}");
    // The corrections folder stays inside the root, for the position read and the one kept.
    let generation = ok(&mut a, "chess_detect", json!({ "doc": doc }))["generation"].as_u64().unwrap();
    let outside = base.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    for store in ["../outside".to_string(), outside.to_string_lossy().into_owned()] {
        for extra in [json!({}), json!({ "fen": CORRECTED, "keep_correction": true })] {
            let mut args = json!({ "doc": doc, "page": 1, "index": 1, "generation": generation, "pieces": "geometric", "store": store });
            if let (Some(o), Value::Object(e)) = (args.as_object_mut(), extra) {
                o.extend(e);
            }
            match a.call("chess_replace_diagram", &args) {
                Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{store}: {m}"),
                other => panic!("store {store} outside the root accepted: {other:?}"),
            }
        }
    }
    assert!(std::fs::read_dir(&outside).unwrap().next().is_none(), "nothing written outside");
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn chess_replace_diagram_refuses_what_it_cannot_place() {
    let (base, root) = workdir("replace-args");
    let (mut a, doc) = opened(&root);
    let generation = ok(&mut a, "chess_detect", json!({ "doc": doc }))["generation"].as_u64().unwrap();
    for (extra, needle) in [
        (json!({ "index": 9, "placement": SICILIAN }), ""),
        (json!({ "index": 0, "placement": SICILIAN }), "index"),
        (json!({ "index": 1 }), "no correction kept"),
        (json!({ "index": 1, "placement": SICILIAN, "fen": "8/8/8/8/8/8/8/8 w - - 0 1" }), "not both"),
        (json!({ "index": 1, "placement": SICILIAN, "keep_correction": true }), "give fen, not placement"),
        (json!({ "index": 1, "placement": "not a board" }), "placement"),
        (json!({ "index": 1, "placement": SICILIAN, "border": 2 }), "border"),
        (json!({ "index": 1, "placement": SICILIAN, "pieces": "merida" }), "a set PdfCraft ships (chessnut"),
        (json!({ "index": 1, "placement": SICILIAN, "generation": generation + 1 }), ""),
    ] {
        let mut args = json!({ "doc": doc, "page": 1, "generation": generation });
        if let (Some(o), Value::Object(e)) = (args.as_object_mut(), extra.clone()) {
            o.extend(e);
        }
        let e = a.call("chess_replace_diagram", &args).unwrap_err();
        assert!(e.to_string().contains(needle), "{extra}: {e}");
    }
    assert_eq!(ok(&mut a, "doc_list", json!({}))["documents"][0]["dirty"], false, "nothing was changed");
    let _ = std::fs::remove_dir_all(base);
}

/// `chess_pieces` lists what Preferences offers: automatic first, the shipped sets with author
/// and licence, plain shapes last; each with its token and, where the tools take it, the value of
/// their `pieces`.
#[test]
fn chess_pieces_lists_the_sets_preferences_offers() {
    let (base, root) = workdir("pieces-list");
    let (mut a, _) = opened(&root);
    let listed = ok(&mut a, "chess_pieces", json!({}));
    let sets = listed["sets"].as_array().unwrap();
    assert_eq!(sets.first().map(|s| &s["token"]), Some(&json!("auto")), "{listed:#}");
    assert_eq!(sets.last().map(|s| &s["pieces"]), Some(&json!("geometric")), "{listed:#}");
    let shipped: Vec<&Value> = sets.iter().filter(|s| s["kind"] == "shipped").collect();
    assert_eq!(shipped.len(), 20, "{listed:#}");
    let chessnut = shipped.iter().find(|s| s["pieces"] == "chessnut").expect("chessnut is listed");
    assert_eq!((&chessnut["token"], &chessnut["licence"]), (&json!("bundled:chessnut"), &json!("Apache-2.0")));
    // The sets drawn for PdfCraft are under its own licence.
    let classic = shipped.iter().find(|s| s["pieces"] == "classic").expect("classic is listed");
    assert_eq!((&classic["token"], &classic["licence"]), (&json!("bundled:classic"), &json!("MIT OR Apache-2.0")));
    assert!(shipped.iter().all(|s| s["author"].is_string() && s["missing"] == json!([])), "{listed:#}");
    assert!(listed["environment"].is_boolean());
    // Every value it gives for `pieces` is one the tools take.
    let (mut b, doc) = opened(&root);
    let generation = ok(&mut b, "chess_detect", json!({ "doc": doc }))["generation"].as_u64().unwrap();
    for pieces in sets.iter().filter_map(|s| s["pieces"].as_str()) {
        let args = json!({ "doc": doc, "page": 1, "index": 1, "generation": generation, "placement": SICILIAN, "pieces": pieces, "dry_run": true });
        ok(&mut b, "chess_replace_diagram", args);
    }
    let _ = std::fs::remove_dir_all(base);
}

/// A page of ours carrying one set of twelve squares, as a script's JSON with percent-encoded
/// values.
fn piece_page() -> String {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><path d="M2 2 H8 V8 H2 Z" fill="black"/></svg>"#;
    let value = format!("data:image/svg+xml,{}", svg.replace('<', "%3C").replace('>', "%3E").replace('"', "%22"));
    let keys = ["wK", "wQ", "wR", "wB", "wN", "wP", "bK", "bQ", "bR", "bB", "bN", "bP"];
    let entries: Vec<String> = keys.iter().map(|k| format!("\"{k}\": \"{value}\"")).collect();
    format!("<html><script>var sets = {{\"squares\": {{{}}}}};</script></html>", entries.join(", "))
}

/// `chess_pieces_import` takes a page's sets into a folder inside the root, says what it wrote and
/// refuses to replace it unless asked; a page or folder outside the root is refused, as is a
/// target outside it, and nothing is written there. The controls pass the same page from inside.
#[test]
fn chess_pieces_import_is_confined_to_the_root() {
    let (base, root) = workdir("pieces-import");
    std::fs::write(root.join("course.html"), piece_page()).unwrap();
    let outside = base.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("course.html"), piece_page()).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let outside_page = outside.join("course.html").to_string_lossy().into_owned();
    let outside_dir = outside.join("pieces").to_string_lossy().into_owned();
    for args in [
        json!({ "from": outside_page, "into": "pieces" }),
        json!({ "from": "../outside/course.html", "into": "pieces" }),
        json!({ "from": "course.html", "into": outside_dir }),
        json!({ "from": "course.html", "into": "../outside/pieces" }),
    ] {
        match a.call("chess_pieces_import", &args) {
            Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{args}: {m}"),
            other => panic!("accepted {args}: {other:?}"),
        }
    }
    assert!(!outside.join("pieces").exists(), "nothing written outside the root");
    assert!(!root.join("pieces").exists());
    // Without into, a confined call does not fall back to the folder beside the executable.
    assert!(a.call("chess_pieces_import", &json!({ "from": "course.html" })).is_err());
    let done = ok(&mut a, "chess_pieces_import", json!({ "from": "course.html", "into": "pieces" }));
    assert_eq!(done["imported"][0]["name"], "squares", "{done:#}");
    assert!(done["imported"][0]["token"].as_str().is_some_and(|t| t.starts_with("folder:")), "{done:#}");
    assert!(root.join("pieces/squares/wK.svg").is_file() && root.join("pieces/squares/ORIGIN.txt").is_file());
    let again = ok(&mut a, "chess_pieces_import", json!({ "from": "course.html", "into": "pieces" }));
    assert_eq!((again["imported"].as_array().map(Vec::len), again["exists"].as_array().map(Vec::len)), (Some(0), Some(1)), "{again:#}");
    let replaced = ok(&mut a, "chess_pieces_import", json!({ "from": "course.html", "into": "pieces", "replace": true }));
    assert_eq!(replaced["imported"][0]["name"], "squares");
    // A folder inside the root is copied too.
    ok(&mut a, "chess_pieces_import", json!({ "from": "pieces/squares", "into": "more" }));
    assert!(root.join("more/squares/bP.svg").is_file());
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-V1 (R2-01): a set whose white king is 300 chained `<use>`s, flat XML that overflowed
/// the stack inside usvg and closed the process, is refused by `chess_pieces_import` with the
/// piece and the reason, on a thread with the main thread's 1 MiB of stack; nothing is written.
#[test]
fn chess_pieces_import_refuses_a_piece_chained_too_deeply() {
    let (base, root) = workdir("pieces-chained");
    let set = root.join("chained");
    std::fs::create_dir_all(&set).unwrap();
    let triangle = r#"d="M 9 36 L 36 36 L 22.5 9 Z" fill="black""#;
    for colour in ["w", "b"] {
        for piece in ["K", "Q", "R", "B", "N", "P"] {
            let plain = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="45" height="45"><path {triangle}/></svg>"#);
            std::fs::write(set.join(format!("{colour}{piece}.svg")), plain).unwrap();
        }
    }
    let uses: String = (1..=300).map(|i| format!(r##"<use id="u{i}" xlink:href="#u{}"/>"##, i - 1)).collect();
    let king = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="45" height="45"><defs><path id="u0" {triangle}/>{uses}</defs><use xlink:href="#u300"/></svg>"##
    );
    std::fs::write(set.join("wK.svg"), king).unwrap();
    let inside = root.clone();
    let reply = std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || Automation::new().with_root(&inside).unwrap().call("chess_pieces_import", &json!({ "from": "chained", "into": "pieces" })))
        .unwrap()
        .join()
        .unwrap();
    match reply {
        Err(ToolError::Failed(m)) => assert!(m.contains("wK") && m.contains("nested or chained too deeply"), "{m}"),
        other => panic!("imported: {other:?}"),
    }
    assert!(!root.join("pieces").exists(), "nothing written");
    let _ = std::fs::remove_dir_all(base);
}

/// `chess_pieces_import` given a folder of fonts (DiagPDF's `Fonts`, say) copies the chess fonts
/// into a fonts folder inside the root: each diagram font a set the picker lists, a figurine font
/// for the exports, a text font passed over. A different file of the same name waits for replace;
/// a folder outside the root is refused.
#[test]
fn chess_pieces_import_takes_a_folder_of_chess_fonts() {
    use pdfcraft_chessvision::pieces::test_font::font;
    let (base, root) = workdir("fonts-import");
    let fonts = root.join("DiagPDF");
    std::fs::create_dir_all(&fonts).unwrap();
    std::fs::write(fonts.join("LeipzigDG.ttf"), font("Chess Leipzig DG", "phbrqkojntwl+ ", true, 0)).unwrap();
    std::fs::write(fonts.join("ChessMerida.ttf"), font("Chess Merida", "pnbrqkomvtwl+ ", true, 0)).unwrap();
    std::fs::write(fonts.join("HastingsFigurine.TTF"), font("HastingsFigurine", "KQRBN", false, 0)).unwrap();
    std::fs::write(fonts.join("Plain.ttf"), font("Plain Sans", "abc", false, 0)).unwrap();
    let outside = base.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::copy(fonts.join("LeipzigDG.ttf"), outside.join("LeipzigDG.ttf")).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    match a.call("chess_pieces_import", &json!({ "from": outside.to_string_lossy(), "into": "fonts" })) {
        Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{m}"),
        other => panic!("accepted a folder outside the root: {other:?}"),
    }
    let done = ok(&mut a, "chess_pieces_import", json!({ "from": "DiagPDF", "into": "fonts" }));
    let got: Vec<(&str, &str)> =
        done["fonts"].as_array().unwrap().iter().map(|f| (f["name"].as_str().unwrap(), f["use"].as_str().unwrap())).collect();
    assert_eq!(got, [("Chess Merida", "pieces"), ("HastingsFigurine", "figurines"), ("Chess Leipzig DG", "pieces")], "{done:#}");
    assert!(done["fonts"][0]["token"].as_str().is_some_and(|t| t.starts_with("font:")), "{done:#}");
    assert!(done["fonts"][1]["token"].is_null());
    assert!(root.join("fonts/LeipzigDG.ttf").is_file() && !root.join("fonts/Plain.ttf").exists());
    // One font file on its own; a different one of the same name waits for replace.
    std::fs::write(fonts.join("LeipzigDG.ttf"), font("Chess Leipzig DG", "phbrqkojntwl+ *", true, 0)).unwrap();
    let again = ok(&mut a, "chess_pieces_import", json!({ "from": "DiagPDF/LeipzigDG.ttf", "into": "fonts" }));
    assert_eq!(again["exists"].as_array().map(Vec::len), Some(1), "{again:#}");
    let replaced = ok(&mut a, "chess_pieces_import", json!({ "from": "DiagPDF/LeipzigDG.ttf", "into": "fonts", "replace": true }));
    assert_eq!(replaced["fonts"][0]["name"], "Chess Leipzig DG", "{replaced:#}");
    // A folder of nothing but a text font has no chess font to import.
    std::fs::create_dir_all(root.join("text")).unwrap();
    std::fs::copy(fonts.join("Plain.ttf"), root.join("text/Plain.ttf")).unwrap();
    match a.call("chess_pieces_import", &json!({ "from": "text", "into": "fonts" })) {
        Err(ToolError::Failed(m)) => assert!(m.contains("no chess font"), "{m}"),
        other => panic!("imported a text font: {other:?}"),
    }
    let _ = std::fs::remove_dir_all(base);
}

/// Plan HC7: the diagrams' squares take a board theme (book hatches the dark squares), and the
/// default stays the boards' brown; the replacement draws the drawings asked for and says them in
/// words. A theme or drawing the tools do not know is refused.
#[test]
fn diagrams_take_a_board_theme_and_drawings() {
    let (base, root) = workdir("theme");
    let (mut a, doc) = opened(&root);
    let args = |theme: Option<&str>, out: &str| {
        let mut v = json!({ "doc": doc, "models_dir": "models", "out": out, "pieces": "geometric" });
        if let Some(t) = theme {
            v["board_theme"] = json!(t);
        }
        v
    };
    ok(&mut a, "chess_export_html", args(None, "brown.html"));
    ok(&mut a, "chess_export_html", args(Some("blue"), "blue.html"));
    ok(&mut a, "chess_export_html", args(Some("book"), "book.html"));
    let read = |name: &str| std::fs::read_to_string(root.join(name)).unwrap();
    let (brown, blue, book) = (read("brown.html"), read("blue.html"), read("book.html"));
    assert!(brown.contains("fill=\"#b58863\"") && !brown.contains("#7a96ac"), "brown by default");
    assert!(blue.contains("fill=\"#7a96ac\"") && !blue.contains("#b58863"), "blue's dark squares");
    let paths = |html: &str| html.matches("<path").count();
    assert_eq!(paths(&blue), paths(&brown), "a flat theme changes colours only");
    assert!(paths(&book) == paths(&brown) && book.len() > brown.len() + 2000, "the book's hatch: {} vs {}", book.len(), brown.len());
    match a.call("chess_export_html", &args(Some("cburnett"), "x.html")) {
        Err(ToolError::InvalidArgs(m)) => assert!(m.contains("board_theme") && m.contains("brown"), "{m}"),
        other => panic!("accepted an unknown theme: {other:?}"),
    }
    // The replacement: drawings described in words; bad ones refused.
    let generation = ok(&mut a, "chess_detect", json!({ "doc": doc }))["generation"].as_u64().unwrap();
    let replace = |drawings: &str| json!({ "doc": doc, "page": 1, "index": 1, "generation": generation, "placement": SICILIAN, "pieces": "geometric", "board_theme": "green", "drawings": drawings, "dry_run": true });
    let dry = ok(&mut a, "chess_replace_diagram", replace("[%cal Gb5c7][%csl Re4]"));
    assert_eq!(dry["drawings"], "red ring on e4, green arrow from b5 to c7", "{dry:#}");
    for bad in ["[%cal Xb5c7]", "an arrow", "[%csl Re9]"] {
        match a.call("chess_replace_diagram", &replace(bad)) {
            Err(ToolError::InvalidArgs(m)) => assert!(m.contains("drawings"), "{bad}: {m}"),
            other => panic!("accepted drawings {bad:?}: {other:?}"),
        }
    }
    let _ = std::fs::remove_dir_all(base);
}

/// A set PdfCraft ships is chosen by its id, whatever its case, and the result says it came from
/// the shipped sets.
#[test]
fn chess_replace_diagram_draws_with_a_shipped_piece_set() {
    let (base, root) = workdir("replace-shipped");
    let (mut a, doc) = opened(&root);
    let generation = ok(&mut a, "chess_detect", json!({ "doc": doc }))["generation"].as_u64().unwrap();
    for id in ["chessnut", "Kiwen-Suwi", "shapes", "classic", "PixelArt", "moves"] {
        let args = json!({ "doc": doc, "page": 1, "index": 1, "generation": generation, "placement": SICILIAN, "pieces": id, "dry_run": true });
        let dry = ok(&mut a, "chess_replace_diagram", args);
        assert_eq!(dry["pieces"]["source"], "bundled", "{dry:#}");
        assert_eq!(dry["pieces"]["family"].as_str(), Some(id.to_ascii_lowercase().as_str()), "{dry:#}");
        assert!(dry["pieces"]["error"].is_null(), "{dry:#}");
    }
    let _ = std::fs::remove_dir_all(base);
}

/// `content_draw` adds checked operators as one undo step and refuses fragments that name a
/// page resource or are unbalanced, saying why.
#[test]
fn content_draw_adds_checked_operators_and_refuses_the_rest() {
    let (base, root) = workdir("draw");
    let (mut a, doc) = opened(&root);
    let before = ok(&mut a, "chess_detect", json!({ "doc": doc }))["diagrams"].as_u64().unwrap();
    for (ops, needle) in [
        ("/Im1 Do", "not allowed"),
        ("q 0 0 10 10 re f", "q without a matching Q"),
        ("BT /PCHelv 12 Tf (x) Tj", "not closed with ET"),
        ("0 0 re f", "wrong operands"),
        ("", "no operators"),
    ] {
        let e = a.call("content_draw", &json!({ "doc": doc, "page": 1, "ops": ops })).unwrap_err();
        assert!(e.to_string().contains(needle), "{ops:?}: {e}");
    }
    assert_eq!(ok(&mut a, "doc_list", json!({}))["documents"][0]["dirty"], false);
    // A 4×4 checkerboard of 30 pt squares is too small a grid to be a board; a full 8×8 one is.
    let mut ops = String::from("0.4 g ");
    for rank in 0..8 {
        for file in 0..8 {
            if (rank + file) % 2 == 0 {
                ops.push_str(&format!("{} {} 15 15 re ", 360 + file * 15, 60 + rank * 15));
            }
        }
    }
    ops.push('f');
    let drawn = ok(&mut a, "content_draw", json!({ "doc": doc, "page": 1, "ops": ops }));
    assert_eq!(drawn["operators"], 34, "{drawn:#}");
    assert_eq!(ok(&mut a, "chess_detect", json!({ "doc": doc }))["diagrams"].as_u64().unwrap(), before + 1);
    ok(&mut a, "edit_undo", json!({ "doc": doc }));
    assert_eq!(ok(&mut a, "chess_detect", json!({ "doc": doc }))["diagrams"].as_u64().unwrap(), before);
    let _ = std::fs::remove_dir_all(base);
}

/// The page's three diagrams become three diagram blocks in reading order; the JSON and PGN come
/// inline or as files in the root, and the document is not changed.
#[test]
fn chess_document_reads_the_page_into_blocks_and_writes_json_and_pgn() {
    let (base, root) = workdir("document");
    let (mut a, doc) = opened(&root);
    let read = ok(&mut a, "chess_document", json!({ "doc": doc, "models_dir": "models", "include": ["json", "pgn"], "lang": "en" }));
    assert_eq!(
        (read["pages"].as_u64(), read["diagrams"].as_u64(), read["lang"].as_str(), read["lang_given"].as_bool()),
        (Some(1), Some(3), Some("en"), Some(true)),
        "{read:#}"
    );
    let blocks = read["document"]["pages"][0]["blocks"].as_array().unwrap();
    assert_eq!(blocks.iter().map(|b| b["type"].as_str().unwrap()).collect::<Vec<_>>(), ["diagram"; 3], "{read:#}");
    // The font diagram is read, with its link; the two others need the piece model.
    assert_eq!(blocks[0]["reading"]["fen"], "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", "{:#}", blocks[0]);
    assert!(blocks[0]["lichess_url"].as_str().unwrap().starts_with("https://lichess.org/analysis/"));
    assert!(blocks[1]["reading"].is_null() && blocks[2]["reading"].is_null(), "{blocks:#?}");
    assert!(read["pgn"].is_string());
    // To files inside the root.
    let files = ok(&mut a, "chess_document", json!({ "doc": doc, "out": "doc.json", "pgn_out": "games.pgn" }));
    assert!(files.get("document").is_none() && files.get("pgn").is_none(), "nothing inline unless asked: {files:#}");
    let written: Value = serde_json::from_str(&std::fs::read_to_string(root.join("doc.json")).unwrap()).unwrap();
    assert_eq!(written["pages"][0]["blocks"].as_array().unwrap().len(), 3);
    assert!(root.join("games.pgn").exists());
    assert_eq!(ok(&mut a, "doc_list", json!({}))["documents"][0]["dirty"], false, "reading is read-only");
    let _ = std::fs::remove_dir_all(base);
}

/// `out` and `pgn_out` are confined to `--root`, and nothing is written outside it. The same
/// call into the root succeeds, so the refusal comes from resolving the path.
#[test]
fn chess_document_outputs_outside_the_root_are_refused() {
    let (base, root) = workdir("document-confined");
    let (mut a, doc) = opened(&root);
    for key in ["out", "pgn_out"] {
        for dir in ["../outside/x.out".to_string(), base.join("outside").join("y.out").to_string_lossy().into_owned()] {
            match a.call("chess_document", &json!({ "doc": doc, key: dir })) {
                Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{key} {dir}: {m}"),
                other => panic!("{key} {dir} accepted: {other:?}"),
            }
        }
        ok(&mut a, "chess_document", json!({ "doc": doc, key: "inside.out" }));
    }
    assert_eq!(std::fs::read_dir(base.join("outside")).unwrap().count(), 0, "nothing was written outside");
    for (args, needle) in [
        (json!({ "doc": doc, "lang": "klingon" }), "lang"),
        (json!({ "doc": doc, "include": ["html"] }), "include"),
        (json!({ "doc": doc, "pages": [2] }), "out of range"),
    ] {
        let e = a.call("chess_document", &args).unwrap_err();
        assert!(e.to_string().contains(needle), "{args}: {e}");
    }
    let _ = std::fs::remove_dir_all(base);
}

/// The book's PGN of `moves.pdf`'s line, the Ruy Lopez to 3...a6.
const RUY_PGN: &str = "[Event \"Chapter 1\"]\n[White \"Ruy\"]\n\n1.e4 e5 2.Nf3 Nc6 3.Bb5 a6 *\n";

/// A book's own PGN links the text's moves: those the reader played are confirmed, and the two
/// after a misprinted number, which the reader stopped at, are recovered with the reader's status
/// kept. The links come in the document JSON, the summary says which game the page discusses,
/// and nothing in the PDF changes.
#[test]
fn chess_document_links_the_moves_to_the_books_pgn() {
    let (base, root) = workdir("document-reference");
    std::fs::write(root.join("moves.pdf"), text_pdf("1.e4 e5 2.Nf3 Nc6 5.Bb5 a6")).unwrap();
    std::fs::write(root.join("book.pgn"), RUY_PGN).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "moves.pdf" }))["doc"].as_u64().unwrap();
    let args = json!({ "doc": doc, "lang": "en", "include": ["json"], "reference_pgn": "book.pgn" });
    let read = ok(&mut a, "chess_document", args);
    let r = &read["reference"];
    assert_eq!((r["pgn"].as_str(), r["games"].as_u64(), r["moves"].as_u64()), (Some("book.pgn"), Some(1), Some(6)), "{r:#}");
    assert_eq!(r["linked"], json!({ "confirmed": 4, "recovered": 2, "conflict": 0, "absent": 0 }), "{r:#}");
    assert_eq!(r["pages"], json!([{ "page": 1, "game": 1, "name": "Chapter 1 · Ruy" }]));
    assert_eq!((r["warnings"].as_array().map(Vec::len), r["stopped_games"].as_array().map(Vec::len)), (Some(0), Some(0)));
    assert_eq!(r["walked_again"], false, "no diagram the PGN confirmed: nothing walked again");
    let inlines = read["document"]["pages"][0]["blocks"][0]["inlines"].as_array().unwrap();
    let moves: Vec<&Value> = inlines.iter().filter(|i| i["type"] == "move").collect();
    assert_eq!(moves.len(), 6, "{inlines:#?}");
    assert_eq!(moves[0]["reference"], json!({ "kind": "confirmed", "game": 0, "node": 1 }));
    assert_eq!((moves[4]["status"].as_str(), &moves[4]["reference"]["kind"]), (Some("out_of_sequence"), &json!("recovered")), "{:#}", moves[4]);
    assert_eq!(moves[4]["review"], json!([{ "flag": "from_reference", "san": "Bb5" }]));
    // A recovered move carries the position after the PGN's move (plan A9-N2), for the exports.
    let a6 = "r1bqkbnr/1ppp1ppp/p1n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 0 4";
    assert_eq!(moves[5]["reference"], json!({ "kind": "recovered", "game": 0, "node": 6, "fen": a6 }));
    // Without the PGN, no link and no summary.
    let plain = ok(&mut a, "chess_document", json!({ "doc": doc, "lang": "en", "include": ["json"] }));
    assert!(plain["reference"].is_null() && !plain["document"].to_string().contains("reference"), "{plain:#}");
    // A PGN of another book is said to be one.
    std::fs::write(root.join("other.pgn"), "1.d4 d5 2.c4 *").unwrap();
    let other = ok(&mut a, "chess_document", json!({ "doc": doc, "lang": "en", "reference_pgn": "other.pgn" }));
    let warnings = other["reference"]["warnings"].as_array().unwrap();
    assert!(warnings.iter().any(|w| w.as_str().unwrap().contains("does not look like this book's")), "{other:#}");
    assert_eq!(ok(&mut a, "doc_list", json!({}))["documents"][0]["dirty"], false, "reading is read-only");
    let _ = std::fs::remove_dir_all(base);
}

/// `reference_pgn` is confined to `--root`: a PGN that exists outside it, and links when copied in,
/// is refused by relative and absolute path alike. A missing file, a PGN with no moves and one
/// over 32 MiB are refused, saying so.
#[test]
fn chess_document_reference_pgn_outside_the_root_is_refused() {
    let (base, root) = workdir("document-reference-confined");
    std::fs::write(root.join("moves.pdf"), text_pdf("1.e4 e5 2.Nf3 Nc6")).unwrap();
    std::fs::write(base.join("outside").join("book.pgn"), RUY_PGN).unwrap();
    std::fs::write(root.join("book.pgn"), RUY_PGN).unwrap();
    std::fs::write(root.join("huge.pgn"), " ".repeat((32 << 20) + 1)).unwrap();
    std::fs::write(root.join("empty.pgn"), "[Event \"x\"]\n\n*\n").unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "moves.pdf" }))["doc"].as_u64().unwrap();
    let inside = ok(&mut a, "chess_document", json!({ "doc": doc, "lang": "en", "reference_pgn": "book.pgn" }));
    assert_eq!(inside["reference"]["linked"]["confirmed"], 4, "the same PGN links inside the root: {inside:#}");
    for path in ["../outside/book.pgn".to_string(), base.join("outside").join("book.pgn").to_string_lossy().into_owned()] {
        match a.call("chess_document", &json!({ "doc": doc, "lang": "en", "reference_pgn": path })) {
            Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{path}: {m}"),
            other => panic!("{path} accepted: {other:?}"),
        }
    }
    for (path, needle) in [("missing.pgn", "missing.pgn"), ("empty.pgn", "no moves"), ("huge.pgn", "more than 32 MiB")] {
        let e = a.call("chess_document", &json!({ "doc": doc, "reference_pgn": path })).unwrap_err();
        assert!(e.to_string().contains(needle), "{path}: {e}");
    }
    let _ = std::fs::remove_dir_all(base);
}

/// Plan "Carregar PGN do livro", R3: with the book's PGN, a diagram whose pieces the PGN has is
/// confirmed (and counted as reference by `chess_diagram_states`), and one a square from a linked
/// position gets a suggestion with its reading left alone. Nothing is written to the corrections.
#[test]
fn the_books_pgn_confirms_a_diagram_and_suggests_a_near_one_without_writing_a_correction() {
    let (base, root) = workdir("document-reference-diagrams");
    std::fs::write(root.join("book.pgn"), RUY_PGN).unwrap();
    // The Merida diagram with no pawn on h7 (a light square: a blank), and the game's moves under it.
    let mut no_h7 = MERIDA_START;
    no_h7[1] = "OoOoOoO ";
    std::fs::write(root.join("near.pdf"), chess_pdf_with(&no_h7, Some("1.e4 e5 2.Nf3 Nc6"))).unwrap();
    let store = root.join(".pdfcraft").join("chess-corrections");
    let (mut a, doc) = opened(&root);
    let args = json!({ "doc": doc, "lang": "en", "include": ["json"], "models_dir": "models", "reference_pgn": "book.pgn" });
    let read = ok(&mut a, "chess_document", args);
    assert_eq!(read["reference"]["diagrams"], json!({ "linked": 1, "confirmed": 1, "suggested": 0 }), "{:#}", read["reference"]);
    let diagram = &read["document"]["pages"][0]["blocks"][0];
    assert_eq!((diagram["type"].as_str(), &diagram["reference"]["kind"]), (Some("diagram"), &json!("confirmed")), "{diagram:#}");
    // The reading stays what was printed; the diagram shows the PGN's position (plan A9-L6b).
    assert!(diagram["reference"]["fen"].as_str().is_some_and(|f| f.ends_with(" w KQkq - 0 1")), "{diagram:#}");
    assert!(diagram["reference"]["before"].is_null() && diagram["reading"]["side_source"].is_string(), "{diagram:#}");
    // The reading only assumed the side the PGN gives: the moves were walked again from the PGN's
    // position (plan A9-L8, A2-11), and the reply says so.
    assert_eq!(
        (diagram["reading"]["side_source"].as_str(), &read["reference"]["walked_again"]),
        (Some("assumed"), &json!(true)),
        "{:#}",
        read["reference"]
    );
    let states = |a: &mut Automation, doc: u64, pgn: Option<&str>| {
        let mut args = json!({ "doc": doc, "models_dir": "models" });
        if let Some(pgn) = pgn {
            args["reference_pgn"] = json!(pgn);
        }
        ok(a, "chess_diagram_states", args)
    };
    let with = states(&mut a, doc, Some("book.pgn"));
    assert_eq!((with["states"]["reference"].as_u64(), with["states"]["read"].as_u64()), (Some(1), Some(0)), "{with:#}");
    assert_eq!((with["reference"]["pgn"].as_str(), with["reference"]["moves"].as_u64()), (Some("book.pgn"), Some(6)), "{with:#}");
    let without = states(&mut a, doc, None);
    assert_eq!((without["states"]["reference"].as_u64(), without["states"]["read"].as_u64()), (Some(0), Some(1)), "{without:#}");
    assert!(without["reference"].is_null());
    // One square off: a suggestion, the reading as read.
    let near = ok(&mut a, "doc_open", json!({ "path": "near.pdf" }))["doc"].as_u64().unwrap();
    let args = json!({ "doc": near, "lang": "en", "include": ["json"], "models_dir": "models", "reference_pgn": "book.pgn" });
    let read = ok(&mut a, "chess_document", args);
    assert_eq!(read["reference"]["diagrams"], json!({ "linked": 0, "confirmed": 0, "suggested": 1 }), "{:#}", read["reference"]);
    let blocks = read["document"]["pages"][0]["blocks"].as_array().unwrap();
    let diagram = blocks.iter().find(|b| b["type"] == "diagram").unwrap();
    assert_eq!(diagram["reference"]["kind"], "suggested", "{diagram:#}");
    assert_eq!(diagram["reference"]["changes"], json!([{ "square": "h7", "from": null, "to": "p" }]), "{diagram:#}");
    assert_eq!(diagram["reference"]["fen"], "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
    assert!(diagram["reading"]["fen"].as_str().unwrap().starts_with("rnbqkbnr/ppppppp1/"), "{diagram:#}");
    let near_states = states(&mut a, near, Some("book.pgn"));
    assert_eq!(near_states["states"]["reference"], 0, "a suggestion is not a confirmation: {near_states:#}");
    // Neither reading nor counting wrote a correction.
    assert!(std::fs::read_dir(&store).map_or(true, |mut d| d.next().is_none()), "a correction was written to {}", store.display());
    assert_eq!(ok(&mut a, "chess_correction_list", json!({ "doc": near }))["count"], 0);
    // The store stays inside the root, as does the PGN.
    match a.call("chess_diagram_states", &json!({ "doc": doc, "reference_pgn": "../outside/book.pgn" })) {
        Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{m}"),
        other => panic!("a PGN outside the root accepted: {other:?}"),
    }
    let _ = std::fs::remove_dir_all(base);
}

/// Plan "Carregar PGN do livro", R4: chess_export_pgn with the book's PGN writes that PGN's games,
/// every move kept, with the book's text as comments and the origin's tags; the PGN is confined to
/// the root.
#[test]
fn chess_export_pgn_writes_the_books_pgn_with_its_text() {
    use pdfcraft_engine::chess::pdfcraft_chess::game::{Game, split_pgn};
    let (base, root) = workdir("export-reference");
    std::fs::write(root.join("moves.pdf"), text_pdf("1.e4 e5 2.Nf3 Nc6 is the main line. 3.Bb5 a6")).unwrap();
    std::fs::write(root.join("book.pgn"), RUY_PGN).unwrap();
    std::fs::write(base.join("outside").join("book.pgn"), RUY_PGN).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "moves.pdf" }))["doc"].as_u64().unwrap();
    let args = json!({ "doc": doc, "lang": "en", "out": "annotated.pgn", "title": "Ruy Book", "reference_pgn": "book.pgn" });
    let made = ok(&mut a, "chess_export_pgn", args);
    assert_eq!(
        made["reference"],
        json!({ "pgn": "book.pgn", "games": 1, "moves": 6, "commented": 1, "book_only": 0, "diagrams": 0, "linked": { "confirmed": 6, "recovered": 0, "conflict": 0, "absent": 0 } }),
        "{made:#}"
    );
    let pgn = std::fs::read_to_string(root.join("annotated.pgn")).unwrap();
    let games = split_pgn(&pgn, 10);
    assert_eq!(games.len(), 1, "{pgn}");
    let (game, report) = Game::from_pgn_report(games[0]).unwrap();
    assert_eq!(report.stopped, None, "{pgn}");
    assert_eq!(game.moves().len(), 6, "{pgn}");
    assert_eq!((game.tag("White"), game.tag("PdfPage"), game.tag("SourceTitle")), (Some("Ruy"), Some("1"), Some("Ruy Book")), "{pgn}");
    assert!(pgn.contains("Nc6 {is the main line.}"), "{pgn}");
    // Without the PGN, the games read from the text, as before.
    let plain = ok(&mut a, "chess_export_pgn", json!({ "doc": doc, "lang": "en", "out": "plain.pgn" }));
    assert!(plain["reference"].is_null(), "{plain:#}");
    // The PGN stays inside the root, and nothing is written when it is refused.
    match a.call("chess_export_pgn", &json!({ "doc": doc, "out": "refused.pgn", "reference_pgn": "../outside/book.pgn" })) {
        Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{m}"),
        other => panic!("a PGN outside the root accepted: {other:?}"),
    }
    assert!(!root.join("refused.pgn").exists());
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-N2 (A8-03): every export takes the book's PGN and the user's games, not only the PGN
/// export. The book's variation lost its brackets, so the reader could not play White's a6 after
/// 3...Nf6; the HTML gives that move the PGN's position, marked as the PGN's, its printed text and
/// the reader's status kept. The user's games (games_pgn) link too, before the book's PGN, and
/// alone they give the PGN export its games; outside the root, they are refused.
#[test]
fn every_export_takes_the_books_pgn_and_the_users_games() {
    use pdfcraft_engine::chess::pdfcraft_chess::game::Game;
    let (base, root) = workdir("export-one-truth");
    std::fs::write(root.join("line.pdf"), text_pdf("1.e4 e5 2.Nf3 Nc6 3.Bb5 Nf6 a6 4.Ba4")).unwrap();
    std::fs::write(root.join("book.pgn"), "[Event \"Ruy\"]\n\n1.e4 e5 2.Nf3 Nc6 3.Bb5 a6 (3...Nf6 4.O-O) 4.Ba4 *\n").unwrap();
    std::fs::write(root.join("mine.pgn"), "[Event \"Mine\"]\n\n1.e4 e5 2.Nf3 Nc6 3.Bb5 a6 *\n").unwrap();
    std::fs::write(base.join("outside").join("mine.pgn"), "1.e4 e5 *\n").unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "line.pdf" }))["doc"].as_u64().unwrap();
    let mut a6 = Game::standard();
    for m in ["e4", "e5", "Nf3", "Nc6", "Bb5", "a6"] {
        a6.play_san(m).unwrap();
    }
    let marked = format!("data-fen=\"{}\" data-reference=\"recovered\" data-reference-san=\"a6\" data-status=\"illegal\"", a6.fen());
    let made = ok(&mut a, "chess_export_html", json!({ "doc": doc, "lang": "en", "out": "book.html", "reference_pgn": "book.pgn" }));
    // 4.Ba4, played from the wrong position, is in conflict with the PGN's.
    assert_eq!(made["reference"]["linked"], json!({ "confirmed": 6, "recovered": 1, "conflict": 1, "absent": 0 }), "{made:#}");
    assert!(made["games_reference"].is_null(), "{made:#}");
    let html = std::fs::read_to_string(root.join("book.html")).unwrap();
    assert!(html.contains(&marked), "{html}");
    // Without a PGN the move has no position, as before.
    ok(&mut a, "chess_export_html", json!({ "doc": doc, "lang": "en", "out": "plain.html" }));
    assert!(!std::fs::read_to_string(root.join("plain.html")).unwrap().contains("data-reference"));
    // The user's games link first; the book's PGN takes what they do not have.
    let both = ok(
        &mut a,
        "chess_export_html",
        json!({ "doc": doc, "lang": "en", "out": "both.html", "reference_pgn": "book.pgn", "games_pgn": "mine.pgn" }),
    );
    assert_eq!(both["games_reference"]["linked"], json!({ "confirmed": 5, "recovered": 1, "conflict": 0, "absent": 2 }), "{both:#}");
    assert!(std::fs::read_to_string(root.join("both.html")).unwrap().contains(&marked));
    // Alone, the user's games are the PGN export's games, with the book's text.
    let pgn = ok(&mut a, "chess_export_pgn", json!({ "doc": doc, "lang": "en", "out": "mine-annotated.pgn", "games_pgn": "mine.pgn" }));
    assert_eq!((pgn["reference"]["pgn"].as_str(), pgn["reference"]["games"].as_u64()), (Some("mine.pgn"), Some(1)), "{pgn:#}");
    assert!(std::fs::read_to_string(root.join("mine-annotated.pgn")).unwrap().contains("[Event \"Mine\"]"));
    // games_pgn stays inside the root, and nothing is written when it is refused.
    match a.call("chess_export_html", &json!({ "doc": doc, "out": "refused.html", "games_pgn": "../outside/mine.pgn" })) {
        Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{m}"),
        other => panic!("games outside the root accepted: {other:?}"),
    }
    assert!(!root.join("refused.html").exists());
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-N19: `chess_errata` lists a knight printed taking on an empty d8 and a check printed on
/// a move that gives none as two CSV rows with their page and move, inline or to a file inside the
/// root; as Markdown too. With the book's PGN, a move in conflict with it on the born-digital page
/// is a row to check (A9-N19b), unless the user kept the book's move in the app, which is counted
/// instead; a mark the position does not bear out is a misprint, listed first.
#[test]
fn chess_errata_lists_what_the_book_printed_that_its_moves_do_not_bear_out() {
    let (base, root) = workdir("errata");
    std::fs::write(root.join("marks.pdf"), text_pdf("1.Nf3 d5 2.Ng5+ Qd6 3.Ne6 Qb4 4.Nxd8 Kxd8")).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "marks.pdf" }))["doc"].as_u64().unwrap();
    let csv = ok(&mut a, "chess_errata", json!({ "doc": doc, "lang": "en" }));
    assert_eq!(
        csv["text"].as_str().unwrap().lines().collect::<Vec<_>>(),
        [
            "page,page_label,move,printed,issue,expected,detail,read_from,kind",
            "1,1,2.,2.Ng5+,check_mark,Ng5,\"printed with a check, but Ng5 gives none\",text,misprint",
            "1,1,4.,4.Nxd8,capture_mark,Nd8,\"printed as a capture, but Nd8 takes nothing\",text,misprint",
        ],
        "{csv:#}"
    );
    assert_eq!(csv["rows"], 2);
    assert_eq!(csv["issues"], json!({ "capture_mark": 1, "check_mark": 1, "mate_mark": 0, "move_number": 0, "book_pgn": 0, "refuted_sign": 0 }));
    assert_eq!((&csv["kind"], &csv["kinds"]), (&json!("all"), &json!({ "misprint": 2, "check": 0, "engine": 0 })));
    assert_eq!((csv["born_digital_pages"].as_u64(), csv["ocr_pages"].as_u64(), &csv["reference"]), (Some(1), Some(0), &Value::Null));
    // As Markdown, to a file inside the root, and nothing inline.
    let md = ok(&mut a, "chess_errata", json!({ "doc": doc, "lang": "en", "format": "markdown", "out": "errata.md", "title": "Marks" }));
    assert!(md.get("text").is_none() && md["out"] == "errata.md", "{md:#}");
    let written = std::fs::read_to_string(root.join("errata.md")).unwrap();
    assert!(written.starts_with("# Notation errata: Marks\n\n| Page |"), "{written}");
    // `4\.` reads `4.` (escaped where a line may start a list, as the Markdown export escapes it).
    assert!(written.contains("| 1 | 1 | 4\\. | 4.Nxd8 | capture mark | Nd8 |") && written.contains("| text layer | misprint |\n"), "{written}");
    // With bom, Excel's byte order mark first.
    ok(&mut a, "chess_errata", json!({ "doc": doc, "lang": "en", "out": "errata.csv", "bom": true }));
    assert!(std::fs::read(root.join("errata.csv")).unwrap().starts_with(b"\xEF\xBB\xBFpage,"));
    // Confined to the root, and nothing is written outside it.
    for out in ["../outside/e.csv".to_string(), base.join("outside").join("e.csv").to_string_lossy().into_owned()] {
        match a.call("chess_errata", &json!({ "doc": doc, "out": out })) {
            Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{out}: {m}"),
            other => panic!("{out} accepted: {other:?}"),
        }
    }
    assert_eq!(std::fs::read_dir(base.join("outside")).unwrap().count(), 0, "nothing was written outside");
    let e = a.call("chess_errata", &json!({ "doc": doc, "format": "xlsx" })).unwrap_err();
    assert!(e.to_string().contains("format"), "{e}");
    let e = a.call("chess_errata", &json!({ "doc": doc, "kind": "erratum" })).unwrap_err();
    assert!(e.to_string().contains("kind"), "{e}");

    // The book's 1...c5 is not in its PGN, which plays 2.Nf3 after 1...e5; a row to check (plan
    // A9-N19b), after the misprint printed later on the page.
    std::fs::write(root.join("line.pdf"), text_pdf("1.e4 e5 (1...c5 2.Nf3) 2.Nf3 Nc6 3.Bxb5")).unwrap();
    std::fs::write(root.join("book.pgn"), "[Event \"Chapter 1\"]\n\n1.e4 e5 2.Nf3 Nc6 3.Bb5 *\n").unwrap();
    let line = ok(&mut a, "doc_open", json!({ "path": "line.pdf" }))["doc"].as_u64().unwrap();
    let pgn = ok(&mut a, "chess_errata", json!({ "doc": line, "lang": "en", "reference_pgn": "book.pgn" }));
    let rows: Vec<&str> = pgn["text"].as_str().unwrap().lines().skip(1).collect();
    assert_eq!(rows.len(), 2, "{pgn:#}");
    assert!(rows[0].starts_with("1,1,3.,3.Bxb5,capture_mark,Bb5,") && rows[0].ends_with(",text,misprint"), "{rows:?}");
    assert!(rows[1].starts_with("1,1,2.,2.Nf3,book_pgn,2.Nf3,\"the book's PGN (game 1, Chapter 1) plays 2.Nf3 from another position;"), "{rows:?}");
    assert!(rows[1].ends_with(",text,check"), "{rows:?}");
    assert_eq!(pgn["kinds"], json!({ "misprint": 1, "check": 1, "engine": 0 }), "{pgn:#}");
    // One kind only; the counts of both stay.
    for (kind, issue) in [("misprint", "capture_mark"), ("check", "book_pgn")] {
        let only = ok(&mut a, "chess_errata", json!({ "doc": line, "lang": "en", "reference_pgn": "book.pgn", "kind": kind }));
        let listed: Vec<&str> = only["text"].as_str().unwrap().lines().skip(1).collect();
        assert_eq!((listed.len(), &only["kind"], &only["kinds"]), (1, &json!(kind), &pgn["kinds"]), "{only:#}");
        assert!(listed[0].contains(&format!(",{issue},")) && listed[0].ends_with(&format!(",{kind}")), "{listed:?}");
    }
    assert_eq!((pgn["reference"]["kept_as_printed"].as_u64(), pgn["reference"]["not_judged"].as_u64()), (Some(0), Some(0)), "{pgn:#}");
    // The user kept the book's move in the app (no tool makes the choice): no row, counted.
    let set = ok(&mut a, "chess_reference_set", json!({ "doc": line, "path": "book.pgn" }));
    let read = ok(&mut a, "chess_document", json!({ "doc": line, "lang": "en", "include": ["json"] }));
    let at = read["document"]["pages"][0]["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .find_map(|(b, block)| {
            let inlines = block["inlines"].as_array()?;
            inlines.iter().position(|i| i["reference"]["kind"] == "conflict").map(|i| (b, i))
        })
        .unwrap_or_else(|| panic!("no move in conflict: {read:#}"));
    let file = root.join(".pdfcraft/chess-reference").join(set["file"].as_str().unwrap());
    let mut kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    kept["decisions"] =
        json!([{ "page": 0, "block": at.0, "inline": at.1, "san": "Nf3", "san_read": "Nf3", "ordinal": 0, "choice": "book", "pgn_san": "Nf3" }]);
    std::fs::write(&file, serde_json::to_vec(&kept).unwrap()).unwrap();
    let decided = ok(&mut a, "chess_errata", json!({ "doc": line, "lang": "en" }));
    assert_eq!((decided["rows"].as_u64(), decided["reference"]["kept_as_printed"].as_u64()), (Some(1), Some(1)), "{decided:#}");
    assert_eq!(decided["kinds"], json!({ "misprint": 1, "check": 0, "engine": 0 }), "the misprint stays: {decided:#}");
    assert_eq!(ok(&mut a, "doc_list", json!({}))["documents"][0]["dirty"], false, "reading is read-only");
    let _ = std::fs::remove_dir_all(base);
}

/// `chess_conflicts` lists the moves in conflict with the book's PGN, as many as the link counts,
/// and `chess_reference_decide` keeps the choice on one, which `chess_conflicts`, `chess_errata` and
/// `chess_reference_status` then show; a place with no conflict, a document with no PGN and a path
/// outside the root are refused.
#[test]
fn the_conflicts_with_the_books_pgn_are_listed_and_decided() {
    let (base, root) = workdir("conflicts");
    std::fs::write(root.join("line.pdf"), text_pdf("1.e4 e5 (1...c5 2.Nf3) 2.Nf3 Nc6 3.Bb5")).unwrap();
    std::fs::write(root.join("book.pgn"), "[Event \"Chapter 1\"]\n\n1.e4 e5 2.Nf3 Nc6 3.Bb5 *\n").unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "line.pdf" }))["doc"].as_u64().unwrap();
    let e = a.call("chess_conflicts", &json!({ "doc": doc })).unwrap_err().to_string();
    assert!(e.contains("no book's PGN is kept"), "{e}");
    // With a PGN given, listed; none is kept, so there is nothing to keep a choice with.
    let given = ok(&mut a, "chess_conflicts", json!({ "doc": doc, "lang": "en", "reference_pgn": "book.pgn" }));
    assert_eq!((given["rows"].as_u64(), given["review"].as_u64()), (Some(1), Some(1)), "{given:#}");
    // Of every page, in the book's order.
    const LINE: &str = "BT /F1 11 Tf 60 730 Td (1.e4 e5 \\(1...c5 2.Nf3\\) 2.Nf3 Nc6 3.Bb5) Tj ET\n";
    std::fs::write(root.join("two.pdf"), text_pages(&[(LINE, 0), (LINE, 0)])).unwrap();
    let two = ok(&mut a, "doc_open", json!({ "path": "two.pdf" }))["doc"].as_u64().unwrap();
    let given = ok(&mut a, "chess_conflicts", json!({ "doc": two, "lang": "en", "reference_pgn": "book.pgn" }));
    let pages: Vec<_> = given["conflicts"].as_array().unwrap().iter().map(|c| c["page"].as_u64()).collect();
    assert_eq!(pages, [Some(1), Some(2)], "{given:#}");
    ok(&mut a, "chess_reference_set", json!({ "doc": doc, "path": "book.pgn" }));
    let list = ok(&mut a, "chess_conflicts", json!({ "doc": doc, "lang": "en" }));
    assert_eq!(list["reference"]["linked"]["conflict"], list["rows"], "as many as the link counts: {list:#}");
    let c = &list["conflicts"][0];
    assert_eq!(
        (&c["page"], &c["printed"], &c["pgn_move"], &c["game"], &c["read_from"], &c["choice"]),
        (&json!(1), &json!("2.Nf3"), &json!("2.Nf3"), &json!("Chapter 1"), &json!("text"), &Value::Null),
        "{list:#}"
    );
    let place = |choice: &str| json!({ "doc": doc, "lang": "en", "page": c["page"], "block": c["block"], "inline": c["inline"], "choice": choice });
    // No conflict there, no such page, no such choice.
    let mut elsewhere = place("book");
    elsewhere["inline"] = json!(9999);
    let e = a.call("chess_reference_decide", &elsewhere).unwrap_err().to_string();
    assert!(e.contains("no move in conflict"), "{e}");
    for (key, value) in [("page", json!(0)), ("block", json!(-1)), ("inline", json!(5_000_000_000_i64)), ("choice", json!("both"))] {
        let mut wrong = place("book");
        wrong[key] = value;
        assert!(a.call("chess_reference_decide", &wrong).is_err(), "{key}");
    }
    assert_eq!(ok(&mut a, "chess_reference_status", json!({ "doc": doc }))["decisions"], 0);
    // Kept, and seen by the list, by the errata (the book's move stands) and by the status.
    let kept = ok(&mut a, "chess_reference_decide", place("book"));
    assert_eq!((&kept["choice"], &kept["decisions"], &kept["pgn_move"]), (&json!("book"), &json!(1), &json!("2.Nf3")), "{kept:#}");
    let errata = ok(&mut a, "chess_errata", json!({ "doc": doc, "lang": "en" }));
    assert_eq!((errata["rows"].as_u64(), errata["reference"]["kept_as_printed"].as_u64()), (Some(0), Some(1)), "{errata:#}");
    // Chosen again, the later choice stands, in place of the first.
    assert_eq!(ok(&mut a, "chess_reference_decide", place("pgn"))["decisions"], 1);
    let decided = ok(&mut a, "chess_conflicts", json!({ "doc": doc, "lang": "en", "show": "decided", "format": "csv" }));
    let text = decided["text"].as_str().unwrap();
    assert!(text.starts_with("page,page_label,move,printed,pgn_move,game,detail,read_from,choice\r\n1,1,2.,2.Nf3,2.Nf3,Chapter 1,"), "{text}");
    assert!(text.ends_with(",text,pgn\r\n"), "{text}");
    let review = ok(&mut a, "chess_conflicts", json!({ "doc": doc, "lang": "en", "show": "review" }));
    assert_eq!(
        (&review["rows"], &review["review"], &review["decided"], &review["conflicts"]),
        (&json!(0), &json!(0), &json!(1), &json!([])),
        "{review:#}"
    );
    // Undone, it is to review again, and its row an erratum again; undone twice, there was none.
    let undone = ok(&mut a, "chess_reference_decide", place("none"));
    assert_eq!((&undone["choice"], &undone["undone"], &undone["decisions"]), (&Value::Null, &json!(true), &json!(0)), "{undone:#}");
    assert_eq!(ok(&mut a, "chess_reference_decide", place("none"))["undone"], false);
    let list = ok(&mut a, "chess_conflicts", json!({ "doc": doc, "lang": "en" }));
    assert_eq!((&list["review"], &list["decided"], &list["conflicts"][0]["choice"]), (&json!(1), &json!(0), &Value::Null), "{list:#}");
    assert_eq!(ok(&mut a, "chess_errata", json!({ "doc": doc, "lang": "en" }))["rows"], 1);
    ok(&mut a, "chess_reference_decide", place("pgn"));
    // To a file inside the root, never outside.
    ok(&mut a, "chess_conflicts", json!({ "doc": doc, "lang": "en", "format": "markdown", "out": "conflicts.md", "title": "Line" }));
    let md = std::fs::read_to_string(root.join("conflicts.md")).unwrap();
    assert!(md.starts_with("# Conflicts with the book's PGN: Line\n\n| Page |") && md.contains("| pgn |\n"), "{md}");
    for bad in [json!({ "doc": doc, "out": "../outside/c.csv" }), json!({ "doc": doc, "reference_store": "../outside/store" })] {
        assert!(a.call("chess_conflicts", &bad).unwrap_err().to_string().contains("outside"), "{bad}");
    }
    let mut outside = place("book");
    outside["reference_store"] = json!("../outside/store");
    assert!(a.call("chess_reference_decide", &outside).unwrap_err().to_string().contains("outside"));
    assert_eq!(std::fs::read_dir(base.join("outside")).unwrap().count(), 0, "nothing was written outside");
    assert_eq!(ok(&mut a, "doc_list", json!({}))["documents"][0]["dirty"], false, "the document is not changed");
    let _ = std::fs::remove_dir_all(base);
}

/// Plan "Carregar PGN do livro", R5: `chess_reference_set` keeps a copy of the book's PGN with the
/// document, and `chess_document`, `chess_diagram_states` and `chess_export_pgn` use it when not
/// given `reference_pgn` (unless `reference` is false), even after the PGN file is gone and after
/// the document is saved as another file. Setting again replaces it; clearing removes it. The PGN
/// and the store stay inside the root.
#[test]
fn the_books_pgn_kept_with_the_document_is_used_until_it_is_removed() {
    let (base, root) = workdir("reference-kept");
    std::fs::write(root.join("moves.pdf"), text_pdf("1.e4 e5 2.Nf3 Nc6 5.Bb5 a6")).unwrap();
    std::fs::write(root.join("book.pgn"), RUY_PGN).unwrap();
    std::fs::write(root.join("empty.pgn"), "[Event \"x\"]\n\n*\n").unwrap();
    std::fs::write(base.join("outside").join("book.pgn"), RUY_PGN).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "moves.pdf" }))["doc"].as_u64().unwrap();
    let status = ok(&mut a, "chess_reference_status", json!({ "doc": doc }));
    assert_eq!(status["kept"], false, "{status:#}");
    let plain = ok(&mut a, "chess_document", json!({ "doc": doc, "lang": "en" }));
    assert!(plain["reference"].is_null() && plain["reference_kept"]["kept"] == false, "{plain:#}");

    let set = ok(&mut a, "chess_reference_set", json!({ "doc": doc, "path": "book.pgn" }));
    assert_eq!(
        (&set["kept"], &set["name"], &set["games"], &set["moves"], &set["replaced"]),
        (&json!(true), &json!("book.pgn"), &json!(1), &json!(6), &json!(false)),
        "{set:#}"
    );
    assert_eq!(set["bytes"], RUY_PGN.len());
    let file = root.join(".pdfcraft/chess-reference").join(set["file"].as_str().unwrap());
    assert!(file.is_file(), "{set:#}");
    // The work folder's name is in every path under it, and in none of what is kept.
    assert!(!std::fs::read_to_string(&file).unwrap().contains("reference-kept"), "no path is kept");

    // The PGN file can go: the document keeps its copy.
    std::fs::remove_file(root.join("book.pgn")).unwrap();
    let read = ok(&mut a, "chess_document", json!({ "doc": doc, "lang": "en" }));
    assert_eq!(read["reference"]["pgn"], "book.pgn", "{read:#}");
    assert_eq!(read["reference"]["linked"], json!({ "confirmed": 4, "recovered": 2, "conflict": 0, "absent": 0 }), "{read:#}");
    assert_eq!(read["reference_kept"]["hash"], set["hash"]);
    let off = ok(&mut a, "chess_document", json!({ "doc": doc, "lang": "en", "reference": false }));
    assert!(off["reference"].is_null() && off["reference_kept"].is_null(), "{off:#}");
    let states = ok(&mut a, "chess_diagram_states", json!({ "doc": doc }));
    assert_eq!(states["reference"], json!({ "pgn": "book.pgn", "games": 1, "moves": 6 }), "{states:#}");
    let made = ok(&mut a, "chess_export_pgn", json!({ "doc": doc, "lang": "en", "out": "annotated.pgn" }));
    assert_eq!(made["reference"]["games"], 1, "{made:#}");
    assert!(std::fs::read_to_string(root.join("annotated.pgn")).unwrap().contains("[White \"Ruy\"]"));

    // Saved as another file, the document keeps its PGN.
    let saved = ok(&mut a, "doc_save", json!({ "doc": doc, "path": "saved.pdf" }));
    assert_eq!(saved["chess_reference"], "kept for the saved file", "{saved:#}");
    let mut b = Automation::new().with_root(&root).unwrap();
    let again = ok(&mut b, "doc_open", json!({ "path": "saved.pdf" }))["doc"].as_u64().unwrap();
    let reopened = ok(&mut b, "chess_document", json!({ "doc": again, "lang": "en" }));
    assert_eq!(reopened["reference"]["linked"]["recovered"], 2, "{reopened:#}");

    // Set again: replaced. A PGN with no game, or outside the root, is refused and changes nothing.
    std::fs::write(root.join("other.pgn"), "[Event \"B\"]\n\n1.d4 d5 *\n").unwrap();
    let replaced = ok(&mut b, "chess_reference_set", json!({ "doc": again, "path": "other.pgn" }));
    assert_eq!((&replaced["replaced"], &replaced["name"], &replaced["moves"]), (&json!(true), &json!("other.pgn"), &json!(2)), "{replaced:#}");
    let e = b.call("chess_reference_set", &json!({ "doc": again, "path": "empty.pgn" })).unwrap_err();
    assert!(e.to_string().contains("no moves"), "{e}");
    for path in ["../outside/book.pgn".to_string(), base.join("outside").join("book.pgn").to_string_lossy().into_owned()] {
        match b.call("chess_reference_set", &json!({ "doc": again, "path": path })) {
            Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{path}: {m}"),
            other => panic!("{path} accepted: {other:?}"),
        }
    }
    match b.call("chess_reference_status", &json!({ "doc": again, "reference_store": "../outside/store" })) {
        Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{m}"),
        other => panic!("a store outside the root accepted: {other:?}"),
    }
    assert!(!base.join("outside").join("store").exists());
    let status = ok(&mut b, "chess_reference_status", json!({ "doc": again }));
    assert_eq!((&status["name"], &status["decisions"]), (&json!("other.pgn"), &json!(0)), "{status:#}");

    // Cleared: no PGN is used any more.
    assert_eq!(ok(&mut b, "chess_reference_clear", json!({ "doc": again }))["cleared"], true);
    let gone = ok(&mut b, "chess_document", json!({ "doc": again, "lang": "en" }));
    assert!(gone["reference"].is_null() && gone["reference_kept"]["kept"] == false, "{gone:#}");
    assert_eq!(ok(&mut b, "chess_reference_clear", json!({ "doc": again }))["cleared"], false);
    let _ = std::fs::remove_dir_all(base);
}

/// The font diagram gets a label and a link under it (found by `link_list`); the two diagrams
/// no model reads are skipped with the reason. A dry run changes nothing, a second run adds
/// nothing, and undo takes it all back.
#[test]
fn chess_add_lichess_links_links_the_read_diagram_and_says_why_not_the_others() {
    let (base, root) = workdir("links");
    let (mut a, doc) = opened(&root);
    let dry = ok(&mut a, "chess_add_lichess_links", json!({ "doc": doc, "models_dir": "models", "dry_run": true }));
    assert_eq!((dry["dry_run"].as_bool(), dry["added"].as_u64()), (Some(true), Some(0)), "{dry:#}");
    assert_eq!(dry["links"].as_array().unwrap().len(), 1, "{dry:#}");
    assert_eq!(ok(&mut a, "doc_list", json!({}))["documents"][0]["dirty"], false, "a dry run changes nothing");
    let done = ok(&mut a, "chess_add_lichess_links", json!({ "doc": doc, "models_dir": "models", "label": "Analisar no lichess" }));
    assert_eq!(done["added"], 1, "{done:#}");
    let link = &done["links"][0];
    assert_eq!((link["page"].as_u64(), link["index"].as_u64(), link["side"].as_str()), (Some(1), Some(1), Some("below")), "{done:#}");
    assert_eq!(link["url"], "https://lichess.org/analysis/rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR%20w%20KQkq%20-%200%201");
    let skipped = done["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 2, "{done:#}");
    assert!(skipped.iter().all(|s| s["reason"].as_str().unwrap().contains("no piece model")), "{skipped:#?}");
    let listed = ok(&mut a, "link_list", json!({ "doc": doc }));
    assert!(listed.to_string().contains("lichess.org/analysis"), "{listed:#}");
    let again = ok(&mut a, "chess_add_lichess_links", json!({ "doc": doc, "models_dir": "models" }));
    assert_eq!(again["added"], 0, "{again:#}");
    ok(&mut a, "edit_undo", json!({ "doc": doc }));
    assert!(!ok(&mut a, "link_list", json!({ "doc": doc })).to_string().contains("lichess.org"));
    for (args, needle) in [
        (json!({ "doc": doc, "label": "♘ lichess" }), "cannot draw"),
        (json!({ "doc": doc, "size": 1 }), "size"),
        (json!({ "doc": doc, "pages": [2] }), "out of range"),
    ] {
        let e = a.call("chess_add_lichess_links", &args).unwrap_err();
        assert!(e.to_string().contains(needle), "{args}: {e}");
    }
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-G9 (A4-09): run, correct the diagram, run again: the diagram has one label and one
/// link, to the corrected position (the second run replaces its own and says what it replaced);
/// before, a second label and link were stacked on the first, which kept the wrong position.
#[test]
fn running_twice_with_a_correction_between_leaves_one_link_with_the_new_url() {
    const CORRECTED: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    let (base, root) = workdir("links-again");
    let (mut a, doc) = opened(&root);
    let first = ok(&mut a, "chess_add_lichess_links", json!({ "doc": doc, "models_dir": "models" }));
    let old = first["links"][0]["url"].as_str().unwrap().to_owned();
    ok(&mut a, "chess_correction_set", json!({ "doc": doc, "page": 1, "index": 1, "fen": CORRECTED, "models_dir": "models" }));
    let again = ok(&mut a, "chess_add_lichess_links", json!({ "doc": doc, "models_dir": "models" }));
    assert_eq!(again["added"], 1, "{again:#}");
    let new = again["links"][0]["url"].as_str().unwrap().to_owned();
    assert!(new.contains("4P3") && new != old, "{again:#}");
    assert_eq!(again["links"][0]["replaces"].as_str(), Some(old.as_str()), "{again:#}");
    let listed = ok(&mut a, "link_list", json!({ "doc": doc }));
    let urls: Vec<&str> =
        listed["links"].as_array().unwrap().iter().filter_map(|l| l["url"].as_str()).filter(|u| u.contains("lichess.org")).collect();
    assert_eq!(urls, [new.as_str()], "one link, the new address: {listed:#}");
    let labels =
        ok(&mut a, "content_list", json!({ "doc": doc }))["items"].as_array().unwrap().iter().filter(|i| i["text"] == "Analyze on lichess").count();
    assert_eq!(labels, 1, "one label");
    let _ = std::fs::remove_dir_all(base);
}

/// The page exports as HTML with its three diagrams in order: the font one redrawn as SVG with
/// its FEN and lichess link, the two unread ones as figures without a position. Read back from
/// the file.
#[test]
fn chess_export_html_writes_the_diagrams_in_order_and_reads_back() {
    let (base, root) = workdir("html");
    let (mut a, doc) = opened(&root);
    let done = ok(&mut a, "chess_export_html", json!({ "doc": doc, "models_dir": "models", "out": "book.html", "pieces": "geometric" }));
    assert_eq!(
        (done["diagrams"].as_u64(), done["diagrams_drawn"].as_u64(), done["diagrams_unread"].as_u64()),
        (Some(3), Some(1), Some(2)),
        "{done:#}"
    );
    assert_eq!(done["pieces"]["source"], "geometric");
    // What was flagged for review is highlighted in HTML, unless asked not to (plan A8 P9b).
    assert!(std::fs::read_to_string(root.join("book.html")).unwrap().contains(".review{background:#fff3c4;border-bottom:2px solid #8a5d00}"));
    ok(&mut a, "chess_export_html", json!({ "doc": doc, "out": "clean.html", "pieces": "geometric", "review_marks": false }));
    assert!(!std::fs::read_to_string(root.join("clean.html")).unwrap().contains(".review{background"));
    // The figurine font is reported: used only when the machine has one configured.
    let font = &done["text_font"];
    assert_eq!(font["used"], font["path"].is_string() || font["format"].is_string(), "{font}");
    let html = std::fs::read_to_string(root.join("book.html")).unwrap();
    assert_eq!(done["bytes"].as_u64(), Some(html.len() as u64));
    assert_eq!(html.matches("<figure class=\"diagram").count(), 3, "{html}");
    assert_eq!(html.matches("<figure class=\"diagram unread").count(), 2);
    assert!(html.contains("data-fen=\"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1\""), "{html}");
    // The board, and its pieces drawn once before it (plan A8 P9b).
    assert_eq!(html.matches("<svg").count(), 2);
    assert_eq!(html.matches("<use ").count(), 32);
    assert_eq!(html.matches("href=\"https://lichess.org/analysis/").count(), 1);
    assert!(!html.contains("<script"));
    // FEN text instead of boards, no links.
    let fen = ok(&mut a, "chess_export_html", json!({ "doc": doc, "out": "fen.html", "diagrams": "fen", "links": false }));
    assert_eq!(fen["diagrams_drawn"], 0);
    let html = std::fs::read_to_string(root.join("fen.html")).unwrap();
    assert!(html.contains("<code>rnbqkbnr/") && !html.contains("<svg") && !html.contains("lichess.org"), "{html}");
    assert_eq!(ok(&mut a, "doc_list", json!({}))["documents"][0]["dirty"], false);
    let _ = std::fs::remove_dir_all(base);
}

/// `out` is confined to `--root`; the same call into the root succeeds. Bad options are refused.
#[test]
fn chess_export_html_outside_the_root_is_refused() {
    let (base, root) = workdir("html-confined");
    let (mut a, doc) = opened(&root);
    for out in ["../outside/x.html".to_string(), base.join("outside").join("y.html").to_string_lossy().into_owned()] {
        match a.call("chess_export_html", &json!({ "doc": doc, "out": out })) {
            Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{out}: {m}"),
            other => panic!("{out} accepted: {other:?}"),
        }
    }
    assert_eq!(std::fs::read_dir(base.join("outside")).unwrap().count(), 0, "nothing was written outside");
    ok(&mut a, "chess_export_html", json!({ "doc": doc, "out": "inside.html" }));
    for (args, needle) in [
        (json!({ "doc": doc, "out": "a.html", "diagrams": "png" }), "diagrams"),
        (json!({ "doc": doc, "out": "a.html", "figurines": "emoji" }), "figurines"),
        (json!({ "doc": doc, "out": "a.html", "figurines": "letters", "letters_lang": "xx" }), "letters_lang"),
        (json!({ "doc": doc, "out": "a.html", "link_text": "" }), "link_text"),
        (json!({ "doc": doc }), "out"),
    ] {
        let e = a.call("chess_export_html", &args).unwrap_err();
        assert!(e.to_string().contains(needle), "{args}: {e}");
    }
    let _ = std::fs::remove_dir_all(base);
}

/// The EPUB is written inside the root, starts with the stored `mimetype`, and holds the
/// package, the navigation and the page; outside the root it is refused and nothing is written.
#[test]
fn chess_export_epub_writes_a_book_inside_the_root_only() {
    let (base, root) = workdir("epub");
    let (mut a, doc) = opened(&root);
    let done =
        ok(&mut a, "chess_export_epub", json!({ "doc": doc, "models_dir": "models", "out": "book.epub", "pieces": "geometric", "title": "Board" }));
    assert_eq!((done["diagrams"].as_u64(), done["diagrams_drawn"].as_u64()), (Some(3), Some(1)), "{done:#}");
    let bytes = std::fs::read(root.join("book.epub")).unwrap();
    assert_eq!(done["bytes"].as_u64(), Some(bytes.len() as u64));
    assert_eq!(&bytes[30..58], b"mimetypeapplication/epub+zip");
    for name in ["META-INF/container.xml", "OEBPS/content.opf", "OEBPS/nav.xhtml", "OEBPS/page-00001.xhtml", "OEBPS/styles.css"] {
        assert!(bytes.windows(name.len()).any(|w| w == name.as_bytes()), "no {name} in the archive");
    }
    for out in ["../outside/x.epub".to_string(), base.join("outside").join("y.epub").to_string_lossy().into_owned()] {
        match a.call("chess_export_epub", &json!({ "doc": doc, "out": out })) {
            Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{out}: {m}"),
            other => panic!("{out} accepted: {other:?}"),
        }
    }
    assert_eq!(std::fs::read_dir(base.join("outside")).unwrap().count(), 0, "nothing was written outside");
    assert_eq!(ok(&mut a, "doc_list", json!({}))["documents"][0]["dirty"], false);
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-X2: `text_lang` is the book's language the export says itself in, over the reading's,
/// and `descriptions: words` names the pieces in words, as the app's export dialog sets them; a
/// tag that is not one, or another naming, is refused.
#[test]
fn chess_export_takes_the_books_language_and_the_pieces_in_words() {
    let (base, root) = workdir("export-lang");
    let (mut a, doc) = opened(&root);
    let args =
        json!({ "doc": doc, "models_dir": "models", "out": "book.html", "pieces": "geometric", "text_lang": "pt-BR", "descriptions": "words" });
    ok(&mut a, "chess_export_html", args);
    let html = std::fs::read_to_string(root.join("book.html")).unwrap();
    assert!(html.contains("<html lang=\"pt-BR\">") && html.contains("Diagrama 1, pág. 1") && html.contains("rei e1"), "{html:.2000}");
    ok(&mut a, "chess_export_html", json!({ "doc": doc, "models_dir": "models", "out": "letters.html", "pieces": "geometric" }));
    let letters = std::fs::read_to_string(root.join("letters.html")).unwrap();
    assert!(!letters.contains("<html lang=\"pt-BR\">") && letters.contains("Ke1") && !letters.contains("king e1"), "{letters:.2000}");
    for (args, needle) in [
        (json!({ "doc": doc, "out": "a.html", "text_lang": "not a tag!" }), "text_lang"),
        (json!({ "doc": doc, "out": "a.html", "descriptions": "Words" }), "descriptions"),
    ] {
        let e = a.call("chess_export_html", &args).unwrap_err();
        assert!(e.to_string().contains(needle), "{args}: {e}");
    }
    let _ = std::fs::remove_dir_all(base);
}

/// Word and RTF: the read diagram becomes an image, the two unread ones are said in words, and
/// both files are confined to the root.
#[test]
fn chess_export_docx_and_rtf_carry_the_diagram_as_an_image() {
    let (base, root) = workdir("office");
    let (mut a, doc) = opened(&root);
    let rtf =
        ok(&mut a, "chess_export_rtf", json!({ "doc": doc, "models_dir": "models", "out": "book.rtf", "pieces": "geometric", "diagram_px": 120 }));
    assert_eq!((rtf["diagrams"].as_u64(), rtf["diagrams_drawn"].as_u64(), rtf["diagrams_unread"].as_u64()), (Some(3), Some(1), Some(2)), "{rtf:#}");
    let text = std::fs::read_to_string(root.join("book.rtf")).unwrap();
    assert_eq!(text.matches("\\pngblip").count(), 1, "{text:.300}");
    assert!(text.contains("\\picw120\\pich120"));
    // The unread diagrams said in words, the read one with its text alternative and caption
    // (plan A8 P9a).
    assert_eq!(text.matches("(not read)").count(), 2, "{text}");
    // No text after it says who is to move (plan A9-L6b).
    assert!(text.contains(r"{\sn wzDescription}{\sv Diagram 1, page 1: side to move not given. White: Ke1"), "{text:.600}");
    assert!(text.contains("FEN rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"));
    assert!(text.contains("https://lichess.org/analysis/"));
    let docx = ok(&mut a, "chess_export_docx", json!({ "doc": doc, "out": "book.docx", "pieces": "geometric", "links": false }));
    assert_eq!(docx["diagrams_drawn"], 1, "{docx:#}");
    let bytes = std::fs::read(root.join("book.docx")).unwrap();
    assert_eq!(&bytes[..2], b"PK");
    assert!(bytes.windows(23).any(|w| w == b"word/media/diagram1.png"));
    for (tool, out) in [("chess_export_docx", "../outside/x.docx"), ("chess_export_rtf", "../outside/x.rtf")] {
        match a.call(tool, &json!({ "doc": doc, "out": out })) {
            Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{tool}: {m}"),
            other => panic!("{tool} accepted {out}: {other:?}"),
        }
    }
    assert_eq!(std::fs::read_dir(base.join("outside")).unwrap().count(), 0);
    let e = a.call("chess_export_docx", &json!({ "doc": doc, "out": "a.docx", "diagram_px": 5000 })).unwrap_err();
    assert!(e.to_string().contains("diagram_px"), "{e}");
    let _ = std::fs::remove_dir_all(base);
}

/// The side and colour type (3: paletted) of the PNG a zip file stores as `name` (Word stores its
/// pictures uncompressed, right after their name).
fn stored_png(zip: &[u8], name: &str) -> (u32, u8) {
    let at = zip.windows(name.len()).position(|w| w == name.as_bytes()).unwrap_or_else(|| panic!("{name} missing")) + name.len();
    let png = &zip[at..];
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "{name}");
    (u32::from_be_bytes(png[16..20].try_into().unwrap()), png[25])
}

/// Plan A9-X1b: `diagram_px`, a number as an old script or MCP call passes it, still sizes the
/// pictures of every tool that takes it (Word, RTF, Markdown, a games book; Anki's cards in their
/// own test); left out, each format's own: Word's PNG the 432 px fallback of its SVG, RTF's and
/// Markdown's 900 px, all paletted. The reply's `bytes` is the file's size.
#[test]
fn diagram_px_given_or_left_out_sizes_each_formats_pictures() {
    let (base, root) = workdir("diagram-px");
    let (mut a, doc) = opened(&root);
    for (px, want, out) in [(None, 432, "default.docx"), (Some(120), 120, "given.docx")] {
        let mut args = json!({ "doc": doc, "out": out, "pieces": "geometric" });
        if let Some(px) = px {
            args["diagram_px"] = json!(px);
        }
        let reply = ok(&mut a, "chess_export_docx", args);
        let bytes = std::fs::read(root.join(out)).unwrap();
        assert_eq!(reply["bytes"].as_u64(), Some(bytes.len() as u64), "{reply:#}");
        assert_eq!(stored_png(&bytes, "word/media/diagram1.png"), (want, 3), "{out}");
        assert!(bytes.windows(23).any(|w| w == b"word/media/diagram1.svg"), "{out}: the SVG beside it");
    }
    ok(&mut a, "chess_export_rtf", json!({ "doc": doc, "out": "default.rtf", "pieces": "geometric" }));
    let rtf = std::fs::read_to_string(root.join("default.rtf")).unwrap();
    assert!(rtf.contains("\\picw900\\pich900"), "{rtf:.400}");
    ok(&mut a, "chess_export_markdown", json!({ "doc": doc, "out": "default.md", "pieces": "geometric" }));
    let png = std::fs::read(root.join("default_diagrams").join("diagram-p0001-1.png")).unwrap();
    assert_eq!((u32::from_be_bytes(png[16..20].try_into().unwrap()), png[25]), (900, 3));
    let pgn = "[White \"Morphy\"]\n[Black \"Duke\"]\n\n1.e4 e5 2.Nf3 d6 $220 3.d4 Bg4 1-0\n";
    for (px, want, out) in [(None, 432, "games.docx"), (Some(96), 96, "games96.docx")] {
        let mut args = json!({ "pgn": pgn, "format": "docx", "out": out, "pieces": "geometric" });
        if let Some(px) = px {
            args["diagram_px"] = json!(px);
        }
        ok(&mut a, "chess_games_book", args);
        assert_eq!(stored_png(&std::fs::read(root.join(out)).unwrap(), "word/media/diagram1.png"), (want, 3), "{out}");
    }
    let _ = std::fs::remove_dir_all(base);
}

/// Markdown: the read diagram is an image in a folder beside the file, with its FEN as alt text;
/// the unread ones say so. PGN: the font diagram's position as a game. Both stay in the root.
#[test]
fn chess_export_markdown_and_pgn_write_inside_the_root() {
    let (base, root) = workdir("markdown");
    let (mut a, doc) = opened(&root);
    std::fs::create_dir_all(root.join("out")).unwrap();
    let md = ok(
        &mut a,
        "chess_export_markdown",
        json!({ "doc": doc, "models_dir": "models", "out": "out/book.md", "pieces": "geometric", "diagram_px": 96 }),
    );
    assert_eq!((md["diagrams_drawn"].as_u64(), md["image_dir"].as_str()), (Some(1), Some("book_diagrams")), "{md:#}");
    let text = std::fs::read_to_string(root.join("out").join("book.md")).unwrap();
    assert!(text.contains("](book_diagrams/diagram-p0001-1.png \"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1\")"), "{text}");
    assert!(text.contains("![Diagram 1, page 1: side to move not given. White: Ke1, Qd1"), "{text}");
    assert_eq!(text.matches("(not read)").count(), 2, "{text}");
    let png = std::fs::read(root.join("out").join("book_diagrams").join("diagram-p0001-1.png")).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    // FEN only: no folder.
    let fen = ok(&mut a, "chess_export_markdown", json!({ "doc": doc, "out": "fen.md", "diagrams": "fen" }));
    assert!(fen["image_dir"].is_null());
    assert!(!root.join("fen_diagrams").exists());
    assert!(std::fs::read_to_string(root.join("fen.md")).unwrap().contains("`rnbqkbnr/"));
    let pgn = ok(&mut a, "chess_export_pgn", json!({ "doc": doc, "out": "games.pgn" }));
    assert_eq!(pgn["position_games"], 1, "{pgn:#}");
    let games = std::fs::read_to_string(root.join("games.pgn")).unwrap();
    // The diagram shows the initial position: written as every PGN PdfCraft writes a game from
    // it, with no FEN (plan A9-F4: one writer).
    assert!(games.contains("[PdfDiagram \"1\"]") && !games.contains("[FEN") && games.trim_end().ends_with("of 3} *"), "{games}");
    // The two unread diagrams were to get a game and did not, and the reply says why (plan A8 P8b).
    let skipped = pgn["positions_skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 2, "{pgn:#}");
    assert!(skipped.iter().all(|s| s["reason"] == "not_read" && s["page"].as_u64() >= Some(1) && s["diagram"].as_u64() >= Some(1)), "{pgn:#}");
    let none = ok(&mut a, "chess_export_pgn", json!({ "doc": doc, "out": "none.pgn", "positions": "none" }));
    assert_eq!((none["position_games"].as_u64(), none["positions_skipped"].as_array().map(Vec::len)), (Some(0), Some(0)), "{none:#}");
    assert!(!std::fs::read_to_string(root.join("none.pgn")).unwrap().contains("[PdfDiagram"));
    let bare = ok(&mut a, "chess_export_pgn", json!({ "doc": doc, "out": "bare.pgn", "comments": "none", "nags": "none", "variations": "main" }));
    assert_eq!(bare["position_games"], 1, "{bare:#}");
    let text = std::fs::read_to_string(root.join("bare.pgn")).unwrap();
    assert!(games.contains('{') && !text.contains('{') && text.contains("[PdfDiagram \"1\"]"), "{text}");
    let e = a.call("chess_export_pgn", &json!({ "doc": doc, "out": "x.pgn", "variations": "deep" })).unwrap_err();
    assert!(e.to_string().contains("variations"), "{e}");
    let e = a.call("chess_export_pgn", &json!({ "doc": doc, "out": "x.pgn", "positions": "some" })).unwrap_err();
    assert!(e.to_string().contains("positions"), "{e}");
    // Plan A9-F1 (decision D18): with bom the file starts with UTF-8's byte order mark; without
    // it, as by default, it does not.
    let with_bom = ok(&mut a, "chess_export_pgn", json!({ "doc": doc, "out": "bom.pgn", "bom": true }));
    let bytes = std::fs::read(root.join("bom.pgn")).unwrap();
    assert!(bytes.starts_with(b"\xef\xbb\xbf[") && !std::fs::read(root.join("bare.pgn")).unwrap().starts_with(b"\xef\xbb\xbf"));
    assert_eq!(with_bom["bytes"].as_u64(), u64::try_from(bytes.len()).ok(), "{with_bom:#}");
    for (tool, out) in [("chess_export_markdown", "../outside/x.md"), ("chess_export_pgn", "../outside/x.pgn")] {
        match a.call(tool, &json!({ "doc": doc, "out": out })) {
            Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{tool}: {m}"),
            other => panic!("{tool} accepted {out}: {other:?}"),
        }
    }
    assert_eq!(std::fs::read_dir(base.join("outside")).unwrap().count(), 0, "nothing was written outside");
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-F1 (A1-01, A1-10, A8-01): a PGN file with a byte order mark reads as its two games, not
/// three (an empty one used to take its first tag line), and a Latin-1 one keeps its accents;
/// the reply says how each was read. `chess_reference_set` reads a book's PGN the same way.
#[test]
fn pgn_files_with_a_bom_or_in_latin_1_read_whole() {
    let (base, root) = workdir("pgn-encoding");
    let two = "[Event \"Teste\"]\n[White \"Réti\"]\n[Black \"João\"]\n\n1. e4 e5 *\n\n[Event \"Dois\"]\n\n1. d4 d5 *\n";
    let mut bom = b"\xef\xbb\xbf".to_vec();
    bom.extend_from_slice(two.as_bytes());
    std::fs::write(root.join("bom.pgn"), &bom).unwrap();
    let latin1: Vec<u8> = two.chars().map(|c| u8::try_from(u32::from(c)).unwrap()).collect();
    std::fs::write(root.join("latin1.pgn"), &latin1).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let r = ok(&mut a, "chess_games", json!({ "path": "bom.pgn" }));
    assert_eq!((r["count"].as_u64(), r["encoding"].as_str()), (Some(2), Some("utf-8 with BOM")), "{r:#}");
    assert!(r["games"][0]["event"] == "Teste" && r["games"][0]["pgn_stopped"].is_null(), "{r:#}");
    let r = ok(&mut a, "chess_games", json!({ "path": "latin1.pgn" }));
    assert_eq!((r["count"].as_u64(), r["encoding"].as_str()), (Some(2), Some("windows-1252")), "{r:#}");
    assert_eq!((r["games"][0]["white"].as_str(), r["games"][0]["black"].as_str()), (Some("Réti"), Some("João")), "{r:#}");
    assert!(r["pgn"].as_str().unwrap().contains("[White \"Réti\"]"), "{r:#}");
    assert!(ok(&mut a, "chess_games", json!({ "pgn": two }))["encoding"].is_null());
    let (mut a, doc) = opened(&root);
    let kept = ok(&mut a, "chess_reference_set", json!({ "doc": doc, "path": "latin1.pgn" }));
    assert_eq!((kept["games"].as_u64(), kept["encoding"].as_str()), (Some(2), Some("windows-1252")), "{kept:#}");
    let _ = std::fs::remove_dir_all(base);
}

/// Chess OCR asked for every page, without the glyph model in models_dir: nothing is read, and
/// the reply says what is missing; a bad mode is refused.
#[test]
fn chess_document_ocr_says_what_it_needs() {
    let (base, root) = workdir("ocr");
    let (mut a, doc) = opened(&root);
    let all = ok(&mut a, "chess_document", json!({ "doc": doc, "models_dir": "models", "ocr": "all" }));
    assert!(all["ocr_pages"].as_array().unwrap().is_empty(), "{all:#}");
    assert!(all["notes"].to_string().contains("needs the chess-glyphs model"), "{all:#}");
    let off = ok(&mut a, "chess_document", json!({ "doc": doc, "models_dir": "models", "ocr": "off" }));
    assert!(!off["notes"].to_string().contains("chess-glyphs"), "{off:#}");
    let e = a.call("chess_document", &json!({ "doc": doc, "ocr": "sometimes" })).unwrap_err();
    assert!(e.to_string().contains("ocr"), "{e}");
    let e = a.call("chess_export_html", &json!({ "doc": doc, "out": "x.html", "ocr": "sometimes" })).unwrap_err();
    assert!(e.to_string().contains("ocr"), "{e}");
    let _ = std::fs::remove_dir_all(base);
}

/// cipher_out saves the book cipher, cipher_in starts from it; both stay in the root, and a
/// file that is not a cipher is refused.
#[test]
fn the_book_cipher_is_saved_and_read_back_inside_the_root() {
    let (base, root) = workdir("cipher");
    let (mut a, doc) = opened(&root);
    let first = ok(&mut a, "chess_document", json!({ "doc": doc, "cipher_out": "book.cipher.json" }));
    assert_eq!(first["cipher"]["saved"], "book.cipher.json", "{first:#}");
    let saved = std::fs::read_to_string(root.join("book.cipher.json")).unwrap();
    assert!(serde_json::from_str::<Value>(&saved).is_ok(), "{saved}");
    let again = ok(&mut a, "chess_export_pgn", json!({ "doc": doc, "out": "g.pgn", "cipher_in": "book.cipher.json" }));
    assert_eq!(again["cipher"]["rows"], first["cipher"]["rows"]);
    std::fs::write(root.join("bad.json"), "{ not json").unwrap();
    let e = a.call("chess_document", &json!({ "doc": doc, "cipher_in": "bad.json" })).unwrap_err();
    assert!(e.to_string().contains("bad.json"), "{e}");
    for (key, path) in [("cipher_in", "../outside/c.json"), ("cipher_out", "../outside/c.json")] {
        match a.call("chess_document", &json!({ "doc": doc, key: path })) {
            Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{key}: {m}"),
            other => panic!("{key} accepted: {other:?}"),
        }
    }
    assert_eq!(std::fs::read_dir(base.join("outside")).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn chess_arguments_out_of_range_are_refused_with_what_is_allowed() {
    let (base, root) = workdir("args");
    let (mut a, doc) = opened(&root);
    for (args, needle) in [
        (json!({ "doc": doc, "dpi": 10 }), "dpi must be between 72 and 600"),
        (json!({ "doc": doc, "dpi": 300, "max_read_dpi": 200 }), "max_read_dpi must be between dpi"),
        (json!({ "doc": doc, "order": "diagonal" }), "order must be"),
        (json!({ "doc": doc, "max_per_page": 0 }), "max_per_page must be from 1 to 64"),
        (json!({ "doc": doc, "pages": [2] }), "out of range"),
    ] {
        let e = a.call("chess_read", &args).unwrap_err();
        assert!(e.to_string().contains(needle), "{args}: {e}");
    }
    let _ = std::fs::remove_dir_all(base);
}

/// chess_game plays a game without a document: from a FEN or a PGN, with moves in SAN or UCI,
/// shown at a ply, and stops at the first illegal move.
/// Plan A9-N4: `chess_mate` gives the keys of a mate in n for the FEN's side or the one asked,
/// which side mates with `side: both`, no mate with the best try and its refutation, and the
/// budget spent; bad arguments are refused.
#[test]
fn chess_mate_solves_a_problem() {
    let mut a = Automation::new();
    let r = ok(&mut a, "chess_mate", json!({ "fen": "8/8/8/8/4R3/6k1/8/4K2R w K - 0 1", "n": 2 }));
    assert_eq!(
        (&r["keys"], &r["unique"], &r["castles"], &r["shortest"], &r["side"]),
        (&json!(["O-O"]), &json!(true), &json!(true), &json!(2), &json!("white")),
        "{r:#}"
    );
    let r = ok(&mut a, "chess_mate", json!({ "fen": "8/8/8/8/4R3/6k1/8/4K2R w - - 0 1", "n": 2 }));
    assert_eq!(r["no_mate"], true, "{r:#}");
    assert!(r["best_try"].is_string() && r["refutation"].is_string(), "{r:#}");
    let r = ok(&mut a, "chess_mate", json!({ "fen": "3r2k1/5ppp/8/8/8/8/5PPP/3R2K1", "n": 1, "side": "both" }));
    assert_eq!((&r["mates"], r["reports"].as_array().map(Vec::len)), (&json!("both"), Some(2)), "{r:#}");
    let r = ok(&mut a, "chess_mate", json!({ "fen": "3r2k1/5ppp/8/8/8/8/5PPP/6K1", "n": 1, "side": "both" }));
    assert_eq!(r["mates"], "black", "{r:#}");
    let r = ok(&mut a, "chess_mate", json!({ "fen": "8/8/8/8/4R3/6k1/8/4K2R w K - 0 1", "n": 2, "budget": 5 }));
    assert_eq!((&r["exhausted"], &r["no_mate"]), (&json!(true), &json!(false)), "{r:#}");
    assert!(r["nodes"].as_u64().is_some_and(|n| n <= 5), "{r:#}");
    for bad in [
        json!({ "fen": "8/8/8/8/4R3/6k1/8/4K2R", "n": 4 }),
        json!({ "fen": "nope", "n": 1 }),
        json!({ "fen": "8/8/8/8/8/8/8/K6k", "n": 1, "side": "red" }),
        json!({ "fen": "8/8/8/8/8/8/8/K6k", "n": 1, "budget": 0 }),
    ] {
        assert!(matches!(a.call("chess_mate", &bad), Err(ToolError::InvalidArgs(_))), "{bad}");
    }
}

/// `chess_game`'s header is what the move list shows (plan HC10): PGN's placeholders are null, a
/// date reads as far as it is known, and the result is `*` while the game goes on. The result
/// read is the game's: a mate beside a `*` read is the board's say, not the result (plan A9-F5).
#[test]
fn chess_game_says_what_the_move_list_header_shows() {
    let (base, root) = workdir("game-header");
    let mut a = Automation::new().with_root(&root).unwrap();
    let pgn = "[Event \"Club ch\"]
[Site \"?\"]
[Date \"2026.10.??\"]
[Round \"-\"]
[White \"Doe\"]
[Black \"Roe\"]
[Result \"*\"]
[WhiteElo \"2100\"]

1. f3 e5 2. g4 Qh4# *
";
    let g = ok(&mut a, "chess_game", json!({ "pgn": pgn }));
    let h = &g["header"];
    assert_eq!((&h["white"], &h["white_elo"], &h["black"], &h["black_elo"]), (&json!("Doe"), &json!("2100"), &json!("Roe"), &Value::Null), "{g:#}");
    assert_eq!((&h["event"], &h["site"], &h["date"], &h["round"]), (&json!("Club ch"), &Value::Null, &json!("2026.10"), &Value::Null), "{g:#}");
    assert_eq!((&h["result"], &h["board_result"]), (&json!("*"), &json!("0-1")), "the mate is the board's say: {g:#}");
    let fresh = ok(&mut a, "chess_game", json!({}));
    let fields = fresh["header"].as_object().unwrap();
    assert!(fields.iter().all(|(k, v)| if k == "result" { v == "*" } else { v.is_null() }), "{fresh:#}");
    // A game played to mate here, with no result read, takes the board's.
    let mated = ok(&mut a, "chess_game", json!({ "moves": ["f3", "e5", "g4", "Qh4#"] }));
    assert_eq!((&mated["header"]["result"], &mated["header"]["board_result"]), (&json!("0-1"), &json!("0-1")), "{mated:#}");
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn chess_game_plays_moves_from_a_fen_or_a_pgn() {
    let (_base, root) = workdir("game");
    let mut auto = Automation::new().with_root(&root).unwrap();
    let call = |auto: &mut Automation, args: Value| ok(auto, "chess_game", args);
    let r = call(&mut auto, json!({ "moves": ["e4", "e7e5", "Qh5", "Nc6", "Bc4", "Nf6", "Qxf7#"] }));
    assert_eq!(r["outcome"], "checkmate");
    assert_eq!(r["plies"], 7);
    assert_eq!(r["movetext"], "1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7#");
    assert!(r["pgn"].as_str().unwrap().contains("[Result \"1-0\"]"));
    assert_eq!(r["legal_moves"].as_array().unwrap().len(), 0);

    let r = call(&mut auto, json!({ "pgn": "1. e4 e5 (1... c5 2. Nf3) 2. Nf3 {develops} *", "ply": 1 }));
    assert_eq!(r["fen"], "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1");
    assert_eq!(r["side_to_move"], "black");
    assert_eq!(r["movetext"], "1. e4 e5 (1... c5 2. Nf3) 2. Nf3 {develops}");
    assert_eq!(r["legal_moves"].as_array().unwrap().len(), 20);

    let r = call(&mut auto, json!({ "fen": "4k3/8/8/8/8/8/8/R3K3 w Q - 0 1", "moves": ["O-O-O", "Ke7", "Kc3"] }));
    assert_eq!(r["movetext"], "1. O-O-O Ke7");
    assert_eq!(r["stopped"], "Kc3");

    for bad in [json!({ "fen": "x" }), json!({ "fen": "8/8/8/8/8/8/8/8", "pgn": "" }), json!({ "moves": "e4" }), json!({ "ply": -1 })] {
        assert!(auto.call("chess_game", &bad).is_err(), "{bad} is refused");
    }
}

/// The position before White's 18th move in the PGN toolbar spec's scenario.
const SCENARIO: &str = "2r2rk1/1p2ppb1/p2p1npp/q4P2/P1b1P2B/2NB4/1PP3PP/R3QR1K w - - 0 18";

/// A `move` fragment item for chess_pgn_edit; `n.` or `n...` before the SAN gives its half-move.
fn item_move(text: &str) -> Value {
    match text.split_once('.') {
        Some((number, san)) => {
            let number: u64 = number.parse().unwrap();
            let black = san.starts_with("..");
            json!({ "item": "move", "san": san.trim_start_matches('.'), "ply": 2 * (number - 1) + u64::from(black) })
        }
        None => json!({ "item": "move", "san": text }),
    }
}

/// chess_pgn_edit with `ops` on the scenario's game (its main line when `main` is set).
fn pgn_edit(auto: &mut Automation, main: bool, ops: Value) -> Value {
    let mut args = if main {
        let r = ok(
            auto,
            "chess_pgn_edit",
            json!({ "fen": SCENARIO, "ops": [{ "op": "play", "at": "main:34", "moves": ["Nd5", "Qxe1", "Nxe7+", "Kh7", "Raxe1"] }] }),
        );
        json!({ "pgn": r["pgn"] })
    } else {
        json!({ "fen": SCENARIO })
    };
    args["ops"] = ops;
    ok(auto, "chess_pgn_edit", args)
}

/// The scenario's variation as fragment items: `18...Qd8 19.Bxf6 Bxf6 20.fxg6 (20.Nxf6+ exf6
/// 21.Bxc4 Rxc4) 20...fxg6 21.Qg3 Kh7 22.e5`.
fn variation_items() -> Value {
    let mut items: Vec<Value> = ["18...Qd8", "19.Bxf6", "Bxf6", "20.fxg6"].iter().map(|m| item_move(m)).collect();
    items.push(json!({ "item": "open" }));
    items.extend(["20.Nxf6+", "exf6", "21.Bxc4", "Rxc4"].iter().map(|m| item_move(m)));
    items.push(json!({ "item": "close" }));
    items.extend(["20...fxg6", "21.Qg3", "Kh7", "22.e5"].iter().map(|m| item_move(m)));
    items.push(json!({ "item": "result" }));
    Value::Array(items)
}

const MAIN: &str = "18. Nd5 Qxe1 19. Nxe7+ Kh7 20. Raxe1";
const WITH_VARIATION: &str =
    "18. Nd5 Qxe1 (18... Qd8 19. Bxf6 Bxf6 20. fxg6 (20. Nxf6+ exf6 21. Bxc4 Rxc4) 20... fxg6 21. Qg3 Kh7 22. e5) 19. Nxe7+ Kh7 20. Raxe1";

/// Plan A8 V4: chess_pgn_edit says which variations of the PGN it kept as comments, and writes
/// the game leaving out what variations, comments and nags say.
#[test]
fn chess_pgn_edit_says_what_it_kept_as_a_comment_and_writes_as_asked() {
    let (_base, root) = workdir("pgn-style");
    let mut auto = Automation::new().with_root(&root).unwrap();
    let pgn = "1. e4 e5 ((1... d5)) (1... c5 {Sicilian} 2. Nf3 (2. c3 $1)) 2. Nf3 *";
    let r = ok(&mut auto, "chess_pgn_edit", json!({ "pgn": pgn, "ops": [] }));
    // A variation holding only that text leaves it on the move it was an alternative to, e5
    // (plan A9-F2b, A1-06; it used to go to the move before).
    assert_eq!(r["pgn_warnings"], json!([{ "kind": "orphan_variation", "at": "path:0.0" }]), "{r:#}");
    assert!(r["movetext"].as_str().unwrap().contains("(d5)"), "{r:#}");
    let main = ok(&mut auto, "chess_pgn_edit", json!({ "pgn": pgn, "ops": [], "variations": "main", "comments": "none" }));
    assert_eq!(main["movetext"], "1. e4 e5 2. Nf3", "{main:#}");
    assert!(
        main["pgn"].as_str().unwrap().ends_with(
            "

1. e4 e5 2. Nf3 *
"
        ),
        "{main:#}"
    );
    let one = ok(&mut auto, "chess_pgn_edit", json!({ "pgn": pgn, "ops": [], "variations": "depth:1", "nags": "none" }));
    assert_eq!(one["movetext"], "1. e4 e5 {(d5)} (1... c5 {Sicilian} 2. Nf3) 2. Nf3", "{one:#}");
    for (key, value) in [("variations", "depth:x"), ("comments", "some"), ("nags", ""), ("dialect", "fritz")] {
        let e = auto.call("chess_pgn_edit", &json!({ "pgn": pgn, "ops": [], key: value })).unwrap_err();
        assert!(e.to_string().contains(key), "{key}: {e}");
    }
    // Plan A9-F7: the dialect. Lichess: Black's code as White's, an unknown glyph as its sign in
    // the comment, the clock kept; ChessBase: Black's code as White's, the diagram as {[#]}.
    let signs = "1. e4 e5 $37 {[%clk 0:03:00]} 2. Nf3 $245 $220 *";
    let lichess = ok(&mut auto, "chess_pgn_edit", json!({ "pgn": signs, "ops": [], "dialect": "lichess" }));
    assert_eq!(lichess["movetext"], "1. e4 e5 $36 {[%clk 0:03:00]} 2. Nf3 {Diagram \u{22a5}}", "{lichess:#}");
    let chessbase = ok(&mut auto, "chess_pgn_edit", json!({ "pgn": signs, "ops": [], "dialect": "chessbase" }));
    assert_eq!(chessbase["movetext"], "1. e4 e5 $36 {[%clk 0:03:00]} 2. Nf3 $245 {[#]}", "{chessbase:#}");
    let standard = ok(&mut auto, "chess_pgn_edit", json!({ "pgn": signs, "ops": [], "dialect": "standard" }));
    assert_eq!(standard["movetext"], "1. e4 e5 $37 {[%clk 0:03:00]} 2. Nf3 $220 $245", "{standard:#}");
}

/// Plan HC11: next_variation and prev_variation walk the variations in reading order, four levels
/// deep, and say when there is nowhere to go.
#[test]
fn chess_pgn_edit_walks_from_variation_to_variation() {
    let (_base, root) = workdir("pgn-variations");
    let mut auto = Automation::new().with_root(&root).unwrap();
    let pgn = "1. e4 e5 (1... c5 2. Nf3 (2. c3 d5 (2... Nf6 3. e5 (3. d3 d5))) d6) (1... e6) 2. Nf3 *";
    // From the start: a game read from PGN shows the end of its main line.
    let mut ops = vec![json!({ "op": "next_variation", "at": "path:" })];
    ops.extend((0..5).map(|_| json!({ "op": "next_variation" })));
    ops.push(json!({ "op": "prev_variation" }));
    let r = ok(&mut auto, "chess_pgn_edit", json!({ "pgn": pgn, "ops": ops }));
    let report = r["report"].as_array().unwrap();
    let paths: Vec<&str> = report.iter().map(|e| e["path"].as_str().unwrap()).collect();
    assert_eq!(paths, ["path:0.1", "path:0.1.1", "path:0.1.1.1", "path:0.1.1.1.1", "path:0.2", "path:0.2", "path:0.1.1.1.1"]);
    let moved: Vec<bool> = report.iter().map(|e| e["moved"].as_bool().unwrap()).collect();
    assert_eq!(moved, [true, true, true, true, true, false, true]);
}

/// chess_pgn_edit steps through the game: back out of a variation and forward again returns into
/// it, and choose picks a reply by its index (the board's ◀, ▶ and continuations).
#[test]
fn chess_pgn_edit_steps_back_and_forward_along_the_line_last_seen() {
    let (_base, root) = workdir("pgn-steps");
    let mut auto = Automation::new().with_root(&root).unwrap();
    let pgn = "1. e4 e5 2. Nf3 Nc6 (2... Nf6 3. Bc4) 3. Bb5 *";
    let ops = json!([
        { "op": "back", "at": "path:0.0.0.1.0", "n": 3 },
        { "op": "forward", "n": 3 },
        { "op": "forward" },
        { "op": "choose", "at": "path:0.0.0", "index": 0 },
        { "op": "back", "n": 99 },
        { "op": "choose", "at": "path:0.0.0", "index": 2 }
    ]);
    let r = ok(&mut auto, "chess_pgn_edit", json!({ "pgn": pgn, "ops": ops }));
    let report = r["report"].as_array().unwrap();
    assert_eq!((report[0]["path"].as_str(), report[0]["moved"].as_u64()), (Some("path:0.0"), Some(3)));
    // Forward retraces the variation, not the main line.
    assert_eq!((report[1]["path"].as_str(), report[1]["moved"].as_u64()), (Some("path:0.0.0.1.0"), Some(3)));
    assert_eq!(report[2]["moved"], 0, "the end of the variation");
    assert_eq!(report[3]["path"], "path:0.0.0.0");
    assert_eq!((report[4]["path"].as_str(), report[4]["moved"].as_u64()), (Some("path:"), Some(4)));
    assert_eq!(report[5]["ok"], false);
    assert!(report[5]["error"].as_str().unwrap().contains("2 replies"), "{}", report[5]);
    assert_eq!(r["applied"], 5);
    // Nothing was lost on the way.
    assert_eq!(r["movetext"], "1. e4 e5 2. Nf3 Nc6 (2... Nf6 3. Bc4) 3. Bb5");
    // Other ops still need at.
    let r = ok(&mut auto, "chess_pgn_edit", json!({ "pgn": pgn, "ops": [{ "op": "cut" }] }));
    assert!(r["report"][0]["error"].as_str().unwrap().contains("at is missing"));
}

/// chess_pgn_edit plays, comments, sets glyphs, reshapes variations and grafts fragments, each
/// at a main-line half-move or a path, and reports every operation.
#[test]
fn chess_pgn_edit_applies_every_operation() {
    let (_base, root) = workdir("pgn-edit");
    let mut auto = Automation::new().with_root(&root).unwrap();
    let a = &mut auto;

    // play, from the start (main:34, the half-move of 18. Nd5).
    let r = pgn_edit(a, true, json!([]));
    assert_eq!((r["movetext"].as_str().unwrap(), r["applied"].as_u64().unwrap()), (MAIN, 0));
    assert!(r["pgn"].as_str().unwrap().contains("[FEN \"2r2rk1/"));
    let r = pgn_edit(a, false, json!([{ "op": "play", "at": "main:34", "moves": ["Nd5", "Qxe1"] }]));
    assert_eq!((r["movetext"].as_str(), r["current_path"].as_str()), (Some("18. Nd5 Qxe1"), Some("path:0.0")));
    assert_eq!(r["report"][0]["path"], "path:0.0");

    // graft: the variation after 18. Nd5 (main:35), in follow mode.
    let r = pgn_edit(a, true, json!([{ "op": "graft", "at": "main:35", "items": variation_items() }]));
    assert_eq!(r["movetext"], WITH_VARIATION);
    let g = &r["report"][0];
    assert_eq!((g["ok"].as_bool(), g["op"].as_str(), g["path"].as_str()), (Some(true), Some("graft"), Some("path:0.1.0.0.0.0.0.0.0")));
    assert_eq!(g["graft"]["played"], 12);
    assert_eq!(g["graft"]["stop"], Value::Null);
    assert_eq!(g["graft"]["new_nodes"][0], "path:0.1");
    assert_eq!(g["graft"]["anchor"], "path:0");
    assert_eq!(g["graft"]["unbalanced"], json!([]));
    assert_eq!(r["current_path"], "path:0.1.0.0.0.0.0.0.0");

    // Line mode demotes the move there; glyphs are given by White's code.
    let line = json!([{ "op": "graft", "at": "path:0", "mode": "line", "items": [item_move("18...Qd8"), { "item": "nag", "code": 36 }, { "item": "comment", "text": "solid" }, { "item": "close" }] }]);
    let r = pgn_edit(a, true, line);
    assert_eq!(r["movetext"], "18. Nd5 Qd8 $37 {solid} (18... Qxe1 19. Nxe7+ Kh7 20. Raxe1)");
    assert_eq!(r["report"][0]["graft"]["demoted"], true);
    assert_eq!(r["report"][0]["graft"]["unbalanced"], json!([3]));

    // A graft that stops reports where and why, and keeps what played.
    let r = pgn_edit(
        a,
        true,
        json!([{ "op": "graft", "at": "main:35", "items": [item_move("18...Qd8"), item_move("19.Qh1"), { "item": "comment", "text": "lost" }] }]),
    );
    let g = &r["report"][0]["graft"];
    assert_eq!((g["stop"]["index"].as_u64(), g["stop"]["reason"].as_str()), (Some(1), Some("illegal")));
    assert_eq!(g["leftover_text"], "Qh1 lost");
    assert!(r["movetext"].as_str().unwrap().starts_with("18. Nd5 Qxe1 (18... Qd8) 19. Nxe7+"));

    // Comment mode writes the items as text.
    let r = pgn_edit(a, true, json!([{ "op": "graft", "at": "path:0", "mode": "comment", "items": [item_move("18...Qd8"), item_move("19.Bxf6")] }]));
    assert_eq!(r["movetext"], "18. Nd5 {18...Qd8 19.Bxf6} 18... Qxe1 19. Nxe7+ Kh7 20. Raxe1");

    // comment, comment_before and nag on the variation's first move, then the structure ops.
    let ops = json!([
        { "op": "graft", "at": "main:35", "items": variation_items() },
        { "op": "comment", "at": "path:0.1", "text": "solid" },
        { "op": "comment_before", "at": "path:0.1", "text": "the try" },
        { "op": "nag", "at": "path:0.1", "code": 5 },
    ]);
    let r = pgn_edit(a, true, ops.clone());
    assert!(r["movetext"].as_str().unwrap().starts_with("18. Nd5 Qxe1 ({the try} 18... Qd8 $5 {solid} 19. Bxf6"), "{}", r["movetext"]);
    assert_eq!(r["applied"], 4);
    assert_eq!(r["report"][3]["path"], "path:0.1");

    let with = |extra: Value| {
        let mut all = ops.as_array().unwrap().clone();
        all.extend(extra.as_array().unwrap().iter().cloned());
        Value::Array(all)
    };
    // The comment before a first reply is written with the comment before it (PGN has no other
    // place for it), and stays on the move.
    let r = pgn_edit(a, true, with(json!([{ "op": "promote_one", "at": "path:0.1" }])));
    assert!(
        r["movetext"].as_str().unwrap().starts_with("18. Nd5 {the try} 18... Qd8 $5 {solid} (18... Qxe1 19. Nxe7+ Kh7 20. Raxe1) 19. Bxf6"),
        "{}",
        r["movetext"]
    );
    let r = pgn_edit(a, true, with(json!([{ "op": "promote_one", "at": "path:0.1" }, { "op": "demote", "at": "path:0.0" }])));
    assert!(r["movetext"].as_str().unwrap().starts_with("18. Nd5 Qxe1 ({the try} 18... Qd8 $5 {solid}"), "{}", r["movetext"]);
    // make_main: 20. Nxf6+ (the variation's variation) becomes the main line.
    let r = pgn_edit(a, true, with(json!([{ "op": "make_main", "at": "path:0.1.0.0.1" }])));
    assert!(r["movetext"].as_str().unwrap().starts_with("18. Nd5 {the try} 18... Qd8 $5 {solid} (18... Qxe1"), "{}", r["movetext"]);
    assert!(r["movetext"].as_str().unwrap().contains("20. Nxf6+ (20. fxg6 fxg6 21. Qg3 Kh7 22. e5) 20... exf6 21. Bxc4 Rxc4"), "{}", r["movetext"]);
    assert_eq!(r["report"][4]["path"], "path:0.0.0.0.0");
    let r = pgn_edit(a, true, with(json!([{ "op": "delete_variation", "at": "path:0.1" }])));
    assert_eq!(r["movetext"], MAIN);
}

/// chess_pgn_edit cuts a line, says what it could not read of the PGN given, and plays on moves
/// already there.
#[test]
fn chess_pgn_edit_cuts_and_says_where_the_pgn_stopped() {
    let (_base, root) = workdir("pgn-edit-stop");
    let mut auto = Automation::new().with_root(&root).unwrap();
    let a = &mut auto;
    let r = pgn_edit(a, true, json!([{ "op": "cut", "at": "main:36" }]));
    assert_eq!(r["movetext"], "18. Nd5 Qxe1");
    assert_eq!(r["current_path"], "path:0.0");
    // A PGN move that cannot be played is said, not dropped silently, with why (plan A9-F2b,
    // A1-15: the cap on moves is not an illegal move), and the rest of its line is a comment
    // where it stopped (plan A9-F3).
    let r = ok(a, "chess_pgn_edit", json!({ "pgn": "1. e4 e5 2. Ke3 Nc6 *", "ops": [] }));
    assert_eq!(
        (r["movetext"].as_str(), r["pgn_stopped"].as_str(), r["pgn_stop_reason"].as_str()),
        (Some("1. e4 e5 {Ke3 Nc6}"), Some("Ke3"), Some("illegal"))
    );
    assert_eq!(pgn_edit(a, false, json!([]))["pgn_stopped"], Value::Null);
    assert_eq!(pgn_edit(a, false, json!([]))["pgn_stop_reason"], Value::Null);
    let r = ok(a, "chess_pgn_edit", json!({ "pgn": "Nf3 Nf6 Ng1 Ng8 ".repeat(2600), "ops": [] }));
    assert_eq!((r["pgn_stopped"].as_str(), r["pgn_stop_reason"].as_str()), (Some("Ng8"), Some("too_long")));
    let r = ok(a, "chess_games", json!({ "pgn": "[Event \"x\"]\n\n1. e4 e5 2. Ke3 *\n", "ops": [] }));
    assert_eq!((r["games"][0]["pgn_stopped"].as_str(), r["games"][0]["pgn_stop_reason"].as_str()), (Some("Ke3"), Some("illegal")), "{r:#}");
    // A move written as books print it is read, and noted.
    let r = ok(a, "chess_pgn_edit", json!({ "pgn": "1. e4 e5 2. Nf3± Nc6 *", "ops": [] }));
    assert_eq!((r["movetext"].as_str(), r["pgn_warnings"][0]["kind"].as_str()), (Some("1. e4 e5 2. Nf3 $16 Nc6"), Some("non_standard")), "{r:#}");

    // play follows a move already there, and takes UCI too.
    let r =
        pgn_edit(a, true, json!([{ "op": "play", "at": "path:0", "moves": ["Qxe1", "d5e7"] }, { "op": "play", "at": "path:0", "moves": ["a5d8"] }]));
    assert_eq!(r["movetext"], "18. Nd5 Qxe1 (18... Qd8) 19. Nxe7+ Kh7 20. Raxe1");
}

/// T15: a null move (a threat shown by passing), a variation moved among the others at its fork
/// and the diagram mark, each refused where the game does not allow it.
#[test]
fn chess_pgn_edit_plays_null_moves_reorders_variations_and_marks_diagrams() {
    let (_base, root) = workdir("pgn-edit-t15");
    let mut auto = Automation::new().with_root(&root).unwrap();
    let a = &mut auto;
    let forks = "1. e4 e5 (1... c5) (1... e6) (1... d5) 2. Nf3 *";
    let edit = |a: &mut Automation, ops: Value| ok(a, "chess_pgn_edit", json!({ "pgn": forks, "ops": ops }));

    // A null move after 2. Nf3 (Black passes), then White's threat.
    let r = edit(a, json!([{ "op": "play_null", "at": "path:0.0.0" }, { "op": "play", "at": "path:0.0.0.0", "moves": ["Nxe5"] }]));
    assert_eq!(r["movetext"], "1. e4 e5 (1... c5) (1... e6) (1... d5) 2. Nf3 -- 3. Nxe5");
    assert_eq!(r["report"][0]["path"], "path:0.0.0.0");
    // Read back from its own PGN: the same text.
    let back = ok(a, "chess_pgn_edit", json!({ "pgn": r["pgn"], "ops": [] }));
    assert_eq!((back["movetext"].clone(), back["pgn_stopped"].clone()), (r["movetext"].clone(), Value::Null));

    // 1...e6 up before 1...c5, then down again; 1...d5 down is refused (it is the last).
    let r = edit(a, json!([{ "op": "move_variation", "at": "path:0.2", "to": "up" }]));
    assert_eq!(r["movetext"], "1. e4 e5 (1... e6) (1... c5) (1... d5) 2. Nf3");
    assert_eq!(r["report"][0]["path"], "path:0.0.0", "the move shown stays");
    let r = edit(a, json!([{ "op": "move_variation", "at": "path:0.2", "to": "up" }, { "op": "move_variation", "at": "path:0.1", "to": "down" }]));
    assert_eq!(r["movetext"], "1. e4 e5 (1... c5) (1... e6) (1... d5) 2. Nf3");

    // The diagram mark, on and off.
    let r = edit(a, json!([{ "op": "diagram", "at": "main:2" }]));
    assert_eq!(r["movetext"], "1. e4 e5 $220 (1... c5) (1... e6) (1... d5) 2. Nf3");
    let r = edit(
        a,
        json!([{ "op": "diagram", "at": "main:2" }, { "op": "diagram", "at": "main:2", "on": false }, { "op": "diagram", "at": "main:2", "on": false }]),
    );
    assert_eq!((r["movetext"].as_str(), r["applied"].as_u64()), (Some("1. e4 e5 (1... c5) (1... e6) (1... d5) 2. Nf3"), Some(3)));

    for (op, needle) in [
        (json!({ "op": "move_variation", "at": "path:0.1", "to": "up" }), "no variation on that side"),
        (json!({ "op": "move_variation", "at": "path:0.3", "to": "down" }), "no variation on that side"),
        (json!({ "op": "move_variation", "at": "path:0.0", "to": "down" }), "already continues its line"),
        (json!({ "op": "move_variation", "at": "path:0.2" }), "up or down"),
        (json!({ "op": "diagram", "at": "path:" }), "cannot go on this move"),
        (json!({ "op": "diagram", "at": "path:0", "on": "yes" }), "true or false"),
    ] {
        let r = edit(a, json!([op]));
        assert_eq!(r["report"][0]["ok"], false, "{op}");
        assert!(r["report"][0]["error"].as_str().unwrap().contains(needle), "{op}: {}", r["report"][0]["error"]);
        assert_eq!(r["movetext"], "1. e4 e5 (1... c5) (1... e6) (1... d5) 2. Nf3", "{op} changed nothing");
    }
    // A side in check cannot pass.
    let r = ok(a, "chess_pgn_edit", json!({ "pgn": "1. e4 f5 2. Qh5+ *", "ops": [{ "op": "play_null", "at": "main:3" }] }));
    assert_eq!(r["report"][0]["ok"], false);
    assert!(r["report"][0]["error"].as_str().unwrap().contains("in check"), "{}", r["report"][0]["error"]);
}

/// A refused operation says why, changes nothing and stops the list; arguments that are wrong as
/// a whole are refused before anything runs.
#[test]
fn chess_pgn_edit_refuses_what_the_game_does_not_allow() {
    let (_base, root) = workdir("pgn-edit-refusals");
    let mut auto = Automation::new().with_root(&root).unwrap();
    let a = &mut auto;
    let refused = [
        (json!({ "op": "play", "at": "main:99", "moves": ["e4"] }), "no move there"),
        (json!({ "op": "play", "at": "path:7", "moves": ["e4"] }), "no such move"),
        (json!({ "op": "play", "at": "path:0.x", "moves": ["e4"] }), "reply indices"),
        (json!({ "op": "play", "at": "18.Nd5", "moves": ["e4"] }), "an address is"),
        (json!({ "op": "play", "moves": ["e4"] }), "at is missing"),
        (json!({ "op": "play", "at": "path:0", "moves": ["Qd8", "Qh1"] }), "Qh1 cannot be played"),
        (json!({ "op": "comment", "at": "path:0", "text": "x".repeat(65_537) }), "longer than"),
        (json!({ "op": "comment_before", "at": "path:", "text": "x" }), "the start"),
        (json!({ "op": "nag", "at": "path:0", "code": 0 }), "cannot be put"),
        (json!({ "op": "nag", "at": "path:", "code": 1 }), "cannot be put"),
        (json!({ "op": "nag", "at": "path:0", "code": "!" }), "PGN code"),
        (json!({ "op": "promote_one", "at": "path:0.0" }), "already continues its line"),
        (json!({ "op": "demote", "at": "path:0.0" }), "no variation to take its place"),
        (json!({ "op": "delete_variation", "at": "path:0" }), "already continues its line"),
        (json!({ "op": "promote_one", "at": "path:" }), "no such move"),
        (json!({ "op": "graft", "at": "path:0", "mode": "sideways", "items": [] }), "follow, line or comment"),
        (json!({ "op": "graft", "at": "path:0", "items": [{ "item": "move", "san": "Zz9" }] }), "items[0]"),
        (json!({ "op": "graft", "at": "path:0", "items": [{ "item": "nag" }] }), "items[0]"),
        (json!({ "op": "graft", "at": "path:0", "items": [{ "item": "jump" }] }), "unknown item"),
        (json!({ "op": "rotate", "at": "path:0" }), "unknown op"),
        (json!("cut"), "an object"),
    ];
    for (op, needle) in refused {
        let r = pgn_edit(a, true, json!([op, { "op": "cut", "at": "path:" }]));
        assert_eq!(r["movetext"], MAIN, "{op} changed the game");
        assert_eq!(r["applied"], 0, "{op}");
        let report = r["report"].as_array().unwrap();
        assert_eq!(report.len(), 1, "{op}: the list stops at the refusal");
        assert_eq!(report[0]["ok"], false);
        assert!(report[0]["error"].as_str().unwrap().contains(needle), "{op}: {}", report[0]["error"]);
    }
    // Moves already played by a refused play are taken back too.
    let r = pgn_edit(a, true, json!([{ "op": "play", "at": "path:0.0.0.0.0", "moves": ["Rf8", "Qh1"] }]));
    assert_eq!(r["movetext"], MAIN);

    // Plan A9-F6 (A7-12): an op the list does not have is refused by its name, word for word;
    // a field an op does not know is accepted, as it always was; a field of the wrong type says
    // which and what it takes.
    let r = pgn_edit(a, true, json!([{ "op": "rotate", "at": "path:0" }]));
    assert_eq!(r["report"][0]["error"], "unknown op \"rotate\"");
    let r = pgn_edit(a, true, json!([{ "op": "cut", "at": "path:0.0.0.0.0", "colour": "blue", "n": "many" }]));
    assert_eq!((r["applied"].as_u64(), r["report"][0]["ok"].as_bool()), (Some(1), Some(true)), "{r:#}");
    for (op, says) in [
        (json!({ "op": "back", "n": 0 }), "n is a number of moves, 1-20000"),
        (json!({ "op": "forward", "n": "two" }), "n is a number of moves"),
        (json!({ "op": "choose", "index": -1 }), "index is the reply to step into"),
        (json!({ "op": "play", "at": 7, "moves": ["e4"] }), "at is main:<half-move> or path:<i.j.k>"),
        (json!({ "op": "play", "at": "path:0", "moves": [7] }), "moves are strings"),
        (json!({ "op": "move_variation", "at": "path:0.1", "to": "left" }), "to is up or down"),
        (json!({ "op": "nag", "at": "path:0", "code": 256 }), "1-255"),
    ] {
        let r = pgn_edit(a, true, json!([op]));
        assert_eq!(r["movetext"], MAIN, "{op} changed the game");
        assert!(r["report"][0]["error"].as_str().unwrap().contains(says), "{op}: {}", r["report"][0]["error"]);
    }

    let too_many: Vec<Value> = (0..2001).map(|_| json!({ "op": "cut", "at": "path:" })).collect();
    let too_long: Vec<Value> = (0..11).map(|_| json!({ "op": "play", "at": "path:", "moves": vec!["Nd5"; 2000] })).collect();
    for bad in [
        json!({ "fen": SCENARIO, "pgn": "", "ops": [] }),
        json!({ "fen": "x", "ops": [] }),
        json!({ "ops": "cut" }),
        json!({}),
        json!({ "ops": too_many }),
        json!({ "fen": SCENARIO, "ops": too_long }),
    ] {
        assert!(matches!(a.call("chess_pgn_edit", &bad), Err(ToolError::InvalidArgs(_))), "{bad} is refused");
    }
}

/// Plan A9-F6 (R8-08): the operations one call may hold shrink as the game grows: every one may
/// visit the whole game. 250 for a game of 8,000 moves, 2,000 for a short one; the moves a call
/// plays count too.
#[test]
fn chess_pgn_edit_takes_fewer_operations_for_a_long_game() {
    let mut a = Automation::new();
    let mut long = String::new();
    for n in 0..2000 {
        long.push_str(&format!("{}. Nf3 Nf6 {}. Ng1 Ng8 ", 2 * n + 1, 2 * n + 2));
    }
    long.push('*');
    let ops = |n: usize| Value::Array((0..n).map(|_| json!({ "op": "back" })).collect());
    let e = a.call("chess_pgn_edit", &json!({ "pgn": long, "ops": ops(251) })).unwrap_err();
    assert!(e.to_string().contains("at most 250 operations for a game of 8000 moves"), "{e}");
    let r = ok(&mut a, "chess_pgn_edit", json!({ "pgn": long, "ops": ops(250) }));
    assert_eq!(r["applied"], 250);
    // 2,000 moves to play: 2,000,000 / 10,000.
    let mut playing = ops(201);
    if let Some(first) = playing.as_array_mut().and_then(|o| o.first_mut()) {
        *first = json!({ "op": "play", "at": "path:", "moves": vec!["Nc3"; 2000] });
    }
    let e = a.call("chess_pgn_edit", &json!({ "pgn": long, "ops": playing })).unwrap_err();
    assert!(e.to_string().contains("at most 200 operations for a game of 8000 moves and 2000 moves and items to add"), "{e}");
    let r = ok(&mut a, "chess_pgn_edit", json!({ "pgn": "1. e4 *", "ops": ops(2000) }));
    assert_eq!(r["applied"], 2000);
}

/// chess_pgn_edit edits any game of a PGN that holds several: `game` (0-based, the first by
/// default) picks it, only that game comes back, the reply says how many the PGN holds, and an
/// index past the last (or a PGN with more games than a collection takes) is refused.
#[test]
fn chess_pgn_edit_edits_the_game_it_is_given_of_several() {
    let mut auto = Automation::new();
    let a = &mut auto;
    let three = "[White \"A\"]\n\n1. e4 e5 *\n\n[White \"B\"]\n\n1. d4 d5 *\n\n[White \"C\"]\n\n1. c4 { a comment\n[split] over two lines } *\n";
    let first = ok(a, "chess_pgn_edit", json!({ "pgn": three, "ops": [] }));
    assert_eq!((first["games"].as_u64(), first["game"].as_u64()), (Some(3), Some(0)), "{first:#}");
    assert!(first["movetext"].as_str().unwrap().starts_with("1. e4 e5"), "{first:#}");
    let second = ok(a, "chess_pgn_edit", json!({ "pgn": three, "game": 1, "ops": [{ "op": "play", "at": "main:2", "moves": ["Nc3"] }] }));
    assert_eq!((second["games"].as_u64(), second["game"].as_u64(), second["applied"].as_u64()), (Some(3), Some(1), Some(1)), "{second:#}");
    assert!(second["movetext"].as_str().unwrap().starts_with("1. d4 d5 2. Nc3"), "{second:#}");
    let pgn = second["pgn"].as_str().unwrap();
    assert!(pgn.contains("[White \"B\"]") && !pgn.contains("[White \"A\"]") && !pgn.contains("[White \"C\"]"), "only game 1 comes back: {pgn}");
    let last = ok(a, "chess_pgn_edit", json!({ "pgn": three, "game": 2, "ops": [] }));
    assert!(last["pgn"].as_str().unwrap().contains("[White \"C\"]"), "a line of a comment starting with [ does not start a game: {last:#}");
    // One game, and no game at all (one blank game, as a collection reads it).
    for (pgn, games) in [("1. e4 *", 1), ("", 1)] {
        let r = ok(a, "chess_pgn_edit", json!({ "pgn": pgn, "game": 0, "ops": [] }));
        assert_eq!(r["games"].as_u64(), Some(games), "{pgn:?}: {r:#}");
    }
    assert_eq!(ok(a, "chess_pgn_edit", json!({ "ops": [] }))["games"].as_u64(), Some(0), "no pgn, no games");
    let many: String = (0..257).map(|i| format!("[Round \"{i}\"]\n\n1. e4 *\n\n")).collect();
    for (bad, says) in [
        (json!({ "pgn": three, "game": 3, "ops": [] }), "holds 3 games, 0 to 2"),
        (json!({ "pgn": "1. e4 *", "game": 1, "ops": [] }), "holds 1 game, 0 to 0"),
        (json!({ "pgn": three, "game": -1, "ops": [] }), "game must be"),
        (json!({ "pgn": three, "game": "1", "ops": [] }), "game must be"),
        (json!({ "fen": SCENARIO, "game": 0, "ops": [] }), "give pgn"),
        (json!({ "game": 0, "ops": [] }), "give pgn"),
        (json!({ "pgn": many, "game": 0, "ops": [] }), "at most 256 games"),
    ] {
        match a.call("chess_pgn_edit", &bad) {
            Err(ToolError::InvalidArgs(m)) => assert!(m.contains(says), "{says}: {m}"),
            other => panic!("chess_pgn_edit accepted {says}: {other:?}"),
        }
    }
}

/// chess_pgn_edit works only on the game in its arguments: it is read-only and no argument, at
/// any depth of its schema, is a path (so it needs no --root confinement).
#[test]
fn chess_pgn_edit_takes_no_path() {
    let def = pdfcraft_automation::tools().into_iter().find(|t| t.name == "chess_pgn_edit").unwrap();
    assert!(def.read_only && !def.destructive);
    let mut names = Vec::new();
    let mut stack = vec![&def.input_schema];
    while let Some(schema) = stack.pop() {
        if let Some(props) = schema["properties"].as_object() {
            for (name, spec) in props {
                names.push(name.clone());
                stack.push(spec);
            }
        }
        if schema["items"].is_object() {
            stack.push(&schema["items"]);
        }
    }
    assert!(names.contains(&"san".to_owned()), "the nested properties are walked: {names:?}");
    let pathish = ["path", "paths", "folder", "out_dir", "file", "out", "image", "dir", "models_dir", "cipher_in", "cipher_out", "pgn_out"];
    for name in &names {
        assert!(!pathish.contains(&name.as_str()), "{name} looks like a path");
        assert!(!name.contains("path") && !name.contains("file") && !name.contains("dir"), "{name} looks like a path");
    }
}

/// The scenario's paragraph as the book sets it, `*` toggling bold: the game's moves in bold.
const PARAGRAPH: &str = "*18.Nd5!* *Qxe1* After 18…Qd8 19.Bxf6! Bxf6 20.fxg6 (less good is
20.Nxf6+, as Black has nothing to fear after 20…exf6 21.Bxc4
Rxc4) 20…fxg6 21.Qg3, White obtains a dangerous initiative. For
example: 21…Kh7 22.e5!. *19.Nxe7+ Kh7 20.Raxe1*";

/// A capture op on `marked` (see [`PARAGRAPH`]): its text, and its bold runs when it has any.
fn capture_op(at: &str, mode: &str, marked: &str) -> Value {
    let (mut text, mut runs, mut open) = (String::new(), Vec::new(), None);
    for c in marked.chars() {
        if c == '*' {
            let here = text.chars().count();
            match open.take() {
                Some(start) => runs.push(json!([start, here])),
                None => open = Some(here),
            }
        } else {
            text.push(c);
        }
    }
    let mut op = json!({ "op": "capture", "at": at, "mode": mode, "text": text });
    if !runs.is_empty() {
        op["bold_runs"] = Value::Array(runs);
    }
    op
}

/// Movetext without comments, and without the number PGN repeats for a Black move after one.
fn without_comments(movetext: &str) -> String {
    let mut flat = String::new();
    let mut depth = 0usize;
    for c in movetext.chars() {
        match c {
            '{' => {
                if depth == 0 {
                    flat.push_str(" {} ");
                }
                depth += 1;
            }
            '}' => depth = depth.saturating_sub(1),
            '(' | ')' if depth == 0 => flat.push_str(&format!(" {c} ")),
            _ if depth == 0 => flat.push(c),
            _ => {}
        }
    }
    let words: Vec<&str> = flat.split_whitespace().collect();
    let mut kept: Vec<&str> = Vec::new();
    for (k, w) in words.iter().enumerate() {
        let repeated = w.ends_with("...") && k >= 2 && words[k - 1] == "{}" && !matches!(words[k - 2], "(" | ")");
        if *w != "{}" && !repeated {
            kept.push(w);
        }
    }
    kept.join(" ").replace("( ", "(").replace(" )", ")")
}

fn capture_of(r: &Value, index: usize) -> &Value {
    let entry = &r["report"][index];
    assert_eq!(entry["ok"], true, "{entry}");
    &entry["capture"]
}

/// §4.10 step 2: the whole paragraph, bold main line marked, in one capture: main line, variation,
/// sub-variation and comments, applied without the preview (complete, one place).
#[test]
fn chess_pgn_edit_captures_the_scenario_paragraph_at_once() {
    let (_base, root) = workdir("pgn-capture");
    let mut auto = Automation::new().with_root(&root).unwrap();
    let mut op = capture_op("path:", "auto", PARAGRAPH);
    op["apply"] = json!("auto");
    let r = pgn_edit(&mut auto, false, json!([op]));
    let c = capture_of(&r, 0);
    assert_eq!((c["applied"].as_bool(), c["needs_preview"].as_bool()), (Some(true), Some(false)), "{c}");
    assert_eq!(c["reasons"], json!([]));
    assert_eq!(c["candidates"].as_array().unwrap().len(), 1);
    assert_eq!((c["candidates"][0]["mode"].as_str(), c["candidates"][0]["played"].as_u64()), (Some("line"), Some(17)));
    let movetext = r["movetext"].as_str().unwrap();
    assert_eq!(
        without_comments(movetext),
        "18. Nd5 $1 Qxe1 (18... Qd8 19. Bxf6 $1 Bxf6 20. fxg6 (20. Nxf6+ exf6 21. Bxc4 Rxc4) 20... fxg6 21. Qg3 Kh7 22. e5 $1) 19. Nxe7+ Kh7 20. Raxe1"
    );
    assert!(movetext.contains("{less good is} 20. Nxf6+ {as Black has nothing to fear after}"), "{movetext}");
    assert_eq!(c["candidates"][0]["movetext"], r["movetext"]);
    assert_eq!(r["current_path"], "path:0.0.0.0.0");
}

/// §4.10 step 3: prose `20…Rc7 21.e5!` extends the main line's end (preview: tip_extension); the
/// bold `20…Rc7 21.Bxc4 Rxc4` then follows 20…Rc7 and demotes 21.e5 (preview: demotes), which
/// `apply: auto` leaves for the preview and the default applies.
#[test]
fn chess_pgn_edit_capture_on_the_line_demotes_a_different_move() {
    let (_base, root) = workdir("pgn-capture-demote");
    let mut auto = Automation::new().with_root(&root).unwrap();
    let a = &mut auto;
    let extend = capture_op("main:39", "auto", "20…Rc7 21.e5!");
    let r = pgn_edit(a, true, json!([extend]));
    let c = capture_of(&r, 0);
    assert_eq!((c["applied"].as_bool(), c["needs_preview"].as_bool()), (Some(true), Some(true)));
    assert_eq!(c["reasons"], json!(["tip_extension"]));
    assert_eq!(r["movetext"], "18. Nd5 Qxe1 19. Nxe7+ Kh7 20. Raxe1 Rc7 21. e5 $1");

    let mut bold = capture_op("main:39", "auto", "*20…Rc7 21.Bxc4 Rxc4*");
    bold["apply"] = json!("auto");
    let r = pgn_edit(a, true, json!([extend, bold]));
    let c = capture_of(&r, 1);
    assert_eq!((c["applied"].as_bool(), c["needs_preview"].as_bool()), (Some(false), Some(true)));
    assert_eq!(c["reasons"], json!(["demotes"]));
    let candidate = &c["candidates"][0];
    assert_eq!((candidate["mode"].as_str(), candidate["graft"]["demoted"].as_bool()), (Some("line"), Some(true)));
    assert_eq!(candidate["movetext"], "18. Nd5 Qxe1 19. Nxe7+ Kh7 20. Raxe1 Rc7 21. Bxc4 (21. e5 $1) 21... Rxc4");
    assert_eq!(r["movetext"], "18. Nd5 Qxe1 19. Nxe7+ Kh7 20. Raxe1 Rc7 21. e5 $1", "not applied");
    assert_eq!(r["current_path"], "path:0.0.0.0.0");

    bold["apply"] = json!("chosen");
    let r = pgn_edit(a, true, json!([extend, bold]));
    assert_eq!(capture_of(&r, 1)["applied"], true);
    assert_eq!(r["movetext"], "18. Nd5 Qxe1 19. Nxe7+ Kh7 20. Raxe1 Rc7 21. Bxc4 (21. e5 $1) 21... Rxc4");
    assert_eq!(r["current_path"], "path:0.0.0.0.0.0.0.0");
}

/// §4.10 step 4: the forced modes from the empty game. The last, `20…fxg6 21.Qg3` as the line
/// from inside the sub-variation, cannot follow 20.Nxf6+ and lands on L1, the variation it left.
#[test]
fn chess_pgn_edit_capture_in_forced_modes() {
    let (_base, root) = workdir("pgn-capture-forced");
    let mut auto = Automation::new().with_root(&root).unwrap();
    let ops = json!([
        capture_op("path:", "line", "18.Nd5! Qxe1"),
        capture_op("path:0.0", "variation", "18…Qd8 19.Bxf6! Bxf6 20.fxg6"),
        capture_op("path:0.1.0.0.0", "subvariation", "20.Nxf6+"),
        capture_op("path:0.1.0.0.1", "line", "20…exf6 21.Bxc4 Rxc4"),
        capture_op("path:0.1.0.0.1.0.0.0", "line", "20…fxg6 21.Qg3"),
    ]);
    let r = pgn_edit(&mut auto, false, ops);
    assert_eq!(r["applied"], 5, "{}", r["report"]);
    let paths: Vec<&str> = (0..5).map(|i| r["report"][i]["path"].as_str().unwrap()).collect();
    assert_eq!(paths, vec!["path:0.0", "path:0.1.0.0.0", "path:0.1.0.0.1", "path:0.1.0.0.1.0.0.0", "path:0.1.0.0.0.0.0"]);
    for i in 0..4 {
        let c = capture_of(&r, i);
        assert_eq!((c["needs_preview"].as_bool(), c["applied"].as_bool()), (Some(false), Some(true)), "op {i}: {c}");
    }
    let last = capture_of(&r, 4);
    assert_eq!(last["reasons"], json!(["outer_line"]));
    assert_eq!(last["chosen"], 1, "the best candidate, not the first");
    let candidates = last["candidates"].as_array().unwrap();
    let summary: Vec<(u64, u64, &str)> =
        candidates.iter().map(|c| (c["line"].as_u64().unwrap(), c["played"].as_u64().unwrap(), c["anchor"].as_str().unwrap())).collect();
    assert_eq!(summary, vec![(0, 0, "path:0.1.0.0.1"), (1, 2, "path:0.1.0.0.0")]);
    assert_eq!(r["movetext"], "18. Nd5 $1 Qxe1 (18... Qd8 19. Bxf6 $1 Bxf6 20. fxg6 (20. Nxf6+ exf6 21. Bxc4 Rxc4) 20... fxg6 21. Qg3)");
}

/// A move that fits two places is offered at both, with the preview; a start at move 1 is
/// offered renumbered; a capture that fits nowhere changes nothing; comments take the text.
#[test]
fn chess_pgn_edit_capture_reports_ambiguity_renumbering_and_no_fit() {
    let (_base, root) = workdir("pgn-capture-ambiguous");
    let mut auto = Automation::new().with_root(&root).unwrap();
    let a = &mut auto;
    // 19…Kh8, a variation of 19…Kh7: 20.Rfxe1 fits after either.
    let r =
        pgn_edit(a, true, json!([{ "op": "play", "at": "path:0.0.0", "moves": ["Kh8"] }, capture_op("path:0.0.0.1", "subvariation", "(20.Rfxe1)")]));
    let c = capture_of(&r, 1);
    assert_eq!(c["needs_preview"], true);
    assert!(c["reasons"].as_array().unwrap().contains(&json!("ambiguous")), "{c}");
    let lines: Vec<(u64, u64)> =
        c["candidates"].as_array().unwrap().iter().map(|c| (c["line"].as_u64().unwrap(), c["played"].as_u64().unwrap())).collect();
    assert_eq!(lines, vec![(0, 1), (1, 1)]);

    let unnumbered = SCENARIO.replace(" 0 18", " 0 1");
    let r = ok(a, "chess_pgn_edit", json!({ "fen": unnumbered, "ops": [capture_op("path:", "auto", "18.Nd5 Qxe1")] }));
    let c = capture_of(&r, 0);
    assert_eq!(c["reasons"], json!(["renumber"]));
    assert_eq!(c["candidates"][0]["renumbered"], 18);
    assert!(c["candidates"][0]["start_fen"].as_str().unwrap().ends_with(" 0 18"));
    assert_eq!(r["movetext"], "18. Nd5 Qxe1");

    let r = pgn_edit(a, true, json!([capture_op("main:39", "auto", "20…Qh1 is no move here")]));
    let c = capture_of(&r, 0);
    assert_eq!((c["applied"].as_bool(), c["chosen"].is_null()), (Some(false), true));
    assert_eq!(c["reasons"], json!(["no_fit"]));
    assert_eq!(r["movetext"], MAIN);

    // comment_before, in Portuguese (`C` is the knight), on a variation's first move.
    let mut op = capture_op("path:0.0.0.1", "comment_before", "a tentativa 20.Cxf6");
    op["lang"] = json!("pt-BR");
    let r = pgn_edit(a, true, json!([{ "op": "play", "at": "path:0.0.0", "moves": ["Kh8"] }, op]));
    assert!(r["movetext"].as_str().unwrap().contains("({a tentativa 20.Nxf6} 19... Kh8)"), "{}", r["movetext"]);
}

/// The Renumber choice is reported beside the places, never chosen over one that plays, and
/// applied when asked for: the moves take the game's numbers.
#[test]
fn chess_pgn_edit_capture_applies_the_renumber_choice_when_asked() {
    let (_base, root) = workdir("pgn-capture-renumber");
    let mut auto = Automation::new().with_root(&root).unwrap();
    let a = &mut auto;
    // After 20.Raxe1: 19…Kh8 fits by its number as an alternative to 19…Kh7, and renumbered as
    // 20…Kh8.
    let r = pgn_edit(a, true, json!([capture_op("path:0.0.0.0.0", "subvariation", "19…Kh8")]));
    let c = capture_of(&r, 0);
    assert_eq!((c["chosen"].as_u64(), c["renumber"].as_u64(), c["needs_preview"].as_bool()), (Some(0), Some(1), Some(false)));
    assert_eq!(c["candidates"][1]["shifted"], 1);
    assert_eq!(c["candidates"][1]["renumbering"], json!({ "printed": "19...Kh8", "played": "20...Kh8" }));
    assert!(c["candidates"][1]["reasons"].as_array().unwrap().contains(&json!("renumber")), "{c}");
    assert_eq!(r["movetext"], "18. Nd5 Qxe1 19. Nxe7+ Kh7 (19... Kh8) 20. Raxe1");
    let mut op = capture_op("path:0.0.0.0.0", "subvariation", "19…Kh8");
    op["apply"] = json!("renumber");
    let r = pgn_edit(a, true, json!([op]));
    assert_eq!(capture_of(&r, 0)["applied"], true);
    assert_eq!(r["movetext"], "18. Nd5 Qxe1 19. Nxe7+ Kh7 20. Raxe1 Kh8");
    // Without a Renumber choice nothing is applied.
    let mut op = capture_op("path:0.0.0.0", "subvariation", "19…Kh8");
    op["apply"] = json!("renumber");
    let r = pgn_edit(a, true, json!([op]));
    let c = capture_of(&r, 0);
    assert_eq!((c["applied"].as_bool(), c["renumber"].is_null()), (Some(false), true));
    assert_eq!(r["movetext"], MAIN);
}

/// A capture with a bad mode, language, bold range or apply is refused like any other op.
#[test]
fn chess_pgn_edit_capture_refuses_bad_arguments() {
    let (_base, root) = workdir("pgn-capture-refusals");
    let mut auto = Automation::new().with_root(&root).unwrap();
    let a = &mut auto;
    let refused = [
        (json!({ "op": "capture", "at": "path:0" }), "text is missing"),
        (json!({ "op": "capture", "at": "path:0", "text": "18…Qd8", "mode": "sideways" }), "auto, line"),
        (json!({ "op": "capture", "at": "path:0", "text": "18…Qd8", "lang": "xx" }), "language tag"),
        (json!({ "op": "capture", "at": "path:0", "text": "18…Qd8", "lang": 7 }), "language tag"),
        (json!({ "op": "capture", "at": "path:0", "text": "18…Qd8", "bold_runs": [[0]] }), "pairs"),
        (json!({ "op": "capture", "at": "path:0", "text": "18…Qd8", "bold_runs": [[0, -1]] }), "pairs"),
        (json!({ "op": "capture", "at": "path:0", "text": "18…Qd8", "bold_runs": "0-3" }), "an array"),
        (json!({ "op": "capture", "at": "path:0", "text": "18…Qd8", "bold_runs": vec![json!([0, 1]); 4097] }), "at most"),
        (json!({ "op": "capture", "at": "path:0", "text": "18…Qd8", "apply": "always" }), "chosen, auto, never or renumber"),
    ];
    for (op, needle) in refused {
        let r = pgn_edit(a, true, json!([op]));
        assert_eq!(r["movetext"], MAIN, "{op} changed the game");
        let entry = &r["report"][0];
        assert_eq!(entry["ok"], false, "{op}");
        assert!(entry["error"].as_str().unwrap().contains(needle), "{op}: {}", entry["error"]);
    }
    // Too long a text, or ranges past it, are reported, not refused.
    let r = pgn_edit(a, true, json!([{ "op": "capture", "at": "path:0", "text": "x".repeat(65_537) }]));
    assert_eq!(capture_of(&r, 0)["reasons"], json!(["too_long"]));
    let r = pgn_edit(a, true, json!([{ "op": "capture", "at": "path:0", "text": "18…Qd8", "bold_runs": [[3, 1], [0, u64::MAX]] }]));
    assert_eq!(capture_of(&r, 0)["applied"], true);
}

/// xorshift64*: deterministic choices for the fuzz-like test below.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}

/// Words a random operation is made of: moves (legal somewhere in the scenario or not, SAN, UCI
/// and figurines), numbers, brackets, separators, glyphs as signs and codes, null moves, results
/// and text that PGN has to escape.
#[rustfmt::skip]
const WORDS: &[&str] = &[
    "18.Nd5!", "Qxe1", "19.Nxe7+", "Kh7", "20.Raxe1", "18…Qd8", "19.Bxf6!", "Bxf6", "20.fxg6", "(", ")", "20.Nxf6+", "exf6", "21.Bxc4", "Rxc4",
    "20...fxg6", "21.Qg3", "22.e5!", "e2e4", "a1a8", "♘d5", "♕xe1", "--", "Z0", "0000", "$14", "$220", "$999", "±", "+-", "!?", "1-0", "1:0",
    "(1-0)", "*", ";", "a)", "b)", "{", "}", "\\", "\"", "posi-", "tion", "Nd7-", "b6", "O-O-O", "0-0", "e8=Q", "1.", "99999999999.", "…",
    "less", "good", "is", "", " ", "\u{0}", "é", "𝄞",
];

/// A random string of [`WORDS`], at most `n` of them.
fn words(rng: &mut Rng, n: usize) -> String {
    let sep = if rng.below(4) == 0 { "\n" } else { " " };
    (0..rng.below(n + 1)).map(|_| *rng.pick(WORDS)).collect::<Vec<_>>().join(sep)
}

/// A random address: mostly one of the scenario's moves, sometimes one that is not there or is
/// not an address.
fn address(rng: &mut Rng) -> String {
    match rng.below(12) {
        0..=3 => format!("main:{}", 34 + rng.below(7)),
        4..=7 => format!("path:{}", (0..rng.below(4)).map(|_| if rng.below(4) == 0 { "1" } else { "0" }).collect::<Vec<_>>().join(".")),
        8 => format!("main:{}", rng.next()),
        9 => format!("path:{}", (0..rng.below(10)).map(|_| rng.below(3).to_string()).collect::<Vec<_>>().join(".")),
        10 => format!("path:{}", rng.next()),
        _ => (*rng.pick(&["main:-1", "path:0..1", "path:x", "", "main:", "path:65536", "cell:3"])).to_owned(),
    }
}

/// A random fragment item for `graft`, valid or not.
fn item(rng: &mut Rng) -> Value {
    match rng.below(7) {
        0 | 1 => {
            let san = *rng.pick(&["Nd5", "Qxe1", "Nxe7+", "Kh7", "Qd8", "Bxf6", "e4", "Kxh1", "--", "Q", ""]);
            json!({ "item": "move", "san": san, "ply": rng.below(80), "bold": rng.below(2) == 0 })
        }
        2 => json!({ "item": "nag", "code": rng.below(300) }),
        3 => json!({ "item": "comment", "text": words(rng, 6), "before": rng.below(2) == 0 }),
        4 => json!({ "item": *rng.pick(&["open", "close", "result"]) }),
        5 => json!({ "item": "move", "san": "Nd5", "ply": rng.next() }),
        _ => json!({ "item": *rng.pick(&["move", "nag", "glyph", "comment"]) }),
    }
}

/// A random operation of chess_pgn_edit, mostly well formed.
fn random_op(rng: &mut Rng) -> Value {
    let at = address(rng);
    match rng.below(16) {
        0 => json!({ "op": "play", "at": at, "moves": (0..rng.below(6)).map(|_| *rng.pick(WORDS)).collect::<Vec<_>>() }),
        1 => json!({ "op": *rng.pick(&["comment", "comment_before"]), "at": at, "text": words(rng, 8) }),
        2 => json!({ "op": "comment", "at": at, "text": "}".repeat(rng.below(5000)) }),
        3 => json!({ "op": "nag", "at": at, "code": rng.below(300) }),
        4 => json!({ "op": "play_null", "at": at }),
        5 => json!({ "op": "move_variation", "at": at, "to": *rng.pick(&["up", "down", "left"]) }),
        6 => json!({ "op": "diagram", "at": at, "on": rng.below(2) == 0 }),
        7 => json!({ "op": *rng.pick(&["promote_one", "demote", "delete_variation", "make_main", "cut"]), "at": at }),
        8 | 9 => {
            let mode = *rng.pick(&["follow", "line", "comment", "sideways"]);
            json!({ "op": "graft", "at": at, "mode": mode, "items": (0..rng.below(12)).map(|_| item(rng)).collect::<Vec<_>>() })
        }
        10..=13 => {
            let text = words(rng, 24);
            let len = text.chars().count();
            let runs: Vec<Value> = (0..rng.below(4)).map(|_| json!([rng.below(len + 3), rng.below(len + 3)])).collect();
            json!({
                "op": "capture", "at": at, "text": text,
                "mode": *rng.pick(&["auto", "line", "variation", "subvariation", "comment", "comment_before"]),
                "lang": *rng.pick(&["en", "pt", "de", "en"]),
                "bold_runs": if rng.below(2) == 0 { Value::Null } else { Value::Array(runs) },
                "apply": *rng.pick(&["chosen", "auto", "never", "renumber"]),
            })
        }
        14 => json!({ "op": *rng.pick(&["unknown", "", "graft"]), "at": at, "items": "x" }),
        _ if rng.below(4) == 0 => json!(rng.below(5)),
        _ => json!({ "op": "play", "at": at, "moves": ["Nd5", "Qxe1", "Nxe7+", "Kh7"] }),
    }
}

/// `pgn` with a few characters deleted, inserted or cut off.
fn mutated(rng: &mut Rng, pgn: &str) -> String {
    let mut chars: Vec<char> = pgn.chars().collect();
    for _ in 0..1 + rng.below(4) {
        let at = rng.below(chars.len() + 1);
        match rng.below(4) {
            0 if at < chars.len() => {
                chars.remove(at);
            }
            1 => chars.insert(at, *rng.pick(&['(', ')', '{', '}', '$', '[', '"', '\\', '!', '\n', '9', ';', '%'])),
            2 => chars.truncate(at),
            _ => {
                let word: Vec<char> = rng.pick(WORDS).chars().collect();
                chars.splice(at..at, word);
            }
        }
    }
    chars.into_iter().collect()
}

/// PGN toolbar T16: random lists of operations (well formed and not, at addresses that are and
/// are not there) on the scenario's game, on games earlier lists built and on mutated PGN. The
/// tool never panics; a reply's game reads back to itself, every operation reported before the
/// last succeeded, the list stops at the first refusal, and the caps hold (at most 2,000
/// operations and 20,000 moves and items a call).
#[test]
fn chess_pgn_edit_survives_random_operation_lists() {
    use pdfcraft_engine::chess::pdfcraft_chess::game::Game;
    let (_base, root) = workdir("pgn-edit-fuzz");
    let mut auto = Automation::new().with_root(&root).unwrap();
    let mut rng = Rng(0x7E16_C0DE);
    let start = format!("[FEN \"{SCENARIO}\"]\n[SetUp \"1\"]\n\n{WITH_VARIATION}");
    let mut kept = start.clone();
    let (mut replied, mut refused, mut applied_ops) = (0usize, 0usize, 0usize);
    for round in 0..4000 {
        // One operation at a time, so the game grows from what the last call made of it; or a list.
        let n = if rng.below(2) == 0 { 1 } else { 1 + rng.below(8) };
        let ops: Vec<Value> = (0..n).map(|_| random_op(&mut rng)).collect();
        let count = ops.len();
        let mut args = match rng.below(8) {
            0 => json!({ "fen": SCENARIO }),
            1..=4 => json!({ "pgn": kept }),
            5 | 6 => json!({ "pgn": mutated(&mut rng, &kept) }),
            _ => json!({ "pgn": mutated(&mut rng, &start) }),
        };
        args["ops"] = Value::Array(ops);
        let Ok(content) = auto.call("chess_pgn_edit", &args) else {
            refused += 1;
            continue;
        };
        replied += 1;
        let r = json_of(content);
        let report = r["report"].as_array().unwrap();
        assert!(!report.is_empty() && report.len() <= count, "round {round}: {} entries for {count} operations", report.len());
        let applied = usize::try_from(r["applied"].as_u64().unwrap()).unwrap();
        applied_ops += applied;
        assert!(applied == report.len() || applied + 1 == report.len(), "round {round}: the list went on after a refusal");
        assert!(report.iter().take(applied).all(|e| e["ok"] == true), "round {round}: {report:?}");
        let pgn = r["pgn"].as_str().unwrap();
        let (again, stopped) = Game::from_pgn(pgn).unwrap_or_else(|e| panic!("round {round}: the reply's PGN does not read: {e}\n{pgn}"));
        assert_eq!(stopped, None, "round {round}: {pgn}");
        assert_eq!(again.pgn(), pgn, "round {round}: the reply's PGN is not a fixed point");
        // The next lists go on from a game with moves, while it stays small.
        if pgn.len() < 16 << 10 && r["movetext"].as_str().is_some_and(|m| !m.is_empty()) {
            kept = pgn.to_owned();
        }
    }
    assert!(replied > 3000 && refused > 0 && applied_ops > 500, "{replied} replies, {refused} refused, {applied_ops} operations applied");
    // The caps on one call: operations, and moves and items over all of them.
    let many = vec![json!({ "op": "cut", "at": "path:" }); 2001];
    assert!(auto.call("chess_pgn_edit", &json!({ "fen": SCENARIO, "ops": many })).is_err());
    let moves = vec![json!("Nd5"); 4000];
    let heavy = vec![json!({ "op": "play", "at": "path:", "moves": moves }); 6];
    assert!(auto.call("chess_pgn_edit", &json!({ "fen": SCENARIO, "ops": heavy })).is_err());
}

// ─── chess_read_area (PGN toolbar T10) ────────────────────────────────────────────────────────

/// A 600 × 800 pt page with `text` in 14 pt Helvetica, its baseline 300 pt from the top.
fn text_pdf(text: &str) -> Vec<u8> {
    let content = format!("BT /F1 14 Tf 60 500 Td ({text}) Tj ET\n");
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 600 800] >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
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

fn refused(a: &mut Automation, args: Value) -> String {
    match a.call("chess_read_area", &args) {
        Err(ToolError::Failed(m) | ToolError::InvalidArgs(m)) => m,
        other => panic!("chess_read_area accepted {args}: {other:?}"),
    }
}

/// Without the glyph model the area is not read and the reply says what to install; a degenerate
/// area, a page the document lacks, a bad language or game, and a models folder outside the root
/// are refused, each saying why.
#[test]
fn chess_read_area_says_what_it_needs_and_stays_in_the_root() {
    let (base, root) = workdir("area");
    std::fs::write(root.join("moves.pdf"), text_pdf("1.e4 e5 2.Nf3 Nc6")).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "moves.pdf" }))["doc"].as_u64().unwrap();
    let area = json!([50, 480, 400, 520]);
    let m = refused(&mut a, json!({ "doc": doc, "page": 1, "rect": area, "models_dir": "models" }));
    assert!(m.contains("chess-glyphs") && m.contains("PDFCRAFT_MODELS"), "{m}");
    let m = refused(&mut a, json!({ "doc": doc, "page": 1, "rect": [50, 480, 51, 481], "models_dir": "models" }));
    assert!(m.contains("not a rectangle"), "{m}");
    let m = refused(&mut a, json!({ "doc": doc, "page": 1, "rect": [-900, -900, -800, -800], "models_dir": "models" }));
    assert!(m.contains("not a rectangle"), "off the page: {m}");
    let m = refused(&mut a, json!({ "doc": doc, "page": 2, "rect": area, "models_dir": "models" }));
    assert!(m.contains("out of range"), "{m}");
    let m = refused(&mut a, json!({ "doc": doc, "page": 1, "rect": [1, 2, 3], "models_dir": "models" }));
    assert!(m.contains("rect"), "{m}");
    let m = refused(&mut a, json!({ "doc": doc, "page": 1, "rect": area, "lang": "xx", "models_dir": "models" }));
    assert!(m.contains("lang"), "{m}");
    let m = refused(&mut a, json!({ "doc": doc, "page": 1, "rect": area, "fen": "nonsense", "models_dir": "models" }));
    assert!(m.starts_with("fen"), "the game is checked before reading: {m}");
    let m = refused(&mut a, json!({ "doc": doc, "page": 1, "rect": area, "at": "main:0", "models_dir": "models" }));
    assert!(m.contains("fen or pgn"), "{m}");
    let m = refused(&mut a, json!({ "doc": doc, "page": 1, "rect": area, "pgn": "1. e4", "at": "main:9", "models_dir": "models" }));
    assert!(m.contains("no move there"), "{m}");
    for dir in ["../outside".to_string(), base.join("outside").to_string_lossy().into_owned()] {
        let m = refused(&mut a, json!({ "doc": doc, "page": 1, "rect": area, "models_dir": dir }));
        assert!(m.contains("is outside the allowed directory"), "{dir}: {m}");
    }
    let _ = std::fs::remove_dir_all(base);
}

/// With `PDFCRAFT_CHESS_TEST_MODELS` naming the folder of the user's models, the glyph model reads
/// the moves of a printed line and the capture is planned from the start position. Printed, and
/// asserted only loosely: this measures the model, not the plumbing.
#[test]
fn chess_read_area_reads_and_plans_with_the_users_model() {
    let Some(models) = pdfcraft_chessvision::models::test_models().unwrap() else {
        eprintln!("skipped: set PDFCRAFT_CHESS_TEST_MODELS to the folder of the chess models");
        return;
    };
    let (base, root) = workdir("area-model");
    std::fs::write(root.join("moves.pdf"), text_pdf("1.e4 e5 2.Nf3 Nc6")).unwrap();
    let mut a = Automation::new();
    let path = root.join("moves.pdf").to_string_lossy().into_owned();
    let doc = ok(&mut a, "doc_open", json!({ "path": path }))["doc"].as_u64().unwrap();
    let r = ok(
        &mut a,
        "chess_read_area",
        json!({
            "doc": doc, "page": 1, "rect": [50, 480, 400, 520], "general_ocr": false,
            "models_dir": models.to_string_lossy(),
            "fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", "at": "path:",
        }),
    );
    eprintln!("read: {} | moves: {} | capture: {}", r["text"], r["moves"], r["capture"]["candidates"]);
    assert_eq!(r["lines"], 1);
    assert!(!r["alternatives"].as_array().unwrap().is_empty());
    assert!(r["capture"]["reasons"].is_array());
    let _ = std::fs::remove_dir_all(base);
}

// ─── chess_games (PGN toolbar wave 10, U2) ────────────────────────────────────────────────────

const ABC: &str = "[Event \"A\"]\n\n1. e4 *\n\n[Event \"B\"]\n\n1. d4 *\n\n[Event \"C\"]\n\n1. c4 *\n";

fn events_of(r: &Value) -> Vec<String> {
    r["games"].as_array().unwrap().iter().map(|g| g["event"].as_str().unwrap().to_owned()).collect()
}

/// Every operation of the list, as the app's list does it: the order, the game shown after each
/// change, the names written as tags, a game from a position, and the export in list order.
#[test]
fn chess_games_renames_duplicates_deletes_moves_and_starts_games_from_a_position() {
    let mut a = Automation::new();
    let r = ok(
        &mut a,
        "chess_games",
        json!({ "pgn": ABC, "active": 1, "ops": [
            { "op": "list" },
            { "op": "rename", "game": 2, "white": "Werle", "black": "Jianu", "site": "Wijk aan Zee NED", "date": "2025.01.??", "round": "6" },
            { "op": "duplicate", "game": 0 },
            { "op": "move", "game": 3, "to": 0 },
            { "op": "delete", "game": 2 },
            { "op": "new_from", "game": 0, "at": "main:1" },
            { "op": "set_active", "game": 3 },
            { "op": "export", "game": 0 },
        ] }),
    );
    let report = r["report"].as_array().unwrap();
    assert_eq!(r["applied"], 8, "{r:#}");
    assert_eq!(report[0]["games"].as_array().unwrap().len(), 3);
    assert_eq!((report[0]["active"].as_u64(), report[0]["games"][1]["shown"].as_bool()), (Some(1), Some(true)));
    assert_eq!(report[1]["name"], "Werle–Jianu");
    assert_eq!((report[2]["game"].as_u64(), report[2]["active"].as_u64()), (Some(1), Some(1)), "the copy right after it, shown");
    // A, copy of A (shown), B, C; then C moved first: C, A, copy (shown), B.
    assert_eq!(report[3]["active"], 2);
    // The copy (shown) deleted: the one after it, B, is shown.
    assert_eq!((report[4]["deleted"].is_null(), report[4]["active"].as_u64()), (false, Some(2)), "{:#}", report[4]);
    assert_eq!((report[5]["game"].as_u64(), report[5]["active"].as_u64()), (Some(1), Some(1)));
    assert_eq!(report[6]["active"], 3);
    assert!(report[7]["pgn"].as_str().unwrap().contains("[White \"Werle\"]"), "{:#}", report[7]);
    assert_eq!(events_of(&r), ["C", "", "A", "B"]);
    assert_eq!(r["count"], 4);
    let games = r["games"].as_array().unwrap();
    assert_eq!(games[0]["name"], "Werle–Jianu");
    assert_eq!((&games[0]["site"], &games[0]["date"], &games[0]["round"]), (&json!("Wijk aan Zee NED"), &json!("2025.01.??"), &json!("6")));
    assert_eq!((&games[2]["site"], &games[2]["date"]), (&json!(""), &json!("")), "an unknown site and date are empty");
    assert_eq!(games[1]["start_fen"], "rnbqkbnr/pppppppp/8/8/2P5/8/PP1PPPPP/RNBQKBNR b KQkq c3 0 1", "after 1. c4 of game 0 (C)");
    assert_eq!((games[0]["moves"].as_u64(), games[3]["shown"].as_bool()), (Some(1), Some(true)));
    let pgn = r["pgn"].as_str().unwrap();
    assert!(pgn.contains("[SetUp \"1\"]") && pgn.contains("1. c4 *\n\n["), "a blank line between two games: {pgn}");
    // Read back: the same list.
    let again = ok(&mut a, "chess_games", json!({ "pgn": pgn }));
    assert_eq!(events_of(&again), events_of(&r));
    assert_eq!(again["pgn"], r["pgn"]);
}

/// new_at starts a game at a position set up, right after the game, which keeps its moves (the
/// board's Set up a position over a game with moves, plan A8 §7, V2a).
#[test]
fn chess_games_starts_a_game_at_a_position_set_up() {
    let mut a = Automation::new();
    let fen = "4k3/8/8/8/8/8/8/R3K3 w - - 0 1";
    let r = ok(
        &mut a,
        "chess_games",
        json!({ "pgn": "1. d4 *", "ops": [{ "op": "new_at", "fen": fen }, { "op": "new_at", "fen": "8/8/8/8/8/8/8/8 w - - 0 1" }] }),
    );
    let report = r["report"].as_array().unwrap();
    assert_eq!((report[0]["game"].as_u64(), report[0]["active"].as_u64()), (Some(1), Some(1)));
    assert_eq!(report[1]["ok"], false, "a position without kings starts no game");
    assert_eq!(r["applied"], 1);
    let games = r["games"].as_array().unwrap();
    assert_eq!((games[0]["moves"].as_u64(), games[1]["start_fen"].as_str()), (Some(1), Some(fen)));
}

/// A refused operation adds an error entry, changes nothing and stops the list; `out` is then not
/// written. Bad collections and arguments are refused with what is allowed.
#[test]
fn chess_games_refuses_what_the_list_does_not_allow() {
    let (base, root) = workdir("games-refused");
    let mut a = Automation::new().with_root(&root).unwrap();
    let r = ok(
        &mut a,
        "chess_games",
        json!({ "pgn": ABC, "out": "games.pgn", "ops": [
            { "op": "move", "game": 0, "to": 2 },
            { "op": "delete", "game": 3 },
            { "op": "rename", "white": "never" },
        ] }),
    );
    assert_eq!(r["applied"], 1);
    assert_eq!(r["report"][1]["ok"], false);
    assert!(r["report"][1]["error"].as_str().unwrap().contains("0 to 2"), "{r:#}");
    assert_eq!(r["report"].as_array().unwrap().len(), 2, "the list stopped there");
    assert_eq!(events_of(&r), ["B", "C", "A"], "the move before it stays");
    assert!(r["written"].is_null() && !root.join("games.pgn").exists(), "nothing written after a refusal");
    for (op, says) in [
        (json!({ "op": "move", "game": 0, "to": 3 }), "to is"),
        (json!({ "op": "new_from", "at": "main:9" }), "no move there"),
        (json!({ "op": "new_from", "at": "nowhere" }), "an address"),
        (json!({ "op": "rename", "white": 3 }), "white is a string"),
        (json!({ "op": "rename", "white": "W", "date": "2025.04.31" }), "not a PGN date"),
        (json!({ "op": "rename", "date": "18/01/2025" }), "YYYY.MM.DD"),
        (json!({ "op": "sort" }), "op \"sort\""),
        (json!({ "op": "set_active", "game": 99 }), "the list has games 0 to 2"),
    ] {
        let r = ok(&mut a, "chess_games", json!({ "pgn": ABC, "ops": [op] }));
        assert_eq!(r["report"][0]["ok"], false, "{r:#}");
        assert!(r["report"][0]["error"].as_str().unwrap().contains(says), "{says}: {r:#}");
        assert_eq!(events_of(&r), ["A", "B", "C"], "unchanged");
    }
    let refused = |a: &mut Automation, args: Value| match a.call("chess_games", &args) {
        Err(ToolError::Failed(m) | ToolError::InvalidArgs(m)) => m,
        other => panic!("chess_games accepted {args}: {other:?}"),
    };
    assert!(refused(&mut a, json!({ "pgn": ABC, "path": "x.pgn" })).contains("not both"));
    assert!(refused(&mut a, json!({ "pgn": ABC, "active": 3 })).contains("0 to 2"));
    assert!(refused(&mut a, json!({ "pgn": "[Event \"x\"]\n1. e4 *\n".repeat(257) })).contains("at most 256 games"));
    assert!(refused(&mut a, json!({ "path": "missing.pgn" })).contains("missing.pgn"));
    // Nothing given: one blank game, and deleting it leaves a blank one.
    let blank = ok(&mut a, "chess_games", json!({ "ops": [{ "op": "delete" }] }));
    assert_eq!((blank["count"].as_u64(), blank["games"][0]["moves"].as_u64()), (Some(1), Some(0)));
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-N9 (A8-12): games of a PGN written as a book, a page per game, a diagram at each `$220`
/// and at a start position of its own: an EPUB and a Word file inside the root, the games picked
/// in the order given, Markdown with its images beside it; PGN, a game listed twice and out or
/// path outside the root are refused, and nothing is written outside it.
#[test]
fn chess_games_book_writes_games_as_a_book_inside_the_root_only() {
    let (base, root) = workdir("games-book");
    let pgn = "[White \"Morphy\"]\n[Black \"Duke\"]\n\n1.e4 e5 2.Nf3 d6 $220 3.d4 Bg4 1-0\n\n\
               [White \"Anderssen\"]\n[Black \"Kieseritzky\"]\n\n1.e4 e5 2.f4 exf4 $220 3.Bc4 *\n\n\
               [SetUp \"1\"]\n[FEN \"6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1\"]\n\n1.Rd8# 1-0\n";
    std::fs::write(root.join("games.pgn"), pgn).unwrap();
    std::fs::write(base.join("outside").join("games.pgn"), pgn).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let epub =
        ok(&mut a, "chess_games_book", json!({ "path": "games.pgn", "games": [0, 1], "format": "epub", "out": "book.epub", "pieces": "geometric" }));
    assert_eq!((epub["games"].as_u64(), epub["diagrams"].as_u64(), epub["diagrams_drawn"].as_u64()), (Some(2), Some(2), Some(2)), "{epub:#}");
    assert_eq!((epub["moves"].as_u64(), epub["format"].as_str(), epub["out"].as_str()), (Some(11), Some("epub"), Some("book.epub")));
    let bytes = std::fs::read(root.join("book.epub")).unwrap();
    assert_eq!(&bytes[30..58], b"mimetypeapplication/epub+zip");
    // The third game starts from a position of its own: a diagram before its move.
    let word = ok(&mut a, "chess_games_book", json!({ "path": "games.pgn", "games": [2, 0], "format": "docx", "out": "book.docx", "title": "Two" }));
    assert_eq!((word["games"].as_u64(), word["diagrams"].as_u64()), (Some(2), Some(2)), "{word:#}");
    let md = ok(&mut a, "chess_games_book", json!({ "pgn": pgn, "format": "markdown", "out": "book.md" }));
    assert_eq!((md["games"].as_u64(), md["image_dir"].as_str()), (Some(3), Some("book_diagrams")), "{md:#}");
    assert_eq!(std::fs::read_dir(root.join("book_diagrams")).unwrap().count(), 3);
    for (args, needle) in [
        (json!({ "path": "games.pgn", "format": "pgn", "out": "x.pgn" }), "format"),
        (json!({ "path": "games.pgn", "games": [0, 0], "format": "html", "out": "x.html" }), "games"),
        (json!({ "path": "games.pgn", "games": [3], "format": "html", "out": "x.html" }), "games"),
        (json!({ "format": "html", "out": "x.html" }), "no game"),
        (json!({ "path": "../outside/games.pgn", "format": "html", "out": "x.html" }), "outside the allowed directory"),
        (json!({ "path": "games.pgn", "format": "html", "out": "../outside/x.html" }), "outside the allowed directory"),
        (json!({ "path": "games.pgn", "format": "html", "out": "games.pgn" }), "a file this call reads"),
    ] {
        let e = a.call("chess_games_book", &args).unwrap_err();
        assert!(e.to_string().contains(needle), "{args}: {e}");
    }
    assert!(!root.join("x.html").exists() && !root.join("x.pgn").exists());
    assert_eq!(std::fs::read_dir(base.join("outside")).unwrap().count(), 1, "nothing written outside");
    let _ = std::fs::remove_dir_all(base);
}

/// The collection read from a file and written to another, both inside the root; either path
/// outside it is refused before anything is read or written. The control call, the same with
/// both paths inside, succeeds, so the refusals can only come from resolving the paths.
#[test]
fn chess_games_reads_and_writes_pgn_files_inside_the_root_only() {
    let (base, root) = workdir("games-files");
    std::fs::write(root.join("abc.pgn"), ABC).unwrap();
    std::fs::write(base.join("outside").join("abc.pgn"), ABC).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let ops = json!([{ "op": "move", "game": 2, "to": 0 }]);
    let outside = base.join("outside");
    for (key, path) in [
        ("path", "../outside/abc.pgn".to_owned()),
        ("path", outside.join("abc.pgn").to_string_lossy().into_owned()),
        ("out", "../outside/written.pgn".to_owned()),
        ("out", outside.join("written.pgn").to_string_lossy().into_owned()),
    ] {
        let mut args = json!({ "path": "abc.pgn", "out": "cab.pgn", "ops": ops });
        args[key] = json!(path);
        match a.call("chess_games", &args) {
            Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{key} {path}: {m}"),
            other => panic!("chess_games accepted {key} {path}: {other:?}"),
        }
    }
    assert!(!outside.join("written.pgn").exists(), "nothing written outside the root");
    assert!(!root.join("cab.pgn").exists(), "nor inside, for a refused call");
    // The control: both inside.
    let r = ok(&mut a, "chess_games", json!({ "path": "abc.pgn", "out": "cab.pgn", "ops": ops }));
    assert_eq!(events_of(&r), ["C", "A", "B"]);
    let written = std::fs::read_to_string(root.join("cab.pgn")).unwrap();
    assert_eq!(written, r["pgn"].as_str().unwrap());
    assert!(r["written"].as_str().unwrap().ends_with("cab.pgn"));
    // Edited in place: the file read is the file written.
    let r = ok(&mut a, "chess_games", json!({ "path": "cab.pgn", "out": "cab.pgn", "ops": [{ "op": "delete", "game": 0 }] }));
    assert_eq!(events_of(&r), ["A", "B"]);
    assert_eq!(std::fs::read_to_string(root.join("cab.pgn")).unwrap(), r["pgn"].as_str().unwrap());
    let _ = std::fs::remove_dir_all(base);
}

// ─── chess_glyph_sample (PGN toolbar wave 10, U3) ─────────────────────────────────────────────

/// The width and height a PNG's header gives.
fn png_size(bytes: &[u8]) -> (u32, u32) {
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "a PNG");
    let be = |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    (be(16), be(20))
}

/// The box of the first characters ("1.e4") of the line `text_pdf` sets, from the top left.
const FIRST_CHARS: [f64; 4] = [58.0, 288.0, 70.0, 302.0];

/// A corrected character becomes a 32 × 32 sample in ChessVisionOFF's review-queue layout inside
/// the root: `<folder>/<class>/<confidence>_<hash>_p<page>_<n>.png`, never overwritten.
#[test]
fn chess_glyph_sample_writes_the_review_queue_layout_inside_the_root() {
    let (base, root) = workdir("sample");
    std::fs::write(root.join("moves.pdf"), text_pdf("1.e4 e5 2.Nf3 Nc6")).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "moves.pdf" }))["doc"].as_u64().unwrap();
    let args = json!({ "doc": doc, "page": 1, "rect": FIRST_CHARS, "text": "1", "confidence": 0.42, "folder": "samples" });
    let first = ok(&mut a, "chess_glyph_sample", args.clone());
    assert_eq!((first["class"].as_str(), first["side"].as_u64()), (Some("digit_1"), Some(32)), "{first:#}");
    let name = first["name"].as_str().unwrap();
    assert!(name.starts_with("0420_") && name.ends_with("_p0001_1.png") && name.len() == "0420_".len() + 16 + "_p0001_1.png".len(), "{name}");
    let written = root.join("samples").join("digit_1").join(name);
    assert_eq!(png_size(&std::fs::read(&written).unwrap()), (32, 32));
    let second = ok(&mut a, "chess_glyph_sample", args);
    assert!(second["name"].as_str().unwrap().ends_with("_p0001_2.png"), "{second:#}");
    assert!(written.exists(), "the first is not overwritten");
    // A figurine goes to its code point's folder.
    let knight = ok(&mut a, "chess_glyph_sample", json!({ "doc": doc, "page": 1, "rect": FIRST_CHARS, "text": "♘", "folder": "samples" }));
    assert_eq!(knight["class"], "sym_9816");
    assert!(knight["name"].as_str().unwrap().starts_with("0000_"), "no confidence given: 0");
    // Refused: what the sample cannot be made of.
    for (bad, says) in [
        (json!({ "text": "" }), "text"),
        (json!({ "text": "x".repeat(17) }), "text"),
        (json!({ "text": "a\nb" }), "text"),
        (json!({ "confidence": 1.5 }), "confidence"),
        (json!({ "rect": [70, 288, 58, 302] }), "not a rectangle"),
        (json!({ "rect": [0, 0, 100, 10] }), "not a rectangle"),
        (json!({ "page": 2 }), "out of range"),
    ] {
        let mut args = json!({ "doc": doc, "page": 1, "rect": FIRST_CHARS, "text": "1", "folder": "samples" });
        for (k, v) in bad.as_object().unwrap() {
            args[k] = v.clone();
        }
        match a.call("chess_glyph_sample", &args) {
            Err(ToolError::Failed(m) | ToolError::InvalidArgs(m)) => assert!(m.contains(says), "{bad}: {m}"),
            other => panic!("chess_glyph_sample accepted {bad}: {other:?}"),
        }
    }
    let _ = std::fs::remove_dir_all(base);
}

/// `folder` is confined to `--root`. The document, page, box and text are valid, and the same call
/// with the folder inside the root writes the sample, so the refusal can only come from resolving
/// the path (with confinement switched off, the outside calls write there and this test fails).
#[test]
fn a_glyph_sample_folder_outside_the_root_is_refused() {
    let (base, root) = workdir("sample-confined");
    std::fs::write(root.join("moves.pdf"), text_pdf("1.e4 e5 2.Nf3 Nc6")).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "moves.pdf" }))["doc"].as_u64().unwrap();
    let outside = base.join("outside");
    for dir in ["../outside".to_string(), outside.to_string_lossy().into_owned(), "samples/../../outside".to_string()] {
        let args = json!({ "doc": doc, "page": 1, "rect": FIRST_CHARS, "text": "1", "folder": dir });
        match a.call("chess_glyph_sample", &args) {
            Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{dir}: {m}"),
            other => panic!("chess_glyph_sample accepted folder {dir}: {other:?}"),
        }
    }
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0, "nothing written outside the root");
    // The control: the same call, with the folder inside the root.
    let r = ok(&mut a, "chess_glyph_sample", json!({ "doc": doc, "page": 1, "rect": FIRST_CHARS, "text": "1", "folder": "samples" }));
    assert!(root.join("samples").join("digit_1").join(r["name"].as_str().unwrap()).exists());
    let _ = std::fs::remove_dir_all(base);
}

/// An encrypted document gives a sample only when allowed (it is written unencrypted), as the app
/// asks first; a document that does not allow copying never gives one.
#[test]
fn an_encrypted_document_gives_a_sample_only_when_allowed() {
    let (base, root) = workdir("sample-encrypted");
    std::fs::write(root.join("moves.pdf"), text_pdf("1.e4 e5 2.Nf3 Nc6")).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "moves.pdf" }))["doc"].as_u64().unwrap();
    ok(&mut a, "doc_protect", json!({ "doc": doc, "open_password": "open", "permissions_password": "boss" }));
    ok(&mut a, "doc_save", json!({ "doc": doc, "path": "locked.pdf" }));
    let mut b = Automation::new().with_root(&root).unwrap();
    let owner = ok(&mut b, "doc_open", json!({ "path": "locked.pdf", "password": "boss" }))["doc"].as_u64().unwrap();
    let args = json!({ "doc": owner, "page": 1, "rect": FIRST_CHARS, "text": "1", "folder": "samples" });
    match b.call("chess_glyph_sample", &args) {
        Err(ToolError::Failed(m)) => assert!(m.contains("allow_encrypted"), "{m}"),
        other => panic!("an encrypted document gave a sample unasked: {other:?}"),
    }
    assert!(!root.join("samples").exists(), "nothing written");
    let mut allowed = args.clone();
    allowed["allow_encrypted"] = json!(true);
    ok(&mut b, "chess_glyph_sample", allowed);
    // Opened with the open password only: copying is not allowed.
    let mut c = Automation::new().with_root(&root).unwrap();
    let user = ok(&mut c, "doc_open", json!({ "path": "locked.pdf", "password": "open" }))["doc"].as_u64().unwrap();
    let mut no_copy = args;
    no_copy["doc"] = json!(user);
    no_copy["allow_encrypted"] = json!(true);
    match c.call("chess_glyph_sample", &no_copy) {
        Err(ToolError::Failed(m)) => assert!(m.contains("copying"), "{m}"),
        other => panic!("a document that forbids copying gave a sample: {other:?}"),
    }
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A8, P3a1: a correction is kept on disk by the document's keys and the diagram's page
/// fingerprint and box, found again after reopening, revised in place, deleted with a tombstone,
/// and only inside the root.
#[test]
fn diagram_corrections_are_kept_found_again_and_confined() {
    const CORRECTED: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    let (base, root) = workdir("corrections");
    let (mut a, doc) = opened(&root);
    let empty = ok(&mut a, "chess_correction_list", json!({ "doc": doc }));
    assert_eq!((empty["count"].as_u64(), empty["read_only"].as_bool()), (Some(0), Some(false)), "{empty:#}");
    let set = ok(&mut a, "chess_correction_set", json!({ "doc": doc, "page": 1, "index": 1, "fen": CORRECTED, "models_dir": "models" }));
    assert_eq!((set["kind"].as_str(), set["legal"].as_bool(), set["rev"].as_u64()), (Some("corrected"), Some(true), Some(1)), "{set:#}");
    let uid = set["uid"].as_str().unwrap().to_owned();
    let file = root.join(".pdfcraft/chess-corrections").join(set["file"].as_str().unwrap());
    assert!(file.is_file(), "written inside the root: {file:?}");
    assert!(set["file"].as_str().is_some_and(|f| f.ends_with(".corrections.json")), "{set:#}");
    assert_eq!((set["skipped"].as_u64(), set["set_aside"].is_null()), (Some(0), true), "{set:#}");
    // A9-G3a (A4-06): an entry that can't be read is left out and said, the others kept, and the
    // file is not renamed by reading; the write that drops it keeps the file as it was beside it.
    let text = std::fs::read_to_string(&file).unwrap();
    let with_bad = text.replacen("\"entries\":[", "\"entries\":[{\"uid\":\"bad\"},", 1);
    assert_ne!(with_bad, text);
    std::fs::write(&file, &with_bad).unwrap();
    let listed = ok(&mut a, "chess_correction_list", json!({ "doc": doc }));
    assert_eq!((listed["count"].as_u64(), listed["skipped"].as_u64(), listed["set_aside"].is_null()), (Some(1), Some(1), true), "{listed:#}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), with_bad, "a reading tool never rewrites or renames");
    // The same diagram again: the next revision of the same correction.
    let verified = ok(&mut a, "chess_correction_set", json!({ "doc": doc, "page": 1, "index": 1, "kind": "verified", "models_dir": "models" }));
    assert_eq!((verified["uid"].as_str(), verified["rev"].as_u64()), (Some(uid.as_str()), Some(2)), "{verified:#}");
    let aside = verified["set_aside"]["file"].as_str().map(|f| root.join(".pdfcraft/chess-corrections").join(f));
    assert_eq!(aside.as_ref().map(|f| std::fs::read_to_string(f).unwrap()), Some(with_bad), "{verified:#}");
    assert_eq!(verified["fen"], "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", "verified keeps the reading");
    // Another session opening the same file finds it, on the same page, unchanged.
    let (mut b, doc_b) = opened(&root);
    let listed = ok(&mut b, "chess_correction_list", json!({ "doc": doc_b }));
    let c = &listed["corrections"][0];
    assert_eq!(
        (listed["count"].as_u64(), c["uid"].as_str(), c["page"].as_u64(), c["located"].as_str()),
        (Some(1), Some(uid.as_str()), Some(1), Some("same")),
        "{listed:#}"
    );
    assert_eq!(c["original_fen"], "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
    // A blank page inserted first: the correction moved with its page.
    ok(&mut b, "page_insert_blank", json!({ "doc": doc_b, "at": 1 }));
    let moved = ok(&mut b, "chess_correction_list", json!({ "doc": doc_b }));
    assert_eq!((moved["corrections"][0]["page"].as_u64(), moved["corrections"][0]["located"].as_str()), (Some(2), Some("moved")), "{moved:#}");
    // Deleted: a tombstone, so it lists no more; a second delete is refused with where to look.
    let deleted = ok(&mut a, "chess_correction_delete", json!({ "doc": doc, "uid": uid }));
    assert_eq!(deleted["deleted"], true);
    assert_eq!(ok(&mut a, "chess_correction_list", json!({ "doc": doc }))["count"], 0);
    match a.call("chess_correction_delete", &json!({ "doc": doc, "uid": uid })) {
        Err(ToolError::Failed(m)) => assert!(m.contains("no correction") && m.contains("chess_correction_list"), "{m}"),
        other => panic!("deleted twice: {other:?}"),
    }
    assert!(std::fs::read_to_string(&file).unwrap().contains("\"deleted\":true"), "kept as a tombstone");
    // Arguments and the root.
    match a.call("chess_correction_set", &json!({ "doc": doc, "page": 1, "index": 9, "fen": CORRECTED, "models_dir": "models" })) {
        Err(ToolError::InvalidArgs(m)) => assert!(m.contains("page 1 has 3 diagrams"), "{m}"),
        other => panic!("index 9 accepted: {other:?}"),
    }
    match a.call("chess_correction_set", &json!({ "doc": doc, "page": 1, "index": 2, "models_dir": "models" })) {
        Err(ToolError::InvalidArgs(m)) => assert!(m.contains("give fen"), "{m}"),
        other => panic!("corrected without a fen: {other:?}"),
    }
    let outside = base.join("outside");
    for store in ["../outside".to_string(), outside.to_string_lossy().into_owned()] {
        match a.call("chess_correction_list", &json!({ "doc": doc, "store": store })) {
            Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{store}: {m}"),
            other => panic!("store {store} outside the root accepted: {other:?}"),
        }
    }
    assert!(std::fs::read_dir(&outside).unwrap().next().is_none(), "nothing written outside");
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A8, P2a2: chess_diagram_states counts the diagrams by the Chess diagrams panel's rule,
/// with the corrections kept for the document (unless corrections is false), and its store stays
/// inside the root.
#[test]
fn chess_diagram_states_counts_by_the_panels_rule_with_the_corrections() {
    const KINGS: &str = "4k3/8/8/8/8/8/8/R3K3 w Q - 0 1";
    let (base, root) = workdir("states");
    let (mut a, doc) = opened(&root);
    let states = |v: &Value| ["read", "review", "verified", "corrected", "unread", "error"].map(|s| v["states"][s].as_u64().unwrap_or(99));
    // No piece model: the font diagram is read, the drawn board and the image are not.
    let before = ok(&mut a, "chess_diagram_states", json!({ "doc": doc, "models_dir": "models" }));
    assert_eq!((before["diagrams"].as_u64(), before["to_review"].as_u64()), (Some(3), Some(2)), "{before:#}");
    assert_eq!(states(&before), [1, 0, 0, 0, 2, 0], "{before:#}");
    assert_eq!((before["pages"][0]["page"].as_u64(), before["pages"][0]["diagrams"].as_u64()), (Some(1), Some(3)));
    assert_eq!(before["corrections"]["kept"], 0);
    // The drawn board corrected and the font diagram verified: the corrections outrank the readings.
    ok(&mut a, "chess_correction_set", json!({ "doc": doc, "page": 1, "index": 2, "fen": KINGS, "models_dir": "models" }));
    ok(&mut a, "chess_correction_set", json!({ "doc": doc, "page": 1, "index": 1, "kind": "verified", "models_dir": "models" }));
    let after = ok(&mut a, "chess_diagram_states", json!({ "doc": doc, "models_dir": "models" }));
    assert_eq!(states(&after), [0, 0, 1, 1, 1, 0], "{after:#}");
    assert_eq!((after["to_review"].as_u64(), after["corrections"]["kept"].as_u64()), (Some(1), Some(2)), "{after:#}");
    assert_eq!(states(&after["pages"][0]), [0, 0, 1, 1, 1, 0]);
    // Without the corrections, the readings alone.
    let without = ok(&mut a, "chess_diagram_states", json!({ "doc": doc, "models_dir": "models", "corrections": false }));
    assert_eq!(states(&without), [1, 0, 0, 0, 2, 0], "{without:#}");
    let outside = base.join("outside");
    match a.call("chess_diagram_states", &json!({ "doc": doc, "store": outside.to_string_lossy() })) {
        Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{m}"),
        other => panic!("a store outside the root accepted: {other:?}"),
    }
    assert!(std::fs::read_dir(&outside).unwrap().next().is_none(), "nothing written outside");
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A8, P2b: chess_page_verify keeps the page's diagrams read with confidence as verified
/// and leaves the others, saying why; a second time, the verified one is kept already.
#[test]
fn chess_page_verify_checks_only_what_was_read_with_confidence() {
    let (base, root) = workdir("verify-page");
    let (mut a, doc) = opened(&root);
    let first = ok(&mut a, "chess_page_verify", json!({ "doc": doc, "page": 1, "models_dir": "models" }));
    let verified: Vec<u64> = first["verified"].as_array().unwrap().iter().map(|v| v["index"].as_u64().unwrap()).collect();
    assert_eq!(verified, [1], "the font diagram, read exactly: {first:#}");
    assert_eq!(first["verified"][0]["fen"], "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
    let left: Vec<(u64, &str)> =
        first["left"].as_array().unwrap().iter().map(|v| (v["index"].as_u64().unwrap(), v["why"].as_str().unwrap())).collect();
    assert_eq!(left, [(2, "unread"), (3, "unread")], "no model: never accepted in bulk");
    let again = ok(&mut a, "chess_page_verify", json!({ "doc": doc, "page": 1, "models_dir": "models" }));
    assert_eq!(again["verified"].as_array().map(Vec::len), Some(0), "{again:#}");
    assert_eq!(again["left"][0]["why"], "kept");
    let states = ok(&mut a, "chess_diagram_states", json!({ "doc": doc, "models_dir": "models" }));
    assert_eq!((states["states"]["verified"].as_u64(), states["states"]["read"].as_u64()), (Some(1), Some(0)), "{states:#}");
    match a.call("chess_page_verify", &json!({ "doc": doc, "page": 9 })) {
        Err(ToolError::InvalidArgs(m)) => assert!(m.contains("page"), "{m}"),
        other => panic!("page 9 of 1 accepted: {other:?}"),
    }
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A8, P3a3: a correction kept for the document wins over the reading in the recognised
/// document, the exports and the lichess links, and is never lost to an edit, an undo, a save,
/// closing and reopening.
#[test]
fn corrections_win_in_readings_exports_and_links_and_are_never_lost() {
    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    const E4: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    const KINGS: &str = "4k3/8/8/8/8/8/8/R3K3 w Q - 0 1";
    let (base, root) = workdir("corrected");
    let (mut a, doc) = opened(&root);
    // The font diagram (read) and the vector one (unread without the piece model) corrected.
    ok(&mut a, "chess_correction_set", json!({ "doc": doc, "page": 1, "index": 1, "fen": E4, "models_dir": "models" }));
    ok(&mut a, "chess_correction_set", json!({ "doc": doc, "page": 1, "index": 2, "fen": KINGS, "models_dir": "models" }));
    let fens = |a: &mut Automation, doc: u64, extra: Value| -> (Vec<Value>, Value) {
        let mut args = json!({ "doc": doc, "models_dir": "models", "include": ["json"], "lang": "en" });
        args.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let read = ok(a, "chess_document", args);
        let blocks = read["document"]["pages"].as_array().unwrap().iter().flat_map(|p| p["blocks"].as_array().unwrap().clone()).collect::<Vec<_>>();
        (blocks.iter().filter(|b| b["type"] == "diagram").map(|b| b["reading"]["fen"].clone()).collect(), read["corrections"].clone())
    };
    let (read, used) = fens(&mut a, doc, json!({}));
    assert_eq!(read, [json!(E4), json!(KINGS), Value::Null], "{used:#}");
    assert_eq!(used["kept"], 2);
    let applied = used["applied"].as_array().unwrap();
    assert_eq!((applied[0]["read_fen"].as_str(), applied[0]["diverged"].as_bool()), (Some(START), Some(false)), "{used:#}");
    assert!(applied[1]["read_fen"].is_null(), "the vector diagram was not read: {used:#}");
    // Asked not to: what was read.
    let (plain, none) = fens(&mut a, doc, json!({ "corrections": false }));
    assert_eq!((plain, none), (vec![json!(START), Value::Null, Value::Null], Value::Null));
    // The exports and the links take the corrected positions.
    ok(&mut a, "chess_export_pgn", json!({ "doc": doc, "out": "book.pgn", "models_dir": "models", "lang": "en" }));
    let pgn = std::fs::read_to_string(root.join("book.pgn")).unwrap();
    assert!(pgn.contains(E4) && pgn.contains(KINGS) && !pgn.contains(START), "{pgn}");
    let html = ok(&mut a, "chess_export_html", json!({ "doc": doc, "out": "book.html", "models_dir": "models", "lang": "en" }));
    assert_eq!((html["diagrams_unread"].as_u64(), html["corrections"]["applied"].as_array().map(Vec::len)), (Some(1), Some(2)), "{html:#}");
    assert!(std::fs::read_to_string(root.join("book.html")).unwrap().contains(&format!("data-fen=\"{KINGS}\"")));
    let links = ok(&mut a, "chess_add_lichess_links", json!({ "doc": doc, "models_dir": "models", "dry_run": true }));
    let linked: Vec<(u64, &str)> =
        links["links"].as_array().unwrap().iter().map(|l| (l["index"].as_u64().unwrap(), l["fen"].as_str().unwrap())).collect();
    assert_eq!(linked, [(1, E4), (2, KINGS)], "{links:#}");
    // An edit that moves the page, its undo, then a save, closing and reopening.
    ok(&mut a, "page_insert_blank", json!({ "doc": doc, "at": 1 }));
    let (moved, used) = fens(&mut a, doc, json!({}));
    assert_eq!((moved, used["applied"][0]["page"].as_u64()), (vec![json!(E4), json!(KINGS), Value::Null], Some(2)), "{used:#}");
    ok(&mut a, "edit_undo", json!({ "doc": doc }));
    let (undone, used) = fens(&mut a, doc, json!({}));
    assert_eq!((undone, used["applied"][0]["page"].as_u64()), (vec![json!(E4), json!(KINGS), Value::Null], Some(1)), "{used:#}");
    ok(&mut a, "page_insert_blank", json!({ "doc": doc, "at": 1 }));
    let saved = ok(&mut a, "doc_save", json!({ "doc": doc, "path": "saved.pdf" }));
    assert_eq!(saved["chess_corrections"], "kept for the saved file", "{saved:#}");
    ok(&mut a, "doc_close", json!({ "doc": doc }));
    let (mut b, again) = {
        let mut b = Automation::new().with_root(&root).unwrap();
        let d = ok(&mut b, "doc_open", json!({ "path": "saved.pdf" }))["doc"].as_u64().unwrap();
        (b, d)
    };
    let (reopened, used) = fens(&mut b, again, json!({}));
    assert_eq!((reopened, used["applied"][1]["page"].as_u64()), (vec![json!(E4), json!(KINGS), Value::Null], Some(2)), "{used:#}");
    let _ = std::fs::remove_dir_all(base);
}

/// A9-G2a, end to end as the analysis's scripts did it (`s2.json`, `s15.json`, `s_a401b.json`):
/// three pages with their diagrams in the same boxes. Deleting a corrected page never gives its
/// correction to the diagram that moves up into its place: not over that diagram's own correction
/// (R1-01), nor over its reading (A4-01). Correcting again a diagram whose page moved revises its
/// one correction (A4-02).
#[test]
fn a_correction_never_lands_on_another_pages_diagram() {
    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    const A: &str = "8/8/8/4k3/8/8/8/4K3 w - - 0 1";
    const B: &str = "4k3/8/8/8/8/8/8/R3K3 w Q - 0 1";
    const C: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    let (base, root) = workdir("g2a");
    let (mut a, doc) = opened(&root);
    ok(&mut a, "page_duplicate", json!({ "doc": doc, "pages": [1] }));
    ok(&mut a, "page_duplicate", json!({ "doc": doc, "pages": [1] }));
    // A line of its own at the foot of pages 2 and 3, so each page has a fingerprint of its own.
    for page in [2, 3] {
        ok(&mut a, "page_add_text", json!({ "doc": doc, "page": page, "text": format!("page {page}"), "at": [60, 770], "size": 8 }));
    }
    let set = |a: &mut Automation, page: u64, fen: &str| {
        ok(a, "chess_correction_set", json!({ "doc": doc, "page": page, "index": 1, "fen": fen, "models_dir": "models" }))["uid"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let read = |a: &mut Automation, page: u64| {
        let r = ok(a, "chess_document", json!({ "doc": doc, "pages": [page], "models_dir": "models", "include": ["json"], "lang": "en" }));
        let fen = r["document"]["pages"][0]["blocks"].as_array().unwrap().iter().find(|b| b["type"] == "diagram").unwrap()["reading"]["fen"].clone();
        (fen, r["corrections"].clone())
    };
    let uids = |v: &Value, key: &str| v[key].as_array().unwrap().iter().map(|c| c["uid"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let a_uid = set(&mut a, 1, A);
    let b_uid = set(&mut a, 2, B);
    // R1-01: page 1 deleted; page 2, with B, is page 1 now.
    ok(&mut a, "page_delete", json!({ "doc": doc, "pages": [1] }));
    let listed = ok(&mut a, "chess_correction_list", json!({ "doc": doc }));
    let located: Vec<(&str, &str)> =
        listed["corrections"].as_array().unwrap().iter().map(|c| (c["uid"].as_str().unwrap(), c["located"].as_str().unwrap())).collect();
    assert_eq!((located, listed["orphans"].as_u64()), (vec![(a_uid.as_str(), "orphan"), (b_uid.as_str(), "moved")], Some(1)), "{listed:#}");
    let (fen, used) = read(&mut a, 1);
    assert_eq!((fen, uids(&used, "applied"), uids(&used, "unmatched")), (json!(B), vec![b_uid.clone()], vec![]), "{used:#}");
    // A4-02: a page inserted first, then B's diagram (page 2 now) corrected again: the same one.
    ok(&mut a, "page_insert_blank", json!({ "doc": doc, "at": 1 }));
    let again = set(&mut a, 2, C);
    assert_eq!(again, b_uid);
    let listed = ok(&mut a, "chess_correction_list", json!({ "doc": doc }));
    assert_eq!((listed["count"].as_u64(), listed["corrections"][1]["rev"].as_u64()), (Some(2), Some(2)), "A and B, revised: {listed:#}");
    let (fen, used) = read(&mut a, 2);
    assert_eq!((fen, uids(&used, "applied")), (json!(C), vec![b_uid.clone()]), "{used:#}");
    // A4-01: that page deleted too; old page 3, which has no correction, keeps its reading.
    ok(&mut a, "page_delete", json!({ "doc": doc, "pages": [2] }));
    let (fen, used) = read(&mut a, 2);
    assert_eq!((fen, uids(&used, "applied"), uids(&used, "unmatched")), (json!(START), vec![], vec![]), "{used:#}");
    assert_eq!(ok(&mut a, "chess_correction_list", json!({ "doc": doc }))["orphans"], 2);
    let _ = std::fs::remove_dir_all(base);
}

// ─── Plan A9, G7a: confinement, overwrite and nothing cut ───────────────────────────────────────

/// A9-G7a (A4-04): with only the automation roots (an MCP server's --automation-read-root and
/// --automation-write-root, no --root), `chess_pieces_import` without `into` used to write into
/// the `pieces` folder beside the executable, outside the write root. It is refused, nothing is
/// written there, and the same import with `into` inside the write root works, its folder named
/// relative to that root.
#[test]
fn chess_pieces_import_without_into_stays_inside_the_automation_roots() {
    let (base, _) = workdir("g7a-import");
    let (read, write) = (base.join("read"), base.join("write"));
    std::fs::create_dir_all(&read).unwrap();
    std::fs::create_dir_all(&write).unwrap();
    // A set name of its own, so a set already beside the test executable is never taken for it.
    let name = format!("g7a-escape-{}", std::process::id());
    std::fs::write(read.join("course.html"), piece_page().replace("\"squares\"", &format!("\"{name}\""))).unwrap();
    let beside = std::env::current_exe().unwrap().parent().unwrap().join("pieces").join(&name);
    let roots = pdfcraft_automation::file_access::AutomationRoots::new(Some(&read), Some(&write)).unwrap();
    let mut a = Automation::new().with_automation_roots(roots);
    let from = read.join("course.html").to_string_lossy().into_owned();
    let refused = a.call("chess_pieces_import", &json!({ "from": from }));
    let escaped = beside.exists();
    let _ = std::fs::remove_dir_all(&beside);
    assert!(!escaped, "written beside the executable, outside the write root: {refused:?}");
    match refused {
        Err(ToolError::Failed(m)) => assert!(m.contains("into is needed"), "{m}"),
        other => panic!("accepted without into: {other:?}"),
    }
    let into = write.join("pieces").to_string_lossy().into_owned();
    let done = ok(&mut a, "chess_pieces_import", json!({ "from": from, "into": into }));
    assert!(write.join("pieces").join(&name).join("wK.svg").is_file(), "{done:#}");
    assert_eq!(done["imported"][0]["folder"].as_str(), Some(std::path::Path::new("pieces").join(&name).to_string_lossy().as_ref()), "{done:#}");
    // Nor in the preferences token: the folders around the roots are never named (R7-06).
    let around = base.file_name().unwrap().to_string_lossy().into_owned();
    assert!(!done.to_string().contains(&around), "{done:#}");
    let _ = std::fs::remove_dir_all(base);
}

/// A9-G7a (A4-11): an export whose `out` is the open PDF used to replace the book with what it
/// wrote (759 bytes of Markdown); a `pgn_out` that is the book's PGN read in the same call, the
/// PGN. Both are refused and the files are left as they were; `overwrite: true` writes anyway.
#[test]
fn exports_never_write_over_the_open_pdf_or_the_books_pgn_unasked() {
    let (base, root) = workdir("g7a-overwrite");
    let (mut a, doc) = opened(&root);
    let pdf = std::fs::read(root.join("board.pdf")).unwrap();
    for (tool, key) in [("chess_export_markdown", "out"), ("chess_export_html", "out"), ("chess_document", "pgn_out"), ("chess_document", "out")] {
        let mut args = json!({ "doc": doc, key: "board.pdf" });
        if tool != "chess_document" {
            args["diagrams"] = json!("fen");
        }
        match a.call(tool, &args) {
            Err(ToolError::InvalidArgs(m)) => assert!(m.contains("open document") && m.contains("overwrite"), "{tool} {key}: {m}"),
            other => panic!("{tool} {key} wrote over the open PDF: {other:?}"),
        }
        assert_eq!(std::fs::read(root.join("board.pdf")).unwrap(), pdf, "{tool} {key}: the PDF is as it was");
    }
    // Written as `./board.pdf`, or with another case on Windows, it is the same file.
    assert!(a.call("chess_export_markdown", &json!({ "doc": doc, "out": "./models/../board.pdf", "diagrams": "fen" })).is_err());
    // The book's PGN read by the same call.
    std::fs::write(root.join("book.pgn"), RUY_PGN).unwrap();
    for (tool, key) in [("chess_document", "pgn_out"), ("chess_export_pgn", "out")] {
        match a.call(tool, &json!({ "doc": doc, key: "book.pgn", "reference_pgn": "book.pgn" })) {
            Err(ToolError::InvalidArgs(m)) => assert!(m.contains("this call reads"), "{tool}: {m}"),
            other => panic!("{tool} wrote over the book's PGN: {other:?}"),
        }
        assert_eq!(std::fs::read_to_string(root.join("book.pgn")).unwrap(), RUY_PGN);
    }
    // Asked for, it is written.
    ok(&mut a, "chess_export_markdown", json!({ "doc": doc, "out": "board.pdf", "diagrams": "fen", "overwrite": true }));
    assert_ne!(std::fs::read(root.join("board.pdf")).unwrap(), pdf);
    let _ = std::fs::remove_dir_all(base);
}

/// A9-G7a (R7-04): two outputs of one call on one file used to answer "exported" while the file
/// held the second (the cipher's JSON in `book.md`). Refused, even with `overwrite`, and nothing
/// is written.
#[test]
fn two_outputs_of_one_call_never_share_a_file() {
    let (base, root) = workdir("g7a-outputs");
    let (mut a, doc) = opened(&root);
    for (tool, args) in [
        ("chess_export_markdown", json!({ "doc": doc, "out": "book.md", "cipher_out": "book.md", "diagrams": "fen" })),
        ("chess_export_markdown", json!({ "doc": doc, "out": "book.md", "cipher_out": "./book.md", "diagrams": "fen", "overwrite": true })),
        ("chess_document", json!({ "doc": doc, "out": "x.json", "pgn_out": "x.json" })),
        ("chess_document", json!({ "doc": doc, "pgn_out": "x.json", "cipher_out": "x.json" })),
    ] {
        match a.call(tool, &args) {
            Err(ToolError::InvalidArgs(m)) => assert!(m.contains("name the same file"), "{tool} {args}: {m}"),
            other => panic!("{tool} {args} accepted: {other:?}"),
        }
    }
    assert!(!root.join("book.md").exists() && !root.join("x.json").exists(), "nothing written");
    let _ = std::fs::remove_dir_all(base);
}

/// A9-G7a (A4-10): `cipher_in` used to be read whole before the cipher's cap (a 600 MB file
/// took 616 MB of memory to refuse). It is refused at the cap: the refusal can no longer say
/// the file's size, which it only knew by reading all of it.
#[test]
fn a_cipher_past_its_cap_is_refused_before_it_is_read_whole() {
    let (base, root) = workdir("g7a-cipher");
    let (mut a, doc) = opened(&root);
    let max = pdfcraft_engine::chess::pdfcraft_chessvision::cipher::MAX_JSON_BYTES;
    let size = max + 4096;
    std::fs::write(root.join("big.json"), vec![b' '; size]).unwrap();
    let e = a.call("chess_document", &json!({ "doc": doc, "cipher_in": "big.json" })).unwrap_err().to_string();
    assert!(!e.contains(&size.to_string()), "the whole file was read: {e}");
    assert!(e.contains("big.json") && e.contains(&max.to_string()), "{e}");
    let _ = std::fs::remove_dir_all(base);
}

/// The study file of A4-05: the first game has an impossible `4. Bxh7` and more after it.
const STUDY: &str = "[Event \"Study\"]\n[White \"A\"]\n[Black \"B\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Bxh7 Nf6 5. O-O Be7 {a long comment the author wrote} 6. Re1 b5 *\n\n[Event \"Other\"]\n\n1. d4 d5 *\n";

/// A9-G7a (A4-05): renaming the *other* game of a study file and writing it back used to cut the
/// first game at its impossible move, losing the moves and the comment after it. `out` is refused
/// and the file kept; deleting the game or `allow_truncate` lets it be written; and `written`
/// names the file relative to the root (R7-06).
#[test]
fn chess_games_never_cuts_a_game_it_writes_back() {
    let (base, root) = workdir("g7a-games");
    std::fs::write(root.join("games.pgn"), STUDY).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let rename = json!([{ "op": "rename", "game": 1, "white": "Renamed" }]);
    match a.call("chess_games", &json!({ "path": "games.pgn", "ops": rename, "out": "games.pgn" })) {
        Err(ToolError::InvalidArgs(m)) => assert!(m.contains("game 0 at Bxh7") && m.contains("allow_truncate"), "{m}"),
        other => panic!("written cut: {other:?}"),
    }
    assert_eq!(std::fs::read_to_string(root.join("games.pgn")).unwrap(), STUDY, "the file is as it was");
    // Without out nothing is written, and the reply still says where the game stops.
    let shown = ok(&mut a, "chess_games", json!({ "path": "games.pgn", "ops": rename }));
    assert_eq!((shown["games"][0]["pgn_stopped"].as_str(), shown["written"].is_null()), (Some("Bxh7"), true), "{shown:#}");
    // Asked for, it is written with the rest of that line as a comment where it stopped (plan
    // A9-F3: text, no longer moves); with the game deleted, there is nothing to cut.
    let cut = ok(&mut a, "chess_games", json!({ "path": "games.pgn", "ops": rename, "out": "cut.pgn", "allow_truncate": true }));
    assert_eq!(cut["written"], "cut.pgn", "relative to the root: {cut:#}");
    let written = std::fs::read_to_string(root.join("cut.pgn")).unwrap();
    assert!(written.contains("{Bxh7") && !written.contains(" Bxh7 "), "{written}");
    let deleted = ok(&mut a, "chess_games", json!({ "path": "games.pgn", "ops": [{ "op": "delete", "game": 0 }], "out": "games.pgn" }));
    assert_eq!(deleted["written"], "games.pgn");
    // The open document's file is not a collection's to write over.
    let doc = ok(&mut a, "doc_open", json!({ "path": "board.pdf" }))["doc"].as_u64().unwrap();
    assert!(doc > 0);
    match a.call("chess_games", &json!({ "pgn": "1. e4 *", "out": "board.pdf" })) {
        Err(ToolError::InvalidArgs(m)) => assert!(m.contains("open document"), "{m}"),
        other => panic!("written over the open PDF: {other:?}"),
    }
    let _ = std::fs::remove_dir_all(base);
}

/// A9-G7a (R7-06): a confined client is told where files are relative to its root, and of a file
/// outside it only the name, with `outside_root`: never the folders around it (`C:\Users\…`).
#[test]
fn confined_replies_name_files_relative_to_the_root() {
    let (base, root) = workdir("g7a-shown");
    let mut a = Automation::new().with_root(&root).unwrap();
    std::fs::write(root.join("models").join("chess-pieces.onnx"), b"not a model").unwrap();
    let status = ok(&mut a, "chess_status", json!({ "models_dir": "models" }));
    assert_eq!((status["folder"].as_str(), status["outside_root"].as_bool()), (Some("models"), Some(false)), "{status:#}");
    // A piece set found outside the root (the fonts installed on the machine): only its name.
    let text = status.to_string();
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_default();
    assert!(home.is_empty() || !text.to_lowercase().contains(&home.to_lowercase().replace('\\', "\\\\")), "{status:#}");
    if status["piece_set"]["outside_root"] == true {
        let name = status["piece_set"]["path"].as_str().unwrap_or_default();
        assert!(!name.contains(['/', '\\']), "only the name of a set outside the root: {status:#}");
    }
    let sets = ok(&mut a, "chess_pieces", json!({}));
    for set in sets["sets"].as_array().unwrap() {
        if set["outside_root"] == true {
            assert!(!set["path"].as_str().unwrap_or_default().contains(['/', '\\']), "{set:#}");
        }
    }
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-F3 (A4-05, A4's script s13): a collection rewritten in place keeps, as a comment where
/// its reading stopped, the rest of a game read only up to an impossible move; and (A4-22) a name
/// cut to the tag's cap is said.
#[test]
fn chess_games_rewritten_in_place_loses_no_text_and_says_what_it_cut() {
    let (_base, root) = workdir("pgn-rest");
    let games =
        "[Event \"Test\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Bxh7 {sharp} Nf6 *\n\n[Event \"Second\"]\n[White \"C\"]\n\n1. d4 d5 2. c4 1-0\n";
    std::fs::write(root.join("games.pgn"), games).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let r = ok(
        &mut a,
        "chess_games",
        json!({ "path": "games.pgn", "ops": [{ "op": "rename", "game": 1, "white": "Carlos" }], "out": "games.pgn", "allow_truncate": true }),
    );
    assert_eq!(r["games"][0]["pgn_stopped"], "Bxh7", "{r:#}");
    let written = std::fs::read_to_string(root.join("games.pgn")).unwrap();
    assert!(written.contains("a6 {Bxh7 sharp Nf6} *") && written.contains("[White \"Carlos\"]"), "{written}");
    let long = "x".repeat(300);
    let r = ok(&mut a, "chess_games", json!({ "pgn": games, "ops": [{ "op": "rename", "game": 1, "white": long, "black": "D" }] }));
    assert_eq!((r["report"][0]["cut"].clone(), r["report"][0]["refused"].clone()), (json!(["White"]), json!([])), "{r:#}");
}

/// Plan A9-F3 (A1-12, R2-02, R2's script s3): capturing text the comment holds only inside a
/// longer sentence adds it; capturing what the comment already ends with says so instead of
/// answering that it was applied.
#[test]
fn chess_pgn_edit_capture_as_a_comment_adds_or_says_it_is_there() {
    let (_base, root) = workdir("pgn-already");
    let mut a = Automation::new().with_root(&root).unwrap();
    let start = json!([
        { "op": "play", "at": "main:0", "moves": ["e4"] },
        { "op": "comment", "at": "main:1", "text": "White's centre is strong and solid" },
    ]);
    let with = |op: Value| {
        let mut ops = start.as_array().unwrap().clone();
        ops.push(op);
        json!({ "ops": ops })
    };
    let r = ok(&mut a, "chess_pgn_edit", with(json!({ "op": "capture", "at": "main:1", "text": "strong", "mode": "comment" })));
    assert_eq!(r["movetext"], "1. e4 {White's centre is strong and solid strong}", "{r:#}");
    let r = ok(&mut a, "chess_pgn_edit", with(json!({ "op": "capture", "at": "main:1", "text": "and solid", "mode": "comment" })));
    assert_eq!(r["movetext"], "1. e4 {White's centre is strong and solid}", "{r:#}");
    let capture = &r["report"][2]["capture"];
    assert!(capture.to_string().contains("already_there"), "{capture:#}");
    assert_eq!(capture["applied"], false, "{capture:#}");
}

// ─── Plan A9, G3a (second PR): the book's PGN in the document store, reading tools that only read ─

/// Every file of `dir` (and its subfolders) by its path under it, with its bytes; nothing for a
/// folder that is not there.
fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let path = e.path();
            if path.is_dir() {
                todo.push(path);
            } else {
                let name = path.strip_prefix(dir).unwrap().to_string_lossy().into_owned();
                out.push((name, std::fs::read(&path).unwrap()));
            }
        }
    }
    out.sort();
    out
}

/// A9-G3a (A4-07, A7-02): the corrections and the book's PGN kept in one folder (`store` and
/// `reference_store` the same) used to share a file name, and one kind set the other's file aside.
/// Here an earlier build's corrections are in that folder under the name both shared
/// (`<hash>.json`): keeping, reading and removing the book's PGN never takes that file for its own
/// nor sets it aside, and the corrections are still found.
#[test]
fn one_folder_for_both_kinds_keeps_both() {
    const CORRECTED: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    let (base, root) = workdir("one-folder");
    std::fs::write(root.join("book.pgn"), RUY_PGN).unwrap();
    let (mut a, doc) = opened(&root);
    let set =
        ok(&mut a, "chess_correction_set", json!({ "doc": doc, "page": 1, "index": 1, "fen": CORRECTED, "models_dir": "models", "store": "shared" }));
    let shared = root.join("shared");
    let own = set["file"].as_str().unwrap().to_owned();
    let before = own.strip_suffix(".corrections.json").map(|h| format!("{h}.json")).unwrap();
    // As an earlier build keeps them: under the name both kinds shared.
    std::fs::rename(shared.join(&own), shared.join(&before)).unwrap();
    let theirs = std::fs::read(shared.join(&before)).unwrap();
    let kept = ok(&mut a, "chess_reference_set", json!({ "doc": doc, "path": "book.pgn", "reference_store": "shared" }));
    assert_eq!((kept["kept"].as_bool(), kept["set_aside"].is_null(), kept["unreadable"].is_null()), (Some(true), true, true), "{kept:#}");
    assert!(kept["file"].as_str().is_some_and(|f| f.ends_with(".reference.json")), "{kept:#}");
    let status = ok(&mut a, "chess_reference_status", json!({ "doc": doc, "reference_store": "shared" }));
    assert_eq!((status["kept"].as_bool(), status["name"].as_str()), (Some(true), Some("book.pgn")), "{status:#}");
    let listed = ok(&mut a, "chess_correction_list", json!({ "doc": doc, "store": "shared" }));
    assert_eq!((listed["count"].as_u64(), listed["corrections"][0]["fen"].as_str()), (Some(1), Some(CORRECTED)), "{listed:#}");
    assert_eq!(ok(&mut a, "chess_reference_clear", json!({ "doc": doc, "reference_store": "shared" }))["cleared"], true);
    assert_eq!(std::fs::read(shared.join(&before)).unwrap(), theirs, "the earlier build's file is left as it was");
    let names: Vec<String> = snapshot(&shared).into_iter().map(|(n, _)| n).collect();
    assert!(names.iter().all(|n| !n.contains(".bad")), "nothing set aside: {names:?}");
    let _ = std::fs::remove_dir_all(base);
}

/// The arguments a reading tool is called with in [`reading_tools_change_no_store_and_need_only_read_access`]:
/// `doc`, and a value for each other argument it requires.
fn reading_args(tool: &pdfcraft_automation::ToolDef, doc: u64) -> Value {
    let mut args = json!({ "doc": doc });
    let props = &tool.input_schema["properties"];
    if props.get("models_dir").is_some() {
        args["models_dir"] = json!("models");
    }
    // A search by material needs something to look for (chess_pattern_find).
    if props.get("material").is_some() {
        args["material"] = json!("KR-K");
    }
    for name in tool.input_schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        let value = match name {
            "doc" => continue,
            "page" => json!(1),
            "pages" => json!([1]),
            "index" => json!(1),
            // A point of the page (chess_move_at).
            "x" | "y" => json!(100.0),
            "out" => json!(format!("made/{}.out", tool.name)),
            other => panic!("{}: give reading_args a value for {other}", tool.name),
        };
        args[name] = value;
    }
    args
}

/// A9-G3a (A4-13, R1-03): every tool the schema calls read only that reads the stores
/// (`store`, `reference_store`) leaves both folders byte for byte as they were, also with a file
/// that can't be read in each (a reading tool used to rename it `….bad`); and with read access
/// alone (an MCP server's --automation-read-root, no write root) the reading tools work: they used
/// to resolve the folders for writing and were refused.
#[test]
fn reading_tools_change_no_store_and_need_only_read_access() {
    const CORRECTED: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    let (base, root) = workdir("read-only");
    std::fs::write(root.join("book.pgn"), RUY_PGN).unwrap();
    let (mut a, doc) = opened(&root);
    let set = ok(&mut a, "chess_correction_set", json!({ "doc": doc, "page": 1, "index": 1, "fen": CORRECTED, "models_dir": "models" }));
    let kept = ok(&mut a, "chess_reference_set", json!({ "doc": doc, "path": "book.pgn" }));
    let (corrections, reference) = (root.join(".pdfcraft/chess-corrections"), root.join(".pdfcraft/chess-reference"));
    // A correction that can't be read beside the good one, and a book's PGN file that can't be
    // read at all, under its name and under the name before.
    let file = corrections.join(set["file"].as_str().unwrap());
    let text = std::fs::read_to_string(&file).unwrap().replacen("\"entries\":[", "\"entries\":[{\"uid\":\"bad\"},", 1);
    std::fs::write(&file, text).unwrap();
    let own = kept["file"].as_str().unwrap().to_owned();
    std::fs::write(reference.join(&own), b"{broken").unwrap();
    std::fs::write(reference.join(own.replace(".reference.json", ".json")), b"{broken").unwrap();
    let before = (snapshot(&corrections), snapshot(&reference));
    let mut called = Vec::new();
    for tool in pdfcraft_automation::tools().into_iter().filter(|t| t.read_only) {
        let props = &tool.input_schema["properties"];
        if props.get("store").is_none() && props.get("reference_store").is_none() {
            continue;
        }
        let args = reading_args(&tool, doc);
        let reply = a.call(tool.name, &args).map(json_of).unwrap_or_else(|e| panic!("{} {args}: {e}", tool.name));
        assert_eq!((snapshot(&corrections), snapshot(&reference)), before, "{} changed a store: {reply:#}", tool.name);
        called.push(tool.name);
    }
    for named in ["chess_correction_list", "chess_reference_status", "chess_diagram_states"] {
        assert!(called.contains(&named), "{named} is a read-only tool that reads the stores: {called:?}");
    }
    // The reading tools that write only what they are asked to (out) read the stores the same way.
    ok(&mut a, "chess_document", json!({ "doc": doc, "lang": "en" }));
    assert_eq!((snapshot(&corrections), snapshot(&reference)), before, "chess_document changed a store");
    let status = ok(&mut a, "chess_reference_status", json!({ "doc": doc }));
    assert_eq!((status["kept"].as_bool(), status["unreadable"]["file"].as_str()), (Some(false), Some(own.as_str())), "{status:#}");
    let listed = ok(&mut a, "chess_correction_list", json!({ "doc": doc }));
    assert_eq!((listed["count"].as_u64(), listed["skipped"].as_u64()), (Some(1), Some(1)), "{listed:#}");

    // Read access alone.
    let roots = pdfcraft_automation::file_access::AutomationRoots::new(Some(&root), None).unwrap();
    let mut r = Automation::new().with_automation_roots(roots);
    let path = |p: &Path| p.to_string_lossy().into_owned();
    let doc = ok(&mut r, "doc_open", json!({ "path": path(&root.join("board.pdf")) }))["doc"].as_u64().unwrap();
    let stores = json!({ "doc": doc, "store": path(&corrections), "reference_store": path(&reference), "models_dir": path(&root.join("models")) });
    let states = ok(&mut r, "chess_diagram_states", stores.clone());
    assert_eq!(states["corrections"]["kept"], 1, "{states:#}");
    let mut list = json!({ "doc": doc, "store": path(&corrections) });
    assert_eq!(ok(&mut r, "chess_correction_list", list.clone())["count"], 1);
    assert_eq!(ok(&mut r, "chess_reference_status", json!({ "doc": doc, "reference_store": path(&reference) }))["kept"], false);
    // A folder that is not there is an empty store, and is not made.
    list["store"] = json!(path(&root.join("none")));
    assert_eq!(ok(&mut r, "chess_correction_list", list)["count"], 0);
    assert!(!root.join("none").exists());
    // Changing needs write access.
    match r.call(
        "chess_correction_set",
        &json!({ "doc": doc, "page": 1, "index": 1, "fen": CORRECTED, "store": path(&corrections), "models_dir": path(&root.join("models")) }),
    ) {
        Err(ToolError::Failed(m)) => assert!(m.contains("write authority is absent"), "{m}"),
        other => panic!("written with read access alone: {other:?}"),
    }
    assert_eq!((snapshot(&corrections), snapshot(&reference)), before);
    let _ = std::fs::remove_dir_all(base);
}

/// A9-G3a (plan A9 §2.3, `persist_policy`): the stores keep what they keep unencrypted. Nothing
/// of a document that does not allow copying is kept; of an encrypted one, only with
/// `allow_encrypted`, as `chess_glyph_sample` asks. Refused, nothing is written.
#[test]
fn protected_documents_keep_nothing_unasked() {
    const CORRECTED: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    let (base, root) = workdir("protected");
    std::fs::write(root.join("book.pgn"), RUY_PGN).unwrap();
    let (mut a, doc) = opened(&root);
    ok(&mut a, "doc_protect", json!({ "doc": doc, "open_password": "open" }));
    ok(&mut a, "doc_save", json!({ "doc": doc, "path": "encrypted.pdf" }));
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "encrypted.pdf", "password": "open" }))["doc"].as_u64().unwrap();
    let stores = root.join(".pdfcraft");
    let correction = json!({ "doc": doc, "page": 1, "index": 1, "fen": CORRECTED, "models_dir": "models" });
    for (tool, args) in [
        ("chess_reference_set", json!({ "doc": doc, "path": "book.pgn" })),
        ("chess_correction_set", correction.clone()),
        ("chess_page_verify", json!({ "doc": doc, "page": 1, "models_dir": "models" })),
    ] {
        match a.call(tool, &args) {
            Err(ToolError::Failed(m)) => assert!(m.contains("encrypted") && m.contains("allow_encrypted"), "{tool}: {m}"),
            other => panic!("{tool} kept an encrypted document's data unasked: {other:?}"),
        }
    }
    assert!(!stores.exists(), "nothing written");
    let mut asked = correction.clone();
    asked["allow_encrypted"] = json!(true);
    assert_eq!(ok(&mut a, "chess_correction_set", asked)["kind"], "corrected");
    assert_eq!(ok(&mut a, "chess_reference_set", json!({ "doc": doc, "path": "book.pgn", "allow_encrypted": true }))["kept"], true);

    // Copying not allowed: never, asked or not.
    let mut b = Automation::new().with_root(&root).unwrap();
    let plain = ok(&mut b, "doc_open", json!({ "path": "board.pdf" }))["doc"].as_u64().unwrap();
    ok(&mut b, "doc_protect", json!({ "doc": plain, "permissions_password": "boss" }));
    ok(&mut b, "doc_save", json!({ "doc": plain, "path": "no-copy.pdf" }));
    let mut c = Automation::new().with_root(&root).unwrap();
    let locked = ok(&mut c, "doc_open", json!({ "path": "no-copy.pdf" }))["doc"].as_u64().unwrap();
    let before = snapshot(&stores);
    for (tool, args) in [
        ("chess_reference_set", json!({ "doc": locked, "path": "book.pgn", "allow_encrypted": true })),
        ("chess_correction_set", json!({ "doc": locked, "page": 1, "index": 1, "fen": CORRECTED, "models_dir": "models", "allow_encrypted": true })),
    ] {
        match c.call(tool, &args) {
            Err(ToolError::Failed(m)) => assert!(m.contains("don't allow copying"), "{tool}: {m}"),
            other => panic!("{tool} kept a document that does not allow copying: {other:?}"),
        }
    }
    assert_eq!(snapshot(&stores), before, "nothing written");
    let _ = std::fs::remove_dir_all(base);
}

// ─── Plan A9, G4: the book's PGN kept again, the same or another ─────────────────────────────

/// A9-G4 (A4-08, A5-08, D25): the same PGN kept again keeps the decisions made in the app, and
/// another PGN keeps them too (it used to drop them all), saying how many name a move it doesn't
/// have (`decisions_unmatched`).
#[test]
fn keeping_the_books_pgn_again_keeps_the_choices() {
    let (base, root) = workdir("reference-again");
    std::fs::write(root.join("book.pgn"), RUY_PGN).unwrap();
    // Another PGN: it plays Nf3 but never Bb5.
    std::fs::write(root.join("other.pgn"), "[Event \"Other\"]\n\n1.e4 e5 2.Nf3 Nf6 *\n").unwrap();
    let (mut a, doc) = opened(&root);
    let set = ok(&mut a, "chess_reference_set", json!({ "doc": doc, "path": "book.pgn" }));
    // Two choices made in the app (no tool makes one), as it writes them.
    let file = root.join(".pdfcraft/chess-reference").join(set["file"].as_str().unwrap());
    let mut kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    kept["decisions"] = json!([
        { "page": 0, "block": 1, "inline": 2, "san": "Nf3", "choice": "pgn", "pgn_san": "Nf3" },
        { "page": 0, "block": 1, "inline": 5, "san": "Bb5", "choice": "book", "pgn_san": "Bb5" },
    ]);
    std::fs::write(&file, serde_json::to_vec(&kept).unwrap()).unwrap();
    let again = ok(&mut a, "chess_reference_set", json!({ "doc": doc, "path": "book.pgn" }));
    assert_eq!(again["decisions"].as_u64(), Some(2), "the same PGN: {again:#}");
    let other = ok(&mut a, "chess_reference_set", json!({ "doc": doc, "path": "other.pgn" }));
    assert_eq!((other["replaced"].as_bool(), other["name"].as_str()), (Some(true), Some("other.pgn")), "{other:#}");
    assert_eq!(other["decisions"].as_u64(), Some(2), "another PGN keeps them: {other:#}");
    assert_eq!((again["decisions_unmatched"].as_u64(), other["decisions_unmatched"].as_u64()), (Some(0), Some(1)), "{other:#}");
    assert_eq!(ok(&mut a, "chess_reference_status", json!({ "doc": doc }))["decisions"], 2);
    let _ = std::fs::remove_dir_all(base);
}

// ─── Plan A9, G5a: one place for the stores (decision D17), migrated into ─────────────────────

/// A9-G5a (A4-12, D17): the command line kept the stores in `.pdfcraft` of its working folder and
/// the app in the recovery folder, so neither saw what the other kept. Given the app's folder
/// (as the command line and the MCP server are), the tools keep them where the app does: a
/// correction set by the tools is in the app's store, and one the app keeps there is read by
/// chess_document without store. The recovery folder's stores (where the app kept them before)
/// are merged in the first time, and left as they were.
#[test]
fn the_app_and_the_command_line_keep_one_store() {
    const CORRECTED: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    let (base, root) = workdir("one-store");
    let (data, earlier) = (base.join("data").join("chess"), base.join("data").join("Recovery").join("chess"));
    let path = |p: &Path| p.to_string_lossy().into_owned();
    // What an earlier app kept in the recovery folder: the book's PGN.
    {
        let mut legacy = Automation::new().with_root(&root).unwrap();
        std::fs::write(root.join("book.pgn"), RUY_PGN).unwrap();
        let doc = ok(&mut legacy, "doc_open", json!({ "path": "board.pdf" }))["doc"].as_u64().unwrap();
        ok(&mut legacy, "chess_reference_set", json!({ "doc": doc, "path": "book.pgn", "reference_store": "recovery-reference" }));
        std::fs::create_dir_all(&earlier).unwrap();
        std::fs::rename(root.join("recovery-reference"), earlier.join("reference")).unwrap();
    }
    let before = snapshot(&earlier);
    let mut cli = Automation::new().with_chess_data(Some(data.clone()), Some(earlier.clone()));
    let doc = ok(&mut cli, "doc_open", json!({ "path": path(&root.join("board.pdf")) }))["doc"].as_u64().unwrap();
    let models = path(&root.join("models"));
    let set = ok(&mut cli, "chess_correction_set", json!({ "doc": doc, "page": 1, "index": 1, "fen": CORRECTED, "models_dir": models }));
    assert!(data.join("corrections").join(set["file"].as_str().unwrap()).is_file(), "in the app's folder: {set:#}");
    assert!(!root.join(".pdfcraft").exists(), "nowhere else");
    let status = ok(&mut cli, "chess_reference_status", json!({ "doc": doc }));
    assert_eq!((status["kept"].as_bool(), status["name"].as_str()), (Some(true), Some("book.pgn")), "brought in: {status:#}");
    assert_eq!(snapshot(&earlier), before, "the earlier folder left as it was");
    // Another session (the app, or a second command line) reads the same store, without store.
    let mut again = Automation::new().with_chess_data(Some(data.clone()), None);
    let doc = ok(&mut again, "doc_open", json!({ "path": path(&root.join("board.pdf")) }))["doc"].as_u64().unwrap();
    let read = ok(&mut again, "chess_document", json!({ "doc": doc, "lang": "en", "models_dir": models }));
    assert_eq!(read["corrections"]["kept"], 1, "{:#}", read["corrections"]);
    assert_eq!(read["reference_kept"]["kept"], true, "{:#}", read["reference_kept"]);
    let _ = std::fs::remove_dir_all(base);
}

/// A9-G5a: `--root` restricts the app's folder, it does not move it. Outside the root, a reading
/// tool reads nothing there and says so (`outside_root`, no path), and a change is refused until
/// `store` names a folder inside the root; inside the root, it is used as it is.
#[test]
fn with_a_root_the_apps_store_must_be_inside_it() {
    const CORRECTED: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    let (base, root) = workdir("root-restricts");
    let outside = base.join("data").join("chess");
    let mut a = Automation::new().with_root(&root).unwrap().with_chess_data(Some(outside.clone()), None);
    let doc = ok(&mut a, "doc_open", json!({ "path": "board.pdf" }))["doc"].as_u64().unwrap();
    let listed = ok(&mut a, "chess_correction_list", json!({ "doc": doc }));
    assert_eq!((listed["count"].as_u64(), listed["outside_root"].as_bool()), (Some(0), Some(true)), "{listed:#}");
    let around = base.file_name().unwrap().to_string_lossy().into_owned();
    assert!(!listed.to_string().contains(&around), "no path outside the root named: {listed:#}");
    let status = ok(&mut a, "chess_reference_status", json!({ "doc": doc }));
    assert_eq!(status["outside_root"], true, "{status:#}");
    let read = ok(&mut a, "chess_document", json!({ "doc": doc, "lang": "en", "models_dir": "models" }));
    assert_eq!(read["corrections"]["outside_root"], true, "{:#}", read["corrections"]);
    match a.call("chess_correction_set", &json!({ "doc": doc, "page": 1, "index": 1, "fen": CORRECTED, "models_dir": "models" })) {
        Err(ToolError::Failed(m)) => assert!(m.contains("give store"), "{m}"),
        other => panic!("written outside the root: {other:?}"),
    }
    assert!(!outside.exists(), "nothing written there");
    let given =
        ok(&mut a, "chess_correction_set", json!({ "doc": doc, "page": 1, "index": 1, "fen": CORRECTED, "models_dir": "models", "store": "mine" }));
    assert!(root.join("mine").join(given["file"].as_str().unwrap()).is_file());
    // The app's folder inside the root: used.
    let inside = root.join("appdata").join("chess");
    let mut b = Automation::new().with_root(&root).unwrap().with_chess_data(Some(inside.clone()), None);
    let doc = ok(&mut b, "doc_open", json!({ "path": "board.pdf" }))["doc"].as_u64().unwrap();
    let set = ok(&mut b, "chess_correction_set", json!({ "doc": doc, "page": 1, "index": 1, "fen": CORRECTED, "models_dir": "models" }));
    assert!(inside.join("corrections").join(set["file"].as_str().unwrap()).is_file(), "{set:#}");
    let _ = std::fs::remove_dir_all(base);
}

/// A9-G5a: `chess_store_migrate` merges what a `.pdfcraft` folder keeps into the stores the tools
/// use, by each kind's rule; run again it merges nothing new, and the source is only read.
#[test]
fn chess_store_migrate_brings_a_pdfcraft_folder_in_once() {
    const CORRECTED: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    let (base, root) = workdir("migrate");
    std::fs::write(root.join("book.pgn"), RUY_PGN).unwrap();
    // What an earlier command line kept in .pdfcraft of the root.
    let (mut old, doc) = opened(&root);
    ok(&mut old, "chess_correction_set", json!({ "doc": doc, "page": 1, "index": 1, "fen": CORRECTED, "models_dir": "models" }));
    ok(&mut old, "chess_reference_set", json!({ "doc": doc, "path": "book.pgn" }));
    let source = snapshot(&root.join(".pdfcraft"));
    let app = root.join("appdata").join("chess");
    let mut a = Automation::new().with_root(&root).unwrap().with_chess_data(Some(app.clone()), None);
    let doc = ok(&mut a, "doc_open", json!({ "path": "board.pdf" }))["doc"].as_u64().unwrap();
    assert_eq!(ok(&mut a, "chess_correction_list", json!({ "doc": doc }))["count"], 0, "not there yet");
    let m = ok(&mut a, "chess_store_migrate", json!({ "from": ".pdfcraft" }));
    assert_eq!((m["corrections"]["merged"].as_u64(), m["reference"]["merged"].as_u64()), (Some(1), Some(1)), "{m:#}");
    assert_eq!(m["corrections"]["to"], json!(std::path::Path::new("appdata").join("chess").join("corrections").to_string_lossy()), "{m:#}");
    let again = ok(&mut a, "chess_store_migrate", json!({ "from": ".pdfcraft" }));
    assert_eq!((again["corrections"]["merged"].as_u64(), again["corrections"]["unchanged"].as_u64()), (Some(0), Some(1)), "{again:#}");
    let listed = ok(&mut a, "chess_correction_list", json!({ "doc": doc }));
    assert_eq!(listed["count"], 1, "once: {listed:#}");
    assert_eq!(ok(&mut a, "chess_reference_status", json!({ "doc": doc }))["name"], "book.pgn");
    assert_eq!(snapshot(&root.join(".pdfcraft")), source, "the source only read");
    match a.call("chess_store_migrate", &json!({ "from": "../outside" })) {
        Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{m}"),
        other => panic!("a source outside the root accepted: {other:?}"),
    }
    let _ = std::fs::remove_dir_all(base);
}

/// A9-G1b, through the tools: a corrections file named by the identifier every PDF earlier builds
/// made shared, holding this book's correction and another book's. Listing shows the other's as
/// `other_book`; the next change moves this book's into its own file and leaves the other's in
/// the shared one, so the list shows this book's alone. Nothing is deleted.
#[test]
fn chess_correction_list_tells_another_books_entries_and_a_change_separates_them() {
    const CORRECTED: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    let (base, root) = workdir("shared-file");
    let (mut a, doc) = opened(&root);
    let set = ok(&mut a, "chess_correction_set", json!({ "doc": doc, "page": 1, "index": 1, "fen": CORRECTED, "models_dir": "models" }));
    let store = root.join(".pdfcraft/chess-corrections");
    let own = store.join(set["file"].as_str().unwrap());
    // As an earlier build kept it: the identifier every PDF it made shared, and another book's
    // correction beside this one's.
    let mut file: Value = serde_json::from_slice(&std::fs::read(&own).unwrap()).unwrap();
    file["doc"]["id0"] = json!("9ba0d5aad0617164a1d073b0d8c7dcd9");
    file["fps"].as_array_mut().unwrap().push(json!("fnv:another-book"));
    let foreign = file["fps"].as_array().unwrap().len() - 1;
    let mut theirs = file["entries"][0].clone();
    theirs["uid"] = json!("another-books");
    theirs["fp"] = json!([null, foreign, null]);
    file["entries"].as_array_mut().unwrap().push(theirs);
    std::fs::remove_file(&own).unwrap();
    let shared = store.join("12fb2ab1ef72d2416a6ebd94a9b56a37.json");
    std::fs::write(&shared, serde_json::to_vec(&file).unwrap()).unwrap();
    let listed = ok(&mut a, "chess_correction_list", json!({ "doc": doc }));
    let flags: Vec<(String, bool)> = listed["corrections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["uid"].as_str().unwrap().to_owned(), c["other_book"].as_bool().unwrap()))
        .collect();
    let uid = set["uid"].as_str().unwrap().to_owned();
    assert!(flags.contains(&(uid.clone(), false)) && flags.contains(&("another-books".to_owned(), true)), "{listed:#}");
    // A change: this book's correction goes to its own file; the other's stays.
    ok(&mut a, "chess_correction_set", json!({ "doc": doc, "page": 1, "index": 1, "kind": "verified", "models_dir": "models" }));
    let listed = ok(&mut a, "chess_correction_list", json!({ "doc": doc }));
    assert_eq!(
        listed["corrections"].as_array().map(|c| c.iter().map(|c| c["uid"].as_str().unwrap().to_owned()).collect::<Vec<_>>()),
        Some(vec![uid]),
        "{listed:#}"
    );
    let left: Value = serde_json::from_slice(&std::fs::read(&shared).unwrap()).unwrap();
    assert_eq!(
        left["entries"].as_array().map(|e| e.iter().map(|e| e["uid"].clone()).collect::<Vec<_>>()),
        Some(vec![json!("another-books")]),
        "{left}"
    );
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-G7b (A2-16): the pages a reading tool is given are read in the book's order, each once:
/// `pages: [2, 1]` read page 2 before page 1 (a game across them read backwards, and the exports in
/// that order), and `[1, 1]` read page 1 twice (its games doubled, its HTML's ids repeated).
#[test]
fn chess_document_reads_pages_in_order_once() {
    let (base, root) = workdir("pageset");
    let (mut a, doc) = opened(&root);
    ok(&mut a, "page_duplicate", json!({ "doc": doc, "pages": [1] }));
    let indices = |read: &Value| -> Vec<u64> { read["document"]["pages"].as_array().unwrap().iter().map(|p| p["index"].as_u64().unwrap()).collect() };
    let read = ok(&mut a, "chess_document", json!({ "doc": doc, "pages": [2, 1], "include": ["json"] }));
    assert_eq!((read["pages"].as_u64(), indices(&read)), (Some(2), vec![0, 1]), "{read:#}");
    let read = ok(&mut a, "chess_document", json!({ "doc": doc, "pages": [1, 1], "include": ["json"] }));
    assert_eq!((read["pages"].as_u64(), indices(&read)), (Some(1), vec![0]), "{read:#}");
    let html = ok(&mut a, "chess_export_html", json!({ "doc": doc, "pages": [2, 1, 2], "out": "two.html" }));
    assert!(html.get("error").is_none(), "{html:#}");
    let text = std::fs::read_to_string(root.join("two.html")).unwrap();
    let first = text.find("data-page=\"1\"").unwrap();
    let second = text.find("data-page=\"2\"").unwrap();
    assert!(first < second && text.matches("data-page=\"2\"").count() == 1, "in order, once");
    let _ = std::fs::remove_dir_all(base);
}

/// The comments of a move text, in order, and the text without them: what an earlier build's
/// writer and this one's write alike when only the place of a comment before a move differs.
fn split_comments(movetext: &str) -> (Vec<String>, String) {
    let mut words = Vec::new();
    let mut rest = String::new();
    let mut inside: Option<String> = None;
    for c in movetext.chars() {
        match (c, inside.as_mut()) {
            ('{', None) => inside = Some(String::new()),
            ('}', Some(_)) => words.extend(inside.take().unwrap_or_default().split_whitespace().map(str::to_owned)),
            (c, Some(text)) => text.push(c),
            (c, None) => rest.push(c),
        }
    }
    words.sort();
    (words, rest.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Plan A9-F4, §2.10 (what an earlier build sees): the PGN this build writes, in 79 columns with
/// a comment before a move after the variations of the move before, frozen in
/// `crates/chess/tests/compat/pgn_79.pgn`. An earlier build's command line (`PDFCRAFT_OLD_CLI`,
/// the installed `dist/app/pdfcraft-cli.exe`) reads every move, variation, glyph and tag of it,
/// nothing stopped and nothing noted, and every word of its comments (its writer may put the
/// comment before a move back with the move before's). Without the variable it is skipped with a
/// warning, and it fails under `PDFCRAFT_REQUIRE_MODELS=1` (the chess gate).
#[test]
fn compat_an_earlier_build_reads_the_pgn_this_build_writes() {
    const FROZEN: &str = include_str!("../../../chess/tests/compat/pgn_79.pgn");
    let cli = match pdfcraft_engine::chess::pdfcraft_chessvision::models::test_resource("PDFCRAFT_OLD_CLI", "an earlier build's pdfcraft-cli") {
        Ok(Some(cli)) => cli,
        Ok(None) => {
            eprintln!("compat_an_earlier_build_reads_the_pgn_this_build_writes skipped: set PDFCRAFT_OLD_CLI to an earlier build's pdfcraft-cli");
            return;
        }
        Err(e) => panic!("{e}"),
    };
    let (base, root) = workdir("old-cli-pgn");
    let args = json!({ "pgn": FROZEN, "ops": [] });
    let mut a = Automation::new().with_root(&root).unwrap();
    let ours = ok(&mut a, "chess_pgn_edit", args.clone());
    assert_eq!(ours["pgn"], FROZEN, "this build writes the frozen text again");
    let steps = json!([{ "tool": "chess_pgn_edit", "args": args }]);
    std::fs::write(root.join("steps.json"), steps.to_string()).unwrap();
    let out = std::process::Command::new(&cli)
        .args(["run", "--report", "--script"])
        .arg(root.join("steps.json"))
        .arg("--root")
        .arg(&root)
        .output()
        .unwrap_or_else(|e| panic!("{}: {e}", cli.display()));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stdout)));
    let theirs = report["steps"][0]["result"][0].clone();
    assert!(theirs.is_object(), "{report}");
    assert_eq!((&theirs["pgn_stopped"], &theirs["pgn_warnings"]), (&Value::Null, &json!([])), "{theirs}");
    let tags = |pgn: &Value| pgn.as_str().unwrap_or_default().lines().filter(|l| l.starts_with('[')).map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(tags(&theirs["pgn"]), tags(&ours["pgn"]));
    let (their_words, their_moves) = split_comments(theirs["movetext"].as_str().unwrap_or_default());
    let (our_words, our_moves) = split_comments(ours["movetext"].as_str().unwrap_or_default());
    assert_eq!(their_words, our_words);
    // Black's number after a comment the earlier writer moved is the only difference left.
    let unnumbered = |m: &str| m.split(' ').filter(|w| !w.ends_with("...")).collect::<Vec<_>>().join(" ");
    assert_eq!(unnumbered(&their_moves), unnumbered(&our_moves));
    let _ = std::fs::remove_dir_all(base);
}

// ─── Plan A9, G3b: the documents' games on the engine's store ─────────────────────────────────

/// A version 1 games file as the app wrote it before plan A9-G3b (`<cid>.games`, two lines), for
/// the document named `board.pdf` of `size` bytes (with `path` too, when given), two games.
fn app_games_v1(size: usize, path: Option<&str>) -> String {
    let header = json!({ "format": "pdfcraft-chess-games", "version": 1, "keys": { "name": "board.pdf", "size": size, "path": path }, "instance": "instance-1-0.lock", "games": 2 });
    let body = json!({ "active": 1, "games": [
        { "pgn": "[White \"Werle\"]\n[Black \"Jianu\"]\n\n1. e4 e5 *\n", "current": [0], "flipped": true },
        { "pgn": "1. d4 d5 2. c4 *\n", "sources": [{ "path": [0], "page": 0, "rect": [1.0, 2.0, 3.0, 4.0] }] },
    ], "trash": [] });
    format!("{header}\n{body}\n")
}

/// A9-G3b (§2.3): the games the app autosaved are in a store the command line reaches: brought
/// in from the app's files of before (left as they were), listed for the document with `doc`,
/// imported into with `pgn`, and kept merged, so another session reads all four.
#[test]
fn the_command_line_reads_and_keeps_the_games_the_app_autosaved() {
    let (base, root) = workdir("games-store");
    let size = chess_pdf().len();
    let (data, earlier) = (base.join("data").join("chess"), base.join("data").join("Recovery").join("chess"));
    std::fs::create_dir_all(&earlier).unwrap();
    let v1 = app_games_v1(size, Some("C:\\Users\\someone\\board.pdf"));
    std::fs::write(earlier.join("18c2f-1a-0.games"), &v1).unwrap();
    let path = |p: &Path| p.to_string_lossy().into_owned();
    let mut cli = Automation::new().with_chess_data(Some(data.clone()), Some(earlier.clone()));
    let doc = ok(&mut cli, "doc_open", json!({ "path": path(&root.join("board.pdf")) }))["doc"].as_u64().unwrap();
    let listed = ok(&mut cli, "chess_games", json!({ "doc": doc, "keep": false }));
    assert_eq!(listed["count"], 2, "the app's games: {listed:#}");
    assert_eq!((listed["active"].as_u64(), listed["games"][0]["white"].as_str()), (Some(1), Some("Werle")));
    let kept = ok(&mut cli, "chess_games", json!({ "doc": doc, "pgn": "[Event \"a\"]\n\n1. c4 *\n\n[Event \"b\"]\n\n1. Nf3 *\n" }));
    assert_eq!(
        (kept["count"].as_u64(), kept["store"]["kept"].as_bool(), kept["store"]["games"].as_u64()),
        (Some(4), Some(true), Some(4)),
        "{:#}",
        kept["store"]
    );
    let file = data.join("games").join(kept["store"]["file"].as_str().unwrap());
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(file.to_string_lossy().ends_with(".games.json") && !text.contains("Users"), "no path in clear: {text}");
    assert_eq!(std::fs::read_to_string(earlier.join("18c2f-1a-0.games")).unwrap(), v1, "the app's file left as it was");
    // Another session reads the four, the move read on a page with them.
    let mut again = Automation::new().with_chess_data(Some(data.clone()), None);
    let doc = ok(&mut again, "doc_open", json!({ "path": path(&root.join("board.pdf")) }))["doc"].as_u64().unwrap();
    let read = ok(&mut again, "chess_games", json!({ "doc": doc, "keep": false, "ops": [{ "op": "delete", "game": 0 }] }));
    assert_eq!(read["count"], 3, "deleted in the list");
    assert_eq!(read["store"]["kept"], false, "keep: false writes nothing");
    let gone = ok(&mut again, "chess_games", json!({ "doc": doc, "ops": [{ "op": "delete", "game": 0 }] }));
    assert_eq!(gone["store"]["games"], 3, "{:#}", gone["store"]);
    // Bringing the app's file in again (the next start) does not bring the deleted game back.
    let mut third = Automation::new().with_chess_data(Some(data.clone()), Some(earlier.clone()));
    let doc = ok(&mut third, "doc_open", json!({ "path": path(&root.join("board.pdf")) }))["doc"].as_u64().unwrap();
    assert_eq!(ok(&mut third, "chess_games", json!({ "doc": doc, "keep": false }))["count"], 3);
    let _ = std::fs::remove_dir_all(base);
}

/// A9-G3b (§2.3): a document whose games a running PdfCraft autosaves (its instance lock held in
/// the recovery folder) is not written by a tool unless the call says `merge`; then the app's
/// games are kept, and so is its name in the file.
#[test]
fn a_running_apps_games_are_merged_into_only_when_asked() {
    let (base, root) = workdir("games-owner");
    let size = chess_pdf().len();
    let (data, recovery) = (base.join("data").join("chess"), base.join("data").join("Recovery"));
    std::fs::create_dir_all(data.join("games")).unwrap();
    std::fs::create_dir_all(recovery.join("chess")).unwrap();
    let lock = std::fs::File::create(recovery.join("instance-77-0.lock")).unwrap();
    lock.try_lock().expect("the app's lock");
    let owned = json!({ "format": "pdfcraft-chess-games", "version": 2, "doc": { "name": "board.pdf", "size": size, "pages": 1 },
        "instance": "instance-77-0.lock", "games": [{ "uid": "a1", "rev": 1, "pgn": "1. e4 *\n" }] });
    std::fs::write(data.join("games").join("0123456789abcdef0123456789abcdef.games.json"), owned.to_string()).unwrap();
    let mut cli = Automation::new().with_chess_data(Some(data.clone()), Some(recovery.join("chess")));
    let doc = ok(&mut cli, "doc_open", json!({ "path": root.join("board.pdf").to_string_lossy() }))["doc"].as_u64().unwrap();
    match cli.call("chess_games", &json!({ "doc": doc, "pgn": "1. d4 *\n" })) {
        Err(ToolError::Failed(m)) => assert!(m.contains("merge: true"), "{m}"),
        other => panic!("written over a running app's games: {other:?}"),
    }
    let merged = ok(&mut cli, "chess_games", json!({ "doc": doc, "pgn": "1. d4 *\n", "merge": true }));
    assert_eq!(merged["store"]["games"], 2, "{:#}", merged["store"]);
    let text = std::fs::read_to_string(data.join("games").join(merged["store"]["file"].as_str().unwrap())).unwrap();
    assert!(text.contains("instance-77-0.lock"), "the app still autosaves them: {text}");
    // Once the app is gone, no merge is needed.
    drop(lock);
    assert_eq!(ok(&mut cli, "chess_games", json!({ "doc": doc, "pgn": "1. c4 *\n" }))["store"]["games"], 3);
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-N8: `chess_evals` reads the engine's evaluations kept for a document (the one of a
/// position, or the newest first), leaves out what it can't read, makes nothing, and its store
/// stays inside the root.
#[test]
fn chess_evals_reads_what_is_kept_inside_the_root() {
    let (base, root) = workdir("evals");
    let (mut a, doc) = opened(&root);
    let none = ok(&mut a, "chess_evals", json!({ "doc": doc }));
    assert_eq!((none["positions"].as_u64(), none["evals"].as_array().map(Vec::len)), (Some(0), Some(0)), "{none:#}");
    assert!(!root.join(".pdfcraft").exists(), "reading makes no folder");
    let file = root.join(".pdfcraft/chess-evals").join(none["file"].as_str().unwrap());
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq -";
    let after_e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq -";
    let mut evals = serde_json::Map::new();
    evals.insert(start.into(), json!({ "depth": 20, "cp": 25, "pv": ["e2e4", "e7e5"], "engine": "Stockfish", "at": 10 }));
    evals.insert(after_e4.into(), json!({ "depth": 18, "mate": -3, "bound": "lower", "pv": ["e7e5"], "at": 20 }));
    evals.insert("not a position".into(), json!({ "depth": 1, "cp": 0, "pv": [], "at": 1 }));
    let kept = json!({ "format": "pdfcraft-chess-evals", "version": 1, "doc": { "pages": 1 }, "evals": evals });
    std::fs::write(&file, serde_json::to_vec(&kept).unwrap()).unwrap();
    let all = ok(&mut a, "chess_evals", json!({ "doc": doc }));
    assert_eq!((all["positions"].as_u64(), all["skipped"].as_u64()), (Some(2), Some(1)), "{all:#}");
    assert_eq!(all["evals"][0]["position"], after_e4, "the newest first: {all:#}");
    assert_eq!((all["evals"][0]["mate"].as_i64(), all["evals"][0]["bound"].as_str()), (Some(-3), Some("lower")));
    let one = ok(&mut a, "chess_evals", json!({ "doc": doc, "fen": format!("{start} 5 9"), "limit": 1 }));
    assert_eq!((one["evals"][0]["depth"].as_u64(), one["evals"][0]["cp"].as_i64()), (Some(20), Some(25)), "{one:#}");
    assert!(a.call("chess_evals", &json!({ "doc": doc, "fen": "nonsense" })).is_err());
    match a.call("chess_evals", &json!({ "doc": doc, "evals_store": "../outside/evals" })) {
        Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{m}"),
        other => panic!("a store outside the root accepted: {other:?}"),
    }
    assert!(!base.join("outside").join("evals").exists());
    let _ = std::fs::remove_dir_all(base);
}

// ─── Plan A9, N16a: positions by material and pawn structure ─────────────────────────────────

/// The book's PGN of two rook endings with a pawn against a rook (the second with the colours
/// swapped) and a queen's game.
const ENDINGS_PGN: &str = "[Event \"Rook ending\"]\n[SetUp \"1\"]\n[FEN \"6k1/8/8/3P4/8/8/r7/4K2R w - - 0 1\"]\n\n\
1.d6 Ra8 2.d7 Rd8 3.Rh7 Kf8 4.Rh8+ Ke7 5.Rxd8 Kxd8 *\n\n\
[Event \"Rook ending, Black's pawn\"]\n[SetUp \"1\"]\n[FEN \"4k2r/R7/8/8/3p4/8/8/6K1 b - - 0 1\"]\n\n\
1...d3 2.Ra1 d2 3.Rd1 Rh2 4.Kxh2 *\n\n\
[Event \"Queen\"]\n[SetUp \"1\"]\n[FEN \"6k1/5ppp/8/8/8/8/5PPP/3Q2K1 w - - 0 1\"]\n\n1.Qd8# 1-0\n";

/// The card's check (plan A9-N16a): KRP-KR with either side gives the two rook endings, each one
/// stretch (eight positions and five), and not the queen's game; a diagram read in this session
/// with doubled pawns is found by its pawns; a book nothing of which is read says so, and nothing
/// is scanned to answer.
#[test]
fn chess_pattern_find_finds_stretches_of_the_books_pgn_and_the_diagrams_read() {
    let (base, root) = workdir("pattern");
    std::fs::write(root.join("endings.pgn"), ENDINGS_PGN).unwrap();
    // A diagram with White's pawns doubled on the c-file: 4k3/pp6/8/8/8/2P5/2P5/4K3 in Chess
    // Merida (a white piece on a dark square in capitals, a black one in o m v t w l).
    const PAWNS: [&str; 8] = [" + +l+ +", "Oo+ + + ", " + + + +", "+ + + + ", " + + + +", "+ P + + ", " +p+ + +", "+ + K + "];
    std::fs::write(root.join("pawns.pdf"), chess_pdf_with(&PAWNS, None)).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "pawns.pdf" }))["doc"].as_u64().unwrap();
    // Nothing read yet, no PGN: said, and nothing scanned.
    let none = ok(&mut a, "chess_pattern_find", json!({ "doc": doc, "pawns": { "doubled": true }, "reference": false }));
    assert_eq!((none["read"]["nothing"].as_bool(), none["found"].as_u64()), (Some(true), Some(0)), "{none:#}");
    assert!(none["why"].as_str().unwrap().contains("nothing of the book is read"), "{none:#}");
    assert_eq!(a.session().chess_scanned(), 0, "nothing is scanned to answer");
    // The book's PGN: the two stretches, one for each rook ending.
    let r = ok(&mut a, "chess_pattern_find", json!({ "doc": doc, "material": "KRP-KR", "either_side": true, "reference_pgn": "endings.pgn" }));
    let stretches: Vec<(u64, &str, &str, u64)> = r["pgn"]["found"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["game"].as_u64().unwrap(), s["first"].as_str().unwrap(), s["last"].as_str().unwrap(), s["positions"].as_u64().unwrap()))
        .collect();
    assert_eq!(stretches, [(1, "1.d6", "4...Ke7", 8), (2, "1...d3", "3...Rh2", 5)], "{r:#}");
    assert_eq!((r["pgn"]["total"].as_u64(), r["pgn"]["played"].as_u64()), (Some(2), Some(3)), "each game played once: {r:#}");
    assert_eq!(
        r["pgn"]["games"],
        json!([{ "game": 1, "name": "Rook ending", "stretches": 1 }, { "game": 2, "name": "Rook ending, Black's pawn", "stretches": 1 }]),
        "{r:#}"
    );
    // Without either_side, the ending with Black's pawn is not found.
    let white = ok(&mut a, "chess_pattern_find", json!({ "doc": doc, "material": "KRP-KR", "reference_pgn": "endings.pgn" }));
    assert_eq!(white["pgn"]["total"], 1, "{white:#}");
    // A diagram read in this session: found by its pawns, not by another's material.
    ok(&mut a, "chess_read", json!({ "doc": doc }));
    let pawns = ok(&mut a, "chess_pattern_find", json!({ "doc": doc, "pawns": { "doubled": true, "side": "white" }, "reference": false }));
    assert_eq!(
        pawns["diagrams"]["found"],
        json!([{ "page": 1, "page_label": "1", "index": 1, "side_assumed": true, "from_disk": false }]),
        "{pawns:#}"
    );
    assert_eq!(pawns["read"]["nothing"], false);
    let black = ok(&mut a, "chess_pattern_find", json!({ "doc": doc, "pawns": { "doubled": true, "side": "black" }, "reference": false }));
    assert_eq!(black["diagrams"]["total"], 0, "{black:#}");
    // What it is not given is refused, with why; paths stay inside the root.
    let e = a.call("chess_pattern_find", &json!({ "doc": doc })).unwrap_err();
    assert!(e.to_string().contains("material, pawns"), "{e}");
    let e = a.call("chess_pattern_find", &json!({ "doc": doc, "material": "KPR-K" })).unwrap_err();
    assert!(e.to_string().contains("order"), "{e}");
    match a.call("chess_pattern_find", &json!({ "doc": doc, "material": "K-K", "reference_pgn": "../outside/endings.pgn" })) {
        Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{m}"),
        other => panic!("a PGN outside the root accepted: {other:?}"),
    }
    let _ = std::fs::remove_dir_all(base);
}

// ─── Plan A9, G5b: a book's review taken to another machine ─────────────────────────────────

/// A document with a correction, a decision on its book's PGN and two games kept in the stores
/// `store`, `reference_store` and `games_store` of the root: the tool, the document, and its
/// counts (corrections in chess_diagram_states, games in chess_games).
fn reviewed(root: &Path) -> (Automation, u64) {
    const CORRECTED: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    std::fs::write(root.join("book.pgn"), RUY_PGN).unwrap();
    let (mut a, doc) = opened(root);
    ok(&mut a, "chess_correction_set", json!({ "doc": doc, "page": 1, "index": 1, "fen": CORRECTED, "models_dir": "models", "store": "a-corr" }));
    ok(&mut a, "chess_reference_set", json!({ "doc": doc, "path": "book.pgn", "reference_store": "a-ref" }));
    ok(&mut a, "chess_games", json!({ "doc": doc, "pgn": "[Event \"a\"]\n\n1. e4 *\n\n[Event \"b\"]\n\n1. d4 *\n", "games_store": "a-games" }));
    (a, doc)
}

/// The counts a review's stores give for `doc`: corrections kept, games kept.
fn review_counts(a: &mut Automation, doc: u64, prefix: &str) -> (Value, Value) {
    let states = ok(
        a,
        "chess_diagram_states",
        json!({ "doc": doc, "models_dir": "models", "store": format!("{prefix}-corr"), "reference_store": format!("{prefix}-ref") }),
    );
    let games = ok(a, "chess_games", json!({ "doc": doc, "keep": false, "games_store": format!("{prefix}-games") }));
    (states["corrections"]["kept"].clone(), games["store"]["games"].clone())
}

/// A9-G5b (A8-19, §2.3): a book's review exported and imported into other stores gives the same
/// counts; imported twice, the same counts again (by uid, never a game twice); the pack names
/// no path.
#[test]
fn a_review_pack_moves_a_books_review_and_imports_once() {
    let (base, root) = workdir("review-pack");
    let (mut a, doc) = reviewed(&root);
    let before = review_counts(&mut a, doc, "a");
    assert_eq!(before, (json!(1), json!(2)), "the review: {before:?}");
    let out = ok(
        &mut a,
        "chess_review_pack_export",
        json!({ "doc": doc, "out": "review.pack", "store": "a-corr", "reference_store": "a-ref", "games_store": "a-games" }),
    );
    assert_eq!((out["corrections"].as_u64(), out["decisions"].as_u64(), out["games"].as_u64()), (Some(1), Some(0), Some(2)), "{out:#}");
    let text = std::fs::read_to_string(root.join("review.pack")).unwrap();
    let around = base.file_name().unwrap().to_string_lossy().into_owned();
    for absent in ["Users", around.as_str(), "board.pdf", "Ruy"] {
        assert!(!text.contains(absent), "{absent} in the pack");
    }
    // Another machine: other stores, the same book.
    let b_stores = json!({ "store": "b-corr", "reference_store": "b-ref", "games_store": "b-games" });
    let import = |a: &mut Automation| {
        let mut args = b_stores.clone();
        args.as_object_mut().unwrap().extend(json!({ "doc": doc, "path": "review.pack" }).as_object().unwrap().clone());
        ok(a, "chess_review_pack_import", args)
    };
    let first = import(&mut a);
    assert_eq!(first["imported"]["games"], 2, "{first:#}");
    assert_eq!(first["other_book"], false);
    assert_eq!(review_counts(&mut a, doc, "b"), before, "the same counts in the other stores");
    let again = import(&mut a);
    assert_eq!(again["pack_id"], first["pack_id"]);
    assert_eq!(review_counts(&mut a, doc, "b"), before, "imported twice: the same counts");
    let _ = std::fs::remove_dir_all(base);
}

/// A9-G5b (R2-03): a pack whose correction names `page = usize::MAX` imports the rest and
/// counts it as discarded; a pack of another book is refused unless forced.
#[test]
fn a_review_pack_with_a_bad_correction_imports_the_rest() {
    let (base, root) = workdir("review-pack-bad");
    let (mut a, doc) = reviewed(&root);
    ok(
        &mut a,
        "chess_review_pack_export",
        json!({ "doc": doc, "out": "review.pack", "store": "a-corr", "reference_store": "a-ref", "games_store": "a-games" }),
    );
    let mut pack: Value = serde_json::from_slice(&std::fs::read(root.join("review.pack")).unwrap()).unwrap();
    let good = pack["corrections"]["entries"][0].clone();
    let mut bad = good.clone();
    bad["uid"] = json!("0123456789abcdef0123456789abcdef");
    bad["page"] = json!(u64::MAX);
    pack["corrections"]["entries"] = json!([good, bad]);
    std::fs::write(root.join("bad.pack"), pack.to_string()).unwrap();
    let r = ok(
        &mut a,
        "chess_review_pack_import",
        json!({ "doc": doc, "path": "bad.pack", "store": "c-corr", "reference_store": "c-ref", "games_store": "c-games" }),
    );
    assert_eq!(
        (r["discarded"]["corrections"].as_u64(), r["imported"]["corrections"].as_u64(), r["imported"]["games"].as_u64()),
        (Some(1), Some(1), Some(2)),
        "{r:#}"
    );
    // Another book's pack.
    pack["doc"]["id0"] = json!("05050505050505050505050505050505");
    pack["doc"]["size"] = json!(7);
    std::fs::write(root.join("other.pack"), pack.to_string()).unwrap();
    match a.call(
        "chess_review_pack_import",
        &json!({ "doc": doc, "path": "other.pack", "store": "c-corr", "reference_store": "c-ref", "games_store": "c-games" }),
    ) {
        Err(ToolError::Failed(m)) => assert!(m.contains("another book") && m.contains("force"), "{m}"),
        other => panic!("another book's review imported: {other:?}"),
    }
    let forced = ok(
        &mut a,
        "chess_review_pack_import",
        json!({ "doc": doc, "path": "other.pack", "force": true, "store": "c-corr", "reference_store": "c-ref", "games_store": "c-games" }),
    );
    assert_eq!(forced["other_book"], true);
    let _ = std::fs::remove_dir_all(base);
}

/// Pages of Helvetica lines, `(top from the page's top, size, text)` each, one content stream a
/// page.
fn lines_pdf(pages: &[Vec<(f32, f32, &str)>]) -> Vec<u8> {
    let n = pages.len();
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 4 + 2 * i)).collect();
    let mut objs: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        format!("<< /Type /Pages /Kids [{}] /Count {n} /MediaBox [0 0 600 800] >>", kids.join(" ")),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
    ];
    for (i, lines) in pages.iter().enumerate() {
        let content: String = lines.iter().map(|(top, size, text)| format!("BT /F2 {size} Tf 60 {} Td ({text}) Tj ET\n", 800.0 - top)).collect();
        objs.push(format!("<< /Type /Page /Parent 2 0 R /Contents {} 0 R /Resources << /Font << /F2 3 0 R >> >> >>", 5 + 2 * i));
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

/// A book of two chapters and three games, each under its header (plan A9-N6's check).
fn two_chapter_book() -> Vec<u8> {
    let moves = "1.e4 e5 2.Nf3 Nc6 3.Bb5 a6";
    lines_pdf(&[
        vec![
            (40.0, 24.0, "Chapter 1"),
            (100.0, 11.0, "(1) Fischer,Robert (2760) - Spassky,Boris (2690) [C95]"),
            (160.0, 11.0, "Siegen ol (5), 1970"),
            (220.0, 11.0, moves),
            (300.0, 11.0, "(2) Tal,Mikhail - Botvinnik,Mikhail"),
            (360.0, 11.0, "Moscow, 1960"),
            (420.0, 11.0, moves),
        ],
        vec![
            (40.0, 24.0, "Chapter 2"),
            (100.0, 11.0, "(3) Carlsen,Magnus - Anand,Viswanathan"),
            (160.0, 11.0, "Chennai (9), 2013"),
            (220.0, 11.0, moves),
        ],
    ])
}

/// Plan A9-N6 (A8-13): `chess_bookmarks {dry_run}` gives the book's tree (Chapters ▸ Games) and
/// changes nothing; applied, the bookmarks are under one of their own, in one step, which undone
/// leaves the document as it was; the index of games as CSV, and its file inside the root.
#[test]
fn chess_bookmarks_shows_then_makes_the_books_outline_in_one_step() {
    let (base, root) = workdir("bookmarks");
    std::fs::write(root.join("book.pdf"), two_chapter_book()).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "book.pdf" }))["doc"].as_u64().unwrap();
    let shown = ok(&mut a, "chess_bookmarks", json!({ "doc": doc, "lang": "en", "dry_run": true, "index": "csv" }));
    let tree: Vec<(u64, String, String, u64)> = shown["tree"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["level"].as_u64().unwrap(),
                e["kind"].as_str().unwrap().to_owned(),
                e["title"].as_str().unwrap().to_owned(),
                e["page"].as_u64().unwrap(),
            )
        })
        .collect();
    let want: Vec<(u64, String, String, u64)> = [
        (1, "chapter", "Chapter 1", 1),
        (2, "game", "1. Fischer\u{2013}Spassky, Siegen ol 1970", 1),
        (2, "game", "2. Tal\u{2013}Botvinnik, Moscow 1960", 1),
        (1, "chapter", "Chapter 2", 2),
        (2, "game", "3. Carlsen\u{2013}Anand, Chennai 2013", 2),
    ]
    .into_iter()
    .map(|(l, k, t, p)| (l, k.to_owned(), t.to_owned(), p))
    .collect();
    assert_eq!(tree, want, "{shown:#}");
    assert_eq!((shown["chapters"].as_u64(), shown["games"].as_u64(), shown["exercises"].as_u64()), (Some(2), Some(3), Some(0)));
    let index = shown["index"].as_str().unwrap();
    assert!(index.starts_with("number,white,black,event,site,date,round,result,eco,page,page_label\r\n"), "{index}");
    assert!(index.contains("1,\"Fischer, Robert\",\"Spassky, Boris\",Siegen ol,,1970.??.??,5,*,C95,1,1\r\n"), "{index}");
    assert_eq!(ok(&mut a, "doc_list", json!({}))["documents"][0]["dirty"], false, "a dry run changes nothing");
    assert_eq!(ok(&mut a, "bookmark_list", json!({ "doc": doc }))["bookmarks"].as_array().map(Vec::len), Some(0));

    let made = ok(&mut a, "chess_bookmarks", json!({ "doc": doc, "lang": "en", "title": "Xadrez" }));
    assert_eq!(made["applied"], true, "{made:#}");
    let listed = ok(&mut a, "bookmark_list", json!({ "doc": doc }));
    let top: Vec<&str> = listed["bookmarks"].as_array().unwrap().iter().filter_map(|b| b["title"].as_str()).collect();
    assert_eq!(top, ["Xadrez"], "{listed:#}");
    // Made again, the tree takes the earlier one's place; `replace: false` adds another.
    let titles = |a: &mut Automation| -> Vec<String> {
        let listed = ok(a, "bookmark_list", json!({ "doc": doc }));
        listed["bookmarks"].as_array().unwrap().iter().filter_map(|b| b["title"].as_str().map(str::to_owned)).collect()
    };
    let shown = ok(&mut a, "chess_bookmarks", json!({ "doc": doc, "lang": "en", "dry_run": true }));
    assert_eq!((made["replaces"].as_u64(), shown["replaces"].as_u64()), (Some(0), Some(1)));
    let again = ok(&mut a, "chess_bookmarks", json!({ "doc": doc, "lang": "en" }));
    assert_eq!((again["replaces"].as_u64(), titles(&mut a)), (Some(1), vec!["Chess".to_owned()]));
    let none = ok(&mut a, "chess_bookmarks", json!({ "doc": doc, "lang": "en", "include": [] }));
    assert_eq!((none["applied"].as_bool(), none["replaces"].as_u64()), (Some(false), Some(0)), "nothing to make takes nothing away");
    let kept = ok(&mut a, "chess_bookmarks", json!({ "doc": doc, "lang": "en", "title": "Two", "replace": false }));
    assert_eq!((kept["replaces"].as_u64(), titles(&mut a)), (Some(0), vec!["Two".to_owned(), "Chess".to_owned()]));
    for _ in 0..3 {
        ok(&mut a, "edit_undo", json!({ "doc": doc }));
    }
    assert_eq!(ok(&mut a, "bookmark_list", json!({ "doc": doc }))["bookmarks"].as_array().map(Vec::len), Some(0), "one step undone");

    // The index to a file inside the root; outside it, refused before anything is read.
    let written = ok(&mut a, "chess_bookmarks", json!({ "doc": doc, "lang": "en", "dry_run": true, "index": "markdown", "out": "index.md" }));
    assert_eq!(written["out"], "index.md");
    assert!(std::fs::read_to_string(root.join("index.md")).unwrap().contains("| 3 | Carlsen, Magnus | Anand, Viswanathan |"));
    match a.call("chess_bookmarks", &json!({ "doc": doc, "dry_run": true, "index": "csv", "out": "../outside/index.csv" })) {
        Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{m}"),
        other => panic!("an index outside the root accepted: {other:?}"),
    }
    assert!(!base.join("outside").join("index.csv").exists());
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-N5b: a reading tool given `cache` keeps the pages' readings there, a second call (in
/// another process, here a new `Automation`) reads none of them again, `chess_cache_status` says
/// what is kept and `chess_cache_clear` takes it out, all confined to the root; without `cache`
/// nothing is kept.
#[test]
fn the_pages_readings_are_kept_in_cache_listed_and_cleared_inside_the_root() {
    let (base, root) = workdir("cache");
    let (mut a, doc) = opened(&root);
    let read = ok(&mut a, "chess_document", json!({ "doc": doc, "models_dir": "models", "cache": "reading" }));
    assert_eq!(read["cache"], json!({ "folder": "reading", "read": 0, "kept": 1, "not_kept": 0, "set_aside": 0 }), "{read:#}");
    let (mut again, doc) = opened(&root);
    let read = ok(&mut again, "chess_export_html", json!({ "doc": doc, "models_dir": "models", "cache": "reading", "out": "book.html" }));
    assert_eq!(read["cache"], json!({ "folder": "reading", "read": 1, "kept": 0, "not_kept": 0, "set_aside": 0 }), "{read:#}");
    assert_eq!(read["diagrams"], 3, "{read:#}");
    let status = ok(&mut again, "chess_cache_status", json!({ "cache": "reading" }));
    assert_eq!((status["entries"].as_u64(), status["books"].as_array().map(Vec::len)), (Some(1), Some(1)), "{status:#}");
    assert_eq!(status["books"][0]["name"], "board.pdf");
    assert_eq!(status["books"][0]["pages"], 1);
    assert_eq!(ok(&mut again, "chess_cache_status", json!({ "cache": "reading", "doc": doc }))["entries"], 1);
    // Without cache: nothing taken or kept.
    let plain = ok(&mut again, "chess_document", json!({ "doc": doc }));
    assert!(plain["cache"].is_null(), "{plain:#}");
    // Confined to the root, as every written path is.
    for tool in ["chess_document", "chess_cache_clear"] {
        let outside = base.join("outside").join("reading").to_string_lossy().into_owned();
        match again.call(tool, &json!({ "doc": doc, "cache": outside })) {
            Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{tool}: {m}"),
            other => panic!("{tool} accepted a folder outside the root: {other:?}"),
        }
    }
    let cleared = ok(&mut again, "chess_cache_clear", json!({ "cache": "reading" }));
    assert_eq!((cleared["books"].as_u64(), cleared["files"].as_u64()), (Some(1), Some(2)), "{cleared:#}");
    assert_eq!(ok(&mut again, "chess_cache_status", json!({ "cache": "reading" }))["entries"], 0);
    assert_eq!(std::fs::read_dir(base.join("outside")).unwrap().count(), 0, "nothing was written outside");
    // With the app's folder outside the root, the status says so and clearing is refused.
    let app = base.join("app-data");
    let mut confined = Automation::new().with_chess_data(Some(app.clone()), None).with_root(&root).unwrap();
    let status = ok(&mut confined, "chess_cache_status", json!({}));
    assert_eq!(status["outside_root"], true, "{status:#}");
    assert!(confined.call("chess_cache_clear", &json!({})).is_err());
    assert!(!app.exists(), "the app's folder was not made");
    let _ = std::fs::remove_dir_all(base);
}

/// Pages each with an `Exercise n` caption in Helvetica over a Merida board and, when it has one,
/// its solution under it.
fn exercise_pages(pages: &[(&str, [&str; 8], Option<&str>)]) -> Vec<u8> {
    let widths = vec!["1000"; 95].join(" ");
    let n = pages.len();
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 5 + 2 * i)).collect();
    let mut objs: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Kids [{}] /Count {n} /MediaBox [0 0 600 800] >>", kids.join(" ")).into_bytes(),
        format!("<< /Type /Font /Subtype /Type1 /BaseFont /ChessMerida /FirstChar 32 /LastChar 126 /Widths [{widths}] >>").into_bytes(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
    ];
    for (i, (caption, board, solution)) in pages.iter().enumerate() {
        let mut c = format!("BT /F2 11 Tf 60 755 Td ({caption}) Tj ET\nBT /F1 20 Tf 60 724 Td ");
        for (k, line) in board.iter().enumerate() {
            if k > 0 {
                c.push_str("0 -20 Td ");
            }
            c.push_str(&format!("({line}) Tj "));
        }
        c.push_str("ET\n");
        if let Some(moves) = solution {
            c.push_str(&format!("BT /F2 11 Tf 60 540 Td ({moves}) Tj ET\n"));
        }
        objs.push(
            format!("<< /Type /Page /Parent 2 0 R /Contents {} 0 R /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> >>", 6 + 2 * i).into_bytes(),
        );
        objs.push(format!("<< /Length {} >>\nstream\n{c}\nendstream", c.len()).into_bytes());
    }
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    out
}

/// Plan A9-N10 (A8-05, decision D20): `chess_export_exercises` writes the book's numbered exercises
/// whose solution was read as a standard problem PGN — `SetUp`/`FEN` of the diagram, the solution
/// as the main line, the statement before the first move — and says which numbered diagram it
/// left out and why.
#[test]
fn chess_export_exercises_writes_a_problem_pgn() {
    let (base, root) = workdir("exercises");
    let board = |rank7: &'static str| {
        let mut b = MERIDA_START;
        b[1] = rank7;
        b
    };
    let pages = [
        ("Exercise 1", board("OoOoOoO "), Some("1.e4 e5 2.Nf3 Nc6")),
        ("Exercise 2", board("+oOoOoOo"), Some("1.d4 d5 2.c4")),
        ("Exercise 3", board("O OoOoOo"), Some("1.c4 c5")),
        ("Exercise 4", board("OoOoOo+o"), None),
    ];
    std::fs::write(root.join("exercises.pdf"), exercise_pages(&pages)).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "exercises.pdf" }))["doc"].as_u64().unwrap();
    let made = ok(&mut a, "chess_export_exercises", json!({ "doc": doc, "lang": "en", "out": "exercises.pgn", "title": "Openings" }));
    let numbers: Vec<u64> = made["exercises"].as_array().unwrap().iter().filter_map(|e| e["number"].as_u64()).collect();
    assert_eq!(numbers, [1, 2, 3], "{made:#}");
    assert_eq!(made["exercises_left_out"], json!([{ "page": 4, "diagram": 1, "number": 4, "reason": "no_solution" }]), "{made:#}");
    let pgn = std::fs::read_to_string(root.join("exercises.pgn")).unwrap();
    let games: Vec<&str> = pgn.split("\n\n[Event").collect();
    assert_eq!(games.len(), 3, "{pgn}");
    for (game, (number, first)) in games.iter().zip([(1, "1. e4 e5 2. Nf3 Nc6"), (2, "1. d4 d5 2. c4"), (3, "1. c4 c5")]) {
        assert!(game.contains("[SetUp \"1\"]") && game.contains("[FEN \"r"), "{game}");
        assert!(game.contains(&format!("[Round \"{number}\"]")) && game.contains("Openings\"]"), "{game}");
        assert!(game.contains(&format!("{{White to move (№ {number}). Page {number}")), "{game}");
        assert!(game.contains(first), "{game}");
    }
    match a.call("chess_export_exercises", &json!({ "doc": doc, "out": "../outside/x.pgn" })) {
        Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{m}"),
        other => panic!("accepted a path outside the root: {other:?}"),
    }
    assert_eq!(std::fs::read_dir(base.join("outside")).unwrap().count(), 0, "nothing was written outside");
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-N10c (decision D20, the D18 session): with `dialect: chessbase`, `chess_export_exercises`
/// opens each statement with ChessBase's training question — the book's language as ChessBase's
/// tab, the question, two empty fields, the first move as its squares, empty feedback and 10 — and
/// lists the exercises whose first move castles or promotes, written without it; the standard
/// dialect writes none and says null. The path stays confined to the root.
#[test]
fn chess_export_exercises_writes_chessbases_training_question() {
    let (base, root) = workdir("exercises-tqu");
    let rows: Vec<Vec<String>> = ["6k1/5ppp/8/8/8/8/8/3R2K1", "4k3/8/8/8/8/8/8/4K2R", "8/P7/8/8/8/8/7k/4K3"].into_iter().map(merida_rows).collect();
    let board = |i: usize| -> [&str; 8] { std::array::from_fn(|r| rows[i][r].as_str()) };
    let pages = [("Exercise 1", board(0), Some("1.Rd8#")), ("Exercise 2", board(1), Some("1.O-O")), ("Exercise 3", board(2), Some("1.a8=Q"))];
    std::fs::write(root.join("exercises.pdf"), exercise_pages(&pages)).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "exercises.pdf" }))["doc"].as_u64().unwrap();
    let args = |dialect: &str, out: &str| json!({ "doc": doc, "lang": "en", "text_lang": "pt", "out": out, "title": "Mates", "dialect": dialect });
    let made = ok(&mut a, "chess_export_exercises", args("chessbase", "cb.pgn"));
    let numbers: Vec<u64> = made["exercises"].as_array().unwrap().iter().filter_map(|e| e["number"].as_u64()).collect();
    assert_eq!(numbers, [1, 2, 3], "{made:#}");
    assert_eq!(
        made["training_left_out"],
        json!([{ "page": 2, "diagram": 1, "number": 2, "reason": "castling" }, { "page": 3, "diagram": 1, "number": 3, "reason": "promotion" }]),
        "{made:#}"
    );
    let pgn = std::fs::read_to_string(root.join("cb.pgn")).unwrap();
    println!("CB-EXERCISES-BEGIN\n{pgn}CB-EXERCISES-END");
    let games: Vec<&str> = pgn.split("\n\n[Event").collect();
    assert_eq!(games.len(), 3, "{pgn}");
    assert!(games[0].contains("\n{[%tqu \"Pt\",\"Brancas jogam (№ 1).\",\"\",\"\",\"d1d8\",\"\",10] Pág. 1"), "{pgn}");
    assert!(games[0].split_whitespace().collect::<Vec<_>>().join(" ").contains("1. Rd8#"), "{pgn}");
    assert!(!games[1].contains("%tqu") && games[1].contains("{Brancas jogam (№ 2).") && games[1].contains("1. O-O"), "{pgn}");
    assert!(!games[2].contains("%tqu") && games[2].contains("{Brancas jogam (№ 3).") && games[2].contains("1. a8=Q"), "{pgn}");
    let standard = ok(&mut a, "chess_export_exercises", args("standard", "standard.pgn"));
    assert_eq!(standard["training_left_out"], Value::Null, "{standard:#}");
    let plain = std::fs::read_to_string(root.join("standard.pgn")).unwrap();
    assert!(!plain.contains("%tqu") && plain.contains("{Brancas jogam (№ 1). Pág. 1"), "{plain}");
    match a.call("chess_export_exercises", &args("chessbase", "../outside/x.pgn")) {
        Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{m}"),
        other => panic!("accepted a path outside the root: {other:?}"),
    }
    assert_eq!(std::fs::read_dir(base.join("outside")).unwrap().count(), 0, "nothing was written outside");
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-N12a (A8-14, decision D30): `chess_export_worksheet` writes the book's exercises as a
/// new PDF — four diagrams a page, each captioned, the solutions at the end, the numbered diagram
/// whose solution was not read among them with "solution not read" — that opens without repair,
/// and never over the book or outside the root.
#[test]
fn chess_export_worksheet_writes_the_exercises_as_a_new_pdf() {
    let (base, root) = workdir("worksheet");
    let board = |rank7: &'static str| {
        let mut b = MERIDA_START;
        b[1] = rank7;
        b
    };
    let pages = [
        ("Exercise 1", board("OoOoOoO "), Some("1.e4 e5 2.Nf3 Nc6")),
        ("Exercise 2", board("+oOoOoOo"), Some("1.d4 d5 2.c4")),
        ("Exercise 3", board("O OoOoOo"), Some("1.c4 c5")),
        ("Exercise 4", board("OoOoOo+o"), None),
    ];
    std::fs::write(root.join("exercises.pdf"), exercise_pages(&pages)).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "exercises.pdf" }))["doc"].as_u64().unwrap();
    let made = ok(
        &mut a,
        "chess_export_worksheet",
        json!({ "doc": doc, "lang": "en", "out": "sheet.pdf", "per_page": 4, "solutions": true, "title": "Openings" }),
    );
    assert_eq!((made["pages"].as_u64(), made["diagram_pages"].as_u64(), made["key_pages"].as_u64()), (Some(2), Some(1), Some(1)), "{made:#}");
    let numbers: Vec<u64> = made["exercises"].as_array().unwrap().iter().filter_map(|e| e["number"].as_u64()).collect();
    assert_eq!(numbers, [1, 2, 3, 4], "{made:#}");
    assert_eq!(made["exercises"][3]["solution"], Value::Null, "{made:#}");
    // The sheet opens without a repair note, and its text holds the captions and the key.
    let sheet = ok(&mut a, "doc_open", json!({ "path": "sheet.pdf" }));
    let id = sheet["doc"].as_u64().unwrap();
    assert_eq!(sheet["pages"], 2, "{sheet:#}");
    assert!(sheet.get("repairs").is_none_or(|r| r.as_array().is_none_or(Vec::is_empty)), "{sheet:#}");
    let text = ok(&mut a, "text_extract", json!({ "doc": id }));
    let all = text.to_string();
    for k in 1..=4 {
        assert!(all.contains(&format!("Nº {k} · p. {k} · White to move")), "caption {k}: {all}");
    }
    assert!(all.contains("Nº 1 · p. 1: 1.e4 e5 2.Nf3 Nc6") && all.contains("Nº 4 · p. 4: solution not read"), "{all}");
    // Plan A9-N12a2: the book's language as the user says it (text_lang, which the sheet ignored):
    // the captions' and the key's.
    let pt = ok(&mut a, "chess_export_worksheet", json!({ "doc": doc, "lang": "en", "out": "sheet-pt.pdf", "text_lang": "pt-BR" }));
    assert_eq!(pt["exercises"][0]["caption"], "Nº 1 · p. 1 · Brancas jogam", "{pt:#}");
    let e = a.call("chess_export_worksheet", &json!({ "doc": doc, "out": "x.pdf", "text_lang": "" })).unwrap_err();
    assert!(e.to_string().contains("text_lang"), "{e}");
    // Never over the open book, never outside the root.
    match a.call("chess_export_worksheet", &json!({ "doc": doc, "out": "exercises.pdf" })) {
        Err(ToolError::Failed(m) | ToolError::InvalidArgs(m)) => assert!(m.contains("open"), "{m}"),
        other => panic!("wrote over the open book: {other:?}"),
    }
    match a.call("chess_export_worksheet", &json!({ "doc": doc, "out": "../outside/sheet.pdf" })) {
        Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{m}"),
        other => panic!("accepted a path outside the root: {other:?}"),
    }
    let e = a.call("chess_export_worksheet", &json!({ "doc": doc, "out": "x.pdf", "per_page": 5 })).unwrap_err();
    assert!(e.to_string().contains("per_page"), "{e}");
    assert_eq!(std::fs::read_dir(base.join("outside")).unwrap().count(), 0, "nothing was written outside");
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-N12a's check with the user's piece model (`PDFCRAFT_CHESS_TEST_MODELS`; skipped
/// without one): the sheet's boards, drawn with a shipped piece set, read back as the exercises'
/// positions.
#[test]
fn the_worksheet_reads_back_with_the_piece_model() {
    let Some(models) = pdfcraft_engine::chess::pdfcraft_chessvision::models::test_models().unwrap() else {
        eprintln!("skipped: set PDFCRAFT_CHESS_TEST_MODELS to the folder of the chess models");
        return;
    };
    let (base, root) = workdir("worksheet-model");
    let board = |rank7: &'static str| {
        let mut b = MERIDA_START;
        b[1] = rank7;
        b
    };
    let pages = [
        ("Exercise 1", board("OoOoOoO "), Some("1.e4 e5")),
        ("Exercise 2", board("+oOoOoOo"), Some("1.d4 d5")),
        ("Exercise 3", board("O OoOoOo"), Some("1.c4 c5")),
    ];
    std::fs::write(root.join("exercises.pdf"), exercise_pages(&pages)).unwrap();
    let mut a = Automation::new();
    let path = |p: &Path| p.to_string_lossy().into_owned();
    let doc = ok(&mut a, "doc_open", json!({ "path": path(&root.join("exercises.pdf")) }))["doc"].as_u64().unwrap();
    let made = ok(&mut a, "chess_export_worksheet", json!({ "doc": doc, "lang": "en", "out": path(&root.join("sheet.pdf")), "pieces": "chessnut" }));
    let fens: Vec<String> = made["exercises"].as_array().unwrap().iter().map(|e| e["caption"].as_str().unwrap().to_owned()).collect();
    assert_eq!(fens.len(), 3, "{made:#}");
    let sheet = ok(&mut a, "doc_open", json!({ "path": path(&root.join("sheet.pdf")) }))["doc"].as_u64().unwrap();
    let read = ok(&mut a, "chess_read", json!({ "doc": sheet, "pages": [1], "models_dir": path(&models) }));
    let placements: Vec<String> = read["pages"][0]["readings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["fen"].as_str().map(|f| f.split(' ').next().unwrap_or_default().to_owned()))
        .collect();
    let original = ok(&mut a, "chess_read", json!({ "doc": doc }));
    let expected: Vec<String> = original["pages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["readings"][0]["fen"].as_str().map(|f| f.split(' ').next().unwrap_or_default().to_owned()))
        .collect();
    eprintln!("read back {placements:?}, the book's {expected:?}");
    // The sheet fills its grid row by row; the reader takes a page of two columns column by
    // column: the same positions, in its order.
    let (mut placements, mut expected) = (placements, expected);
    placements.sort();
    expected.sort();
    assert_eq!(placements, expected, "{read:#}");
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-N10b (A8-05): `chess_export_anki` writes the same exercises as Anki's cards — a text
/// file in the form Anki's manual gives (its headers, a tab between front and back, HTML on) and
/// a picture per card in a folder beside it — named and drawn the same on every run, and says
/// which numbered diagram it left out.
#[test]
fn chess_export_anki_writes_cards_and_their_pictures_the_same_on_every_run() {
    let (base, root) = workdir("anki");
    let board = |rank7: &'static str| {
        let mut b = MERIDA_START;
        b[1] = rank7;
        b
    };
    let pages = [
        ("Exercise 1", board("OoOoOoO "), Some("1.e4 e5 2.Nf3 Nc6")),
        ("Exercise 2", board("+oOoOoOo"), Some("1.d4 d5 2.c4")),
        ("Exercise 3", board("O OoOoOo"), Some("1.c4 c5")),
        ("Exercise 4", board("OoOoOo+o"), None),
    ];
    std::fs::write(root.join("exercises.pdf"), exercise_pages(&pages)).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "exercises.pdf" }))["doc"].as_u64().unwrap();
    let args = json!({ "doc": doc, "lang": "en", "out": "exercises.txt", "title": "Openings: Vol. 1", "diagram_px": 64 });
    let made = ok(&mut a, "chess_export_anki", args.clone());
    let numbers: Vec<u64> = made["exercises"].as_array().unwrap().iter().filter_map(|e| e["number"].as_u64()).collect();
    assert_eq!(numbers, [1, 2, 3], "{made:#}");
    assert_eq!(made["exercises_left_out"], json!([{ "page": 4, "diagram": 1, "number": 4, "reason": "no_solution" }]), "{made:#}");
    assert_eq!((made["image_dir"].as_str(), made["diagrams_drawn"].as_u64()), (Some("exercises_diagrams"), Some(3)), "{made:#}");
    let tsv = std::fs::read_to_string(root.join("exercises.txt")).unwrap();
    let lines: Vec<&str> = tsv.lines().collect();
    assert_eq!(lines.get(..3), Some(["#separator:tab", "#html:true", "#tags:openings-vol-1"].as_slice()), "{tsv}");
    assert_eq!(lines.len(), 6, "{tsv}");
    let folder = root.join("exercises_diagrams");
    let mut pictures = Vec::new();
    for (line, (n, back)) in lines.iter().skip(3).zip([(1, "1.e4 e5 2.Nf3 Nc6"), (2, "1.d4 d5 2.c4"), (3, "1.c4 c5")]) {
        let name = format!("openings-vol-1-p{n:04}-1.png");
        let front = format!(r#"<img src="{name}"><br>White to move (№ {n}). Page {n}"#);
        let fields: Vec<&str> = line.split('\t').collect();
        assert_eq!(fields.len(), 2, "{line}");
        assert!(fields.first().is_some_and(|f| f.starts_with(&front)), "{line}");
        assert_eq!(fields.get(1), Some(&back), "{line}");
        let png = std::fs::read(folder.join(&name)).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "{name} is a PNG");
        assert_eq!(png.get(16..24), Some([0, 0, 0, 64, 0, 0, 0, 64].as_slice()), "{name}: diagram_px square");
        pictures.push(png);
    }
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 3, "a picture per card, nothing else");
    // Again: the same file, the same names, the same pictures (Anki updates the cards).
    ok(&mut a, "chess_export_anki", args);
    assert_eq!(std::fs::read_to_string(root.join("exercises.txt")).unwrap(), tsv);
    for (n, png) in (1..).zip(&pictures) {
        assert_eq!(&std::fs::read(folder.join(format!("openings-vol-1-p{n:04}-1.png"))).unwrap(), png);
    }
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 3);
    match a.call("chess_export_anki", &json!({ "doc": doc, "out": "../outside/x.txt" })) {
        Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{m}"),
        other => panic!("accepted a path outside the root: {other:?}"),
    }
    assert_eq!(std::fs::read_dir(base.join("outside")).unwrap().count(), 0, "nothing was written outside");
    let _ = std::fs::remove_dir_all(base);
}

/// A book's cipher table with one settled symbol, as `cipher_out` writes one.
const ONE_SYMBOL: &str = r#"{"entries":{"W":{"evidence":{"Q":{"legality":6,"glyph":0}},"examples":[]}}}"#;

/// Plan A9-G3c, V4b: the cipher a reading ends with is kept for the document in `cipher_store`
/// when asked (`keep_cipher`), and a reading in another process starts from it, unless
/// `cipher_kept` is false; an encrypted document's only with `allow_encrypted`, one that does not
/// allow copying never; `cipher_store` is confined to the root.
#[test]
fn the_cipher_kept_for_a_book_is_where_its_next_reading_starts() {
    let (base, root) = workdir("cipher-kept");
    std::fs::write(root.join("seed.json"), ONE_SYMBOL).unwrap();
    let (mut a, doc) = opened(&root);
    let fresh = ok(&mut a, "chess_document", json!({ "doc": doc, "cipher_store": "ciphers" }));
    assert_eq!((fresh["cipher"]["rows"].as_u64(), fresh["cipher"]["kept"].is_null()), (Some(0), true), "{:#}", fresh["cipher"]);
    let kept = ok(&mut a, "chess_document", json!({ "doc": doc, "cipher_in": "seed.json", "keep_cipher": true, "cipher_store": "ciphers" }));
    assert_eq!(kept["cipher"]["rows"], 1);
    assert!(kept["cipher"]["kept"].as_str().is_some_and(|f| f.starts_with("ciphers") && f.ends_with(".cipher.json")), "{:#}", kept["cipher"]);
    let (mut again, doc) = opened(&root);
    let next = ok(&mut again, "chess_export_pgn", json!({ "doc": doc, "out": "g.pgn", "cipher_store": "ciphers" }));
    assert_eq!((next["cipher"]["rows"].as_u64(), next["cipher"]["settled"].as_u64()), (Some(1), Some(1)), "started from the kept one");
    let off = ok(&mut again, "chess_document", json!({ "doc": doc, "cipher_store": "ciphers", "cipher_kept": false }));
    assert_eq!(off["cipher"]["rows"], 0);
    match again.call("chess_document", &json!({ "doc": doc, "keep_cipher": true, "cipher_store": "../outside/c" })) {
        Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{m}"),
        other => panic!("a cipher_store outside the root accepted: {other:?}"),
    }
    assert_eq!(std::fs::read_dir(base.join("outside")).unwrap().count(), 0);
    // An encrypted document: kept only with allow_encrypted; without copying, never.
    ok(&mut again, "doc_protect", json!({ "doc": doc, "open_password": "open", "permissions_password": "boss" }));
    ok(&mut again, "doc_save", json!({ "doc": doc, "path": "locked.pdf" }));
    let mut owner = Automation::new().with_root(&root).unwrap();
    let locked = ok(&mut owner, "doc_open", json!({ "path": "locked.pdf", "password": "boss" }))["doc"].as_u64().unwrap();
    let args = json!({ "doc": locked, "cipher_in": "seed.json", "keep_cipher": true, "cipher_store": "locked-ciphers" });
    match owner.call("chess_document", &args) {
        Err(ToolError::Failed(m)) => assert!(m.contains("allow_encrypted"), "{m}"),
        other => panic!("an encrypted document's cipher kept unasked: {other:?}"),
    }
    assert!(!root.join("locked-ciphers").exists(), "nothing written");
    let mut allowed = args.clone();
    allowed["allow_encrypted"] = json!(true);
    ok(&mut owner, "chess_document", allowed);
    let mut reader = Automation::new().with_root(&root).unwrap();
    let user = ok(&mut reader, "doc_open", json!({ "path": "locked.pdf", "password": "open" }))["doc"].as_u64().unwrap();
    let mut no_copy = args;
    no_copy["doc"] = json!(user);
    no_copy["allow_encrypted"] = json!(true);
    assert!(reader.call("chess_document", &no_copy).is_err(), "a document that forbids copying is not even read");
    let _ = std::fs::remove_dir_all(base);
}

/// Two games reaching the same position by two move orders (plan A9-N3).
const TRANSPOSED_PGN: &str =
    "[Event \"Open\"]\n[White \"Open\"]\n\n1.e4 e5 2.Nf3 Nc6 3.Bb5 a6 *\n\n[Event \"Reti\"]\n[White \"Reti\"]\n\n1.Nf3 Nc6 2.e4 e5 3.Bc4 *\n";

/// Plan A9-N3: `chess_position_find` looks only in what is read. With nothing read it says so
/// and reads nothing; with the book's PGN, the position two move orders reach is found twice and
/// the transposition counted; a diagram read in the session, and one kept on disk by another
/// session, is found by its page; the paths are confined to the root.
#[test]
fn chess_position_find_looks_only_in_what_is_read() {
    let (base, root) = workdir("position-find");
    std::fs::write(root.join("book.pgn"), TRANSPOSED_PGN).unwrap();
    std::fs::write(base.join("outside").join("book.pgn"), TRANSPOSED_PGN).unwrap();
    let (mut a, doc) = opened(&root);
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    let four = json!(["e4", "e5", "Nf3", "Nc6"]);
    // Nothing read: said, and no page is scanned for it.
    let none = ok(&mut a, "chess_position_find", json!({ "doc": doc, "moves": four, "cache": "reading" }));
    assert_eq!((none["read"]["nothing"].as_bool(), none["occurrences"].as_u64()), (Some(true), Some(0)), "{none:#}");
    assert!(none["why"].as_str().unwrap().contains("nothing of the book is read"), "{none:#}");
    assert_eq!(none["read"]["pages_read"], 0);
    assert_eq!(none["read"]["pages"], 1);
    assert_eq!(a.session().chess_scanned(), 0, "no page was read for it");
    // The book's PGN: twice, by two orders.
    let pgn = ok(&mut a, "chess_position_find", json!({ "doc": doc, "moves": four, "reference_pgn": "book.pgn" }));
    assert_eq!((pgn["occurrences"].as_u64(), pgn["read"]["nothing"].as_bool()), (Some(2), Some(false)), "{pgn:#}");
    let p = &pgn["pgn"];
    assert_eq!((p["total"].as_u64(), p["lines"].as_u64(), p["transpositions"].as_u64()), (Some(2), Some(2), Some(1)), "{pgn:#}");
    let found = p["found"].as_array().unwrap();
    assert_eq!((found[0]["game"].as_u64(), found[0]["move"].as_str(), found[0]["transposition"].as_bool()), (Some(1), Some("2...Nc6"), Some(false)));
    assert_eq!((found[1]["game"].as_u64(), found[1]["move"].as_str(), found[1]["transposition"].as_bool()), (Some(2), Some("2...e5"), Some(true)));
    assert_eq!(found[1]["name"], "Reti");
    assert!(found.iter().all(|f| f["main_line"] == true));
    // The same, given as a FEN; and a position the book does not reach.
    let fen = "r1bqkbnr/pppp1ppp/2n5/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 2 3";
    assert_eq!(ok(&mut a, "chess_position_find", json!({ "doc": doc, "fen": fen, "reference_pgn": "book.pgn" }))["occurrences"], 2);
    let elsewhere = ok(&mut a, "chess_position_find", json!({ "doc": doc, "moves": ["d4"], "reference_pgn": "book.pgn" }));
    assert_eq!((elsewhere["occurrences"].as_u64(), elsewhere["read"]["nothing"].as_bool()), (Some(0), Some(false)), "{elsewhere:#}");
    // A diagram read in this session: the font diagram, the start position (and both games' start);
    // its side to move is assumed (no caption says it), so its pieces are compared.
    ok(&mut a, "chess_read", json!({ "doc": doc, "models_dir": "models" }));
    let read = ok(&mut a, "chess_position_find", json!({ "doc": doc, "fen": start, "reference_pgn": "book.pgn" }));
    assert_eq!(read["diagrams"]["found"], json!([{ "page": 1, "index": 1, "side_assumed": true, "from_disk": false }]), "{read:#}");
    assert_eq!((read["read"]["pages_read"].as_u64(), read["occurrences"].as_u64()), (Some(1), Some(3)), "{read:#}");
    // Kept on disk by a session that reads the page (this one answers from its own cache, and
    // keeps nothing), found by another that read nothing.
    let (mut keeper, kept_doc) = opened(&root);
    let kept = ok(&mut keeper, "chess_document", json!({ "doc": kept_doc, "models_dir": "models", "cache": "reading" }));
    assert_eq!(kept["cache"]["kept"], 1, "{kept:#}");
    let (mut again, doc) = opened(&root);
    let kept = ok(&mut again, "chess_position_find", json!({ "doc": doc, "fen": start, "models_dir": "models", "cache": "reading" }));
    assert_eq!(kept["diagrams"]["found"], json!([{ "page": 1, "index": 1, "side_assumed": true, "from_disk": true }]), "{kept:#}");
    assert_eq!((kept["read"]["from_disk"].as_u64(), kept["read"]["nothing"].as_bool()), (Some(1), Some(false)), "{kept:#}");
    assert_eq!(again.session().chess_scanned(), 0, "taken from the disk, not read");
    // Confined to the root.
    for (arg, path) in [("reference_pgn", "../outside/book.pgn"), ("cache", "../outside/reading")] {
        match again.call("chess_position_find", &json!({ "doc": doc, "fen": start, arg: path })) {
            Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{arg}: {m}"),
            other => panic!("{arg} outside the root accepted: {other:?}"),
        }
    }
    // A move that cannot be played; and no position given is the start position.
    assert!(again.call("chess_position_find", &json!({ "doc": doc, "moves": ["e4", "e4"] })).unwrap_err().to_string().contains("move 2"));
    assert_eq!(ok(&mut again, "chess_position_find", json!({ "doc": doc }))["fen"], start);
    let _ = std::fs::remove_dir_all(base);
}

// ─── Plan A9, N1: the printed move under a point ────────────────────────────────────────────

/// 600 × 800 pt pages of Helvetica text, `(content, rotate)` each: a page turned by `/Rotate`.
fn text_pages(pages: &[(&str, u32)]) -> Vec<u8> {
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 4 + 2 * i)).collect();
    let mut objs = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!("<< /Type /Pages /Kids [{}] /Count {} /MediaBox [0 0 600 800] >>", kids.join(" "), pages.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_string(),
    ];
    for (i, (content, rotate)) in pages.iter().enumerate() {
        objs.push(format!("<< /Type /Page /Parent 2 0 R /Rotate {rotate} /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> >>", 5 + 2 * i));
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

/// The box of the first `word` the text layer has on `page` (from 1), from `text_find`: points
/// from the top-left of the displayed page, the same space `chess_move_at` takes its point in.
fn word_box(a: &mut Automation, doc: u64, page: u64, word: &str) -> [f64; 4] {
    let found = ok(a, "text_find", json!({ "doc": doc, "query": word }));
    let m = found["matches"].as_array().unwrap().iter().find(|m| m["page"] == page).unwrap_or_else(|| panic!("{word} on page {page}: {found:#}"));
    let r: Vec<f64> = m["rects"][0].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    [r[0], r[1], r[2], r[3]]
}

/// Plan A9-N1: `chess_move_at` finds the printed move under a point given as page_render and
/// text_find give points (from the top-left of the displayed page), through the page's crop box
/// and rotation, with the position after it; prose, the gap between two moves and a point off the
/// page find nothing; a page turned by /Rotate maps the same.
#[test]
fn chess_move_at_finds_the_printed_move_under_a_point() {
    const GAME: &str = "BT /F1 11 Tf 60 730 Td (1.e4 e5 2.Nf3 Nc6) Tj ET\nBT /F1 11 Tf 60 700 Td (A quiet line of prose.) Tj ET\n";
    let (base, root) = workdir("move-at");
    std::fs::write(root.join("game.pdf"), text_pages(&[(GAME, 0), (GAME, 90), ("", 0)])).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "game.pdf" }))["doc"].as_u64().unwrap();
    let centre = |r: [f64; 4]| [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
    for page in [1u64, 2] {
        let e5 = word_box(&mut a, doc, page, "e5");
        let [x, y] = centre(e5);
        let found = ok(&mut a, "chess_move_at", json!({ "doc": doc, "page": page, "x": x, "y": y }));
        assert_eq!((found["found"].as_bool(), found["on_page"].as_bool()), (Some(true), Some(true)), "page {page}: {found:#}");
        let m = &found["move"];
        assert_eq!(
            (m["text"].as_str(), m["san"].as_str(), m["status"].as_str(), m["opens"].as_bool()),
            (Some("e5"), Some("e5"), Some("valid"), Some(true)),
            "{found:#}"
        );
        assert!(m["fen"].as_str().unwrap().starts_with("rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w "), "{found:#}");
        assert_eq!(m["game"], 1);
        // The point in user space is inside the move's box there.
        let u: Vec<f64> = found["user"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        let r: Vec<f64> = m["rect"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert!(r[0] <= u[0] && u[0] <= r[2] && r[1] <= u[1] && u[1] <= r[3], "page {page}: {u:?} in {r:?}");
        // The move number printed before it is in its box: `1.` finds 1.e4.
        let one = word_box(&mut a, doc, page, "1.e4");
        let [x, y] = centre([one[0], one[1], one[0] + 2.0, one[3]]);
        let first = ok(&mut a, "chess_move_at", json!({ "doc": doc, "page": page, "x": x, "y": y }));
        assert_eq!((first["move"]["text"].as_str(), first["move"]["number"].as_str()), (Some("e4"), Some("1.")), "{first:#}");
        // Prose and the gap between e4 and e5.
        let [x, y] = centre(word_box(&mut a, doc, page, "quiet"));
        let prose = ok(&mut a, "chess_move_at", json!({ "doc": doc, "page": page, "x": x, "y": y }));
        assert_eq!((prose["found"].as_bool(), prose["move"].is_null()), (Some(false), true), "{prose:#}");
        assert!(prose["read"]["moves"].as_u64().unwrap() >= 4, "{prose:#}");
        let gap = if page == 1 { [e5[0] - 1.5, (e5[1] + e5[3]) / 2.0] } else { [(e5[0] + e5[2]) / 2.0, e5[1] - 1.5] };
        let between = ok(&mut a, "chess_move_at", json!({ "doc": doc, "page": page, "x": gap[0], "y": gap[1] }));
        assert_eq!(between["found"], false, "page {page}, between e4 and e5: {between:#}");
    }
    // Off the page (negative points), and a page with nothing read on it: nothing, no error.
    let off = ok(&mut a, "chess_move_at", json!({ "doc": doc, "page": 1, "x": -5.0, "y": -5.0 }));
    assert_eq!((off["found"].as_bool(), off["on_page"].as_bool()), (Some(false), Some(false)), "{off:#}");
    let blank = ok(&mut a, "chess_move_at", json!({ "doc": doc, "page": 3, "x": 100.0, "y": 100.0 }));
    assert_eq!((blank["found"].as_bool(), blank["read"]["moves"].as_u64()), (Some(false), Some(0)), "{blank:#}");
    assert_eq!(ok(&mut a, "doc_list", json!({}))["documents"][0]["dirty"], false, "reading is read-only");
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-N1: what `chess_move_at` refuses, with what is allowed, and never a panic: a page out
/// of range, a point that is not a finite number (JSON has no NaN or infinity; past `f32` it is
/// one), a coordinate of another type, an unknown document, an `ocr` it does not know.
#[test]
fn chess_move_at_refuses_what_is_not_a_point_of_a_page() {
    let (base, root) = workdir("move-at-refused");
    let (mut a, doc) = opened(&root);
    let refused = |a: &mut Automation, args: Value| match a.call("chess_move_at", &args) {
        Err(ToolError::InvalidArgs(m)) => m,
        other => panic!("{args} accepted: {other:?}"),
    };
    assert!(refused(&mut a, json!({ "doc": doc, "page": 0, "x": 1.0, "y": 1.0 })).contains("out of range"));
    assert!(refused(&mut a, json!({ "doc": doc, "page": 2, "x": 1.0, "y": 1.0 })).contains("out of range"));
    assert!(refused(&mut a, json!({ "doc": doc, "page": i64::MIN, "x": 1.0, "y": 1.0 })).contains("out of range"));
    for (x, y) in
        [(json!(1e300), json!(1.0)), (json!(1.0), json!(-1e39)), (json!("12"), json!(1.0)), (json!(1.0), json!([1.0])), (Value::Null, json!(1.0))]
    {
        let m = refused(&mut a, json!({ "doc": doc, "page": 1, "x": x, "y": y }));
        assert!(m.starts_with("x ") || m.starts_with("y ") || m.contains("missing argument"), "{x}, {y}: {m}");
    }
    assert!(refused(&mut a, json!({ "doc": doc, "page": 1, "x": 1.0, "y": 1.0, "ocr": "maybe" })).contains("\"auto\", \"off\" or \"all\""));
    assert!(a.call("chess_move_at", &json!({ "doc": 999, "page": 1, "x": 1.0, "y": 1.0 })).is_err(), "an unknown document");
    let _ = std::fs::remove_dir_all(base);
}

// ─── Plan A9, N17a: the book says × the engine says ──────────────────────────────────────────

/// `placement` (a FEN's first field) in the Chess Merida layout of [`MERIDA_START`].
fn merida_rows(placement: &str) -> Vec<String> {
    placement
        .split('/')
        .enumerate()
        .map(|(r, row)| {
            let mut out = String::new();
            for c in row.chars() {
                let n = c.to_digit(10).unwrap_or(0);
                for _ in 0..n.max(u32::from(n == 0)) {
                    let light = (out.chars().count() + 1 + (8 - r)) % 2 == 1;
                    let glyph = if n > 0 {
                        if light { ' ' } else { '+' }
                    } else {
                        let white = "PNBRQK".find(c).map(|i| ['p', 'n', 'b', 'r', 'q', 'k'][i]);
                        let black = "pnbrqk".find(c).map(|i| ['o', 'm', 'v', 't', 'w', 'l'][i]);
                        let g = white.or(black).unwrap();
                        if light { g } else { g.to_ascii_uppercase() }
                    };
                    out.push(glyph);
                }
            }
            out
        })
        .collect()
}

/// A book of two pages, 600 × 800 pt, F1 Chess Merida and F2 Helvetica: a heading on the first;
/// on the second the lines `moves` at the top, then a diagram of each of `diagrams` (placement,
/// caption), one under the other, its caption under it.
fn review_pdf(moves: &[&str], diagrams: &[(&str, &str)]) -> Vec<u8> {
    let mut second = String::new();
    for (i, line) in moves.iter().enumerate() {
        second.push_str(&format!("BT /F2 10 Tf 50 {} Td ({line}) Tj ET\n", 760 - 15 * i));
    }
    for (k, (placement, caption)) in diagrams.iter().enumerate() {
        let top = 150 + 270 * k;
        second.push_str(&format!("BT /F1 20 Tf 50 {} Td ", 800 - top - 16));
        for (i, row) in merida_rows(placement).iter().enumerate() {
            if i > 0 {
                second.push_str("0 -20 Td ");
            }
            second.push_str(&format!("({row}) Tj "));
        }
        second.push_str("ET\n");
        second.push_str(&format!("BT /F2 10 Tf 50 {} Td ({caption}) Tj ET\n", 800 - top - 174));
    }
    let contents = ["BT /F2 14 Tf 60 700 Td (Chapter 1) Tj ET\n".to_owned(), second];
    let widths = vec!["1000"; 95].join(" ");
    let mut objs: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /MediaBox [0 0 600 800] >>".into(),
        "<< /Type /Page /Parent 2 0 R /Contents 5 0 R /Resources << /Font << /F1 7 0 R /F2 8 0 R >> >> >>".into(),
        "<< /Type /Page /Parent 2 0 R /Contents 6 0 R /Resources << /Font << /F1 7 0 R /F2 8 0 R >> >> >>".into(),
    ];
    objs.extend(contents.iter().map(|c| format!("<< /Length {} >>\nstream\n{c}\nendstream", c.len())));
    objs.push(format!("<< /Type /Font /Subtype /Type1 /BaseFont /ChessMerida /FirstChar 32 /LastChar 126 /Widths [{widths}] >>"));
    objs.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into());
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

/// The 12 moves before the card's `12.Nf3!`.
const BEFORE_NF3: [&str; 22] = [
    "d4", "d5", "c4", "e6", "Nc3", "Nf6", "Bg5", "Be7", "e3", "O-O", "Rc1", "h6", "Bh4", "b6", "cxd5", "exd5", "Bd3", "Bb7", "Qc2", "c5", "Bf5",
    "Nc6",
];

/// The position key (FEN's first four fields) after `sans` from the start.
fn key_after(sans: &[&str]) -> String {
    use pdfcraft_engine::chess::pdfcraft_chess::game::Game;
    let mut g = Game::standard();
    for s in sans {
        g.play_san(s).unwrap();
    }
    g.fen().split(' ').take(4).collect::<Vec<_>>().join(" ")
}

/// The card's check (plan A9-N17a): in a book with `12.Nf3!` on its second page, an evaluation kept
/// that loses two pawns to the engine's move is one divergence, on that page; the "#2" with no mate
/// (plan A9-N4) is in the same list from the solver, and "White to play and win" with −3 kept is
/// contradicted. The limits are the caller's, the store stays inside the root, `chess_errata` with
/// the store lists the refuted `!`, and the PGN export gives the move the engine's comment.
#[test]
fn chess_engine_review_lists_where_the_book_and_the_computation_disagree() {
    let (base, root) = workdir("engine-review");
    let moves = ["1.d4 d5 2.c4 e6 3.Nc3 Nf6 4.Bg5 Be7 5.e3 O-O 6.Rc1 h6", "7.Bh4 b6 8.cxd5 exd5 9.Bd3 Bb7 10.Qc2 c5 11.Bf5 Nc6 12.Nf3! Qd7"];
    let rook = "4k3/8/8/8/8/8/8/R4K2";
    let pdf = review_pdf(&moves, &[(rook, "White to play and win"), ("8/8/8/4k3/8/8/8/K6R", "White to play. Mate in 2")]);
    std::fs::write(root.join("book.pdf"), pdf).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let doc = ok(&mut a, "doc_open", json!({ "path": "book.pdf" }))["doc"].as_u64().unwrap();
    let store = ".pdfcraft/chess-evals";
    // Nothing kept: the solver's word only, and the signs not judged for want of evaluations.
    let bare = ok(&mut a, "chess_engine_review", json!({ "doc": doc, "lang": "en", "evals_store": store }));
    assert_eq!(bare["findings"]["no_mate"], 1, "{bare:#}");
    assert_eq!(bare["not_judged"]["no_eval"], 2, "the ! and the goal: {bare:#}");
    // The evaluations as the app keeps them.
    let file = root.join(store).join(bare["evals"]["file"].as_str().unwrap());
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let mut with_nf3 = BEFORE_NF3.to_vec();
    with_nf3.push("Nf3");
    let mut evals = serde_json::Map::new();
    evals.insert(key_after(&BEFORE_NF3), json!({ "depth": 20, "cp": 50, "pv": ["a2a3"], "engine": "Stockfish 17", "at": 10 }));
    evals.insert(key_after(&with_nf3), json!({ "depth": 20, "cp": -150, "pv": ["d8d7"], "engine": "Stockfish 17", "at": 10 }));
    evals.insert(format!("{rook} w - -"), json!({ "depth": 20, "cp": -300, "pv": ["a1a8"], "engine": "Stockfish 17", "at": 10 }));
    let kept = json!({ "format": "pdfcraft-chess-evals", "version": 1, "doc": { "pages": 2 }, "evals": evals });
    std::fs::write(&file, serde_json::to_vec(&kept).unwrap()).unwrap();

    let r = ok(&mut a, "chess_engine_review", json!({ "doc": doc, "lang": "en", "evals_store": store }));
    let found: Vec<(u64, &str, &str)> = r["divergences"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| (d["page"].as_u64().unwrap(), d["finding"].as_str().unwrap(), d["source"].as_str().unwrap()))
        .collect();
    assert_eq!(found, [(2, "refuted", "engine"), (2, "goal_contradicted", "engine"), (2, "no_mate", "solver")], "{r:#}");
    let nf3 = &r["divergences"][0];
    assert_eq!((nf3["printed"].as_str(), nf3["nag"].as_u64(), nf3["loss"].as_i64()), (Some("12.Nf3!"), Some(1), Some(200)), "{nf3:#}");
    assert_eq!((&nf3["eval"], &nf3["best"]), (&json!({ "cp": -150 }), &json!({ "move": "12.a3", "eval": { "cp": 50 } })), "{nf3:#}");
    assert_eq!((nf3["depth"].as_u64(), nf3["engine"].as_str()), (Some(20), Some("Stockfish 17")));
    assert_eq!(r["divergences"][1]["found"], json!({ "band": "black_wins", "sign": "−+" }), "{r:#}");
    assert_eq!((r["count"].as_u64(), r["judged"].as_u64(), &r["not_judged"]), (Some(3), Some(3), &json!({ "no_eval": 0, "shallow": 0 })));
    assert_eq!(r["limits"], json!({ "refuted": 150, "questioned": 30, "bands": [30, 70, 150], "min_depth": 18 }));
    // The caller's limits: a ! may lose 2.5 pawns, and depth 20 is too shallow for 25.
    let lenient = ok(&mut a, "chess_engine_review", json!({ "doc": doc, "lang": "en", "evals_store": store, "limits": { "refuted": 250 } }));
    assert_eq!(lenient["findings"]["refuted"], 0, "{lenient:#}");
    let deep = ok(&mut a, "chess_engine_review", json!({ "doc": doc, "lang": "en", "evals_store": store, "limits": { "min_depth": 25 } }));
    assert_eq!((deep["count"].as_u64(), deep["not_judged"]["shallow"].as_u64()), (Some(1), Some(2)), "{deep:#}");
    let e = a.call("chess_engine_review", &json!({ "doc": doc, "limits": { "bands": [70, 30, 150] } })).unwrap_err();
    assert!(e.to_string().contains("limits"), "{e}");
    // As CSV inside the root; the store and out stay inside it.
    let csv = ok(&mut a, "chess_engine_review", json!({ "doc": doc, "lang": "en", "evals_store": store, "out": "review.csv" }));
    assert_eq!(csv["out"], "review.csv");
    let written = std::fs::read_to_string(root.join("review.csv")).unwrap();
    assert!(written.lines().nth(1).unwrap().starts_with("2,2,move,12.Nf3!,refuted,!,"), "{written}");
    for (arg, path) in [("evals_store", "../outside/evals"), ("out", "../outside/review.csv")] {
        match a.call("chess_engine_review", &json!({ "doc": doc, arg: path })) {
            Err(ToolError::Failed(m)) => assert!(m.contains("is outside the allowed directory"), "{arg}: {m}"),
            other => panic!("{arg} outside the root accepted: {other:?}"),
        }
    }
    assert_eq!(std::fs::read_dir(base.join("outside")).unwrap().count(), 0, "nothing was written outside");

    // chess_errata with the store lists the refuted !, of its own kind, last.
    let errata = ok(&mut a, "chess_errata", json!({ "doc": doc, "lang": "en", "evals_store": store }));
    assert_eq!(errata["kinds"], json!({ "misprint": 0, "check": 0, "engine": 1 }), "{errata:#}");
    let rows: Vec<&str> = errata["text"].as_str().unwrap().lines().skip(1).collect();
    assert_eq!(rows.len(), 1, "{errata:#}");
    assert!(rows[0].starts_with("2,2,12.,12.Nf3!,refuted_sign,12.a3,"), "{rows:?}");
    assert!(rows[0].ends_with(",text,engine"), "{rows:?}");
    // Without it, as before.
    let plain = ok(&mut a, "chess_errata", json!({ "doc": doc, "lang": "en" }));
    assert_eq!((plain["rows"].as_u64(), plain.get("evals")), (Some(0), None), "{plain:#}");

    // The PGN export gives 12.Nf3 the engine's comment.
    let pgn = ok(&mut a, "chess_export_pgn", json!({ "doc": doc, "lang": "en", "out": "book.pgn", "evals_store": store }));
    assert_eq!(pgn["engine_comments"], 1, "{pgn:#}");
    // In lines of at most 79 columns, as every PGN is written.
    let text = std::fs::read_to_string(root.join("book.pgn")).unwrap().split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(text.contains("12. Nf3 $1 {Engine: \u{2212}1.50/20; 12.a3 +0.50/20 (Stockfish 17)} 12... Qd7"), "{text}");
    let plain = ok(&mut a, "chess_export_pgn", json!({ "doc": doc, "lang": "en", "out": "plain.pgn" }));
    assert_eq!(plain["engine_comments"], Value::Null);
    assert!(!std::fs::read_to_string(root.join("plain.pgn")).unwrap().contains("Engine:"));
    assert_eq!(ok(&mut a, "doc_list", json!({}))["documents"][0]["dirty"], false, "reading is read-only");
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-N15a: `chess_library_build` indexes the books of a folder inside the root (the same
/// content under two names is one book with both paths), a second call reads none again,
/// `chess_library_status` lists them and `chess_library_clear` takes out one or all; every folder
/// is confined to the root, and the app's Library outside it is said and never made.
#[test]
fn the_library_is_built_listed_and_cleared_inside_the_root() {
    let (base, root) = workdir("library");
    let books = root.join("books");
    std::fs::create_dir_all(&books).unwrap();
    std::fs::write(books.join("a.pdf"), chess_pdf()).unwrap();
    std::fs::write(books.join("b.pdf"), chess_pdf_with(&MERIDA_START, Some("1.e4 e5 2.Nf3 Nc6"))).unwrap();
    std::fs::write(books.join("copy.pdf"), chess_pdf()).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let args = json!({ "dirs": ["books"], "library": "lib", "models_dir": "models", "workers": 1 });
    let built = ok(&mut a, "chess_library_build", args.clone());
    let listed = built["books"].as_array().unwrap();
    assert_eq!(listed.len(), 2, "{built:#}");
    assert_eq!(built["read"], 2);
    assert!(listed.iter().all(|b| b["state"] == "indexed" && b["run"]["current"] == false), "{built:#}");
    let paths: Vec<Vec<String>> =
        listed.iter().map(|b| b["paths"].as_array().unwrap().iter().map(|p| p.as_str().unwrap().replace('\\', "/")).collect()).collect();
    assert_eq!(paths, [vec!["books/a.pdf".to_owned(), "books/copy.pdf".to_owned()], vec!["books/b.pdf".to_owned()]]);
    assert_eq!(built["library"], "lib");
    assert!(listed[1]["counts"]["moves"].as_u64().unwrap() >= 4, "{built:#}");
    // Again: nothing read.
    let again = ok(&mut a, "chess_library_build", args.clone());
    assert_eq!((again["read"].as_u64(), again["pages"]["scanned"].as_u64()), (Some(0), Some(0)), "{again:#}");
    let status = ok(&mut a, "chess_library_status", json!({ "library": "lib" }));
    assert_eq!((status["indexes"].as_u64(), status["states"]["indexed"].as_u64()), (Some(2), Some(2)), "{status:#}");
    assert!(status["books"].as_array().unwrap().iter().all(|b| b["index"] == true));
    // Confined: a folder, the Library or the models outside the root are refused.
    let outside = base.join("outside").to_string_lossy().into_owned();
    for (key, value) in [("dirs", json!([outside.clone()])), ("library", json!(outside.clone())), ("models_dir", json!(outside.clone()))] {
        let mut args = args.clone();
        args[key] = value;
        assert!(a.call("chess_library_build", &args).is_err(), "{key} outside the root accepted");
    }
    assert!(a.call("chess_library_clear", &json!({ "library": outside })).is_err());
    // One book cleared by its path: read again by the next build.
    let one = ok(&mut a, "chess_library_clear", json!({ "library": "lib", "book": "books/b.pdf" }));
    assert_eq!(one["indexes"], 1, "{one:#}");
    assert_eq!(ok(&mut a, "chess_library_build", args.clone())["read"], 1);
    let all = ok(&mut a, "chess_library_clear", json!({ "library": "lib" }));
    assert_eq!(all["indexes"], 2, "{all:#}");
    assert_eq!(ok(&mut a, "chess_library_status", json!({ "library": "lib" }))["indexes"], 0);
    assert_eq!(std::fs::read_dir(base.join("outside")).unwrap().count(), 0, "nothing was written outside");
    // The app's Library outside the root: said, never made, building and clearing refused.
    let app = base.join("app-data");
    let mut confined = Automation::new().with_chess_data(Some(app.clone()), None).with_root(&root).unwrap();
    assert_eq!(ok(&mut confined, "chess_library_status", json!({}))["outside_root"], true);
    assert!(confined.call("chess_library_build", &json!({ "dirs": ["books"], "models_dir": "models" })).is_err());
    assert!(confined.call("chess_library_clear", &json!({})).is_err());
    assert!(!app.exists(), "the app's folder was not made");
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-N15c (the review of #431, 2): while another build or change holds the Library (the
/// desktop app's Library panel, another PdfCraft), `chess_library_build` is refused with why, and
/// `chess_library_clear` takes nothing out and says so; once it is let go of, both work.
#[test]
fn a_library_held_by_another_build_is_said_never_written_over() {
    use pdfcraft_engine::chess::library::Library;
    let (base, root) = workdir("library-held");
    let books = root.join("books");
    std::fs::create_dir_all(&books).unwrap();
    std::fs::write(books.join("a.pdf"), chess_pdf()).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let args = json!({ "dirs": ["books"], "library": "lib", "models_dir": "models", "workers": 1 });
    assert_eq!(ok(&mut a, "chess_library_build", args.clone())["read"], 1);
    let catalog = std::fs::read(root.join("lib").join("catalog.json")).unwrap();
    let held = Library::new(root.join("lib")).lock().unwrap();
    let refused = a.call("chess_library_build", &args).expect_err("a second build refused");
    assert!(refused.to_string().contains("another build or change of this Library is running"), "{refused}");
    let cleared = ok(&mut a, "chess_library_clear", json!({ "library": "lib" }));
    assert_eq!((cleared["busy"].as_bool(), cleared["indexes"].as_u64()), (Some(true), Some(0)), "{cleared:#}");
    assert!(cleared["why"].as_str().is_some_and(|w| w.contains("wait for it to end")), "{cleared:#}");
    assert_eq!(std::fs::read(root.join("lib").join("catalog.json")).unwrap(), catalog, "the catalog as it was");
    drop(held);
    assert_eq!(ok(&mut a, "chess_library_build", args)["read"], 0, "let go of: built, nothing new to read");
    assert_eq!(ok(&mut a, "chess_library_clear", json!({ "library": "lib" }))["busy"], false);
    let _ = std::fs::remove_dir_all(base);
}

/// Plan A9-N15b: `chess_library_find` looks through every book of the Library: a position by its
/// FEN or by its moves, a SAN, a player's games; by book, with the page as it numbers it, the move
/// as numbered and the game; at most `max` listed, all counted; confined like the other tools.
#[test]
fn chess_library_find_looks_through_every_book() {
    let (base, root) = workdir("library-find");
    let books = root.join("books");
    std::fs::create_dir_all(&books).unwrap();
    std::fs::write(books.join("a.pdf"), chess_pdf_with(&MERIDA_START, Some("1.e4 e5 2.Nf3 Nc6 3.Bb5 a6"))).unwrap();
    std::fs::write(books.join("b.pdf"), chess_pdf_with(&MERIDA_START, Some("1.e4 e5 2.Nf3 Nc6 3.Bb5 Nf6"))).unwrap();
    let mut a = Automation::new().with_root(&root).unwrap();
    let built = ok(&mut a, "chess_library_build", json!({ "dirs": ["books"], "library": "lib", "models_dir": "models", "workers": 1 }));
    assert_eq!(built["read"], 2, "{built:#}");
    let fen = "r1bqkbnr/pppp1ppp/2n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 3 3";
    let by_fen = ok(&mut a, "chess_library_find", json!({ "library": "lib", "fen": fen }));
    assert_eq!((by_fen["total"].as_u64(), by_fen["indexes_read"].as_u64()), (Some(2), Some(2)), "{by_fen:#}");
    let first = &by_fen["books"][0]["found"][0];
    assert_eq!((first["page"].as_u64(), first["page_label"].as_str(), first["move"].as_str()), (Some(1), Some("1"), Some("3.Bb5")), "{by_fen:#}");
    let by_moves = ok(&mut a, "chess_library_find", json!({ "library": "lib", "moves": ["e4", "e5", "Nf3", "Nc6", "Bb5"] }));
    assert_eq!(by_moves["total"], 2);
    assert_eq!(by_moves["fen"], by_fen["fen"]);
    assert_eq!(ok(&mut a, "chess_library_find", json!({ "library": "lib", "san": "Nf6" }))["total"], 1);
    assert_eq!(ok(&mut a, "chess_library_find", json!({ "library": "lib", "san": "Bb5", "max": 1 }))["listed"], 1);
    // Nothing asked, a bad material or a move that cannot be played: refused.
    for bad in [json!({ "library": "lib" }), json!({ "library": "lib", "material": "KPR-K" }), json!({ "library": "lib", "moves": ["e5"] })] {
        assert!(a.call("chess_library_find", &bad).is_err(), "{bad}");
    }
    // Confined; the app's Library outside the root is said.
    let outside = base.join("outside").to_string_lossy().into_owned();
    assert!(a.call("chess_library_find", &json!({ "library": outside, "san": "e4" })).is_err());
    let mut confined = Automation::new().with_chess_data(Some(base.join("app-data")), None).with_root(&root).unwrap();
    assert_eq!(ok(&mut confined, "chess_library_find", json!({ "san": "e4" }))["outside_root"], true);
    let _ = std::fs::remove_dir_all(base);
}
