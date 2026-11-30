//! Embedded font registry.
//!
//! Sixteen OpenType faces are compiled into the binary: the New Computer Modern
//! text/math/mono family, Inter for sans-serif text, and the Font Awesome 6
//! Free/Brands faces used by `fontawesome5` icons. They are parsed exactly once
//! per process behind a [`OnceLock`], so repeated compilations never touch the
//! filesystem and never re-parse font tables.
//!
//! | Family | Faces |
//! | --- | --- |
//! | New Computer Modern | Regular, Italic, Bold, Bold Italic |
//! | New Computer Modern Math | Regular, Bold |
//! | New Computer Modern Mono | Regular, Italic, Bold |
//! | Inter | Regular, Italic, Bold, Bold Italic |
//! | Font Awesome 6 Free | Solid, Regular |
//! | Font Awesome 6 Brands | Regular |

use std::sync::OnceLock;

use typst::foundations::Bytes;
use typst::text::{Font, FontBook};

/// The number of embedded faces. Asserted by the test-suite.
pub const FONT_COUNT: usize = 16;

/// A parsed, immutable collection of fonts and their metadata.
#[derive(Debug)]
pub struct FontSet {
    pub fonts: Vec<Font>,
    pub book: FontBook,
}

static FONT_SET: OnceLock<FontSet> = OnceLock::new();

const FONT_DATA: &[&[u8]] = &[
    include_bytes!("../assets/fonts/NewCM10-Regular.otf"),
    include_bytes!("../assets/fonts/NewCM10-Italic.otf"),
    include_bytes!("../assets/fonts/NewCM10-Bold.otf"),
    include_bytes!("../assets/fonts/NewCM10-BoldItalic.otf"),
    include_bytes!("../assets/fonts/NewCMMath-Regular.otf"),
    include_bytes!("../assets/fonts/NewCMMath-Bold.otf"),
    include_bytes!("../assets/fonts/NewCMMono10-Regular.otf"),
    include_bytes!("../assets/fonts/NewCMMono10-Italic.otf"),
    include_bytes!("../assets/fonts/NewCMMono10-Bold.otf"),
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-Italic.ttf"),
    include_bytes!("../assets/fonts/Inter-Bold.ttf"),
    include_bytes!("../assets/fonts/Inter-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/FontAwesome6Free-Solid.otf"),
    include_bytes!("../assets/fonts/FontAwesome6Free-Regular.otf"),
    include_bytes!("../assets/fonts/FontAwesome6Brands-Regular.otf"),
];

fn build() -> FontSet {
    let fonts: Vec<Font> = FONT_DATA
        .iter()
        .filter_map(|data| Font::new(Bytes::new(*data), 0))
        .collect();

    debug_assert_eq!(
        fonts.len(),
        FONT_COUNT,
        "one or more embedded fonts failed to parse"
    );

    let book = FontBook::from_fonts(&fonts);
    FontSet { fonts, book }
}

/// Borrow the process-wide font set, initialising it on first use.
pub fn font_set() -> &'static FontSet {
    FONT_SET.get_or_init(build)
}

/// Borrow the parsed faces.
pub fn fonts() -> &'static [Font] {
    &font_set().fonts
}

/// Borrow the font metadata index.
pub fn book() -> &'static FontBook {
    &font_set().book
}

/// Number of fonts currently registered.
pub fn font_count() -> usize {
    fonts().len()
}

/// The family names available to Typst stylesheets.
pub fn family_names() -> Vec<String> {
    book()
        .families()
        .map(|(name, _)| name.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embeds_all_fonts() {
        assert_eq!(font_count(), FONT_COUNT);
    }

    #[test]
    fn exposes_expected_families() {
        let families = family_names();
        assert!(
            families.iter().any(|f| f == "New Computer Modern"),
            "missing serif family: {families:?}"
        );
        assert!(
            families.iter().any(|f| f == "New Computer Modern Math"),
            "missing math family: {families:?}"
        );
        assert!(
            families.iter().any(|f| f == "New Computer Modern Mono"),
            "missing mono family: {families:?}"
        );
        assert!(
            families.iter().any(|f| f == "Inter"),
            "missing sans family: {families:?}"
        );
        assert!(
            families.iter().any(|f| f == "Font Awesome 6 Free"),
            "missing icon family: {families:?}"
        );
        assert!(
            families.iter().any(|f| f == "Font Awesome 6 Brands"),
            "missing brand family: {families:?}"
        );
    }

    #[test]
    fn registry_is_stable_across_calls() {
        let first = fonts().as_ptr() as usize;
        let second = fonts().as_ptr() as usize;
        assert_eq!(first, second);
    }
}
