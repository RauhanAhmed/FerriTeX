//! A completely in-memory [`typst::World`].
//!
//! The world owns the generated Typst source, the embedded font registry, and
//! the caller's asset map. It never touches the filesystem, never spawns a
//! process, and never performs a network request.

use std::collections::HashMap;
use std::sync::OnceLock;

use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime};
use typst::syntax::{FileId, Source, VirtualPath};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt};

use crate::fonts;

/// The virtual path of the generated main source file.
pub const MAIN_PATH: &str = "main.typ";

/// Fixed, process-stable "today" so that repeated compiles are byte-identical
/// and safe to run concurrently.
static TODAY: OnceLock<Option<Datetime>> = OnceLock::new();

fn today() -> Option<Datetime> {
    *TODAY.get_or_init(|| {
        let now = time::OffsetDateTime::now_utc();
        Datetime::from_ymd(now.year(), u8::from(now.month()), now.day())
    })
}

/// An in-memory Typst world.
#[derive(Debug)]
pub struct FerriWorld {
    library: LazyHash<Library>,
    book: LazyHash<FontBook>,
    main: FileId,
    source: Source,
    assets: HashMap<FileId, Bytes>,
}

impl FerriWorld {
    /// Create a world for `typst_source` with the given in-memory assets.
    ///
    /// Asset keys are virtual, root-relative paths such as `figures/plot.png`.
    /// They are validated by the pre-processor before reaching this point.
    pub fn new(typst_source: String, assets: &HashMap<String, Vec<u8>>) -> Self {
        let main = FileId::new(None, VirtualPath::new(MAIN_PATH));
        let source = Source::new(main, typst_source);

        let assets = assets
            .iter()
            .map(|(path, data)| {
                (
                    FileId::new(None, VirtualPath::new(path)),
                    Bytes::new(data.clone()),
                )
            })
            .collect();

        Self {
            library: LazyHash::new(Library::default()),
            book: LazyHash::new(fonts::book().clone()),
            main,
            source,
            assets,
        }
    }

    /// The generated Typst source, for `debug=True` output.
    pub fn typst_source(&self) -> &str {
        self.source.text()
    }
}

impl typst::World for FerriWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.book
    }

    fn main(&self) -> FileId {
        self.main
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main {
            Ok(self.source.clone())
        } else {
            Err(FileError::NotFound(
                id.vpath().as_rootless_path().to_path_buf(),
            ))
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        self.assets
            .get(&id)
            .cloned()
            .ok_or_else(|| FileError::NotFound(id.vpath().as_rootless_path().to_path_buf()))
    }

    fn font(&self, index: usize) -> Option<Font> {
        fonts::fonts().get(index).cloned()
    }

    fn today(&self, _offset: Option<i64>) -> Option<Datetime> {
        today()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use typst::World as _;

    #[test]
    fn exposes_main_source_and_fonts() {
        let world = FerriWorld::new("Hello".into(), &HashMap::new());
        assert_eq!(world.main(), FileId::new(None, VirtualPath::new(MAIN_PATH)));
        assert_eq!(world.source(world.main()).unwrap().text(), "Hello");
        assert!(world.font(0).is_some());
        assert!(world.font(usize::MAX).is_none());
    }

    #[test]
    fn resolves_assets_in_memory() {
        let mut assets = HashMap::new();
        assets.insert("figures/a.png".to_string(), vec![1, 2, 3]);
        let world = FerriWorld::new("Hello".into(), &assets);
        let id = FileId::new(None, VirtualPath::new("figures/a.png"));
        assert_eq!(world.file(id).unwrap().as_slice(), &[1, 2, 3]);
    }

    #[test]
    fn missing_asset_is_not_found() {
        let world = FerriWorld::new("Hello".into(), &HashMap::new());
        let id = FileId::new(None, VirtualPath::new("nope.png"));
        assert!(matches!(world.file(id), Err(FileError::NotFound(_))));
    }
}
