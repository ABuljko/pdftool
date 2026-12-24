use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use lopdf::Document;

/// Graphics cards can't show pictures larger than 8192 pixels.
const MAX_PIXELS: f32 = 8000.0;

pub fn load(path: &Path) -> Result<Document> {
    if !path.exists() {
        bail!("file not found: {}", path.display());
    }
    if path.is_dir() {
        bail!("{} is a folder, not a PDF file", path.display());
    }

    let doc = match Document::load(path) {
        Ok(doc) => doc,
        Err(lopdf::Error::IO(err)) => bail!("could not read {}: {err}", path.display()),
        Err(_) => bail!("{} is not a PDF file, or it is damaged", path.display()),
    };

    // We refuse every encrypted file, even one that opens without a password:
    // lopdf decrypts those by itself, so a saved copy would lose its protection.
    // The first check finds the files lopdf decrypted, the second one the rest.
    if doc.was_encrypted() || doc.trailer.has(b"Encrypt") {
        bail!(
            "{} is password-protected, or protected against editing",
            path.display()
        );
    }

    if let Err(problem) = check_pages(&doc) {
        bail!("{} is damaged: {problem}", path.display());
    }

    Ok(doc)
}

/// Makes sure lopdf found every page. If it missed one, the page numbers
/// after it would be wrong, and we would silently pick the wrong pages.
fn check_pages(doc: &Document) -> Result<()> {
    let pages = doc.get_pages();
    if pages.is_empty() {
        bail!("it has no pages");
    }

    for (number, id) in &pages {
        if doc.get_dictionary(*id).is_err() {
            bail!("page {number} is missing or unreadable");
        }
    }

    let page_tree = doc.catalog()?.get_deref(b"Pages", doc)?.as_dict()?;
    let expected = page_tree.get_deref(b"Count", doc)?.as_i64()?;
    let found = pages.len();
    if expected != found as i64 {
        bail!("it should have {expected} pages, but {found} were found");
    }

    Ok(())
}

pub fn page_count(path: &Path) -> Result<usize> {
    let doc = load(path)?;
    Ok(doc.get_pages().len())
}

/// lopdf can't draw pages, so this uses hayro.
pub struct Preview {
    pdf: Pdf,
}

pub struct PageImage {
    pub width: usize,
    pub height: usize,
    /// Four bytes for each pixel: red, green, blue and alpha.
    pub pixels: Vec<u8>,
}

impl Preview {
    /// `page_count` is the number of pages lopdf found. If hayro finds another
    /// number, the page numbers in the window would not match the ones split and
    /// reorder use.
    pub fn open(path: &Path, page_count: usize) -> Result<Preview> {
        let bytes = fs::read(path).with_context(|| format!("could not read {}", path.display()))?;
        let Ok(pdf) = Pdf::new(bytes) else {
            bail!("{} can't be shown, it may be damaged", path.display());
        };

        let found = pdf.pages().len();
        if found != page_count {
            bail!(
                "{} can't be shown: its page count is {found} instead of {page_count}. \
                 If the file has changed, remove it and open it again.",
                path.display()
            );
        }
        Ok(Preview { pdf })
    }

    pub fn page_sizes(&self) -> Vec<(f32, f32)> {
        let pages = self.pdf.pages().iter();
        pages.map(|page| page.render_dimensions()).collect()
    }

    pub fn draw(&self, index: usize, width: f32) -> Result<PageImage> {
        let Some(page) = self.pdf.pages().get(index) else {
            bail!("there is no page {}", index + 1);
        };

        let (page_width, page_height) = page.render_dimensions();
        let scale = (width / page_width)
            .min(MAX_PIXELS / page_width)
            .min(MAX_PIXELS / page_height);
        let settings = PixmapSettings {
            // At least one pixel, even for a page that is extremely narrow or flat.
            x_scale: scale.max(1.5 / page_width),
            y_scale: scale.max(1.5 / page_height),
            bg_color: WHITE,
        };
        let image = hayro::render(
            page,
            &RenderCache::new(),
            &InterpreterSettings::default(),
            &RenderSettings::default(),
            &settings,
        );

        Ok(PageImage {
            width: image.width().into(),
            height: image.height().into(),
            pixels: image.data_as_u8_slice().to_vec(),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use lopdf::{Object, Stream, dictionary};

    /// The colors are PDF commands, for example "1 0 0 rg" for red.
    fn save_colored_pdf(name: &str, colors: &[&str]) -> std::path::PathBuf {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let mut kids = Vec::new();
        for color in colors {
            let commands = format!("{color} 0 0 100 200 re f");
            let content = doc.add_object(Stream::new(dictionary! {}, commands.into_bytes()));
            let page = doc.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), 100.into(), 200.into()],
                "Contents" => content,
            });
            kids.push(Object::Reference(page));
        }
        let count = colors.len() as u32;
        let pages = dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count };
        doc.objects.insert(pages_id, pages.into());
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog);

        let path = std::env::temp_dir().join(name);
        doc.save(&path).unwrap();
        path
    }

    #[test]
    fn preview_draws_the_right_page() {
        let path = save_colored_pdf("pdftool-preview.pdf", &["1 0 0 rg", "0 0 1 rg"]);
        let preview = Preview::open(&path, 2).unwrap();
        fs::remove_file(&path).unwrap();

        assert_eq!(preview.page_sizes(), [(100.0, 200.0), (100.0, 200.0)]);

        let red = preview.draw(0, 50.0).unwrap();
        assert_eq!((red.width, red.height), (50, 100));
        assert_eq!(red.pixels.len(), 50 * 100 * 4);
        assert_eq!(red.pixels[..4], [255, 0, 0, 255]);

        let blue = preview.draw(1, 50.0).unwrap();
        assert_eq!(blue.pixels[..4], [0, 0, 255, 255]);

        assert!(preview.draw(2, 50.0).is_err());
    }

    #[test]
    fn preview_limits_the_picture_size() {
        let path = save_colored_pdf("pdftool-preview-size.pdf", &["1 0 0 rg"]);
        let preview = Preview::open(&path, 1).unwrap();
        fs::remove_file(&path).unwrap();

        let image = preview.draw(0, 1_000_000.0).unwrap();

        assert!(image.height <= 8000, "{}", image.height);
    }

    #[test]
    fn preview_refuses_a_different_page_count() {
        let path = save_colored_pdf("pdftool-preview-count.pdf", &["1 0 0 rg"]);
        let result = Preview::open(&path, 2);
        fs::remove_file(&path).unwrap();

        let message = result.err().unwrap().to_string();
        assert!(
            message.contains("page count is 1 instead of 2"),
            "{message}"
        );
    }
}
