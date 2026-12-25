//! Help ▸ Check for updates (issue #28), with a stand-in release source (no network).
//!
//! In this fork (plan A9, E2) the command never asks for releases: the original PdfCraft's lack
//! the chess tools, and new builds come from `dist/app`. The original's tests that offered,
//! downloaded or installed a newer release went with that path.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use craft::host::Host;
use craft::update::stack_dialogs::{UpdateCheckDialog, UpdatePromptDialog};
use craft::update::updater::CheckSource;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pdfcraft_ui_egui::PdfCraftApp;
use pdfcraft_ui_egui::settings::import_json;

use crate::control::{info, services_asking};
use crate::support::AppHarness as _;

/// A source that counts the times it is asked and always offers `v99.0.0`.
fn counting_source(calls: &Arc<AtomicUsize>) -> CheckSource {
    let calls = calls.clone();
    Arc::new(move || {
        calls.fetch_add(1, SeqCst);
        Ok(Some(craft::update::Release {
            tag: "v99.0.0".into(),
            version: craft::update::parse_version("v99.0.0"),
            html_url: "https://github.com/storytold/pdfcraft/releases/tag/v99.0.0".into(),
            ..Default::default()
        }))
    })
}

/// Plan A9, E2 (R10-02): Check for updates used to ask GitHub for the original PdfCraft's latest
/// release and offer it for download, a build without the chess tools. Now the release source (a
/// stand-in that counts its calls) is never called, at start or from the command, whatever the
/// settings say, and the message says which build this is and where new ones come from.
#[test]
fn the_fork_never_asks_for_the_original_pdfcrafts_releases() {
    let calls = Arc::new(AtomicUsize::new(0));
    let source = counting_source(&calls);
    let mut h = Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let host = Arc::new(Host::builder(info()).build());
        let mut app = PdfCraftApp::with_host(host, services_asking(Some(source)));
        app.apply_settings(&import_json(r#"{"update_check_at_start": true}"#).0);
        app.set_option(&cc.egui_ctx, "language", "en").unwrap();
        app.set_startup_update_check(true);
        app
    });
    let ran = |h: &mut Harness<'static, PdfCraftApp>| {
        // Long enough for a check thread to have answered, had one started.
        for _ in 0..20 {
            h.run_steps(2);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    ran(&mut h);
    assert_eq!(calls.load(SeqCst), 0, "asked at start");
    h.execute("help.check_updates");
    h.run_steps(2);
    let build = pdfcraft_engine::build_info::BUILD;
    h.get_by_label_contains(&format!("PdfCraft Xadrez {build}: new versions come from the dist/app folder."));
    ran(&mut h);
    assert_eq!(calls.load(SeqCst), 0, "asked by the command");
    let app = h.state();
    assert!(!app.dialogs.is_open::<UpdateCheckDialog>() && !app.dialogs.is_open::<UpdatePromptDialog>(), "no update is offered");
}
