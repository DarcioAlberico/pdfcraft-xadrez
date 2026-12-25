//! The Knife (plan/borracha-e-faca.md B2): cut pages into parts on the canvas. A dashed line
//! follows the pointer across the page under it, upright or (with Shift held, or Horizontal
//! chosen in the panel) across; a click places a cut there, a right-click takes away the nearest
//! one, Enter cuts and Esc clears. A line snaps to the page's middle and to the widest gap
//! between its columns of text near the middle, so a spread splits where its two pages meet.

use std::collections::HashMap;
use std::sync::Arc;

use craft::behavior::{CancelReason, Cursor, CursorIcon, PointerButton};
use craft::keymap::Mods;
use craft::ui::canvas::{CanvasTool, ToolAction, ToolContext, ToolKey, ToolPath, ToolPointer};
use craft::ui::primitives::Draw;
use egui::{Color32, Pos2, Stroke};
use pdfcraft_engine::{Cut, CutAxis, Edit, MAX_CUT_PARTS};
use pdfcraft_render::DocInfo;

use crate::canvas::{PageSession, PageXform};

/// How close, in screen points, a line must come to the middle or a gutter to snap to it.
const SNAP: f32 = 10.0;
/// A gutter is looked for in this middle share of the page.
const GUTTER_SEARCH: (f32, f32) = (0.3, 0.7);
/// Least width of a gutter, as a share of the page.
const GUTTER_MIN: f32 = 0.01;
const LINE: Color32 = Color32::from_rgb(0xE3, 0x22, 0x22);

/// Which pages a cut applies to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KnifePages {
    #[default]
    This,
    Selected,
    All,
}

/// The Knife's state for one view: the cuts placed on a page, as shares (0–1) of its width
/// (vertical) or height (horizontal), as it is shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KnifeView {
    pub page: Option<usize>,
    pub axis: Option<CutAxis>,
    pub at: Vec<f32>,
    /// The cut being dragged (its index in `at`).
    pub drag: Option<usize>,
    /// Where the button went down, until it comes up.
    pub pressed: Option<Pos2>,
    /// Enter was pressed over the cuts placed: the page is cut after the canvas's pass.
    pub cut_asked: bool,
}

/// The Knife's choices, for this run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KnifePrefs {
    pub axis: CutAxis,
    pub pages: KnifePages,
    pub right_to_left: bool,
    /// Erase what lies outside each part (B3).
    pub trim_outside: bool,
}

impl Default for KnifePrefs {
    fn default() -> Self {
        KnifePrefs { axis: CutAxis::Vertical, pages: KnifePages::This, right_to_left: false, trim_outside: false }
    }
}

impl KnifePrefs {
    /// As saved between runs (`"knife_prefs"` in the settings file).
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "axis": if self.axis == CutAxis::Horizontal { "across" } else { "upright" },
            "pages": match self.pages { KnifePages::This => "this", KnifePages::Selected => "selected", KnifePages::All => "all" },
            "right_to_left": self.right_to_left,
            "trim_outside": self.trim_outside,
        })
    }

    /// Settings are untrusted: each value is taken only when it reads as what it should be.
    pub fn from_json(v: &serde_json::Value) -> Option<Self> {
        if !v.is_object() {
            return None;
        }
        let mut p = KnifePrefs::default();
        if v["axis"].as_str() == Some("across") {
            p.axis = CutAxis::Horizontal;
        }
        p.pages = match v["pages"].as_str() {
            Some("selected") => KnifePages::Selected,
            Some("all") => KnifePages::All,
            _ => KnifePages::This,
        };
        if let Some(b) = v["right_to_left"].as_bool() {
            p.right_to_left = b;
        }
        if let Some(b) = v["trim_outside"].as_bool() {
            p.trim_outside = b;
        }
        Some(p)
    }
}

impl KnifeView {
    pub fn clear(&mut self) {
        *self = KnifeView::default();
    }
}

/// The axis in force: the panel's, turned while Shift is held.
fn axis(shift: bool, prefs: &KnifePrefs) -> CutAxis {
    match (prefs.axis, shift) {
        (CutAxis::Vertical, false) | (CutAxis::Horizontal, true) => CutAxis::Vertical,
        _ => CutAxis::Horizontal,
    }
}

/// The share (0–1) of the page the pointer is at, along `axis`, on the page as shown (the view's
/// own rotation undone).
fn share(xf: &PageXform, axis: CutAxis, p: Pos2) -> f32 {
    let (u, v) = xf.screen_to_norm(p);
    let s = match axis {
        CutAxis::Vertical => u,
        CutAxis::Horizontal => v,
    };
    if s.is_finite() { s.clamp(0.0, 1.0) } else { 0.5 }
}

/// The line at share `at` along `axis`, on screen.
fn ends(xf: &PageXform, axis: CutAxis, at: f32) -> (Pos2, Pos2) {
    match axis {
        CutAxis::Vertical => (xf.norm_to_screen(at, 0.0), xf.norm_to_screen(at, 1.0)),
        CutAxis::Horizontal => (xf.norm_to_screen(0.0, at), xf.norm_to_screen(1.0, at)),
    }
}

/// The middle of the widest run of the page without glyphs, along `axis`, near the middle, as a
/// share; `glyphs` are view-space boxes and `size` the page's view size.
pub fn gutter(glyphs: &[[f32; 4]], size: [f32; 2], axis: CutAxis) -> Option<f32> {
    let (extent, lo, hi) = match axis {
        CutAxis::Vertical => (size[0], 0usize, 2usize),
        CutAxis::Horizontal => (size[1], 1usize, 3usize),
    };
    if !(extent.is_finite() && extent > 0.0) {
        return None;
    }
    let mut spans: Vec<(f32, f32)> = glyphs
        .iter()
        .filter_map(|g| Some((*g.get(lo)? / extent, *g.get(hi)? / extent)))
        .filter(|(a, b)| a.is_finite() && b.is_finite() && b > a)
        .collect();
    if spans.is_empty() {
        return None;
    }
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (from, to) = GUTTER_SEARCH;
    let mut best: Option<(f32, f32)> = None;
    let mut reach = 0.0f32;
    for (a, b) in spans {
        if a > reach {
            // A gap from `reach` to `a`, clipped to the search band.
            let (g0, g1) = (reach.max(from), a.min(to));
            if g1 - g0 >= GUTTER_MIN && best.is_none_or(|(b0, b1)| g1 - g0 > b1 - b0) {
                best = Some((g0, g1));
            }
        }
        reach = reach.max(b);
    }
    best.map(|(a, b)| (a + b) / 2.0)
}

/// Most changes between ink and paper a gutter's column may have going down, as a share of the
/// image's height: text crosses a column many times, a margin or the spine's shadow hardly ever.
const QUIET_COLUMN: f32 = 0.02;
/// The scale (pixels per point) a page without text is rendered at to find its gutter.
pub const GUTTER_SCALE: f32 = 0.3;

/// The gutter of a page image with no text layer (a scan): the middle of the widest run of
/// columns, in the middle 30–70% of the width, that ink seldom crosses going down. That is the
/// margin between a spread's two pages whether the scan shows it white or as the spine's dark
/// shadow, which a lightest-column rule would miss. `lum` is `w` × `h` gray values (0 dark),
/// row-major. A share of the width; `None` without such a run.
pub fn raster_gutter(lum: &[u8], w: usize, h: usize) -> Option<f32> {
    if w < 8 || h < 8 || lum.len() < w.checked_mul(h)? {
        return None;
    }
    let limit = ((h as f32 * QUIET_COLUMN) as usize).max(2);
    let quiet = |x: usize| {
        let mut changes = 0usize;
        let mut prev: Option<bool> = None;
        for y in 0..h {
            let dark = lum.get(y.saturating_mul(w).saturating_add(x)).is_some_and(|v| *v < 128);
            if prev.is_some_and(|p| p != dark) {
                changes += 1;
            }
            prev = Some(dark);
        }
        changes <= limit
    };
    let (from, to) = ((w as f32 * GUTTER_SEARCH.0) as usize, ((w as f32 * GUTTER_SEARCH.1) as usize).min(w));
    let least = ((w as f32 * GUTTER_MIN) as usize).max(1);
    let mut best: Option<(usize, usize)> = None;
    let mut start: Option<usize> = None;
    for x in from..=to {
        let q = x < to && quiet(x);
        match (q, start) {
            (true, None) => start = Some(x),
            (false, Some(s)) => {
                if x - s >= least && best.is_none_or(|(b0, b1)| x - s > b1 - b0) {
                    best = Some((s, x));
                }
                start = None;
            }
            _ => {}
        }
    }
    best.map(|(a, b)| (a + b) as f32 / 2.0 / w as f32)
}

/// The gutter of page `page`'s picture along `axis` ([`raster_gutter`]; across, the picture is
/// turned so its rows are read as columns): the page rendered at [`GUTTER_SCALE`].
pub fn scan_gutter(doc: &pdfcraft_engine::Document, page: usize, axis: CutAxis) -> Option<f32> {
    let config = pdfcraft_render::RenderConfig { password: doc.password.as_deref().map(std::sync::Arc::from), ..Default::default() };
    let mut r = pdfcraft_render::PageRenderer::new(doc.bytes.clone(), config);
    let out =
        r.render(pdfcraft_render::RenderRequest { page, kind: pdfcraft_render::RequestKind::Pixels, scale: GUTTER_SCALE, ..Default::default() });
    if out.error.is_some() {
        return None;
    }
    let (w, h) = (out.width as usize, out.height as usize);
    let lum = luminance(&out.rgba);
    match axis {
        CutAxis::Vertical => raster_gutter(&lum, w, h),
        CutAxis::Horizontal => {
            // Row y of the page is column y of the turned picture.
            let mut turned = vec![255u8; lum.len()];
            for y in 0..h {
                for x in 0..w {
                    if let (Some(v), Some(slot)) = (lum.get(y * w + x), turned.get_mut(x * h + y)) {
                        *slot = *v;
                    }
                }
            }
            raster_gutter(&turned, h, w)
        }
    }
}

/// Gray values (0 dark) of premultiplied RGBA pixels; a pixel left transparent is paper.
pub fn luminance(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .map(|&[r, g, b, a]| if a > 0 { ((u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000) as u8 } else { 255 })
        .collect()
}

/// The share a line at `p` snaps to: the middle, or the gutter, when close enough on screen.
fn snapped(xf: &PageXform, axis: CutAxis, p: Pos2, gutter: Option<f32>) -> f32 {
    let s = share(xf, axis, p);
    let here = ends(xf, axis, s).0;
    [gutter, Some(0.5)].into_iter().flatten().find(|t| (ends(xf, axis, *t).0 - here).length() <= SNAP).unwrap_or(s)
}

/// The text layers read so far, whose glyphs say where a page's gutter is.
#[derive(Clone, Copy)]
pub(crate) struct PageGlyphs<'a>(pub &'a HashMap<usize, Arc<pdfcraft_render::PageText>>);

/// The line under the pointer: the page, its axis and where on the page (0–1).
type HoverLine = Option<(usize, CutAxis, f32)>;
/// The gutters found in scanned pages' pictures, by (page, edit generation, upright).
type Gutters = HashMap<(usize, u64, bool), Option<f32>>;

/// The Knife for one pass: the line under the pointer; a click places a cut, a drag moves the cut
/// it started on, a right-click takes the nearest away.
pub(crate) struct KnifeTool<'a> {
    editable: bool,
    prefs: KnifePrefs,
    xforms: &'a [(usize, PageXform)],
    doc: &'a pdfcraft_engine::Document,
    glyphs: PageGlyphs<'a>,
    knife: &'a mut KnifeView,
    hover: &'a mut HoverLine,
    scans: &'a mut Gutters,
}

impl<'a> KnifeTool<'a> {
    /// The tool over the placed pages, with whether the document allows changes, the user's
    /// choices, and the session's cuts, hover line and gutters.
    pub(crate) fn new(
        (editable, prefs): (bool, KnifePrefs),
        xforms: &'a [(usize, PageXform)],
        doc: &'a pdfcraft_engine::Document,
        glyphs: PageGlyphs<'a>,
        (knife, hover, scans): (&'a mut KnifeView, &'a mut HoverLine, &'a mut Gutters),
    ) -> Self {
        KnifeTool { editable, prefs, xforms, doc, glyphs, knife, hover, scans }
    }

    fn under(&self, p: Pos2) -> Option<(usize, PageXform)> {
        self.xforms.iter().find(|(_, xf)| xf.rect.contains(p)).copied()
    }

    fn placed(&self, page: usize) -> Option<PageXform> {
        self.xforms.iter().find(|(i, _)| *i == page).map(|(_, xf)| *xf)
    }

    /// The share a line at `p` of `page` goes to, snapped to the middle or the page's gutter.
    fn at(&mut self, page: usize, xf: &PageXform, axis: CutAxis, p: Pos2) -> f32 {
        let glyphs: Vec<[f32; 4]> = self.glyphs.0.get(&page).map(|t| t.glyphs.iter().map(|g| g.rect).collect()).unwrap_or_default();
        // A page with no text (a scan): the gutter of its picture, found once per page and edit.
        let gutter = gutter(&glyphs, [xf.pw, xf.ph], axis).or_else(|| {
            let key = (page, self.doc.edit_generation(), axis == CutAxis::Vertical);
            if self.scans.len() > 64 {
                self.scans.clear();
            }
            let doc = self.doc;
            *self.scans.entry(key).or_insert_with(|| scan_gutter(doc, page, axis))
        });
        snapped(xf, axis, p, gutter)
    }

    /// The cuts are on `page` along `axis`: the ones of another page or axis are let go of.
    fn own(&mut self, page: usize, axis: CutAxis) {
        if self.knife.page != Some(page) || self.knife.axis != Some(axis) {
            *self.knife = KnifeView { page: Some(page), axis: Some(axis), ..KnifeView::default() };
        }
    }

    fn settle(&mut self) {
        self.knife.at.sort_by(f32::total_cmp);
        self.knife.at.dedup_by(|a, b| (*a - *b).abs() < 0.005);
    }
}

impl CanvasTool for KnifeTool<'_> {
    fn each_pass(&mut self, cx: &mut ToolContext<'_>) {
        *self.hover = None;
        if !self.editable || self.knife.drag.is_some() {
            return;
        }
        let axis = axis(cx.mods.shift, &self.prefs);
        if let Some(p) = cx.pointer.map(|p| p.pos)
            && let Some((page, xf)) = self.under(p)
        {
            let at = self.at(page, &xf, axis, p);
            *self.hover = Some((page, axis, at));
        }
    }

    fn press(&mut self, pointer: &ToolPointer, _cx: &mut ToolContext<'_>) -> ToolAction {
        let Some((page, xf)) = self.under(pointer.pos).filter(|_| self.editable) else { return ToolAction::Ignored };
        let axis = axis(pointer.mods.shift, &self.prefs);
        if pointer.button == PointerButton::Secondary {
            let at = self.at(page, &xf, axis, pointer.pos);
            self.own(page, axis);
            let nearest = self.knife.at.iter().enumerate().min_by(|a, b| (a.1 - at).abs().total_cmp(&(b.1 - at).abs())).map(|(i, _)| i);
            if let Some(i) = nearest {
                self.knife.at.remove(i);
            }
            return ToolAction::Done;
        }
        self.knife.pressed = Some(pointer.pos);
        ToolAction::Claimed
    }

    fn drag(&mut self, pointer: &ToolPointer, _cx: &mut ToolContext<'_>) {
        let (Some(page), Some(axis)) = (self.knife.page, self.knife.axis) else { return };
        let Some(xf) = self.placed(page) else { return };
        // A placed cut the button went down on is dragged to where it should be; it snaps as a
        // new one does.
        if self.knife.drag.is_none()
            && let Some(origin) = self.knife.pressed.filter(|p| xf.rect.contains(*p))
        {
            let from = ends(&xf, axis, share(&xf, axis, origin)).0;
            self.knife.drag = self.knife.at.iter().position(|a| (ends(&xf, axis, *a).0 - from).length() <= SNAP);
        }
        if let Some(i) = self.knife.drag {
            let at = self.at(page, &xf, axis, pointer.pos);
            if let Some(slot) = self.knife.at.get_mut(i) {
                *slot = at;
            }
        }
    }

    fn release(&mut self, pointer: &ToolPointer, cx: &mut ToolContext<'_>) {
        let pressed = self.knife.pressed.take();
        if self.knife.drag.is_some() {
            self.drag(pointer, cx);
            self.knife.drag = None;
            self.settle();
            return;
        }
        let click = pressed.is_some_and(|p| p.distance(pointer.pos) <= cx.slop);
        let Some((page, xf)) = self.under(pointer.pos).filter(|_| click) else { return };
        let axis = axis(pointer.mods.shift, &self.prefs);
        let at = self.at(page, &xf, axis, pointer.pos);
        self.own(page, axis);
        if self.knife.at.len() + 1 < MAX_CUT_PARTS {
            self.knife.at.push(at);
            self.settle();
        }
    }

    /// Enter cuts the page, and Escape lets go of the cuts placed; with none, it goes on to the
    /// window, whose Escape leaves the tool.
    fn key(&mut self, key: &ToolKey, _cx: &mut ToolContext<'_>) -> bool {
        let placed = !self.knife.at.is_empty();
        match key {
            ToolKey::Submit if placed => self.knife.cut_asked = true,
            ToolKey::Cancel if placed => self.knife.clear(),
            _ => return false,
        }
        true
    }

    fn cancel(&mut self, _reason: CancelReason, _cx: &mut ToolContext<'_>) {
        self.knife.pressed = None;
        self.knife.drag = None;
        self.settle();
    }

    /// The cuts are drawn over the pages ([`paint`]).
    fn paint(&self, _draw: &Draw<'_>, _cx: &ToolContext<'_>) {}

    fn cursor(&self, cx: &ToolContext<'_>) -> Cursor {
        Cursor::System(if cx.pointer.is_some_and(|p| self.under(p.pos).is_some()) { CursorIcon::Crosshair } else { CursorIcon::Default })
    }

    fn takes(&self, button: PointerButton, _mods: Mods) -> bool {
        matches!(button, PointerButton::Primary | PointerButton::Secondary)
    }

    fn command_form(&self) -> ToolPath {
        ToolPath::Command("the Split double pages command and the page_cut tool")
    }
}

/// The cuts placed, and the line under the pointer, on the placed pages.
pub(crate) fn paint(painter: &egui::Painter, placed: &[(usize, PageXform)], session: &PageSession) {
    for (page, xf) in placed {
        let line = |at: f32, axis: CutAxis, alpha: f32| {
            let (a, b) = ends(xf, axis, at);
            painter.extend(egui::Shape::dashed_line(&[a, b], Stroke::new(1.5, LINE.gamma_multiply(alpha)), 6.0, 4.0));
        };
        if session.knife.page == Some(*page)
            && let Some(axis) = session.knife.axis
        {
            for at in &session.knife.at {
                line(*at, axis, 1.0);
            }
        }
        if let Some((p, axis, at)) = session.knife_hover
            && p == *page
        {
            line(at, axis, 0.5);
        }
    }
}

/// The edit for the cuts placed: at the same shares on `pages` (0-based), measured on each page
/// as shown. `None` when no cut is placed.
pub fn cut_edit(knife: &KnifeView, info: &DocInfo, pages: &[usize], prefs: &KnifePrefs) -> Option<Edit> {
    let axis = knife.axis?;
    if knife.at.is_empty() {
        return None;
    }
    let cuts: Vec<Cut> = pages
        .iter()
        .filter_map(|&page| {
            let p = info.pages.get(page)?;
            let extent = f64::from(match axis {
                CutAxis::Vertical => p.width,
                CutAxis::Horizontal => p.height,
            });
            Some(Cut { page, axis, at: knife.at.iter().map(|a| f64::from(*a) * extent).collect() })
        })
        .collect();
    (!cuts.is_empty()).then_some(Edit::CutPages { cuts, right_to_left: prefs.right_to_left, trim_outside: prefs.trim_outside })
}

impl crate::PdfCraftApp {
    /// Cut the pages the Knife's choices name at the cuts placed (Enter, or Cut in the panel),
    /// as one undo step; the cuts are let go of when it worked.
    pub fn knife_cut(&mut self) -> bool {
        let Some((i, id)) = self.active_ids() else { return false };
        let Some(doc) = self.session.get(id) else { return false };
        let view = &self.views[i];
        let Some(page) = view.session.knife.page else { return false };
        let n = doc.info.pages.len();
        let pages: Vec<usize> = match self.knife_prefs.pages {
            KnifePages::This => vec![page],
            KnifePages::Selected if !view.selected.items.is_empty() => view.selected.items.iter().copied().filter(|p| *p < n).collect(),
            KnifePages::Selected => vec![page],
            KnifePages::All => (0..n).collect(),
        };
        let Some(edit) = cut_edit(&view.session.knife, &doc.info, &pages, &self.knife_prefs) else { return false };
        let ctx = self.ctx.clone().unwrap_or_default();
        let done = self.apply_edit(&ctx, edit);
        if done {
            self.views[i].session.knife.clear();
        }
        done
    }

    /// Split double pages: every page shown wider than tall (or the selected pages) is cut once,
    /// upright, at the gap between its columns of text when its text is known, else at the gutter
    /// of its picture ([`raster_gutter`], a scan), else at its middle.
    /// Returns how many pages were cut.
    pub fn split_spreads(&mut self) -> usize {
        let Some((i, id)) = self.active_ids() else { return 0 };
        let Some(doc) = self.session.get(id) else { return 0 };
        let view = &self.views[i];
        let n = doc.info.pages.len();
        let pages: Vec<usize> = if view.selected.items.len() > 1 {
            view.selected.items.iter().copied().filter(|p| *p < n).collect()
        } else {
            (0..n).filter(|p| doc.info.pages.get(*p).is_some_and(|q| q.width > q.height)).collect()
        };
        // Pages whose text is not at hand are rendered small to find their gutter.
        let cuts: Vec<Cut> = pages
            .iter()
            .filter_map(|&page| {
                let p = doc.info.pages.get(page)?;
                let glyphs: Vec<[f32; 4]> = view.session.texts.get(&page).map(|t| t.glyphs.iter().map(|g| g.rect).collect()).unwrap_or_default();
                let share =
                    gutter(&glyphs, [p.width, p.height], CutAxis::Vertical).or_else(|| scan_gutter(doc, page, CutAxis::Vertical)).unwrap_or(0.5);
                Some(Cut { page, axis: CutAxis::Vertical, at: vec![f64::from(share) * f64::from(p.width)] })
            })
            .collect();
        if cuts.is_empty() {
            self.notify_tr("No double pages were found: none is wider than tall");
            return 0;
        }
        let count = cuts.len();
        let edit = Edit::CutPages { cuts, right_to_left: self.knife_prefs.right_to_left, trim_outside: self.knife_prefs.trim_outside };
        let ctx = self.ctx.clone().unwrap_or_default();
        if self.apply_edit(&ctx, edit) { count } else { 0 }
    }
}

/// The Knife's options in the tool panel.
pub(crate) fn panel(app: &mut crate::PdfCraftApp, ui: &mut egui::Ui) {
    use crate::widgets;
    widgets::section_title(ui, tl!("Knife (cut pages)"));
    ui.label(tl!("Click to place a cut, right-click to take one away, Enter to cut"));
    let p = &mut app.knife_prefs;
    ui.horizontal(|ui| {
        if ui.add(widgets::radio(p.axis == CutAxis::Vertical, tl!("Up and down"))).clicked() {
            p.axis = CutAxis::Vertical;
        }
        if ui.add(widgets::radio(p.axis == CutAxis::Horizontal, tl!("Across"))).clicked() {
            p.axis = CutAxis::Horizontal;
        }
    });
    ui.label(egui::RichText::new(tl!("Hold Shift for the other direction.")).small());
    for (pages, label) in [(KnifePages::This, "Current page"), (KnifePages::Selected, "Selected pages"), (KnifePages::All, "All pages")] {
        if ui.add(widgets::radio(p.pages == pages, tl!(label))).clicked() {
            p.pages = pages;
        }
    }
    ui.add(widgets::checkbox(&mut p.right_to_left, tl!("Right part first")));
    ui.add(widgets::checkbox(&mut p.trim_outside, tl!("Remove what lies outside each part")));
    let trim = p.trim_outside;
    let placed = app.active_ids().map_or(0, |(i, _)| app.views[i].session.knife.at.len());
    ui.horizontal(|ui| {
        if ui.add_enabled_ui(placed > 0, |ui| widgets::pill_button(ui, tl!("Cut"), true)).inner.clicked() {
            app.knife_cut();
        }
        if ui.add_enabled_ui(placed > 0, |ui| widgets::pill_button(ui, tl!("Clear"), false)).inner.clicked()
            && let Some((i, _)) = app.active_ids()
        {
            app.views[i].session.knife.clear();
        }
    });
    if !trim {
        ui.label(egui::RichText::new(tl!("Nothing is erased: each part shows its piece of the page.")).small());
    }
    if widgets::pill_button(ui, tl!("Split double pages"), false).clicked() {
        app.split_spreads();
    }
    ui.add_space(6.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page picture: lines of text (rows of short dark dashes) in two blocks, from `a` to `b`
    /// and from `c` to `d` of the width, with a dark band (the spine's shadow) from `s` to `t`.
    fn spread(w: usize, h: usize, blocks: [(f32, f32); 2], shadow: Option<(f32, f32)>) -> Vec<u8> {
        let mut px = vec![255u8; w * h];
        for (from, to) in blocks {
            for y in (10..h - 10).step_by(6) {
                for x in (w as f32 * from) as usize..(w as f32 * to) as usize {
                    if x % 7 != 0 {
                        px[y * w + x] = 0;
                        px[(y + 1) * w + x] = 0;
                    }
                }
            }
        }
        if let Some((s, t)) = shadow {
            for y in 0..h {
                for x in (w as f32 * s) as usize..(w as f32 * t) as usize {
                    px[y * w + x] = 40;
                }
            }
        }
        px
    }

    /// A scan's gutter is the widest run of columns text does not cross, white margin and dark
    /// spine shadow alike; text across the middle has none; a lightest-column rule would land in
    /// the margin beside the shadow. (Fails with columns judged by their darkness.)
    #[test]
    fn a_scans_gutter_is_found_without_text() {
        let (w, h) = (200, 120);
        let g = raster_gutter(&spread(w, h, [(0.05, 0.40), (0.60, 0.95)], None), w, h).unwrap();
        assert!((g - 0.5).abs() < 0.01, "a white gutter: {g}");
        let g = raster_gutter(&spread(w, h, [(0.05, 0.40), (0.60, 0.95)], Some((0.48, 0.52))), w, h).unwrap();
        assert!((g - 0.5).abs() < 0.01, "a dark spine between white margins: {g}");
        let g = raster_gutter(&spread(w, h, [(0.05, 0.35), (0.50, 0.95)], None), w, h).unwrap();
        assert!((g - 0.425).abs() < 0.01, "off the middle: {g}");
        assert_eq!(raster_gutter(&spread(w, h, [(0.05, 0.95), (0.0, 0.0)], None), w, h), None, "one column of text");
        assert_eq!(raster_gutter(&[], 0, 0), None);
        assert_eq!(raster_gutter(&[0; 10], 100, 100), None, "too short a buffer");
    }

    /// Two columns of text with a gap from 45% to 55% of the width: the gutter is its middle.
    /// A page with no gap near the middle, or no text, has none.
    #[test]
    fn the_gutter_is_the_widest_gap_near_the_middle() {
        let size = [200.0, 300.0];
        let glyphs = [[10.0, 10.0, 90.0, 20.0], [110.0, 10.0, 190.0, 20.0], [12.0, 40.0, 88.0, 50.0]];
        let g = gutter(&glyphs, size, CutAxis::Vertical).unwrap();
        assert!((g - 0.5).abs() < 1e-6, "{g}");
        assert_eq!(gutter(&[[10.0, 10.0, 190.0, 20.0]], size, CutAxis::Vertical), None, "one wide line");
        assert_eq!(gutter(&[], size, CutAxis::Vertical), None);
        assert_eq!(gutter(&glyphs, [0.0, 0.0], CutAxis::Vertical), None);
        // The widest gap wins, not the first: 65–70 is narrow, 75–130 is wide.
        let two = [[10.0, 10.0, 65.0, 20.0], [70.0, 10.0, 75.0, 20.0], [130.0, 10.0, 190.0, 20.0]];
        let g = gutter(&two, size, CutAxis::Vertical).unwrap();
        assert!((g - (0.375 + 0.65) / 2.0).abs() < 1e-6, "{g}");
        // Across: lines at the top and the bottom.
        let rows = [[10.0, 10.0, 190.0, 100.0], [10.0, 200.0, 190.0, 290.0]];
        let g = gutter(&rows, size, CutAxis::Horizontal).unwrap();
        assert!((g - 0.5).abs() < 1e-6, "{g}");
    }
}
