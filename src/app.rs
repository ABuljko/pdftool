//! The window. Only GUI code in here: all PDF work goes through pdf.rs.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;

use anyhow::{Result, anyhow};
use eframe::egui::{self, Align, Color32, Layout, RichText};

use crate::pdf;

const ACCENT: Color32 = Color32::from_rgb(45, 110, 220);

const MAX_PAGE_WIDTH: f32 = 1000.0;

const TITLE_HEIGHT: f32 = 32.0;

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
    viewer: Option<Viewer>,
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
                    self.viewer = None;
                }
            });
        });
    }

    fn show_first_file(&mut self, ctx: &egui::Context) {
        if self.viewer.is_some() {
            return;
        }
        for file in &self.files {
            if let PageCount::Ready(count) = file.pages {
                self.viewer = Some(Viewer::open(file.path.clone(), count, ctx));
                return;
            }
        }
    }

    fn show_files(&mut self, ui: &mut egui::Ui) {
        let mut opened = None;
        let mut removed = None;
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                for (index, file) in self.files.iter().enumerate() {
                    let is_shown = match &self.viewer {
                        Some(viewer) => viewer.path == file.path,
                        None => false,
                    };
                    match show_file(ui, file, is_shown) {
                        Some(RowClick::View(page_count)) => {
                            let path = file.path.clone();
                            opened = Some(Viewer::open(path, page_count, ui.ctx()));
                        }
                        Some(RowClick::Remove) => removed = Some(index),
                        None => {}
                    }
                }
            });

        // Not inside the loop, because the loop is still reading the list.
        if opened.is_some() {
            self.viewer = opened;
        }
        if let Some(index) = removed {
            self.remove_file(index);
        }
    }

    fn remove_file(&mut self, index: usize) {
        self.files.remove(index);
        // The same file can be in the list twice, so check if one is left.
        if let Some(viewer) = &self.viewer
            && !self.files.iter().any(|file| file.path == viewer.path)
        {
            self.viewer = None;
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
        self.show_first_file(ui.ctx());

        let toolbar = egui::Frame::side_top_panel(ui.style()).inner_margin(8.0);
        egui::Panel::top("toolbar")
            .frame(toolbar)
            .show(ui, |ui| self.show_toolbar(ui, frame));
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.label(RichText::new(self.status()).weak());
        });
        if !self.files.is_empty() {
            egui::Panel::left("files")
                .default_size(340.0)
                .min_size(200.0)
                .show(ui, |ui| self.show_files(ui));
        }
        egui::CentralPanel::default().show(ui, |ui| {
            if is_hovering {
                let line = egui::Stroke::new(3.0, ACCENT);
                let area = ui.max_rect();
                ui.painter()
                    .rect_stroke(area, 8.0, line, egui::StrokeKind::Outside);
            }
            match &mut self.viewer {
                Some(viewer) => viewer.show(ui),
                None if self.files.is_empty() => show_welcome(ui),
                None => {}
            }
        });
    }
}

enum RowClick {
    View(usize),
    Remove,
}

fn show_file(ui: &mut egui::Ui, file: &OpenFile, is_shown: bool) -> Option<RowClick> {
    let mut click = None;

    // From right to left, so the name gets the space that is left over.
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let remove = ui.button("Remove");
            if remove.clicked() {
                click = Some(RowClick::Remove);
            }

            let mut pages = String::new();
            match &file.pages {
                PageCount::Loading(_) => {
                    ui.spinner();
                }
                PageCount::Ready(count) => pages = plural(*count, "page"),
                PageCount::Failed(_) => {}
            }

            let can_view = matches!(file.pages, PageCount::Ready(_));
            let name = egui::Button::selectable(is_shown, file_name(&file.path))
                .right_text(pages)
                .truncate();
            let size = egui::vec2(ui.available_width(), remove.rect.height());
            let path = file.path.to_string_lossy();
            let name = ui
                .add_enabled(can_view, name.min_size(size))
                .on_hover_text(path.clone())
                .on_disabled_hover_text(path);
            if let PageCount::Ready(count) = file.pages
                && name.clicked()
            {
                click = Some(RowClick::View(count));
            }
        });
    });
    if let PageCount::Failed(message) = &file.pages {
        ui.colored_label(ui.visuals().error_fg_color, message);
    }
    click
}

fn show_welcome(ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.4);
        ui.heading("Drop PDF files here");
        ui.label(RichText::new("or click Open PDFs…").weak());
    });
}

struct Viewer {
    path: PathBuf,
    /// Empty until the PDF is open.
    page_sizes: Vec<(f32, f32)>,
    pictures: HashMap<usize, Picture>,
    requests: Sender<Request>,
    answers: Receiver<Result<Answer>>,
    /// True while the thread draws a page. We wait for it before we ask for the
    /// next one, so scrolling fast doesn't leave a long queue of old pages.
    is_drawing: bool,
    error: Option<String>,
}

struct Request {
    index: usize,
    /// In pixels.
    width: f32,
}

enum Answer {
    Opened(Vec<(f32, f32)>),
    Drawn(Request, pdf::PageImage),
}

struct Picture {
    /// The width that was asked for. When the window is resized, it no longer
    /// matches and the page is drawn again.
    width: f32,
    texture: egui::TextureHandle,
}

impl Viewer {
    fn open(path: PathBuf, page_count: usize, ctx: &egui::Context) -> Viewer {
        let (requests, thread_requests) = mpsc::channel::<Request>();
        let (thread_answers, answers) = mpsc::channel();

        let thread_path = path.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            // Sending only fails if the viewer was closed. That's fine.
            let send = |answer| {
                let _ = thread_answers.send(answer);
                ctx.request_repaint();
            };
            let preview = match pdf::Preview::open(&thread_path, page_count) {
                Ok(preview) => preview,
                Err(err) => return send(Err(err)),
            };
            send(Ok(Answer::Opened(preview.page_sizes())));
            // This loop ends when the viewer is closed.
            for request in thread_requests {
                let image = preview.draw(request.index, request.width);
                send(image.map(|image| Answer::Drawn(request, image)));
            }
        });

        Viewer {
            path,
            page_sizes: Vec::new(),
            pictures: HashMap::new(),
            requests,
            answers,
            is_drawing: false,
            error: None,
        }
    }

    fn collect_answers(&mut self, ctx: &egui::Context) {
        loop {
            match self.answers.try_recv() {
                Ok(Ok(Answer::Opened(page_sizes))) => self.page_sizes = page_sizes,
                Ok(Ok(Answer::Drawn(request, image))) => {
                    self.is_drawing = false;
                    let size = [image.width, image.height];
                    let image = egui::ColorImage::from_rgba_unmultiplied(size, &image.pixels);
                    let texture = ctx.load_texture("page", image, egui::TextureOptions::LINEAR);
                    let picture = Picture {
                        width: request.width,
                        texture,
                    };
                    self.pictures.insert(request.index, picture);
                }
                Ok(Err(err)) => self.error = Some(error_text(&err, &self.path)),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    if self.error.is_none() {
                        self.error = Some("something went wrong while showing this PDF".into());
                    }
                    return;
                }
            }
        }
    }

    fn show(&mut self, ui: &mut egui::Ui) {
        self.collect_answers(ui.ctx());
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            return;
        }
        if self.page_sizes.is_empty() {
            ui.centered_and_justified(|ui| ui.spinner());
            return;
        }

        let width = ui.available_width().min(MAX_PAGE_WIDTH);
        let height_of = |(page_width, page_height)| TITLE_HEIGHT + width * page_height / page_width;
        let total_height = self.page_sizes.iter().copied().map(height_of).sum();

        let mut request = None;
        let mut near_pages = Vec::new();
        egui::ScrollArea::vertical()
            .id_salt(&self.path)
            .auto_shrink(false)
            .show_viewport(ui, |ui, screen| {
                ui.set_height(total_height);
                let left = ui.max_rect().center().x - width / 2.0;
                // Pages up to one screen away are drawn too, so they are ready when
                // they scroll in. The rest is skipped, or big PDFs would be slow.
                let near = screen.y_range().expand(screen.height());
                let mut top = 0.0;
                for index in 0..self.page_sizes.len() {
                    let height = height_of(self.page_sizes[index]);
                    if near.intersects(egui::Rangef::new(top, top + height)) {
                        let corner = egui::pos2(left, ui.max_rect().top() + top);
                        let area = egui::Rect::from_min_size(corner, egui::vec2(width, height));
                        let wanted = self.show_page(ui, index, area);
                        request = request.take().or(wanted);
                        near_pages.push(index);
                    }
                    top += height;
                }
            });
        // Forget the pictures that are far away, to save memory.
        self.pictures.retain(|index, _| near_pages.contains(index));

        if let Some(request) = request
            && !self.is_drawing
        {
            self.is_drawing = self.requests.send(request).is_ok();
        }
    }

    /// Returns a request if the page still has to be drawn.
    fn show_page(&self, ui: &mut egui::Ui, index: usize, area: egui::Rect) -> Option<Request> {
        let (title_area, area) = area.split_top_bottom_at_y(area.top() + TITLE_HEIGHT);
        let title = format!("Page {} of {}", index + 1, self.page_sizes.len());
        ui.put(title_area, egui::Label::new(RichText::new(title).weak()));

        ui.painter().rect_filled(area, 0.0, Color32::WHITE);
        let request = Request {
            index,
            width: (area.width() * ui.ctx().pixels_per_point()).round(),
        };
        let Some(picture) = self.pictures.get(&index) else {
            ui.put(area, egui::Spinner::new().color(Color32::GRAY));
            return Some(request);
        };
        let whole_picture = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter()
            .image(picture.texture.id(), area, whole_picture, Color32::WHITE);
        if picture.width == request.width {
            None
        } else {
            Some(request)
        }
    }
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

    fn app_with_files(names: &[&str], shown: &str) -> App {
        let files = names.iter().map(|name| OpenFile {
            path: PathBuf::from(name),
            pages: PageCount::Ready(1),
        });
        App {
            files: files.collect(),
            viewer: Some(Viewer::open(shown.into(), 1, &egui::Context::default())),
        }
    }

    #[test]
    fn removing_the_shown_file_closes_it() {
        let mut app = app_with_files(&["a.pdf", "b.pdf"], "b.pdf");
        app.remove_file(1);
        assert!(app.viewer.is_none());
    }

    #[test]
    fn removing_one_of_two_copies_keeps_the_file_open() {
        let mut app = app_with_files(&["a.pdf", "b.pdf", "b.pdf"], "b.pdf");
        app.remove_file(2);
        assert!(app.viewer.is_some());
    }

    #[test]
    fn an_error_shows_the_file_name_and_the_reason() {
        let path = PathBuf::from("some/folder/a.pdf");
        let err = anyhow!("it is gone").context(format!("could not read {}", path.display()));
        assert_eq!(error_text(&err, &path), "could not read a.pdf: it is gone");
    }
}
