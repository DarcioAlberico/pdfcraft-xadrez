//! Chess ▸ Scan diagrams as tools (blueprint S9): `chess_detect`, `chess_read`, `chess_status`;
//! and Chess ▸ Replace diagram (S10): `chess_replace_diagram`.
//!
//! The scanning tools are read-only: they find and read diagrams, and never change a document.
//! They report the document's edit `generation`, which `chess_replace_diagram` takes back so a
//! diagram numbered before a later edit is never the one replaced. Pages and
//! diagram numbers are 1-based; diagram `n` is the `n`-th in the engine's reading order, the same
//! one the interface and exports use. Boxes are given twice: `rect` in points from the top-left
//! of the displayed page (the tools' convention) and `bbox_user` in PDF user space (where links
//! and replacements go).

use std::sync::Arc;

use pdfcraft_engine::Edit;
use pdfcraft_engine::chess::document::{OcrMode, OcrOptions};
use pdfcraft_engine::chess::export::{ChessExportOptions, ChessFormat};
use pdfcraft_engine::chess::links::Side;
use pdfcraft_engine::chess::pdfcraft_chess::draw::{BoardStyle, PieceSet, Rgb};
use pdfcraft_engine::chess::pdfcraft_chess::fen;
use pdfcraft_engine::chess::pdfcraft_chess::pgn::{self, PgnEncoding};
use pdfcraft_engine::chess::pdfcraft_chess::rules::Legality;
use pdfcraft_engine::chess::pdfcraft_chess::san::Lang;
use pdfcraft_engine::chess::pdfcraft_chessvision::board::{BoardReading, ReadPosition, ReadingSource, Unreadable};
use pdfcraft_engine::chess::pdfcraft_chessvision::cipher::BookCipher;
use pdfcraft_engine::chess::pdfcraft_chessvision::coords::{PageGeometry, PageRect};
use pdfcraft_engine::chess::pdfcraft_chessvision::detect::Source;
use pdfcraft_engine::chess::pdfcraft_chessvision::doc::{Block, Inline, LangTag, MoveInline, MoveStatus, markdown, reference};
use pdfcraft_engine::chess::pdfcraft_chessvision::merge::Merged;
use pdfcraft_engine::chess::pdfcraft_chessvision::pieces::{self, PieceSource};
use pdfcraft_engine::chess::{self, ChessPage, ChessScanSettings, DiagramReplacement, LinkSettings, ModelState, ReadingOrder};
use serde_json::{Value, json};

/// Where to save the book cipher: the path as given, and resolved in the root.
type CipherOut = (String, std::path::PathBuf);

/// `ocr`: when chess OCR reads a page instead of its text layer (default auto: when the layer is
/// poor or missing, or another program's invisible OCR over a scan). The general OCR reads the
/// prose when its models are installed.
pub(crate) fn ocr_options(a: &Args) -> Result<OcrOptions<'static>> {
    let mode = match a.opt_str("ocr")? {
        None | Some("auto") => OcrMode::Auto,
        Some("off") => OcrMode::Off,
        Some("all") => OcrMode::All,
        Some(_) => return Err(Args::wrong("ocr", "\"auto\", \"off\" or \"all\"")),
    };
    Ok(OcrOptions::new(mode))
}

use crate::{Args, Automation, Result, ToolError, comments, failed};

/// What the move list shows above and after the moves (plan HC10): each tag null when it says
/// nothing (PGN's `?`, a date as far as it is known), and the result, `*` while the game goes on;
/// the result read is the game's, and what the board says at the end of the main line is beside
/// it (`board_result`, plan A9-F5).
fn header_json(game: &pdfcraft_engine::chess::pdfcraft_chess::game::Game) -> Value {
    let h = game.header();
    json!({
        "white": h.white,
        "white_elo": h.white_elo,
        "black": h.black,
        "black_elo": h.black_elo,
        "event": h.event,
        "site": h.site,
        "date": h.date,
        "round": h.round,
        "result": game.result(),
        "board_result": game.board_result(),
    })
}

/// What `pieces` takes, for the error that refuses anything else.
fn pieces_expected() -> String {
    let ids: Vec<&str> = pieces::bundled::SETS.iter().map(|s| s.id).collect();
    format!("\"installed\", \"geometric\" or a set PdfCraft ships ({})", ids.join(", "))
}

/// Two decimals: enough for points, and stable in test output.
/// A piece-letter language by its tag, or what `key` takes.
pub(crate) fn lang_of(key: &str, tag: &str) -> Result<Lang> {
    Lang::from_tag(tag).ok_or_else(|| Args::wrong(key, "a piece-letter language such as en, de, pt or fr"))
}

/// `text_lang`: the book's language as the user says it, a BCP 47 tag (the exports' and the
/// exercise sheet's, plan A9-X2 and A9-N12a2).
pub(crate) fn text_lang_arg(a: &Args) -> Result<Option<LangTag>> {
    match a.opt_str("text_lang")? {
        None => Ok(None),
        Some(t) => {
            Some(LangTag::parse(t)).filter(|tag| !tag.is_empty()).map(Some).ok_or_else(|| Args::wrong("text_lang", "a BCP 47 language tag (pt-BR)"))
        }
    }
}

/// What a chess export's reply says of how it looked ([`Automation::export_look`]): the piece set
/// and the user's fonts.
pub(crate) struct ExportLook {
    pub pieces: Value,
    pub fonts: pdfcraft_engine::chess::pdfcraft_chessvision::text_font::UserFonts,
}

/// What a chess export of a document writes: the document as its format, or its exercises alone
/// (plan A9-N10) as a problem PGN or as Anki's cards (A9-N10b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Exercises {
    No,
    Pgn,
    Anki,
}

/// Markdown's and Anki's diagram images written into `folder` (created when there are any), each
/// by its file name; `image_dir` names the folder in an error.
pub(crate) fn write_images(folder: Option<&std::path::Path>, image_dir: &str, images: &[(String, Vec<u8>)]) -> Result<()> {
    let Some(dir) = folder.filter(|_| !images.is_empty()) else { return Ok(()) };
    std::fs::create_dir_all(dir).map_err(|e| failed(format!("{image_dir}: {e}")))?;
    for (rel, png) in images {
        // `rel` is `<image_dir>/<name>`, a name made here: only its file name is used.
        let name = std::path::Path::new(rel).file_name().ok_or_else(|| failed("an image has no file name"))?;
        crate::write_atomic(&dir.join(name), png)?;
    }
    Ok(())
}

fn round(v: f32) -> f64 {
    (f64::from(v) * 100.0).round() / 100.0
}

fn user_rect(r: PageRect) -> Value {
    json!([round(r.x0), round(r.y0), round(r.x1), round(r.y1)])
}

/// A user-space box in points from the top-left of the displayed page.
fn view_rect(geometry: Option<&PageGeometry>, r: PageRect) -> Value {
    match geometry.and_then(|g| g.user_to_view(r)) {
        Some(v) => json!([round(v.x0), round(v.y0), round(v.x1), round(v.y1)]),
        None => Value::Null,
    }
}

fn source_name(s: Source) -> &'static str {
    match s {
        Source::Embedded => "image",
        Source::Contour => "contour",
        Source::Font => "font",
        Source::Vector => "vector",
    }
}

fn diagram(index: usize, d: &Merged, geometry: Option<&PageGeometry>) -> Value {
    let c = &d.candidate;
    let corners = c.corners.map(|cs| {
        cs.iter()
            .map(|&(x, y)| match geometry.and_then(|g| g.user_to_view_point(x as f32, y as f32)) {
                Some([vx, vy]) => json!([round(vx), round(vy)]),
                None => Value::Null,
            })
            .collect::<Vec<_>>()
    });
    json!({
        "index": index + 1,
        "rect": view_rect(geometry, c.bbox_user),
        "bbox_user": user_rect(c.bbox_user),
        "source": source_name(c.source),
        "sources": d.sources.iter().map(|s| source_name(*s)).collect::<Vec<_>>(),
        "score": round(c.score),
        "dpi_hint": round(c.dpi_hint),
        "corners": corners,
        "position_in_text": c.placement.is_some(),
    })
}

fn unreadable_code(u: &Unreadable) -> &'static str {
    match u {
        Unreadable::NoModel => "no_model",
        Unreadable::BadDpi => "bad_dpi",
        Unreadable::BadGeometry => "bad_geometry",
        Unreadable::OffPage => "off_page",
        Unreadable::DegenerateQuad => "degenerate_quad",
        Unreadable::TooMany => "too_many",
        Unreadable::Model(_) => "model_failed",
        Unreadable::Probabilities(_) => "bad_model_output",
    }
}

/// Most positions `chess_mate` may be asked to play.
const MAX_MATE_BUDGET: u64 = 5_000_000;

/// A mate report as the tools write it.
fn mate_report(r: &pdfcraft_engine::chess::pdfcraft_chess::mate::MateReport) -> Value {
    json!({
        "n": r.n,
        "side": if r.side == pdfcraft_engine::chess::pdfcraft_chess::placement::Color::White { "white" } else { "black" },
        "keys": r.keys,
        "shortest": r.shortest,
        "unique": r.unique(),
        "cooked": r.cooked(),
        "no_mate": r.no_mate(),
        "best_try": r.best_try,
        "refutation": r.refutation,
        "castles": r.castles,
        "nodes": r.nodes,
        "exhausted": r.exhausted,
    })
}

/// What the solver found for the mate a diagram's page asks (plan A9-N4), as the tools write it.
fn mate_finding(m: &pdfcraft_engine::chess::pdfcraft_chessvision::board::MateFinding) -> Value {
    use pdfcraft_engine::chess::pdfcraft_chessvision::board::MateFinding;
    match m {
        MateFinding::Solved(r) => mate_report(r),
        MateFinding::BothSides { n } => json!({ "n": n, "both_sides": true }),
    }
}

fn position(p: &ReadPosition) -> Value {
    let (legality, violations) = match &p.legality {
        Legality::Legal => ("legal".to_string(), Vec::new()),
        Legality::OnlyWithSideToMove { side, other } => {
            (format!("legal_only_with_{}_to_move", side.fen_char()), other.iter().map(|v| format!("{v:?}")).collect())
        }
        Legality::Illegal(v) => ("illegal".to_string(), v.iter().map(|v| format!("{v:?}")).collect()),
    };
    let piece = |p: Option<pdfcraft_engine::chess::pdfcraft_chess::placement::Piece>| p.map(|p| p.fen_char().to_string());
    json!({
        "fen": p.fen,
        "legal": p.legality.allows(p.side.color),
        "legality": legality,
        "violations": violations,
        "side_to_move": p.side.color.fen_char().to_string(),
        "side_source": format!("{:?}", p.side.source),
        "side_assumed": p.side.is_assumed(),
        "orientation": p.orientation.map(|v| json!({
            "upright": v.upright,
            "rule": format!("{:?}", v.rule),
            "ambiguous": v.ambiguous,
            "black_point_of_view": v.black_point_of_view,
            "black_view_from_pieces": v.black_view_from_pieces,
        })),
        "min_confidence": round(p.min_confidence),
        "accepted": p.accepted,
        "uncertain": p.uncertain.iter().map(|u| json!({
            "square": u.square.to_string(),
            "confidence": round(u.confidence),
            "alternative": piece(u.alternative),
            "alternative_confidence": round(u.alternative_confidence),
        })).collect::<Vec<_>>(),
        "repaired": p.repaired(),
        "repairs": p.repairs.iter().map(|c| json!({ "square": c.square.to_string(), "from": piece(c.from), "to": piece(c.to) })).collect::<Vec<_>>(),
        "lichess_url": chess::lichess_url(p),
        "mate": p.mate.as_ref().map(mate_finding),
    })
}

fn reading(r: &BoardReading, geometry: Option<&PageGeometry>) -> Value {
    let mut out = json!({
        "index": r.index + 1,
        "rect": view_rect(geometry, r.bbox_user),
        "bbox_user": user_rect(r.bbox_user),
        "read_by": match r.source { ReadingSource::Font => "font", ReadingSource::Model => "model", ReadingSource::User => "user" },
        "dpi": round(r.dpi),
    });
    let extra = match &r.outcome {
        Ok(p) => position(p),
        Err(u) => json!({ "unreadable": unreadable_code(u), "reason": u.to_string() }),
    };
    if let (Some(o), Value::Object(e)) = (out.as_object_mut(), extra) {
        o.extend(e);
    }
    out
}

/// A reading's notes as the tools give them: the page (from 1) and the note's English sentence
/// (plan A9-I5: the engine's notes are typed; the interface translates them).
pub(crate) fn notes_reply(notes: &[(usize, pdfcraft_engine::chess::ScanNote)]) -> Vec<Value> {
    notes.iter().map(|(p, n)| json!({ "page": p + 1, "note": n.to_string() })).collect()
}

/// The pages whose text layer was not believed and that chess OCR did not read, with why in
/// English.
pub(crate) fn needs_ocr_reply(pages: &[(usize, pdfcraft_engine::chess::NeedsOcr)]) -> Vec<Value> {
    pages.iter().map(|(p, why)| json!({ "page": p + 1, "reason": why.to_string() })).collect()
}

fn page(p: &ChessPage) -> Value {
    let g = p.geometry.as_ref();
    let mut out = json!({
        "page": p.page + 1,
        "dpi": round(p.dpi),
        "diagrams": p.diagrams.iter().enumerate().map(|(i, d)| diagram(i, d, g)).collect::<Vec<_>>(),
        "truncated": p.truncated,
        "error": p.error,
        "notes": p.notes.iter().map(ToString::to_string).collect::<Vec<_>>(),
    });
    if let (Some(o), Some(readings)) = (out.as_object_mut(), &p.readings) {
        o.insert("readings".into(), readings.iter().map(|r| reading(r, g)).collect());
    }
    out
}

fn page_rect(r: [f64; 4]) -> PageRect {
    let [x0, y0, x1, y1] = r.map(|v| v as f32);
    PageRect::new(x0, y0, x1, y1)
}

/// `light`, `dark`, `border`, `border_color`, `coordinates` and `flipped`, over the default style.
/// The default style in the board theme `board_theme` names (plan HC7): its squares' colours, and
/// a book's hatched dark squares. Brown, the boards' colours, when not given.
fn theme_style(a: &Args) -> Result<BoardStyle> {
    use pdfcraft_engine::chess::pdfcraft_chess::{texture::Texture, theme};
    let Some(id) = a.opt_str("board_theme")? else { return Ok(BoardStyle::default()) };
    let t = theme::by_id(id).ok_or_else(|| {
        let ids: Vec<&str> = theme::THEMES.iter().map(|t| t.id).collect();
        Args::wrong("board_theme", &ids.join(", "))
    })?;
    Ok(BoardStyle { light: t.light, dark: t.dark, hatched: t.texture == Some(Texture::Hatched), ..BoardStyle::default() })
}

/// The arrows and rings `drawings` names, as PGN comment commands (`[%cal Gb5c7][%csl Re4]`).
fn drawings_arg(a: &Args) -> Result<Vec<pdfcraft_engine::chess::pdfcraft_chess::game::Drawing>> {
    use pdfcraft_engine::chess::pdfcraft_chess::game::split_drawings;
    let Some(text) = a.opt_str("drawings")? else { return Ok(Vec::new()) };
    let mut drawings = Vec::new();
    let rest = split_drawings(text, &mut drawings);
    if !rest.trim().is_empty() {
        return Err(Args::wrong(
            "drawings",
            &format!("[%cal …] and [%csl …] commands only, with G, R, Y or B and square names; not {:?}", rest.trim()),
        ));
    }
    Ok(drawings)
}

fn board_style(a: &Args) -> Result<BoardStyle> {
    let mut style = theme_style(a)?;
    let colour = |key: &str| -> Result<Option<Rgb>> {
        Ok(a.opt_str(key)?.map(comments::parse_color).transpose()?.map(|c| {
            let [r, g, b] = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            Rgb(r, g, b)
        }))
    };
    if let Some(c) = colour("light")? {
        style.light = c;
    }
    if let Some(c) = colour("dark")? {
        style.dark = c;
    }
    if let Some(c) = colour("border_color")? {
        style.border_color = c;
    }
    if let Some(b) = a.opt_num("border")? {
        if !(0.0..=1.0).contains(&b) {
            return Err(Args::wrong("border", "from 0 to 1 (a share of a square)"));
        }
        style.border = b as f32;
    }
    if let Some(c) = a.opt_bool("coordinates")? {
        style.coordinates = c;
    }
    if let Some(f) = a.opt_bool("flipped")? {
        style.flipped = f;
    }
    Ok(style)
}

impl Automation {
    /// A model's state for a reply; the reason names files relative to the root when confined.
    fn chess_model_json<T>(&self, state: &ModelState<T>) -> Value {
        let (word, reason) = chess::model_state(state);
        json!({ "state": word, "reason": reason.map(|r| self.shown_text(r)) })
    }

    /// The scan settings from the arguments. Out-of-range numbers are refused, not clamped, so
    /// the agent learns what is allowed.
    pub(crate) fn chess_settings(&self, a: &Args) -> Result<ChessScanSettings> {
        let mut s = self.scan_settings(a)?;
        // Pages' readings kept on disk (plan A9-N5b): only where `cache` names a folder, confined
        // like any written path; without it every page is read, as before.
        if let Some(dir) = a.opt_str("cache")? {
            let encrypted = a.opt_bool("allow_encrypted")?.unwrap_or(false);
            s.cache = Some(chess::ReadingCache { dir: self.resolve(dir, true)?, encrypted });
        }
        Ok(s)
    }

    /// [`Self::chess_settings`] without `cache`: for a tool that only reads what is kept
    /// (`chess_position_find`, plan A9-N3), which never scans.
    pub(crate) fn scan_settings(&self, a: &Args) -> Result<ChessScanSettings> {
        let mut s = ChessScanSettings::default();
        if let Some(dpi) = a.opt_num("dpi")? {
            if !(f64::from(chess::MIN_DPI)..=f64::from(chess::MAX_DPI)).contains(&dpi) {
                return Err(Args::wrong("dpi", &format!("between {} and {}", chess::MIN_DPI, chess::MAX_DPI)));
            }
            s.dpi = dpi as f32;
        }
        if let Some(dpi) = a.opt_num("max_read_dpi")? {
            if !(f64::from(s.dpi)..=f64::from(chess::MAX_DPI)).contains(&dpi) {
                return Err(Args::wrong("max_read_dpi", &format!("between dpi ({}) and {}", s.dpi, chess::MAX_DPI)));
            }
            s.max_read_dpi = dpi as f32;
        }
        if let Some(order) = a.opt_str("order")? {
            s.order = match order {
                "column" => ReadingOrder::Column,
                "row" => ReadingOrder::Row,
                _ => return Err(Args::wrong("order", "\"column\" or \"row\"")),
            };
        }
        if let Some(n) = a.opt_int("max_per_page")? {
            s.max_diagrams = usize::try_from(n)
                .ok()
                .filter(|n| (1..=chess::MAX_DIAGRAMS_PER_PAGE).contains(n))
                .ok_or_else(|| Args::wrong("max_per_page", &format!("from 1 to {}", chess::MAX_DIAGRAMS_PER_PAGE)))?;
        }
        if let Some(b) = a.opt_bool("allow_unverified_fonts")? {
            s.allow_unverified_fonts = b;
        }
        s.models_dir = self.models_dir(a)?;
        Ok(s)
    }

    /// `models_dir`, confined to the root like every other path; without it, the folder
    /// [`chess::ChessModels::locate`] finds (`$PDFCRAFT_MODELS`, then `models` beside the
    /// executable and the executable's folder), as the engine never looks for one itself (plan
    /// A9-T3). `None` when no folder holds a model.
    pub(crate) fn models_dir(&self, a: &Args) -> Result<Option<std::path::PathBuf>> {
        let Some(dir) = a.opt_str("models_dir")? else { return Ok(chess::ChessModels::locate(None, self.install_dir())) };
        let path = self.resolve(dir, false)?;
        if !path.is_dir() {
            return Err(failed(format!("models_dir {dir} is not a folder")));
        }
        Ok(Some(path))
    }

    fn chess_pages(&mut self, a: &Args, settings: &ChessScanSettings, read: bool) -> Result<Vec<std::sync::Arc<ChessPage>>> {
        let pages = if a.opt_ints("pages")?.is_some() { self.pages(a, "pages")? } else { Vec::new() };
        let id = self.doc(a)?.id;
        self.session.chess_scan(id, &pages, settings, read).map_err(failed)
    }

    pub(crate) fn chess_detect(&mut self, a: &Args) -> Result<Value> {
        let settings = self.chess_settings(a)?;
        let pages = self.chess_pages(a, &settings, false)?;
        let mut detected: Vec<Value> = pages.iter().map(|p| page(p)).collect();
        // A cached read answers a detection: leave its readings out, as asked.
        for p in &mut detected {
            if let Some(o) = p.as_object_mut() {
                o.remove("readings");
            }
        }
        let generation = self.doc(a)?.edit_generation();
        Ok(json!({ "diagrams": pages.iter().map(|p| p.diagrams.len()).sum::<usize>(), "generation": generation, "pages": detected }))
    }

    pub(crate) fn chess_read(&mut self, a: &Args) -> Result<Value> {
        let settings = self.chess_settings(a)?;
        let models = chess::models(settings.models_dir.as_deref());
        let pages = self.chess_pages(a, &settings, true)?;
        let readings = || pages.iter().flat_map(|p| p.readings.iter().flatten());
        let mut model = self.chess_model_json(&models.pieces);
        if let Some(o) = model.as_object_mut() {
            o.insert("folder".into(), models.folder.as_ref().map(|f| self.path_json(f)).into());
            if models.folder.as_ref().is_some_and(|f| self.shown_path(f).1) {
                o.insert("outside_root".into(), true.into());
            }
        }
        let generation = self.doc(a)?.edit_generation();
        Ok(json!({
            "model": model,
            "generation": generation,
            "diagrams": pages.iter().map(|p| p.diagrams.len()).sum::<usize>(),
            "read": readings().filter(|r| r.position().is_some()).count(),
            "accepted": readings().filter(|r| r.accepted()).count(),
            "pages": pages.iter().map(|p| page(p)).collect::<Vec<_>>(),
        }))
    }

    /// Chess ▸ Replace diagram: plan it against the page as it is now, and (unless `dry_run`)
    /// apply it as one undoable step.
    pub(crate) fn chess_replace_diagram(&mut self, a: &Args) -> Result<Value> {
        let page = self.page(a)?;
        let index = a.int("index")?;
        let index = usize::try_from(index).ok().and_then(|i| i.checked_sub(1)).ok_or_else(|| Args::wrong("index", "1 or more"))?;
        let generation = u64::try_from(a.int("generation")?).map_err(|_| Args::wrong("generation", "0 or more"))?;
        let id = self.doc(a)?.id;
        let keep = a.opt_bool("keep_correction")?.unwrap_or(false);
        let given = match (a.opt_str("fen")?, a.opt_str("placement")?) {
            (Some(fen), None) => {
                Some((*fen::Fen::parse(fen).map_err(|e| ToolError::InvalidArgs(format!("fen: {e}")))?.placement(), Some(fen.trim().to_owned())))
            }
            (None, Some(p)) => Some((fen::parse_placement(p).map_err(|e| ToolError::InvalidArgs(format!("placement: {e}")))?, None)),
            (None, None) => None,
            _ => return Err(ToolError::InvalidArgs("give fen or placement (the first field of a FEN), not both".into())),
        };
        // Redraw in the PDF (plan A8, P3b4): the diagram as found and read now, for the position
        // kept for it and the correction kept after the drawing.
        let target = if given.is_none() || keep { Some(self.diagram_target(a, id, page, index)?) } else { None };
        let mut from_correction = None;
        let (placement, full) = match given {
            Some(given) => given,
            None => {
                let rect = target.as_ref().map(|t| t.0).ok_or_else(|| failed("the diagram could not be found"))?;
                let (uid, fen) = self.kept_correction(a, id, page, rect)?.ok_or_else(|| {
                    ToolError::InvalidArgs(
                        "give fen or placement: the diagram has no correction kept in store (chess_correction_set keeps one)".into(),
                    )
                })?;
                from_correction = Some(uid);
                (*fen::Fen::parse(&fen).map_err(|e| failed(format!("the kept correction: {e}")))?.placement(), Some(fen))
            }
        };
        if keep && full.is_none() {
            return Err(ToolError::InvalidArgs("keep_correction keeps a whole position: give fen, not placement".into()));
        }
        // The folder the correction goes to, checked before anything is drawn.
        if keep {
            self.may_keep(a, id)?;
            self.correction_store(a)?;
        }
        let style = board_style(a)?;
        let (pieces, source, error) = match a.opt_str("pieces")? {
            None | Some("installed") => pieces::find(self.install_dir()),
            Some("geometric") => (PieceSet::geometric(), PieceSource::Geometric, None),
            Some(id) => pieces::from_bundled(pieces::bundled::by_id(id).ok_or_else(|| Args::wrong("pieces", &pieces_expected()))?),
        };
        let mut settings = self.chess_settings(a)?;
        settings.models_dir = None;
        let drawings = drawings_arg(a)?;
        let described = pdfcraft_engine::chess::pdfcraft_chess::draw::describe(&drawings);
        let mut replacement = DiagramReplacement::new(page, index, generation, placement);
        replacement.style = style;
        replacement.pieces = Arc::new(pieces);
        replacement.scan = settings;
        replacement.drawings = drawings;
        let plan = self.session.chess_replacement(id, &replacement).map_err(failed)?;
        let geometry = self.session.chess_scan(id, &[page], &replacement.scan, false).ok().and_then(|p| p.first().and_then(|p| p.geometry));
        let dry_run = a.opt_bool("dry_run")?.unwrap_or(false);
        let mut out = if dry_run { json!({}) } else { self.apply(a, Edit::ReplaceDiagram(Box::new(replacement)))? };
        let correction = match (keep && !dry_run, target, full) {
            (true, Some((rect, read)), Some(fen)) => self.keep_correction(a, id, page, rect, read, fen)?,
            _ => Value::Null,
        };
        let user = |r: [f64; 4]| page_rect(r);
        let removed = match (plan.deleted_image, plan.removed_lines.is_empty()) {
            (Some(_), _) => "image_deleted",
            (None, false) => "text_removed_and_covered",
            (None, true) => "covered",
        };
        let fields = json!({
            "dry_run": dry_run,
            "drawings": described,
            "page": page + 1,
            "index": index + 1,
            "source": source_name(plan.source),
            "sources": plan.sources.iter().map(|s| source_name(*s)).collect::<Vec<_>>(),
            "bbox_user": user_rect(plan.bbox_user),
            "rect": view_rect(geometry.as_ref(), plan.bbox_user),
            "old_diagram": removed,
            "deleted_image": plan.deleted_image.map(|i| i + 1),
            "removed_text_lines": plan.removed_lines.len(),
            "cover_user": plan.cover.map(|c| user_rect(user(c))),
            "board_user": user_rect(user(plan.board_user)),
            "board_rect": view_rect(geometry.as_ref(), user(plan.board_user)),
            "fen": fen::format_placement(&placement),
            "pieces": match source {
                PieceSource::Font { family, .. } => json!({ "source": "font", "family": family, "error": Value::Null }),
                PieceSource::Images { dir } => json!({ "source": "images", "family": self.path_json(&dir), "error": Value::Null }),
                PieceSource::Bundled { id } => json!({ "source": "bundled", "family": id, "error": Value::Null }),
                PieceSource::Geometric => json!({ "source": "geometric", "family": Value::Null, "error": error.map(|e| e.to_string()) }),
            },
            "notes": plan.notes,
            "from_correction": from_correction,
            "correction": correction,
        });
        if let (Some(o), Value::Object(f)) = (out.as_object_mut(), fields) {
            o.extend(f);
        }
        Ok(out)
    }

    /// Chess ▸ Recognised document: the pages read into a `ChessDoc`. A summary always; the
    /// document as JSON and the games as PGN inline (`include`) or written to `out` / `pgn_out`.
    pub(crate) fn chess_document(&mut self, a: &Args) -> Result<Value> {
        let settings = self.chess_settings(a)?;
        let disk_before = self.session.chess_disk();
        let pages = if a.opt_ints("pages")?.is_some() { self.pages(a, "pages")? } else { Vec::new() };
        let lang = match a.opt_str("lang")? {
            None => None,
            Some(tag) => Some(Lang::from_tag(tag).ok_or_else(|| Args::wrong("lang", "a piece-letter language such as en, de, pt or fr"))?),
        };
        let mut inline_json = false;
        let mut inline_pgn = false;
        let include = if a.get("include").is_some_and(|v| !v.is_null()) { a.strs("include")? } else { Vec::new() };
        for item in include {
            match item {
                "json" => inline_json = true,
                "pgn" => inline_pgn = true,
                _ => return Err(Args::wrong("include", "a list of \"json\" and \"pgn\"")),
            }
        }
        // Resolved before reading, so a path outside the root costs nothing.
        let out = a.opt_str("out")?.map(|p| self.resolve(p, true).map(|r| (p, r))).transpose()?;
        let pgn_out = a.opt_str("pgn_out")?.map(|p| self.resolve(p, true).map(|r| (p, r))).transpose()?;
        let id = self.doc(a)?.id;
        // The book's own PGN (plan "Carregar PGN do livro", R2; the kept one, R5).
        let (reference, reference_kept) = self.book_pgn(a, id)?;
        let (seed, cipher_out) = self.cipher_args(a)?;
        let outputs: Vec<(&str, &std::path::Path)> = [("out", out.as_ref()), ("pgn_out", pgn_out.as_ref())]
            .into_iter()
            .filter_map(|(arg, o)| o.map(|(_, path)| (arg, path.as_path())))
            .chain(cipher_out.as_ref().map(|(_, path)| ("cipher_out", path.as_path())))
            .collect();
        self.check_outputs(a, &outputs, &self.input_paths(a)?.iter().map(|p| p.as_path()).collect::<Vec<_>>())?;
        let ocr = ocr_options(a)?.with_book(seed.as_ref());
        let loaded = self.use_store_corrections(a, id)?;
        let mut read = self.session.chess_document_with(id, &pages, &settings, lang, &ocr).map_err(failed)?;
        let mut reference_kept = reference_kept;
        let reference = reference.map(|r| {
            let linked = reference::link(&mut read.doc, &r.index);
            // The choices made on the pages read, found on their moves as read now (plan A9-L1b).
            if reference_kept.is_object() {
                let on: Vec<_> = read.doc.pages.iter().map(|p| r.decisions.on_page(p)).collect();
                reference_kept["decisions_found"] = json!(on.iter().map(|o| o.found.len()).sum::<usize>());
                reference_kept["decisions_unmatched"] = json!(on.iter().map(|o| o.unmatched).sum::<usize>());
            }
            reference_reply(&r.shown, &r.index, &linked)
        });
        let mut cipher = Self::cipher_reply(&read.cipher, cipher_out.as_ref())?;
        cipher["kept"] = self.keep_cipher(a, id, &read.cipher)?;
        let corrections = crate::chess_corrections::corrections_reply(loaded, &read);
        let doc = &read.doc;
        let blocks = doc.pages.iter().flat_map(|p| &p.blocks);
        let count = |f: fn(&Block) -> bool| doc.pages.iter().flat_map(|p| &p.blocks).filter(|b| f(b)).count();
        let moves: Vec<&MoveInline> = blocks.flat_map(|b| b.inlines()).filter_map(|i| if let Inline::Move(m) = i { Some(m) } else { None }).collect();
        let json_text = doc.to_json().map_err(|e| failed(format!("the document could not be written as JSON: {e}")))?;
        let pgn = doc.pgn();
        let mut result = json!({
            "pages": doc.pages.len(),
            "lang": read.lang.lang.code(),
            "lang_given": read.lang_given,
            "text_lang": read.text_lang.as_str(),
            "headings": count(|b| matches!(b, Block::Heading { .. })),
            "paragraphs": count(|b| matches!(b, Block::Paragraph { .. })),
            "diagrams": count(|b| matches!(b, Block::Diagram(_))),
            "games": doc.games.len(),
            "moves": moves.len(),
            "valid_moves": moves.iter().filter(|m| m.status == MoveStatus::Valid).count(),
            "flagged_moves": moves.iter().filter(|m| matches!(m.status, MoveStatus::Illegal | MoveStatus::Ambiguous)).count(),
            "caption_moves": moves.iter().filter(|m| m.status == MoveStatus::Caption).count(),
            "needs_ocr": needs_ocr_reply(&read.needs_ocr),
            "ocr_pages": read.ocr_pages.iter().map(|o| json!({ "page": o.page + 1, "lines": o.lines, "repaired": o.edits, "unsettled": o.flags, "general_ocr": o.general_ocr })).collect::<Vec<_>>(),
            "cipher": cipher,
            "notes": notes_reply(&read.notes),
            "corrections": corrections,
            "reference": reference,
            "reference_kept": reference_kept,
            "cache": self.cache_reply(settings.cache.as_ref(), disk_before),
        });
        if let Some((shown, path)) = out {
            crate::write_atomic(&path, json_text.as_bytes())?;
            result["out"] = json!(shown);
        }
        if let Some((shown, path)) = pgn_out {
            crate::write_atomic(&path, pgn.as_bytes())?;
            result["pgn_out"] = json!(shown);
        }
        if inline_json {
            result["document"] = serde_json::from_str(&json_text).map_err(|e| failed(format!("the document JSON could not be read back: {e}")))?;
        }
        if inline_pgn {
            result["pgn"] = json!(pgn);
        }
        Ok(result)
    }

    /// Chess ▸ Add lichess links: plan the labels on the pages as they are now and (unless
    /// `dry_run`) add them as one undoable step.
    pub(crate) fn chess_add_lichess_links(&mut self, a: &Args) -> Result<Value> {
        let scan = self.chess_settings(a)?;
        let pages = if a.opt_ints("pages")?.is_some() { self.pages(a, "pages")? } else { Vec::new() };
        let mut settings = LinkSettings::default();
        if let Some(text) = a.opt_str("label")? {
            settings.text = text.to_owned();
        }
        if let Some(size) = a.opt_num("size")? {
            settings.size = size;
        }
        settings.allow_unaccepted = a.opt_bool("allow_unaccepted")?.unwrap_or(false);
        let dry_run = a.opt_bool("dry_run")?.unwrap_or(false);
        let id = self.doc(a)?.id;
        let corrections = self.use_store_corrections(a, id)?;
        let plan = self.session.chess_link_plan(id, &pages, &scan, &settings).map_err(failed)?;
        let mut out = match (&plan.edit, dry_run) {
            (Some(edit), false) => self.apply(a, edit.clone())?,
            _ => json!({}),
        };
        let fields = json!({
            "dry_run": dry_run,
            "added": if dry_run { 0 } else { plan.links.len() },
            "links": plan.links.iter().map(|l| json!({
                "page": l.page + 1,
                "index": l.index + 1,
                "fen": l.fen,
                "url": l.url,
                "side": match l.side { Side::Below => "below", Side::Right => "right", Side::Above => "above" },
                "rect": ([l.label_view.x0, l.label_view.y0, l.label_view.x1, l.label_view.y1].map(round)),
                "link_user": (l.link_user.map(|v| round(v as f32))),
                // The address of the label and link it takes away (plan A9-G9): the diagram had
                // one of ours to another position; null otherwise.
                "replaces": l.replaces,
                // What was assumed (plan A9-G9b): the side, for a confirmed position whose
                // diagram's reading does not say it; null otherwise.
                "note": l.note,
            })).collect::<Vec<_>>(),
            "skipped": plan.skipped.iter().map(|s| json!({ "page": s.page + 1, "index": s.index + 1, "reason": s.reason })).collect::<Vec<_>>(),
            // Stale labels and links of ours taken from a diagram that keeps its pair to its
            // position (plan A9-G9b).
            "removed": plan.removed.iter().map(|r| json!({ "page": r.page + 1, "index": r.index + 1, "url": r.url })).collect::<Vec<_>>(),
            "corrections": corrections,
        });
        if let (Some(o), Value::Object(f)) = (out.as_object_mut(), fields) {
            o.extend(f);
        }
        Ok(out)
    }

    /// Chess ▸ Export ▸ HTML: the recognised document as one static HTML file at `out`.
    pub(crate) fn chess_export_html(&mut self, a: &Args) -> Result<Value> {
        self.chess_export(a, ChessFormat::Html)
    }

    /// Chess ▸ Export ▸ EPUB: the same document as an EPUB 3 book at `out`.
    pub(crate) fn chess_export_epub(&mut self, a: &Args) -> Result<Value> {
        self.chess_export(a, ChessFormat::Epub)
    }

    /// Chess ▸ Export ▸ Word: the same document as a .docx file at `out`, diagrams as images.
    pub(crate) fn chess_export_docx(&mut self, a: &Args) -> Result<Value> {
        self.chess_export(a, ChessFormat::Docx)
    }

    /// Chess ▸ Export ▸ Markdown: the same document as a .md file at `out`, diagrams as PNG files
    /// in a folder beside it.
    pub(crate) fn chess_export_markdown(&mut self, a: &Args) -> Result<Value> {
        self.chess_export(a, ChessFormat::Markdown)
    }

    /// Chess ▸ Export ▸ PGN: every game, and every legal diagram as a position, at `out`.
    pub(crate) fn chess_export_pgn(&mut self, a: &Args) -> Result<Value> {
        self.chess_export(a, ChessFormat::Pgn)
    }

    /// Chess ▸ Export ▸ RTF: the same document as an .rtf file at `out`, diagrams as pictures.
    pub(crate) fn chess_export_rtf(&mut self, a: &Args) -> Result<Value> {
        self.chess_export(a, ChessFormat::Rtf)
    }

    /// The book's exercises as a standard problem PGN at `out` (plan A9-N10): the numbered
    /// diagrams whose solution was read, each with `SetUp`/`FEN`, its solution as the main line
    /// and its statement before it.
    pub(crate) fn chess_export_exercises(&mut self, a: &Args) -> Result<Value> {
        self.chess_export_as(a, ChessFormat::Pgn, Exercises::Pgn)
    }

    /// The book's exercises as Anki's cards (plan A9-N10b): a text file at `out` that Anki's
    /// File ▸ Import reads, and the diagrams' pictures in a folder beside it.
    pub(crate) fn chess_export_anki(&mut self, a: &Args) -> Result<Value> {
        self.chess_export_as(a, ChessFormat::Pgn, Exercises::Anki)
    }

    fn chess_export(&mut self, a: &Args, format: ChessFormat) -> Result<Value> {
        self.chess_export_as(a, format, Exercises::No)
    }

    /// An export of the document as `format`; with `exercises`, its exercises alone, as PGN or as
    /// Anki's cards.
    fn chess_export_as(&mut self, a: &Args, format: ChessFormat, exercises: Exercises) -> Result<Value> {
        let lang = a.opt_str("lang")?.map(|t| lang_of("lang", t)).transpose()?;
        let pgn_style = crate::chess_pgn::pgn_style(a)?;
        let positions = match a.opt_str("positions")? {
            None => markdown::PgnPositions::default(),
            Some(name) => markdown::PgnPositions::from_name(name).ok_or_else(|| Args::wrong("positions", "\"unused\", \"all\" or \"none\""))?,
        };
        let ocr = ocr_options(a)?.mode;
        let (book, cipher_out) = self.cipher_args(a)?;
        let scan = self.chess_settings(a)?;
        let (cache, disk_before) = (scan.cache.clone(), self.session.chess_disk());
        let pages = if a.opt_ints("pages")?.is_some() { self.pages(a, "pages")? } else { Vec::new() };
        let shown = a.str("out")?.to_owned();
        // Resolved before reading, so a path outside the root costs nothing.
        let path = self.resolve(&shown, true)?;
        // The book's own PGN (plan "Carregar PGN do livro", R4; the kept one, R5) and the user's
        // games (games_pgn), for every format since plan A9-N2, indexed before the pages are read.
        let id = self.doc(a)?.id;
        let (book_pgn, reference_kept) = self.book_pgn(a, id)?;
        let reference = book_pgn.map(|r| (r.shown, r.index));
        let games = match a.opt_str("games_pgn")? {
            Some(p) => Some((p.to_owned(), self.read_reference(&self.resolve(p, false)?, p)?)),
            None => None,
        };
        let title = match a.opt_str("title")? {
            Some(t) => t.to_owned(),
            None => self.doc(a)?.name.trim_end_matches(".pdf").to_owned(),
        };
        let (mut options, look) = self.export_look(a, &title, lang.unwrap_or(Lang::En))?;
        let (image_dir, mut folder) = self.image_folder(&shown, format, &options)?;
        // Anki's cards have their pictures beside them, as Markdown has (plan A9-N10b).
        if exercises == Exercises::Anki {
            folder = Some(self.resolve(&std::path::Path::new(&shown).with_file_name(&image_dir).to_string_lossy(), true)?);
        }
        let mut outputs: Vec<(&str, &std::path::Path)> = vec![("out", path.as_path())];
        outputs.extend(cipher_out.as_ref().map(|(_, p)| ("cipher_out", p.as_path())));
        outputs.extend(folder.as_ref().map(|f| ("image_dir", f.as_path())));
        self.check_outputs(a, &outputs, &self.input_paths(a)?.iter().map(|p| p.as_path()).collect::<Vec<_>>())?;
        let id = self.doc(a)?.id;
        options.pages = pages;
        options.scan = scan;
        options.lang = lang;
        options.ocr = ocr;
        options.image_dir = image_dir.clone();
        options.book = book;
        options.positions = positions;
        options.pgn_style = pgn_style;
        options.reference = reference.as_ref().map(|(_, index)| index.clone());
        options.games = games.as_ref().map(|(_, index)| index.clone());
        options.exercises = exercises != Exercises::No;
        options.anki = exercises == Exercises::Anki;
        // Plan A9-N17a (decision C): the PGN of the games read gets the engine's word on the moves
        // it disagrees with, from the evaluations kept in evals_store.
        let mut evals_json = Value::Null;
        if format == ChessFormat::Pgn && exercises == Exercises::No && a.opt_str("evals_store")?.is_some() {
            let limits = crate::chess_review::limits_arg(a)?;
            let kept = self.kept_evals(a, id)?;
            evals_json = kept.reply;
            options.engine = Some(std::sync::Arc::new(pdfcraft_engine::chess::review::EngineReview { evals: kept.file, limits }));
        }
        // The book's language and the diagrams' descriptions, as the app's export dialog says
        // them (plan A9-X2).
        options.text_lang = text_lang_arg(a)?;
        options.naming = match a.opt_str("descriptions")? {
            None => pdfcraft_engine::chess::pdfcraft_chess::describe::Naming::Letters,
            Some(name) => pdfcraft_engine::chess::pdfcraft_chess::describe::Naming::from_name(name)
                .ok_or_else(|| Args::wrong("descriptions", "\"letters\" or \"words\""))?,
        };
        let loaded = self.use_store_corrections(a, id)?;
        let made = self.session.chess_export(id, format, &options).map_err(failed)?;
        write_images(folder.as_deref(), &image_dir, &made.images)?;
        // A PGN starts with a byte order mark only when asked (decision D18).
        let bom = format == ChessFormat::Pgn && exercises != Exercises::Anki && a.opt_bool("bom")?.unwrap_or(false);
        let bytes: std::borrow::Cow<[u8]> = if bom { [pgn::BOM, &made.bytes].concat().into() } else { made.bytes.as_slice().into() };
        crate::write_atomic(&path, &bytes)?;
        let (all, positioned) = made.diagram_counts();
        let read = &made.read;
        let mut notes: Vec<Value> = notes_reply(&read.notes);
        notes.extend(made.notes.iter().map(|n| json!({ "note": n })));
        // The links, in the order given to the engine: the user's games, then the book's PGN.
        let mut linked = made.linked.iter();
        let games_linked = games.as_ref().and_then(|_| linked.next());
        let reference_linked = reference.as_ref().and_then(|_| linked.next());
        // PGN: what the PGN written was given (the book's, else the user's games), as before, with
        // its links; the other formats: the links, as chess_document says them.
        let reference_json = if format == ChessFormat::Pgn && exercises == Exercises::No {
            let written = reference.as_ref().map(|r| (r, reference_linked)).or(games.as_ref().map(|g| (g, games_linked)));
            written.zip(made.annotated.as_ref()).map(|(((p, index), l), n)| {
                json!({
                    "pgn": p,
                    "games": n.games,
                    "moves": index.moves(),
                    "commented": n.commented,
                    "book_only": n.book_only,
                    "diagrams": n.diagrams,
                    "linked": l.map(|l| l.alignment.counts),
                })
            })
        } else {
            reference.as_ref().zip(reference_linked).map(|((p, index), l)| reference_reply(p, index, l))
        };
        let games_json = games.as_ref().zip(games_linked).map(|((p, index), l)| reference_reply(p, index, l));
        let mut cipher_json = Self::cipher_reply(&made.read.cipher, cipher_out.as_ref())?;
        cipher_json["kept"] = self.keep_cipher(a, id, &made.read.cipher)?;
        Ok(json!({
            "out": shown,
            "bytes": bytes.len(),
            "pages": read.doc.pages.len(),
            "lang": read.lang.lang.code(),
            "text_lang": read.text_lang.as_str(),
            "diagrams": all,
            "diagrams_drawn": made.drawn,
            "diagrams_unread": all - positioned,
            "games": read.doc.games.len(),
            "text_font": self.font_json(look.fonts.figurines.as_ref(), matches!(format, ChessFormat::Html | ChessFormat::Epub), &look.fonts.errors),
            "sign_font": self.font_json(look.fonts.signs.as_ref(), matches!(format, ChessFormat::Html | ChessFormat::Epub), &[]),
            "pieces": look.pieces,
            "needs_ocr": needs_ocr_reply(&read.needs_ocr),
            "ocr_pages": read.ocr_pages.iter().map(|o| json!({ "page": o.page + 1, "lines": o.lines, "repaired": o.edits, "unsettled": o.flags, "general_ocr": o.general_ocr })).collect::<Vec<_>>(),
            "notes": notes,
            "position_games": made.position_games,
            "pgn_warnings": made.pgn_warnings.iter().map(|w| json!({ "game": w.game.saturating_add(1), "kind": w.warning.kind.name() })).collect::<Vec<_>>(),
            "positions_skipped": made.positions_skipped.iter().map(|s| json!({
                "page": s.at.page.saturating_add(1),
                "diagram": s.at.index.saturating_add(1),
                "reason": s.reason.name(),
            })).collect::<Vec<_>>(),
            "cipher": cipher_json,
            "image_dir": folder.as_ref().filter(|_| !made.images.is_empty()).map(|_| image_dir),
            "corrections": crate::chess_corrections::corrections_reply(loaded, read),
            "reference": reference_json,
            "games_reference": games_json,
            "reference_kept": reference_kept,
            "cache": self.cache_reply(cache.as_ref(), disk_before),
            // The exercises written and the numbered diagrams left out, pages and diagrams from 1
            // (plan A9-N10); null for the other exports.
            "exercises": made.exercises.as_ref().map(|e| e.exercises.iter().map(|x| json!({
                "page": x.at.page.saturating_add(1),
                "diagram": x.at.index.saturating_add(1),
                "number": x.number,
                "moves": x.moves,
            })).collect::<Vec<_>>()),
            "exercises_left_out": made.exercises.as_ref().map(|e| e.left_out.iter().map(|x| json!({
                "page": x.at.page.saturating_add(1),
                "diagram": x.at.index.saturating_add(1),
                "number": x.number,
                "reason": x.reason.name(),
            })).collect::<Vec<_>>()),
            // The exercises written without ChessBase's training question, and why (plan
            // A9-N10c); null when none is written (another dialect, comments none, the other
            // exports).
            "training_left_out": made.exercises.as_ref().and_then(|e| e.training_left_out.as_ref()).map(|t| t.iter().map(|x| json!({
                "page": x.at.page.saturating_add(1),
                "diagram": x.at.index.saturating_add(1),
                "number": x.number,
                "reason": x.reason.name(),
            })).collect::<Vec<_>>()),
            // The moves that got the engine's comment, and the evaluations read (plan A9-N17a);
            // null without evals_store.
            "engine_comments": made.engine_comments,
            "evals": evals_json,
        }))
    }

    /// What the pages' readings kept on disk did for this call (plan A9-N5b): the folder, the
    /// pages taken from it (not read), read and kept, read and not kept (the disk nearly full, the
    /// book alone past the budget, an encrypted document without allow_encrypted), and the entries
    /// set aside (their pages read again). `null` without `cache`.
    pub(crate) fn cache_reply(&self, cache: Option<&chess::ReadingCache>, before: chess::DiskUse) -> Value {
        let Some(cache) = cache else { return Value::Null };
        let now = self.session.chess_disk();
        json!({
            "folder": self.shown_path(&cache.dir).0,
            "read": now.read.saturating_sub(before.read),
            "kept": now.kept.saturating_sub(before.kept),
            "not_kept": now.not_kept.saturating_sub(before.not_kept),
            "set_aside": now.set_aside.saturating_sub(before.set_aside),
        })
    }

    /// How a chess export looks, from the call (plan A9-N9: the one reading of these arguments for
    /// the exports of a document and of games): diagrams as SVG or FEN, figurines (letters in
    /// `letters_lang`, else in `letters`), the piece set, the lichess links and their text, the
    /// diagram images' size, the board's colours, the review marks and the user's fonts, set on
    /// export options titled `title`. With what the reply says of the pieces and the fonts.
    pub(crate) fn export_look(&self, a: &Args, title: &str, letters: Lang) -> Result<(ChessExportOptions, ExportLook)> {
        use pdfcraft_engine::chess::pdfcraft_chessvision::doc::html::{DiagramMode, Figurines};
        let mut options = ChessExportOptions::new(title, self.install_dir());
        options.diagrams = match a.opt_str("diagrams")? {
            None | Some("svg") => DiagramMode::Svg,
            Some("fen") => DiagramMode::Fen,
            Some(_) => return Err(Args::wrong("diagrams", "\"svg\" or \"fen\"")),
        };
        options.figurines = match a.opt_str("figurines")? {
            None | Some("unicode") => Figurines::Unicode,
            Some("printed") => Figurines::AsPrinted,
            Some("letters") => Figurines::Letters(match a.opt_str("letters_lang")? {
                Some(t) => lang_of("letters_lang", t)?,
                None => letters,
            }),
            Some(_) => return Err(Args::wrong("figurines", "\"unicode\", \"letters\" or \"printed\"")),
        };
        let (pieces, source, error) = match a.opt_str("pieces")? {
            None | Some("installed") => pieces::find(self.install_dir()),
            Some("geometric") => (PieceSet::geometric(), PieceSource::Geometric, None),
            Some(id) => pieces::from_bundled(pieces::bundled::by_id(id).ok_or_else(|| Args::wrong("pieces", &pieces_expected()))?),
        };
        options.pieces = Arc::new(pieces);
        let link_text = a.opt_str("link_text")?.unwrap_or(chess::links::DEFAULT_TEXT).to_owned();
        if link_text.trim().is_empty() || link_text.chars().count() > 80 {
            return Err(Args::wrong("link_text", "1 to 80 characters"));
        }
        options.link_text = link_text;
        options.links = a.opt_bool("links")?.unwrap_or(true);
        // Not given: each format's own (Word's is the fallback of its SVG; plan A9-X1b).
        options.diagram_px = a
            .opt_int("diagram_px")?
            .map(|n| {
                u32::try_from(n)
                    .ok()
                    .filter(|n| (32..=chess::office::MAX_DIAGRAM_PX).contains(n))
                    .ok_or_else(|| Args::wrong("diagram_px", &format!("from 32 to {}", chess::office::MAX_DIAGRAM_PX)))
            })
            .transpose()?;
        options.style = theme_style(a)?;
        options.review_marks = a.opt_bool("review_marks")?;
        // HTML and EPUB show figurines with the user's font when there is one.
        let fonts = pdfcraft_engine::chess::pdfcraft_chessvision::text_font::find_fonts(self.install_dir());
        options.text_font = fonts.figurines.clone().map(Arc::new);
        options.sign_font = fonts.signs.clone().map(Arc::new);
        let pieces = match source {
            PieceSource::Font { family, .. } => json!({ "source": "font", "family": family, "error": Value::Null }),
            PieceSource::Images { dir } => json!({ "source": "images", "family": self.path_json(&dir), "error": Value::Null }),
            PieceSource::Bundled { id } => json!({ "source": "bundled", "family": id, "error": Value::Null }),
            PieceSource::Geometric => json!({ "source": "geometric", "family": Value::Null, "error": error.map(|e| e.to_string()) }),
        };
        Ok((options, ExportLook { pieces, fonts }))
    }

    /// Where Markdown's images go: a folder beside the file named `shown` (`book.md` →
    /// `book_diagrams/`), as the Markdown links it, and resolved in the root when the export writes
    /// images (Markdown with drawn diagrams).
    pub(crate) fn image_folder(
        &self,
        shown: &str,
        format: ChessFormat,
        options: &ChessExportOptions,
    ) -> Result<(String, Option<std::path::PathBuf>)> {
        use pdfcraft_engine::chess::pdfcraft_chessvision::doc::html::DiagramMode;
        let out = std::path::Path::new(shown);
        let stem = out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "document".into());
        let image_dir = markdown::image_folder(&stem);
        let folder = if format == ChessFormat::Markdown && options.diagrams == DiagramMode::Svg {
            Some(self.resolve(&out.with_file_name(&image_dir).to_string_lossy(), true)?)
        } else {
            None
        };
        Ok((image_dir, folder))
    }

    /// `cipher_in`: a book cipher saved by an earlier run (JSON), to start from; without it, the
    /// cipher kept for the document in `cipher_store` (plan A9-G3c), unless `cipher_kept` is
    /// false; `cipher_out`: where to save the cipher these pages taught. All confined to the root.
    pub(crate) fn cipher_args(&self, a: &Args) -> Result<(Option<BookCipher>, Option<CipherOut>)> {
        let seed = match a.opt_str("cipher_in")? {
            None if a.opt_bool("cipher_kept")?.unwrap_or(true) => self.kept_cipher(a)?,
            None => None,
            Some(p) => {
                let path = self.resolve(p, false)?;
                // Capped before it is read whole (A4-10): the cipher reads no more than this.
                let max = pdfcraft_engine::chess::pdfcraft_chessvision::cipher::MAX_JSON_BYTES;
                let bytes = crate::chess_files::read_capped(&path, p, max)?;
                let text = String::from_utf8(bytes).map_err(|_| failed(format!("{p}: not UTF-8 text")))?;
                Some(BookCipher::from_json(&text).map_err(|e| failed(format!("{p}: {e}")))?)
            }
        };
        let out = a.opt_str("cipher_out")?.map(|p| self.resolve(p, true).map(|r| (p.to_owned(), r))).transpose()?;
        Ok((seed, out))
    }

    /// The files this call reads besides the document (the book's PGN, the user's games, a saved
    /// cipher), resolved:
    /// an output may not be one of them unless the call says `overwrite` (plan A9, G7a).
    pub(crate) fn input_paths(&self, a: &Args) -> Result<Vec<std::path::PathBuf>> {
        ["reference_pgn", "games_pgn", "cipher_in"]
            .into_iter()
            .filter_map(|key| a.opt_str(key).transpose())
            .map(|p| self.resolve(p?, false))
            .collect()
    }

    /// Save `cipher` to `out` (when asked) and say what it holds.
    fn cipher_reply(cipher: &BookCipher, out: Option<&CipherOut>) -> Result<Value> {
        if let Some((_, path)) = out {
            let text = cipher.to_json().map_err(|e| failed(format!("the cipher could not be written: {e}")))?;
            crate::write_atomic(path, text.as_bytes())?;
        }
        Ok(json!({ "rows": cipher.entries().len(), "settled": cipher.proven().len(), "saved": out.map(|(shown, _)| shown.clone()) }))
    }

    /// The cipher kept for the document `a` names, in `cipher_store` (the app's own by default;
    /// plan A9-G3c): `None` when none is kept, or the app's folder is outside the folders the tools
    /// are confined to. Only read.
    fn kept_cipher(&self, a: &Args) -> Result<Option<BookCipher>> {
        let doc = self.doc(a)?;
        let (keys, pages) = (doc.doc_keys(), doc.info.pages.len());
        let crate::chess_store_migrate::StoreAt::Folder(dir) = self.chess_store_at(a, crate::chess_store_migrate::CIPHER, false)? else {
            return Ok(None);
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let loaded = pdfcraft_engine::chess::cipher_store::DirStore::new(dir).load(&keys, pages);
            // No keys keep nothing; a file that can't be read is said by the store's own tools.
            Ok(loaded.ok().map(|l| l.file.cipher).filter(|c| !c.is_empty()))
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (dir, keys, pages);
            Ok(None)
        }
    }

    /// With `keep_cipher`, keep `cipher` (what the pages taught) for document `id` in
    /// `cipher_store`, merged by page with what is kept there (plan A9-G3c): never for a document
    /// that does not allow copying, and for an encrypted one only with `allow_encrypted` (the store
    /// keeps it unencrypted). The file kept in, or null when not asked.
    fn keep_cipher(&self, a: &Args, id: pdfcraft_engine::DocId, cipher: &BookCipher) -> Result<Value> {
        if !a.opt_bool("keep_cipher")?.unwrap_or(false) {
            return Ok(Value::Null);
        }
        let doc = self.session.get(id).ok_or_else(|| failed("no such document"))?;
        match pdfcraft_engine::chess::store::persist_policy(doc) {
            pdfcraft_engine::chess::store::Persist::Never => {
                return Err(failed("the document's permissions don't allow copying its content, so its cipher is not kept"));
            }
            pdfcraft_engine::chess::store::Persist::Ask if !a.opt_bool("allow_encrypted")?.unwrap_or(false) => {
                return Err(failed("the document is encrypted and the cipher is kept unencrypted: give allow_encrypted to keep it"));
            }
            _ => {}
        }
        let (keys, pages) = (doc.doc_keys(), doc.info.pages.len());
        let crate::chess_store_migrate::StoreAt::Folder(dir) = self.chess_store_at(a, crate::chess_store_migrate::CIPHER, true)? else {
            return Err(failed("no folder to keep the cipher in"));
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let store = pdfcraft_engine::chess::cipher_store::DirStore::new(&dir);
            store.keep(&keys, pages, cipher).map_err(failed)?;
            let name = pdfcraft_engine::chess::store::file_name(&keys, "cipher").unwrap_or_default();
            Ok(json!(self.shown_path(&dir.join(name)).0))
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (dir, keys, pages, cipher);
            Err(failed("the web build keeps no cipher"))
        }
    }

    /// `chess_mate`: a mate in n solved (plan A9-N4).
    pub(crate) fn chess_mate(&self, a: &Args) -> Result<Value> {
        use pdfcraft_engine::chess::pdfcraft_chess::fen::Fen;
        use pdfcraft_engine::chess::pdfcraft_chess::mate::{self, MateError, MatingSide};
        use pdfcraft_engine::chess::pdfcraft_chess::placement::Color;
        let fen = Fen::parse(a.str("fen")?).map_err(|e| ToolError::InvalidArgs(format!("fen: {e}")))?;
        let n = u8::try_from(a.int("n")?).ok().filter(|n| (1..=mate::MAX_MATE_MOVES).contains(n)).ok_or_else(|| Args::wrong("n", "1 to 3"))?;
        let budget = match a.opt_int("budget")? {
            Some(b) => u64::try_from(b).ok().filter(|b| (1..=MAX_MATE_BUDGET).contains(b)).ok_or_else(|| Args::wrong("budget", "1 to 5,000,000"))?,
            None => mate::DEFAULT_MATE_BUDGET,
        };
        let refused = |e: MateError| ToolError::InvalidArgs(e.to_string());
        let side = match a.opt_str("side")? {
            None => fen.side().unwrap_or(Color::White),
            Some("white") => Color::White,
            Some("black") => Color::Black,
            Some("both") => {
                let mut reports = Vec::new();
                for side in [Color::White, Color::Black] {
                    match mate::solve_side(&fen, side, n, budget) {
                        Ok(r) => reports.push(mate_report(&r)),
                        Err(MateError::Illegal(_)) => {}
                        Err(e) => return Err(refused(e)),
                    }
                }
                let mates = match mate::mating_side(&fen, n, budget).map_err(refused)? {
                    MatingSide::One(r) if r.side == Color::White => "white",
                    MatingSide::One(_) => "black",
                    MatingSide::Both => "both",
                    MatingSide::Neither => "neither",
                    MatingSide::Unknown => "unknown",
                };
                return Ok(json!({ "n": n, "mates": mates, "reports": reports }));
            }
            Some(_) => return Err(Args::wrong("side", "white, black or both")),
        };
        mate::solve_side(&fen, side, n, budget).map(|r| mate_report(&r)).map_err(refused)
    }

    pub(crate) fn chess_game(&self, a: &Args) -> Result<Value> {
        use pdfcraft_engine::chess::pdfcraft_chess::game::{Game, Outcome};
        let (fen, pgn) = (a.opt_str("fen")?, a.opt_str("pgn")?);
        let (mut game, mut stopped) = match (fen, pgn) {
            (Some(_), Some(_)) => return Err(ToolError::InvalidArgs("give fen or pgn, not both".into())),
            (Some(fen), None) => (Game::from_fen(fen).map_err(|e| ToolError::InvalidArgs(format!("fen: {e}")))?, None),
            (None, Some(pgn)) => Game::from_pgn(pgn).map_err(|e| ToolError::InvalidArgs(format!("pgn: {e}")))?,
            (None, None) => (Game::standard(), None),
        };
        let moves = if a.get("moves").is_some() { a.strs("moves")? } else { Vec::new() };
        if moves.len() > 2000 {
            return Err(Args::wrong("moves", "at most 2000 moves"));
        }
        game.go_to(usize::MAX);
        for mv in moves {
            if stopped.is_some() {
                break;
            }
            // UCI first: `e2e4` is not SAN, and no SAN reads as UCI.
            if game.play_uci(mv).is_err() && game.play_san(mv).is_err() {
                stopped = Some(mv.to_owned());
            }
        }
        // The main line's length, then the move asked for along it.
        game.go_to_node(0);
        let plies = game.len();
        let ply = match a.opt_int("ply")? {
            Some(p) => usize::try_from(p).map_err(|_| Args::wrong("ply", "0 or more"))?,
            None => plies,
        };
        game.go_to(ply);
        let outcome = match game.outcome() {
            Outcome::Ongoing => "ongoing",
            Outcome::Checkmate => "checkmate",
            Outcome::Stalemate => "stalemate",
            Outcome::FiftyMoves => "fifty_moves",
        };
        Ok(json!({
            "fen": game.fen(),
            "start_fen": game.start_fen(),
            "side_to_move": if game.side_to_move() == pdfcraft_engine::chess::pdfcraft_chess::placement::Color::White { "white" } else { "black" },
            "in_check": game.in_check(),
            "outcome": outcome,
            "legal_moves": game.legal_moves(),
            "ply": game.ply(),
            "plies": plies,
            "movetext": game.movetext(),
            "pgn": game.pgn(),
            "stopped": stopped,
            "header": header_json(&game),
        }))
    }

    /// A piece set's preferences token as a reply gives it: its file or folder named as
    /// [`shown_path`](Self::shown_path) names it, so a confined client never reads the folders
    /// around its root in a token either (plan A9, G7a; R7-06).
    fn shown_token(&self, choice: &pieces::choice::PieceChoice) -> String {
        use pieces::choice::PieceChoice;
        match choice {
            PieceChoice::Font(p) => PieceChoice::Font(self.shown_path(p).0.into()).token(),
            PieceChoice::Folder(p) => PieceChoice::Folder(self.shown_path(p).0.into()).token(),
            other => other.token(),
        }
    }

    /// The piece sets that can be chosen (Preferences ▸ Chess pieces, plan HC2).
    pub(crate) fn chess_pieces(&self) -> Result<Value> {
        use pieces::choice::{self, CandidateKind, PieceChoice};
        let sets: Vec<Value> = choice::candidates(self.install_dir())
            .into_iter()
            .map(|c| {
                let kind = match c.kind {
                    CandidateKind::Auto => "auto",
                    CandidateKind::Shipped => "shipped",
                    CandidateKind::Font => "font",
                    CandidateKind::Folder => "folder",
                    CandidateKind::Geometric => "geometric",
                };
                // What the chess tools' `pieces` takes for this set, when they take it.
                let argument = match &c.choice {
                    PieceChoice::Auto => Some("installed".to_owned()),
                    PieceChoice::Geometric => Some("geometric".to_owned()),
                    PieceChoice::Bundled(id) => Some(id.clone()),
                    PieceChoice::Font(_) | PieceChoice::Folder(_) => None,
                };
                json!({
                    "token": self.shown_token(&c.choice),
                    "kind": kind,
                    "name": c.name,
                    "author": c.author,
                    "licence": c.licence,
                    "outside_root": c.path.as_ref().is_some_and(|p| self.shown_path(p).1),
                    "path": c.path.map(|p| self.shown_path(&p).0),
                    "missing": c.missing,
                    "pieces": argument,
                })
            })
            .collect();
        Ok(json!({ "sets": sets, "environment": choice::environment_overrides() }))
    }

    /// Import piece sets from a folder or a saved web page into a pieces folder (plan HC3), or
    /// chess fonts from a font file or a folder of them into the fonts folder.
    pub(crate) fn chess_pieces_import(&self, a: &Args) -> Result<Value> {
        use pieces::import::{self, ImportError};
        let from = self.resolve(a.str("from")?, false)?;
        let fonts = import::holds_fonts(&from);
        let into = match a.opt_str("into")? {
            Some(p) => self.resolve(p, true)?,
            // The default folders are beside the executable, outside any root (A4-04).
            None if self.confined() => return Err(failed("into is needed when files are confined (--root or the automation roots)")),
            None if fonts => pdfcraft_engine::chess::pdfcraft_chessvision::text_font::fonts_folder(self.install_dir())
                .ok_or_else(|| failed("no fonts folder beside the executable"))?,
            None => pieces::pieces_folder(self.install_dir()).ok_or_else(|| failed("no pieces folder beside the executable"))?,
        };
        let replace = a.opt_bool("replace")?.unwrap_or(false);
        if fonts {
            return match import::import_fonts(std::slice::from_ref(&from), &into, replace) {
                Ok(found) => {
                    let fonts: Vec<Value> = found
                        .into_iter()
                        .map(|f| {
                            let pieces = f.kind == import::FontUse::Pieces;
                            json!({
                                "name": f.name,
                                "file": self.path_json(&f.path),
                                "use": if pieces { "pieces" } else { "figurines" },
                                "token": pieces.then(|| self.shown_token(&pieces::choice::PieceChoice::Font(f.path))),
                            })
                        })
                        .collect();
                    Ok(json!({ "imported": [], "fonts": fonts, "licence": "the font's own: for personal use only" }))
                }
                Err(ImportError::Exists(files)) => Ok(json!({
                    "imported": [],
                    "fonts": [],
                    "exists": files.iter().map(|f| self.shown_path(f).0).collect::<Vec<_>>(),
                    "refused": "a different font of that file name is already there; pass replace to replace it",
                })),
                Err(e) => Err(failed(e.to_string())),
            };
        }
        match import::import(&from, &into, replace) {
            Ok(sets) => {
                let sets: Vec<Value> = sets
                    .into_iter()
                    .map(|s| json!({ "name": s.name, "folder": self.path_json(&s.dir), "token": self.shown_token(&pieces::choice::PieceChoice::Folder(s.dir)) }))
                    .collect();
                Ok(json!({ "imported": sets, "licence": "unknown: for personal use only" }))
            }
            Err(ImportError::Exists(dirs)) => Ok(json!({
                "imported": [],
                "exists": dirs.iter().map(|d| self.shown_path(d).0).collect::<Vec<_>>(),
                "refused": "a set of that name is already there; pass replace to replace it",
            })),
            Err(e) => Err(failed(e.to_string())),
        }
    }

    pub(crate) fn chess_status(&self, a: &Args) -> Result<Value> {
        let dir = self.models_dir(a)?;
        let models = chess::models(dir.as_deref());
        let (_, source, error) = pieces::find(self.install_dir());
        let mut set_path: Option<std::path::PathBuf> = None;
        let mut piece_set = match source {
            PieceSource::Font { path, family } => {
                set_path.clone_from(&path);
                json!({ "source": "font", "family": family, "path": path.map(|p| self.shown_path(&p).0) })
            }
            PieceSource::Images { dir } => {
                let shown = self.path_json(&dir);
                set_path = Some(dir);
                json!({ "source": "images", "family": Value::Null, "path": shown })
            }
            PieceSource::Bundled { id } => json!({ "source": "bundled", "family": id, "path": Value::Null }),
            PieceSource::Geometric => json!({ "source": "geometric", "family": Value::Null, "path": Value::Null }),
        };
        if let Some(o) = piece_set.as_object_mut() {
            o.insert("error".into(), error.map(|e| e.to_string()).into());
            if set_path.as_ref().is_some_and(|p| self.shown_path(p).1) {
                o.insert("outside_root".into(), true.into());
            }
        }
        // What a replacement of a set left beside the sets (plan A9-V6a): a staging folder of an
        // import that stopped, or an old set kept aside because it held a folder of its own.
        let leftovers: Vec<Value> = pieces::pieces_folder(self.install_dir())
            .map(|dir| pieces::import::leftovers(&dir))
            .unwrap_or_default()
            .iter()
            .map(|p| self.path_json(p))
            .collect();
        Ok(json!({
            "pieces": self.chess_model_json(&models.pieces),
            "glyphs": self.chess_model_json(&models.glyphs),
            "piece_leftovers": leftovers,
            "folder": models.folder.as_ref().map(|f| self.path_json(f)),
            "outside_root": models.folder.as_ref().is_some_and(|f| self.shown_path(f).1),
            "looked_in": if a.opt_str("models_dir")?.is_some() { "models_dir" } else { "PDFCRAFT_MODELS, then beside the executable" },
            "reads_fonts_without_model": true,
            "piece_set": piece_set,
            // Which build answers (plan A9, E2 and A9-V): the chess edition's release number,
            // upstream's version, and the build that tells two builds of one release apart.
            "edition": pdfcraft_engine::build_info::EDITION,
            "build": pdfcraft_engine::build_info::BUILD,
            "version": pdfcraft_engine::build_info::VERSION,
        }))
    }
}

impl Automation {
    /// What an export says about one of the user's fonts (`chessvision::text_font`).
    pub(crate) fn font_json(
        &self,
        font: Option<&pdfcraft_engine::chess::pdfcraft_chessvision::text_font::TextFont>,
        exported: bool,
        errors: &[pdfcraft_engine::chess::pdfcraft_chessvision::text_font::TextFontError],
    ) -> Value {
        json!({
            "path": font.and_then(|f| f.path.as_ref()).map(|p| self.path_json(p)),
            "family": font.map(|f| f.family.clone()),
            "role": font.map(|f| format!("{:?}", f.role).to_lowercase()),
            "format": font.map(|f| f.format.extension()),
            "used": font.is_some() && exported,
            "error": errors.first().map(|e| e.to_string()),
        })
    }
}

impl Automation {
    /// A book's PGN at `path` (`shown` as the caller named it), indexed once a session for the same
    /// text (plan A9-I3b). Refused past [`reference::MAX_REFERENCE_BYTES`] before it is read; read
    /// as `pgn::decode` reads it (a line that is not UTF-8 as Windows-1252, a byte order mark
    /// dropped).
    pub(crate) fn read_reference(&self, path: &std::path::Path, shown: &str) -> Result<std::sync::Arc<reference::ReferenceIndex>> {
        let (text, _, _) = read_reference_text(path, shown)?;
        self.session.chess_book_index(&text).map_err(|e| failed(format!("{shown}: {e}")))
    }
}

/// The name a reply gives the cap past which an index left the rest of its PGN out.
pub(crate) fn cut_name(cut: reference::Cut) -> &'static str {
    match cut {
        reference::Cut::Games => "games",
        reference::Cut::Moves => "moves",
        reference::Cut::Memory => "memory",
    }
}

/// The text of the book's PGN at `path`, as [`read_reference`] reads it, how it was decoded, and
/// the file's bytes (a kept PGN is also known by the hash older builds gave them).
pub(crate) fn read_reference_text(path: &std::path::Path, shown: &str) -> Result<(String, PgnEncoding, Vec<u8>)> {
    let max = reference::MAX_REFERENCE_BYTES;
    let too_large = || failed(format!("{shown}: a PGN of more than {} MiB is not read", max >> 20));
    if std::fs::metadata(path).map_err(|e| failed(format!("{shown}: {e}")))?.len() > max as u64 {
        return Err(too_large());
    }
    // One byte past the cap, so a file that grew since is still refused.
    let bytes = pdfcraft_engine::chess::corrections::read_capped(path, max).map_err(|e| failed(format!("{shown}: {e}")))?;
    if bytes.len() > max {
        return Err(too_large());
    }
    let (text, encoding) = pgn::decode(&bytes);
    Ok((text, encoding, bytes))
}

/// The `reference` field of `chess_document`'s reply. Pages and games count from 1.
pub(crate) fn reference_reply(shown: &str, index: &reference::ReferenceIndex, linked: &reference::Linked) -> Value {
    let games = index.games();
    let name = |g: usize| games.get(g).map(|g| g.name.as_str()).unwrap_or_default();
    let a = &linked.alignment;
    json!({
        "pgn": shown,
        "games": games.len(),
        "moves": index.moves(),
        "stopped_games": games
            .iter()
            .enumerate()
            .filter(|(_, g)| g.stopped.is_some() || g.error.is_some())
            .map(|(k, g)| {
                json!({ "game": k + 1, "name": g.name, "stopped_at": g.stopped, "stop_reason": g.stop_reason.map(|r| r.name()), "error": g.error })
            })
            .collect::<Vec<_>>(),
        "linked": a.counts,
        // Past a cap of the index, which one (plan A9-I3b); the warnings say what was left out.
        "cut": index.cut().map(cut_name),
        "diagrams": {
            "linked": a.diagrams.iter().filter(|d| d.node.is_some()).count(),
            "confirmed": linked.diagrams.confirmed,
            "suggested": linked.diagrams.suggested,
        },
        "pages": a.pages.iter().map(|p| json!({ "page": u64::from(p.page) + 1, "game": p.game + 1, "name": name(p.game) })).collect::<Vec<_>>(),
        "warnings": linked.warnings,
        // The moves were walked again from the diagrams the PGN confirmed with another position
        // (plan A9-L0b, L8: A2-11).
        "walked_again": linked.walked_again,
    })
}
