#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

rust_i18n::i18n!("locales/ui", fallback = "zh-CN");

mod browser;
mod controls;
mod language;
mod library;
mod locations;
mod view;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use eframe::egui::{self, *};
use rust_i18n::t;
use vera20k_migrate::{Report, Save, Version, check_reference, migrate_file};

fn main() -> eframe::Result {
    language::init();
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title(t!("app.window").into_owned())
            .with_icon(controls::window_icon())
            .with_inner_size([940., 668.])
            .with_min_inner_size([760., 550.])
            .with_drag_and_drop(true),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "vera20k-migrate",
        options,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    )
}

enum Dialog {
    Help,
    Library { reference: bool },
    Error(String),
    Done(Report),
}

struct App {
    banner: TextureHandle,
    library: library::Library,
    source: Option<Save>,
    target: Version,
    reference: Option<Save>,
    output: PathBuf,
    worker: Option<Receiver<Result<Report>>>,
    dialog: Option<Dialog>,
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        controls::theme(ctx);
        let image = image::load_from_memory(include_bytes!("../assets/horizon.png"))
            .expect("embedded illustration")
            .into_rgba8();
        let pixels = ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        );
        let mut app = Self {
            banner: ctx.load_texture("horizon", pixels, TextureOptions::NEAREST),
            library: library::Library::new(),
            source: None,
            target: Version::LAST,
            reference: None,
            output: PathBuf::new(),
            worker: None,
            dialog: None,
        };
        if let Some(path) = std::env::args_os().nth(1) {
            app.open_path(ctx, path.into(), false);
        }
        if !app.library.scanning() {
            app.library.refresh(ctx);
        }
        app
    }

    fn needs_reference(&self) -> bool {
        self.target.requires_rules()
            && self
                .source
                .as_ref()
                .is_some_and(|s| s.version != self.target)
    }

    fn ready(&self) -> bool {
        self.worker.is_none()
            && self.source.is_some()
            && (!self.needs_reference() || self.reference.is_some())
    }

    fn reset_output(&mut self) {
        self.output = self
            .source
            .as_ref()
            .map(|s| s.suggested_path(self.target))
            .unwrap_or_default();
        self.reference = None;
    }

    fn open_path(&mut self, ctx: &egui::Context, path: PathBuf, reference: bool) {
        if path.is_dir() {
            self.library
                .set_folder(ctx, Some(std::path::absolute(&path).unwrap_or(path)));
            self.dialog = Some(Dialog::Library { reference });
        } else {
            self.load(path, reference);
        }
    }

    fn load(&mut self, path: PathBuf, reference: bool) {
        let result = Save::inspect(path).and_then(|save| {
            if reference {
                let src = self
                    .source
                    .as_ref()
                    .with_context(|| t!("errors.no_source"))?;
                check_reference(&src.head, self.target, &save.head)?;
                self.reference = Some(save);
            } else {
                self.source = Some(save);
                self.reset_output();
            }
            Ok(())
        });
        self.dialog = result.err().map(|e| Dialog::Error(format!("{e:#}")));
    }

    fn browse(&mut self, reference: bool) {
        let title = if reference {
            t!("picker.reference")
        } else {
            t!("browser.pick_source")
        };
        let mut dialog = rfd::FileDialog::new()
            .set_title(title)
            .add_filter(t!("picker.saves"), &["sav", "bin"])
            .add_filter(t!("picker.all"), &["*"]);
        if let Some(parent) = self
            .source
            .as_ref()
            .and_then(|s| s.path.parent())
            .or_else(|| self.library.folder())
        {
            dialog = dialog.set_directory(parent);
        }
        if let Some(path) = dialog.pick_file() {
            self.load(path, reference);
        }
    }

    fn choose_output(&mut self) {
        let Some(parent) = self.output.parent() else {
            return;
        };
        let Some(name) = self.output.file_name() else {
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .set_title(t!("picker.output"))
            .add_filter(t!("picker.saves"), &["sav", "bin"])
            .set_directory(parent)
            .set_file_name(name.to_string_lossy())
            .save_file()
        else {
            return;
        };
        if path.exists() {
            self.dialog = Some(Dialog::Error(t!("errors.exists").into_owned()));
        } else if !matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("sav" | "bin")
        ) {
            self.dialog = Some(Dialog::Error(t!("errors.extension").into_owned()));
        } else {
            self.output = path;
        }
    }

    fn start(&mut self, ctx: &egui::Context) {
        if !self.ready() {
            return;
        }
        let Some(src) = self.source.clone() else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let to = self.target;
        let reference = self.reference.clone();
        let path = self.output.clone();
        let task = std::thread::Builder::new()
            .name("migration".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                let _ = tx.send(migrate_file(&src, to, reference.as_ref(), &path));
                ctx.request_repaint();
            });
        match task {
            Ok(_) => self.worker = Some(rx),
            Err(e) => self.dialog = Some(Dialog::Error(t!("errors.start", error = e).into_owned())),
        }
    }

    fn update_worker(&mut self, ctx: &egui::Context) {
        let Some(worker) = &self.worker else { return };
        let result = match worker.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(80));
                if ctx.input(|i| i.viewport().close_requested()) {
                    ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                }
                return;
            }
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!(t!("errors.interrupted"))),
        };
        self.worker = None;
        self.dialog = Some(match result {
            Ok(report) => {
                self.library.refresh(ctx);
                if let Some(src) = &self.source {
                    self.output = src.suggested_path(self.target);
                }
                Dialog::Done(report)
            }
            Err(err) => {
                let causes: Vec<_> = err.chain().map(ToString::to_string).collect();
                Dialog::Error(causes.into_iter().rev().collect::<Vec<_>>().join("\n"))
            }
        });
    }
}

fn open_directory(path: &Path) -> Result<()> {
    let parent = path.parent().with_context(|| t!("errors.no_output"))?;
    let folder = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    ensure!(folder.is_dir(), t!("errors.missing_output"));
    let program = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program)
        .arg(std::path::absolute(folder)?)
        .spawn()
        .with_context(|| t!("errors.open_output"))?;
    Ok(())
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.library.poll(&ctx);
        self.update_worker(&ctx);
        let available =
            self.worker.is_none() && matches!(self.dialog, None | Some(Dialog::Library { .. }));
        if available {
            let reference = matches!(self.dialog, Some(Dialog::Library { reference: true }));
            let dropped = ctx.input(|i| i.raw.dropped_files.clone());
            if let [file] = &dropped[..] {
                self.open_path(&ctx, file.path().to_owned(), reference);
            } else if !dropped.is_empty() {
                self.dialog = Some(Dialog::Error(t!("errors.drop_one").into_owned()));
            } else if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::O)) {
                self.browse(reference);
            } else if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5))
                && !self.library.scanning()
            {
                self.library.refresh(&ctx);
            }
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(controls::BG))
            .show(ui, |ui| {
                if self.worker.is_some() {
                    ui.disable();
                }
                ScrollArea::vertical()
                    .auto_shrink([false; 2])
                    .show(ui, |ui| self.page(ui));
            });
        self.show_dialog(&ctx);
        if available && ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let p = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("drop")));
            let r = ctx.content_rect();
            p.rect_filled(r, 0, Color32::from_black_alpha(195));
            p.rect_stroke(
                r.shrink(18.),
                16,
                Stroke::new(2., controls::ACCENT),
                StrokeKind::Inside,
            );
            controls::center(
                &p,
                r.center(),
                &t!("app.drop"),
                controls::bold(24.),
                controls::TEXT,
            );
        }
    }
}
