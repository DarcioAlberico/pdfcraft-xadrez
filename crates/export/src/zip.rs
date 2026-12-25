//! Zip writer for Office files and EPUBs using `craft-zip`.
//!
//! The archives stay within what a zip file holds without zip64, which not every reader of these
//! formats takes: at most 65,535 files, each and all of them under 4 GB, and names of at most [`MAX_NAME`] bytes.
//! Past any of these, [`Zip::add`] and [`Zip::finish`] refuse with a [`ZipError`].

use craft_zip::{Compression, Writer};

/// Longest file name, in bytes: the `zip` crate keeps a name and its header under 64 KB together.
const MAX_NAME: usize = 65_000;

/// Why an archive, or the Office package it holds, could not be made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZipError {
    /// A file is 4 GB or larger.
    FileTooLarge(String),
    /// A file's name is longer than 65,000 bytes.
    NameTooLong,
    /// The archive holds 65,535 files already.
    TooManyFiles,
    /// The archive is 4 GB or larger.
    ArchiveTooLarge,
    /// The writer refused a file (a name the archive already has, a failed compression).
    Write(String),
    /// The Word or PowerPoint writer refused the document.
    Package(String),
}

impl std::fmt::Display for ZipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ZipError::FileTooLarge(name) => write!(f, "{name} is 4 GB or larger, more than a zip file holds"),
            ZipError::NameTooLong => write!(f, "a file name is longer than a zip file holds ({MAX_NAME} bytes)"),
            ZipError::TooManyFiles => write!(f, "more than {} files, the most a zip file holds", u16::MAX),
            ZipError::ArchiveTooLarge => f.write_str("the file would be 4 GB or larger, more than a zip file holds"),
            ZipError::Write(error) => f.write_str(error),
            ZipError::Package(error) => write!(f, "the document could not be written: {error}"),
        }
    }
}

impl std::error::Error for ZipError {}

/// Zip archive writer wrapping [`Writer`].
#[derive(Default)]
pub struct Zip {
    writer: Writer,
    count: u16,
}

impl Zip {
    /// Add a file. Already-compressed data (images) is stored; the rest is deflated. Past a limit
    /// the file is refused and the archive left as it was; after [`ZipError::Write`] the archive
    /// is incomplete and must be dropped.
    pub fn add(&mut self, name: &str, data: &[u8], compress: bool) -> Result<(), ZipError> {
        let count = self.count.checked_add(1).ok_or(ZipError::TooManyFiles)?;
        if name.len() > MAX_NAME {
            return Err(ZipError::NameTooLong);
        }
        if u32::try_from(data.len()).is_err() {
            return Err(ZipError::FileTooLarge(name.to_owned()));
        }
        let compression = if compress { Compression::Deflated } else { Compression::Stored };
        self.writer.add(name, data, compression).map_err(|e| ZipError::Write(e.to_string()))?;
        self.count = count;
        Ok(())
    }

    /// The archive's bytes; refused when it is 4 GB or larger.
    pub fn finish(self) -> Result<Vec<u8>, ZipError> {
        let bytes = self.writer.finish().map_err(|e| ZipError::Write(e.to_string()))?;
        if u32::try_from(bytes.len()).is_err() {
            return Err(ZipError::ArchiveTooLarge);
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_has_both_directories() {
        let mut z = Zip::default();
        z.add("a.txt", b"hello hello hello", true).unwrap();
        z.add("b.png", b"\x89PNG", false).unwrap();
        let b = z.finish().unwrap();
        assert!(b.starts_with(b"PK\x03\x04"));
        assert_eq!(b.windows(4).filter(|w| *w == b"PK\x01\x02").count(), 2);
        assert_eq!(&b[b.len() - 22..b.len() - 18], b"PK\x05\x06");
    }

    /// Plan A9-X1a (A4-18): past what a zip file without zip64 holds, the archive refuses the
    /// file, unchanged, instead of cutting its sizes or its count.
    #[test]
    fn what_a_zip_file_cannot_hold_is_refused() {
        let filled = |refused: bool| {
            let mut z = Zip::default();
            z.add("a.txt", b"a", true).unwrap();
            if refused {
                assert_eq!(z.add(&"n".repeat(MAX_NAME + 1), b"x", true), Err(ZipError::NameTooLong));
            }
            z.add(&"n".repeat(MAX_NAME), b"x", false).expect("the longest name a zip file holds");
            z.count = u16::MAX;
            if refused {
                assert_eq!(z.add("one-too-many.txt", b"x", true), Err(ZipError::TooManyFiles));
            }
            z.finish().unwrap()
        };
        assert!(filled(true) == filled(false), "a refused file leaves the archive as it was");
    }

    /// A name the archive already has is an error, not a file silently left out.
    #[test]
    fn a_writer_error_is_reported() {
        let mut z = Zip::default();
        z.add("a.txt", b"a", true).unwrap();
        assert!(matches!(z.add("a.txt", b"b", true), Err(ZipError::Write(_))));
    }
}
