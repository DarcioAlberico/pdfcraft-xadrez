//! The app's mark: PdfCraft's own icon. This modified version carries no ArtCraft logo
//! (`docs/brand/LICENSE-brand.txt`). The pictures come from the framework's SVG source, which bounds the decode and
//! draws nothing for bytes it cannot read.

use craft::ui::contract::Show as _;
use craft::ui::display::{Picture, PictureSize};

pub(crate) const MARK: &[u8] = include_bytes!("../../../assets/app-icon/pdfcraft-small.svg");

/// PdfCraft's square icon at `size`.
pub(crate) fn mark(ui: &mut egui::Ui, size: PictureSize) {
    let _ = Picture::svg("PdfCraft".to_string(), MARK).extent(size).show(ui);
}
