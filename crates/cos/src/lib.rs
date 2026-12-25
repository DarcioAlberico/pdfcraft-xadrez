//! PDF object layer (`craft-pdf::cos`), with what this fork adds on top of it: which objects a
//! document reads differently from an earlier state of it ([`ObjectState`]), and file identifiers
//! that tell two documents made from nothing apart ([`write_full`] and the other saves).
pub use craft_pdf::cos::*;

mod changes;
mod file_id;

pub use changes::ObjectState;
// These replace the glob's functions of the same names.
pub use file_id::{write_full, write_full_to, write_incremental, write_linearized};
