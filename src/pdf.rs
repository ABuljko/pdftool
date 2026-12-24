use std::path::Path;

use anyhow::{Result, bail};
use lopdf::Document;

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
