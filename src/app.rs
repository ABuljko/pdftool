//! The window. Only GUI code in here: all PDF work goes through pdf.rs.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use anyhow::{Result, anyhow};
use eframe::egui::{self, Align, Color32, Layout, RichText};

use crate::pdf;

const ACCENT: Color32 = Color32::from_rgb(45, 110, 220);

pub fn run() -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 720.0])
            .with_min_inner_size([560.0, 320.0]),
        ..Default::default()
    };

    eframe::run_native(
        "pdftool",
        options,
        Box::new(|creation_context| {
            set_style(&creation_context.egui_ctx);
            Ok(Box::new(App::default()))
        }),
    )
    .map_err(|err| anyhow!("could not open the window: {err}"))
}

fn set_style(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        for font in style.text_styles.values_mut() {
            font.size *= 1.15;
        }
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.visuals.selection.bg_fill = ACCENT;
        style.visuals.selection.stroke.color = Color32::WHITE;
        style.visuals.error_fg_color = if style.visuals.dark_mode {
            Color32::from_rgb(255, 130, 120)
        } else {
            Color32::from_rgb(180, 35, 25)
        };
    });
}

#[derive(Default)]
struct App {
    files: Vec<OpenFile>,
}

struct OpenFile {
    path: PathBuf,
    pages: PageCount,
}

enum PageCount {
    Loading(Receiver<Result<usize>>),
    Ready(usize),
    Failed(String),
}

impl App {
    /// Counts the pages in the background, so a big file does not freeze the window.
    fn open_files(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        let mut jobs = Vec::new();
        for path in paths {
            let (sender, receiver) = mpsc::channel();
            jobs.push((path.clone(), sender));
            self.files.push(OpenFile {
                path,
                pages: PageCount::Loading(receiver),
            });
        }

        let ctx = ctx.clone();
        thread::spawn(move || {
            for (path, sender) in jobs {
                // Sending only fails if the file was removed from the list. That's fine.
                let _ = sender.send(pdf::page_count(&path));
                ctx.request_repaint();
            }
        });
    }

    fn collect_page_counts(&mut self) {
        for file in &mut self.files {
            let PageCount::Loading(receiver) = &file.pages else {
                continue;
            };
            file.pages = match receiver.try_recv() {
                Ok(Ok(count)) => PageCount::Ready(count),
                Ok(Err(err)) => PageCount::Failed(error_text(&err, &file.path)),
                Err(TryRecvError::Empty) => continue,
                Err(TryRecvError::Disconnected) => {
                    PageCount::Failed("something went wrong while reading this file".to_string())
                }
            };
        }
    }

    fn show_toolbar(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        ui.horizontal(|ui| {
            let text = RichText::new("Open PDFs…").color(Color32::WHITE);
            if ui.add(egui::Button::new(text).fill(ACCENT)).clicked() {
                let dialog = rfd::FileDialog::new()
                    .set_parent(frame)
                    .add_filter("PDF files", &["pdf"]);
                if let Some(paths) = dialog.pick_files() {
                    self.open_files(paths, ui.ctx());
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !self.files.is_empty() && ui.button("Clear list").clicked() {
                    self.files.clear();
                }
            });
        });
    }

    fn show_files(&mut self, ui: &mut egui::Ui) {
        let mut removed = None;
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                for (index, file) in self.files.iter().enumerate() {
                    if show_file(ui, file) {
                        removed = Some(index);
                    }
                }
            });

        // Not inside the loop, because the loop is still reading the list.
        if let Some(index) = removed {
            self.files.remove(index);
        }
    }

    fn status(&self) -> String {
        if self.files.is_empty() {
            return "No files open".to_string();
        }
        let mut pages = 0;
        for file in &self.files {
            if let PageCount::Ready(count) = file.pages {
                pages += count;
            }
        }
        let files = plural(self.files.len(), "file");
        format!("{files}, {}", plural(pages, "page"))
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.collect_page_counts();

        let (dropped, is_hovering) = ui.input(|input| {
            let files = &input.raw.dropped_files;
            let paths: Vec<PathBuf> = files.iter().map(|file| file.path().into()).collect();
            (paths, !input.raw.hovered_files.is_empty())
        });
        if !dropped.is_empty() {
            self.open_files(dropped, ui.ctx());
        }

        let toolbar = egui::Frame::side_top_panel(ui.style()).inner_margin(8.0);
        egui::Panel::top("toolbar")
            .frame(toolbar)
            .show(ui, |ui| self.show_toolbar(ui, frame));
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.label(RichText::new(self.status()).weak());
        });
        egui::CentralPanel::default().show(ui, |ui| {
            if is_hovering {
                let line = egui::Stroke::new(3.0, ACCENT);
                let area = ui.max_rect();
                ui.painter()
                    .rect_stroke(area, 8.0, line, egui::StrokeKind::Outside);
            }
            if self.files.is_empty() {
                show_welcome(ui);
            } else {
                self.show_files(ui);
            }
        });
    }
}

/// Returns true when Remove was clicked.
fn show_file(ui: &mut egui::Ui, file: &OpenFile) -> bool {
    let mut is_removed = false;

    // From right to left, so the name gets the space that is left over.
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            is_removed = ui.button("Remove").clicked();
            match &file.pages {
                PageCount::Loading(_) => {
                    ui.spinner();
                }
                PageCount::Ready(count) => {
                    ui.label(plural(*count, "page"));
                }
                PageCount::Failed(_) => {}
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(file_name(&file.path)).truncate())
                    .on_hover_text(file.path.to_string_lossy());
            });
        });
    });
    if let PageCount::Failed(message) = &file.pages {
        ui.colored_label(ui.visuals().error_fg_color, message);
    }
    is_removed
}

fn show_welcome(ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.4);
        ui.heading("Drop PDF files here");
        ui.label(RichText::new("or click Open PDFs…").weak());
    });
}

fn file_name(path: &Path) -> String {
    match path.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => path.display().to_string(),
    }
}

/// The error holds the full path, but here the file name is enough.
fn error_text(err: &anyhow::Error, path: &Path) -> String {
    // {:#} also adds the reason, for example ": access is denied".
    let text = format!("{err:#}");
    text.replace(&path.display().to_string(), &file_name(path))
}

fn plural(count: usize, word: &str) -> String {
    if count == 1 {
        format!("{count} {word}")
    } else {
        format!("{count} {word}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_shows_the_file_name_and_the_reason() {
        let path = PathBuf::from("some/folder/a.pdf");
        let err = anyhow!("it is gone").context(format!("could not read {}", path.display()));
        assert_eq!(error_text(&err, &path), "could not read a.pdf: it is gone");
    }
}
