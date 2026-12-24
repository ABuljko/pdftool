#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use lopdf::{Document, Object, dictionary};

/// The name must be different in every test, because the tests run at the same time.
fn temp_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)
}

/// Page n is 100 + n points wide, so a test can tell the pages apart.
fn build_doc(page_count: u32) -> Document {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();

    let mut kids = Vec::new();
    for n in 1..=page_count {
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), (100 + n).into(), 200.into()],
        });
        kids.push(Object::Reference(page_id));
    }

    let pages = dictionary! {
        "Type" => "Pages",
        "Kids" => kids,
        "Count" => page_count,
    };
    doc.objects.insert(pages_id, Object::Dictionary(pages));

    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    doc
}

fn save(mut doc: Document, name: &str) -> PathBuf {
    let path = temp_path(name);
    doc.save(&path).unwrap();
    path
}

fn make_pdf(name: &str, page_count: u32) -> PathBuf {
    save(build_doc(page_count), name)
}

fn pdftool(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pdftool"))
        .args(args)
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn info_prints_the_page_count() {
    let pdf = make_pdf("three-pages.pdf", 3);

    let output = pdftool(&["info", pdf.to_str().unwrap()]);

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stdout(&output).contains("3 pages"), "{}", stdout(&output));
}

#[test]
fn info_says_page_for_one_page() {
    let pdf = make_pdf("one-page.pdf", 1);

    let output = pdftool(&["info", pdf.to_str().unwrap()]);

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stdout(&output).contains("1 page\n") || stdout(&output).contains("1 page\r\n"));
}

#[test]
fn info_reports_a_missing_file() {
    let missing = temp_path("does-not-exist.pdf");

    let output = pdftool(&["info", missing.to_str().unwrap()]);

    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("file not found"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn info_reports_a_file_that_is_not_a_pdf() {
    let not_a_pdf = temp_path("not-a-pdf.pdf");
    std::fs::write(&not_a_pdf, "hello, I am a text file").unwrap();

    let output = pdftool(&["info", not_a_pdf.to_str().unwrap()]);

    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("is not a PDF"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn info_reports_a_folder() {
    let output = pdftool(&["info", env!("CARGO_TARGET_TMPDIR")]);

    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("is a folder"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn info_counts_pages_inside_a_group() {
    let mut doc = build_doc(3);
    let old_pages = doc.catalog().unwrap().get(b"Pages").unwrap().clone();
    let new_pages = doc.add_object(dictionary! {
        "Type" => "Pages",
        "Kids" => vec![old_pages],
        "Count" => 3,
    });
    doc.catalog_mut().unwrap().set("Pages", new_pages);
    let pdf = save(doc, "page-group.pdf");

    let output = pdftool(&["info", pdf.to_str().unwrap()]);

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stdout(&output).contains("3 pages"), "{}", stdout(&output));
}

#[test]
fn info_does_not_panic_when_nobody_reads_the_output() {
    let pdf = make_pdf("closed-output.pdf", 1);

    let mut child = Command::new(env!("CARGO_BIN_EXE_pdftool"))
        .args(["info", pdf.to_str().unwrap()])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let output = child.wait_with_output().unwrap();

    assert!(!stderr(&output).contains("panicked"), "{}", stderr(&output));
}

#[test]
fn merge_accepts_options_between_the_files() {
    let output = pdftool(&["merge", "a.pdf", "-o", "out.pdf", "b.pdf"]);

    // Merge is not built yet, but the arguments must be understood.
    assert!(
        stderr(&output).contains("not built yet"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn merge_needs_two_files() {
    let output = pdftool(&["merge", "a.pdf", "-o", "out.pdf"]);

    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("at least two"),
        "{}",
        stderr(&output)
    );
}
