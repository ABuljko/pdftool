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

    Ok(doc)
}

pub fn page_count(path: &Path) -> Result<usize> {
    let doc = load(path)?;
    Ok(doc.get_pages().len())
}
