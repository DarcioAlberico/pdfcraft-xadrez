//! Chess ▸ Chess models… (U4): the folder the chess models are read from, chosen in the app and
//! remembered in the settings, and on the web the model files picked and installed for the
//! session. No weights are committed (decision D2): the folders here hold files that are not
//! models, so what is checked is that each is found, judged and reported.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pdfcraft_ui_egui::PdfCraftApp;

const PDF: &[u8] = b"%PDF-1.7
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 300 400] >> endobj
3 0 obj << /Type /Page /Parent 2 0 R >> endobj
trailer << /Root 1 0 R >>
%%EOF";

/// The models installed from files are the process's (the engine's `static MODELS`), seen by
/// every test of this binary: each test here takes this lock first, so none sees what another
/// installed (plan A9-Q4b: the installer's test left invalid models there while the others ran).
static MODEL_CACHE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn model_cache() -> std::sync::MutexGuard<'static, ()> {
    // A test that panicked while holding it put the models back first, or the next one does.
    MODEL_CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The app with a page open, after `settings` were restored and the given options set.
fn harness(settings: &str, options: &[(&str, &str)]) -> Harness<'static, PdfCraftApp> {
    let settings = settings.to_owned();
    let options: Vec<(String, String)> = options.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 1000.0)).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::support::inline_chess_app();
        app.restore(&settings);
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.open_bytes(&egui::Context::default(), "page.pdf", None, PDF.to_vec()).unwrap();
        for (k, v) in &options {
            app.set_option(&egui::Context::default(), k, v).unwrap();
        }
        app
    });
    h.run_steps(4);
    h
}

/// A fresh folder with a glyph model that is not one (and no description beside it).
fn models_folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pdfcraft-ui-models-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("chess-glyphs.onnx"), b"not a model").unwrap();
    dir
}

/// Click the button `label` in the scrolling Preferences: brought into view and pointed at first.
fn press(h: &mut Harness<'static, PdfCraftApp>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run_steps(6);
    h.get_by_label(label).hover();
    h.run_steps(1);
    h.get_by_label(label).click();
    h.run_steps(3);
}

/// What the app says now: the error, the notice or the toast.
fn toast(h: &Harness<'static, PdfCraftApp>) -> String {
    h.state().said().unwrap_or_default().to_owned()
}

/// The Diagrams tab's Chess models… picks the folder, checks it at once (each model found or not,
/// and why one could not be loaded), and the folder is remembered: the next session uses it and
/// Preferences ▸ Chess shows it. Forget goes back to the search.
#[test]
fn the_chosen_models_folder_is_checked_shown_and_remembered() {
    let _cache = model_cache();
    let dir = models_folder("chosen");
    let mut h = harness("", &[]);
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.panel"));
    h.run_steps(3);
    crate::support::answer_opens(Some(vec![dir.display().to_string()]));
    h.get_by_label("More chess actions").click();
    h.run_steps(2);
    h.get_by_label("Chess models…").click();
    h.run_steps(3);
    assert_eq!(h.state().chess.models.folder.as_deref(), Some(dir.as_path()));
    let said = toast(&h);
    assert!(
        said.contains("piece model not found") && said.contains("glyph model couldn't be loaded: ") && said.contains("chess-glyphs.json"),
        "{said}"
    );
    assert_eq!(h.state().chess.models.models_dir().as_deref(), Some(dir.as_path()), "the chosen folder comes first");
    // A model that couldn't be loaded: an error, kept until dismissed (plan A9-I17).
    assert!(h.state().alert.as_ref().is_some_and(|a| a.text == said), "said as an error");

    let saved: serde_json::Value = serde_json::from_str(&h.state().persist()).unwrap();
    assert_eq!(saved["chess_models"]["folder"].as_str(), dir.to_str(), "{saved}");
    let mut h = harness(&saved.to_string(), &[("left", "closed")]);
    h.state_mut().open_preferences_at("chess");
    h.run_steps(3);
    assert_eq!(h.state().chess.models.folder.as_deref(), Some(dir.as_path()));
    h.get_by_label(&dir.display().to_string());
    press(&mut h, "Check again");
    h.get_by_label("Piece model: not found");
    assert!(h.query_by_label_contains("Glyph model: couldn't be loaded").is_some());
    // A danger callout, an alert, not small grey text (plan A9-I17, finding R4-09).
    let alert = h.get_all_by_role(egui::accesskit::Role::Alert).find(|n| n.query_by_label_contains("Glyph model: couldn't be loaded").is_some());
    assert!(alert.is_some(), "the model that couldn't be loaded is an alert");
    assert!(
        h.get_all_by_role(egui::accesskit::Role::Alert).all(|n| n.query_by_label("Piece model: not found").is_none()),
        "a model not found is not"
    );

    // The folder gone: kept, but the search is used, and Preferences says so.
    std::fs::remove_dir_all(&dir).unwrap();
    h.run_steps(2);
    assert!(h.query_by_label_contains("This folder holds no chess model, or is gone").is_some());
    assert_ne!(h.state().chess.models.models_dir().as_deref(), Some(dir.as_path()));
    press(&mut h, "Forget");
    assert_eq!(h.state().chess.models.folder, None);
    let saved: serde_json::Value = serde_json::from_str(&h.state().persist()).unwrap();
    assert!(saved["chess_models"]["folder"].is_null(), "{saved}");
}

/// The command picks a folder too; a choice that is not a usable folder (relative) is refused
/// and says so, keeping the folder before.
#[test]
fn the_command_chooses_and_a_relative_folder_is_refused() {
    let _cache = model_cache();
    let dir = models_folder("command");
    let mut h = harness("", &[]);
    crate::support::answer_opens(Some(vec![dir.display().to_string()]));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.models"));
    h.run_steps(3);
    assert_eq!(h.state().chess.models.folder.as_deref(), Some(dir.as_path()));
    crate::support::answer_opens(Some(vec!["models"]));
    assert!(h.state_mut().execute(&egui::Context::default(), "chess.models"));
    h.run_steps(3);
    assert_eq!(h.state().chess.models.folder.as_deref(), Some(dir.as_path()));
    assert!(toast(&h).contains("can't be used as the chess models folder"), "{}", toast(&h));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The settings are untrusted: a bad value is ignored and the app starts with no folder chosen.
#[test]
fn bad_models_settings_are_ignored() {
    let _cache = model_cache();
    let long = format!("{}{}", std::env::temp_dir().display(), "x".repeat(5000));
    for bad in [
        serde_json::json!("yes"),
        serde_json::json!([1, 2]),
        serde_json::json!({ "folder": 3 }),
        serde_json::json!({ "folder": "" }),
        serde_json::json!({ "folder": "relative/models" }),
        serde_json::json!({ "folder": format!("{}\u{0}", std::env::temp_dir().display()) }),
        serde_json::json!({ "folder": long }),
        serde_json::Value::Null,
    ] {
        let mut app = crate::support::chess_app();
        app.restore(&serde_json::json!({ "chess_models": bad, "chess_capture_on_copy": true }).to_string());
        assert_eq!(app.chess.models.folder, None, "{bad}");
        assert!(app.chess.capture.on_copy, "the other settings are still read beside {bad}");
    }
}

/// The web's installer, which is target-independent: files picked become the session's models
/// wherever no folder is given, each judged (a model with one of its files is invalid and says
/// which is missing), and files that are not model files are listed.
#[test]
fn model_files_picked_are_installed_for_the_session() {
    let _cache = model_cache();
    let mut app = crate::support::chess_app();
    app.set_option(&egui::Context::default(), "language", "en").unwrap();
    let meta = br#"{"kind":"chess-glyphs","input":{"name":"glyphs"},"output":{"name":"logits","classes":["a"]}}"#.to_vec();
    app.install_chess_model_files(vec![
        ("chess-pieces.onnx".into(), Ok(b"not a model".to_vec())),
        ("chess-glyphs.json".into(), Ok(meta)),
        ("readme.txt".into(), Ok(Vec::new())),
    ]);
    let installed = pdfcraft_engine::chess::models(None);
    let report = app.chess.models.report.clone().expect("a report");
    pdfcraft_engine::chess::install_models(None);
    assert!(
        matches!(&installed.pieces, pdfcraft_engine::chess::ModelState::Invalid(why) if why.contains("chess-pieces.json is missing")),
        "{:?}",
        installed.pieces
    );
    assert!(
        matches!(&installed.glyphs, pdfcraft_engine::chess::ModelState::Invalid(why) if why.contains("chess-glyphs.onnx is missing")),
        "{:?}",
        installed.glyphs
    );
    assert_eq!(report.ignored, ["readme.txt"]);
    assert!(app.said().is_some_and(|t| t.contains("piece model couldn't be loaded")), "{:?}", app.said());
}

/// With no folder chosen and none installed from files, there are no models: what the web app
/// has before its user picks model files, and what every other test of this binary sees, the
/// installer's models put back before the lock is let go.
#[test]
fn without_a_folder_or_files_there_is_no_model() {
    let _cache = model_cache();
    let h = harness("", &[]);
    assert_eq!(h.state().chess.models.folder, None);
    let models = pdfcraft_engine::chess::models(None);
    assert!(matches!(models.pieces, pdfcraft_engine::chess::ModelState::Missing), "{:?}", models.pieces);
    assert!(matches!(models.glyphs, pdfcraft_engine::chess::ModelState::Missing), "{:?}", models.glyphs);
}

/// Plan A9-I17 (review of #401, item 2): errors said in the same frame are all kept, in one error
/// notice: the first three, then how many more, the whole list on hover. Before, each took the
/// place of the one before, and only the last was seen.
#[test]
fn errors_said_in_one_frame_are_all_kept() {
    let mut h = harness("", &[]);
    for name in ["one", "two", "three", "four"] {
        h.state_mut().use_chess_models_folder(std::path::PathBuf::from(name));
    }
    h.run_steps(2);
    let text = h.state().alert.as_ref().map(|a| a.text.clone()).unwrap_or_default();
    let each = |n: &str| format!("{n} can't be used as the chess models folder.");
    assert_eq!(text, format!("{} · {} · {} (and 1 more)", each("one"), each("two"), each("three")));
    // An error in a later frame takes the place of the one shown.
    h.state_mut().use_chess_models_folder(std::path::PathBuf::from("five"));
    h.run_steps(2);
    assert_eq!(h.state().alert.as_ref().map(|a| a.text.clone()), Some(each("five")));
}
