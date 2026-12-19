//! Recent saves on the start page and the full, filterable save browser.
use std::path::PathBuf;

use eframe::egui::{self, *};
use rust_i18n::t;

use crate::controls::*;
use crate::library::Library;
use crate::locations::directory_label;
use crate::view::{file_name, save_time};
use crate::{App, Dialog, Save, Version};

impl App {
    pub fn library_button(&mut self, ui: &Ui, end: Pos2) {
        let p = ui.painter();
        let count = self.library.catalog.saves.len();
        let text = if count > 0 {
            t!("browser.title_count", count = count)
        } else {
            t!("browser.title")
        };
        let title = p.layout_no_wrap(text.into_owned(), bold(14.), ACCENT);
        let r = area(
            end.x - title.size().x - 36.,
            end.y - 15.,
            title.size().x + 36.,
            30.,
        );
        let res = action(ui, r, &t!("browser.title"), true).on_hover_text(t!("browser.title_hint"));
        if res.hovered() {
            p.rect_filled(r, 7, HOVER);
        }
        icon(
            p,
            r.left_center() + vec2(13., 0.),
            Icon::Folder,
            18.,
            ACCENT,
        );
        p.galley(
            r.left_center() + vec2(28., -title.size().y / 2.),
            title,
            ACCENT,
        );
        if res.clicked() {
            self.dialog = Some(Dialog::Library { reference: false });
        }
    }

    pub fn recent_saves(&mut self, ui: &Ui, r: Rect) {
        let p = ui.painter();
        panel(p, r, SURFACE, EDGE);
        let saves = &self.library.catalog.saves;
        let count = saves.len().min(if r.height() < 195. { 2 } else { 3 });
        let h = ((r.height() - 43.) / count as f32).min(66.);
        let mut selected = None;
        for (i, save) in saves.iter().take(count).enumerate() {
            let line = area(
                r.left() + 5.,
                r.top() + 4. + h * i as f32,
                r.width() - 10.,
                h,
            );
            if save_row(ui, line, save, true) {
                selected = Some(save.path.clone());
            }
        }
        let bottom = r.with_min_y(r.top() + 6. + h * count as f32);
        p.hline(r.x_range().shrink(16.), bottom.top(), Stroke::new(1., EDGE));
        let manual = action(ui, bottom, &t!("browser.pick_source"), true)
            .on_hover_text(t!("browser.pick_source_hint"));
        let tall = bottom.height() >= 110.;
        if tall {
            disk(p, bottom.center() - vec2(0., 15.), SURFACE);
        }
        center(
            p,
            bottom.center() + vec2(0., if tall { 30. } else { 0. }),
            &t!("browser.drop"),
            bold(13.),
            if manual.hovered() { TEXT } else { ACCENT },
        );
        if let Some(path) = selected {
            self.load(path, false);
        } else if manual.clicked() {
            self.browse(false);
        }
    }

    pub fn library_dialog(&mut self, ctx: &egui::Context, reference: bool) {
        let mut manual = false;
        let mut close = false;
        let mut selected = None;
        let modal = Modal::new(Id::unique("save-browser"))
            .frame(
                Frame::window(&ctx.global_style())
                    .inner_margin(24)
                    .corner_radius(16),
            )
            .backdrop_color(Color32::from_black_alpha(172))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 100.).min(666.));
                ui.spacing_mut().button_padding = vec2(12., 7.);
                ui.horizontal(|ui| {
                    let title = if reference {
                        t!("browser.reference_title")
                    } else {
                        t!("browser.title")
                    };
                    ui.label(RichText::new(title).font(bold(22.)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let r = ui.allocate_space(vec2(30., 30.)).1;
                        let exit = action(ui, r, &t!("browser.close"), true);
                        icon(
                            ui.painter(),
                            r.center(),
                            Icon::Close,
                            20.,
                            if exit.hovered() { TEXT } else { SUB },
                        );
                        close = exit.clicked();
                        manual = ui
                            .add(button(&t!("browser.open")))
                            .on_hover_text("Ctrl+O")
                            .clicked();
                        if ui
                            .add_enabled(!self.library.scanning(), button(&t!("browser.refresh")))
                            .on_hover_text("F5")
                            .clicked()
                        {
                            self.library.refresh(ctx);
                        }
                    });
                });
                ui.add_space(4.);
                self.library.directory_controls(ui);
                ui.add_space(1.);
                let height = (ctx.content_rect().height() - 304.).clamp(135., 342.);
                selected = self.library.list(
                    ui,
                    height,
                    if reference {
                        self.source.as_ref().map(|s| (s, self.target))
                    } else {
                        None
                    },
                );
            });

        if close || modal.should_close() {
            self.dialog = None;
        } else if let Some(path) = selected {
            self.load(path, reference);
        } else if manual {
            self.browse(reference);
        }
    }
}

fn button(text: &str) -> Button<'_> {
    Button::new(RichText::new(text).font(bold(14.)).color(TEXT))
        .fill(HOVER)
        .stroke(Stroke::new(1., EDGE))
        .corner_radius(7)
}

impl Library {
    fn directory_controls(&mut self, ui: &mut Ui) {
        let r = ui.allocate_space(vec2(ui.available_width(), 66.)).1;
        let p = ui.painter();
        panel(p, r, BG, EDGE);
        icon(
            p,
            r.left_center() + vec2(25., 0.),
            Icon::Folder,
            22.,
            ACCENT,
        );
        let custom = self.custom.is_some();
        let resettable = custom || self.notice.is_some();
        let count = self.catalog.folders.len();
        let title = if custom {
            t!("browser.custom_folder")
        } else if count > 1 {
            t!("browser.auto_folders", count = count)
        } else {
            t!("browser.auto")
        };
        label(
            p,
            pos2(r.left() + 48., r.center().y - 11.),
            &title,
            bold(14.),
            TEXT,
        );
        let path = self
            .folder()
            .or(self.custom.as_deref())
            .map(directory_label)
            .unwrap_or_else(|| {
                if self.scanning() {
                    t!("browser.searching").into_owned()
                } else if !self.catalog.errors.is_empty() {
                    t!("browser.folder_failed").into_owned()
                } else {
                    t!("browser.folder_missing").into_owned()
                }
            });
        let choose = area(r.right() - 129., r.center().y - 17., 116., 34.);
        let reset = choose.translate(vec2(-116., 0.));
        let buttons_x = if resettable {
            reset.left()
        } else {
            choose.left()
        };
        let text = area(
            r.left() + 48.,
            r.center().y,
            buttons_x - r.left() - 60.,
            25.,
        );
        clipped(p, text, &path, FontId::proportional(13.), SUB);
        ui.interact(
            r.with_max_x(text.right()),
            ui.make_persistent_id("save-folders"),
            Sense::hover(),
        )
        .on_hover_ui(|ui| {
            if let Some(custom) = &self.custom {
                ui.label(self.folder().unwrap_or(custom).display().to_string());
            } else {
                for dir in &self.catalog.folders {
                    ui.label(dir.display().to_string());
                }
                if self.catalog.folders.is_empty() {
                    for dir in &self.catalog.missing {
                        ui.label(dir.display().to_string());
                    }
                    for error in &self.catalog.errors {
                        ui.label(error);
                    }
                }
            }
        });
        let choose_text = t!("browser.choose_folder");
        let select =
            action(ui, choose, &choose_text, true).on_hover_text(t!("browser.choose_folder_hint"));
        panel(
            p,
            choose,
            if select.hovered() {
                rgb(0x503a32)
            } else {
                rgb(0x3b2d2b)
            },
            rgb(0x78513e),
        );
        center(p, choose.center(), &choose_text, bold(14.), ACCENT);
        if resettable {
            let reset_text = t!("browser.reset");
            let reset_button =
                action(ui, reset, &reset_text, true).on_hover_text(t!("browser.reset_hint"));
            center(
                p,
                reset.center(),
                &reset_text,
                bold(14.),
                if reset_button.hovered() { TEXT } else { SUB },
            );
            if reset_button.clicked() {
                self.set_folder(ui.ctx(), None);
            }
        }
        if select.clicked() {
            let mut dialog = rfd::FileDialog::new().set_title(t!("browser.pick_folder"));
            if let Some(folder) = self.folder() {
                dialog = dialog.set_directory(folder);
            }
            if let Some(path) = dialog.pick_folder() {
                self.set_folder(ui.ctx(), Some(path));
            }
        }
    }

    fn list(
        &mut self,
        ui: &mut Ui,
        height: f32,
        reference: Option<(&Save, Version)>,
    ) -> Option<PathBuf> {
        ui.horizontal(|ui| {
            if let Some((_, version)) = reference {
                ui.label(
                    RichText::new(t!("browser.same_map", version = version))
                        .font(bold(15.))
                        .color(SUCCESS),
                );
            } else {
                ui.visuals_mut().widgets.inactive.weak_bg_fill = HOVER;
                ui.visuals_mut().widgets.inactive.bg_fill = HOVER;
                let all = t!("browser.all_versions");
                ComboBox::from_id_salt("source-version")
                    .width(142.)
                    .height((ui.ctx().content_rect().height() - 252.).clamp(180., 410.))
                    .selected_text(self.filter.map(Version::name).unwrap_or(all.as_ref()))
                    .show_ui(ui, |ui| {
                        ui.spacing_mut().button_padding = vec2(10., 4.);
                        ui.spacing_mut().item_spacing.y = 3.;
                        ui.visuals_mut().selection.bg_fill = rgb(0x34526b);
                        ui.selectable_value(&mut self.filter, None, all.as_ref());
                        for v in Version::all().rev() {
                            let n = self.catalog.saves.iter().filter(|s| s.version == v).count();
                            if n > 0 {
                                ui.selectable_value(
                                    &mut self.filter,
                                    Some(v),
                                    format!("{v}    ({n})"),
                                );
                            }
                        }
                    });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.scanning() {
                    ui.spinner();
                }
                ui.label(
                    RichText::new(t!("browser.newest_first"))
                        .size(13.)
                        .color(SUB),
                );
            });
        });
        let version = reference.map(|(_, v)| v).or(self.filter);
        let entries = self.catalog.matching(self.filter, reference);
        if entries.is_empty() {
            let r = ui.allocate_space(vec2(ui.available_width(), height)).1;
            let p = ui.painter();
            panel(p, r, BG, EDGE);
            disk(p, r.center() - vec2(0., 23.), BG);
            let message = if self.scanning() {
                t!("browser.loading")
            } else if self.catalog.folders.is_empty() && !self.catalog.errors.is_empty() {
                t!("browser.folder_failed")
            } else if reference.is_some() {
                t!("browser.no_reference")
            } else if self.filter.is_some() {
                t!("browser.no_version")
            } else if self.catalog.folders.is_empty() {
                t!("browser.no_folder")
            } else {
                t!("browser.empty_folder")
            };
            center(p, r.center() + vec2(0., 32.), &message, bold(15.), TEXT);
            self.status(ui, reference.is_some(), 0);
            return None;
        }
        let mut selected = None;
        ScrollArea::vertical()
            .id_salt((
                "save-rows",
                version.map(Version::name),
                reference.is_some(),
                &self.custom,
            ))
            .auto_shrink([false; 2])
            .max_height(height)
            .show_rows(ui, 62., entries.len(), |ui, rows| {
                for i in rows {
                    let row = ui.allocate_space(vec2(ui.available_width() - 9., 62.)).1;
                    if save_row(ui, row, entries[i], false) {
                        selected = Some(entries[i].path.clone());
                    }
                }
            });
        self.status(ui, reference.is_some(), entries.len());
        selected
    }

    fn status(&self, ui: &mut Ui, reference: bool, count: usize) {
        let catalog = &self.catalog;
        let msg = if let Some(error) = &self.notice {
            Some((t!("browser.settings_error"), error.clone()))
        } else if !catalog.errors.is_empty() {
            Some((t!("browser.folder_error"), catalog.errors.join("\n")))
        } else if catalog.skipped > 0 {
            Some((
                t!("browser.skipped", count = catalog.skipped),
                t!("browser.skipped_hint").into_owned(),
            ))
        } else {
            None
        };
        ui.horizontal(|ui| {
            let hint = if reference {
                t!("browser.reference_hint")
            } else {
                t!("browser.row_hint")
            };
            ui.label(RichText::new(hint).size(13.).color(SUB));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let count = if reference || self.filter.is_some() {
                    t!("browser.matches", count = count)
                } else {
                    t!("browser.total", count = count)
                };
                ui.label(RichText::new(count).size(13.).color(SUB));
                if let Some((message, detail)) = msg {
                    ui.label(RichText::new(message).size(13.).color(WARN))
                        .on_hover_text(detail);
                }
            });
        });
    }
}

fn save_row(ui: &Ui, r: Rect, save: &Save, compact: bool) -> bool {
    let p = ui.painter();
    let response = ui
        .interact(
            r,
            ui.make_persistent_id(("save", &save.path)),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(save.path.display().to_string());
    let name = file_name(&save.path);
    response.widget_info(|| {
        WidgetInfo::labeled(Role::Button, true, format!("{name}  {}", save.version))
    });
    let active = response.hovered() || response.has_focus();
    if !compact {
        panel(
            p,
            r,
            if active { HOVER } else { BG },
            if active { ACCENT } else { EDGE },
        );
    } else if active {
        p.rect_filled(r, 7, HOVER);
    }
    let time = save_time(save.head.timestamp);
    let badge = Rect::from_center_size(
        r.right_center() - vec2(if compact { 42. } else { 207. }, 0.),
        vec2(62., 25.),
    );
    p.rect_filled(badge, 6, rgb(0x1d393c));
    center(p, badge.center(), save.version.name(), bold(13.), SUCCESS);
    let x = r.left() + if compact { 12. } else { 45. };
    let width = badge.left() - x - 10.;
    if !compact {
        icon(
            p,
            r.left_center() + vec2(23., 0.),
            Icon::File,
            21.,
            if active { ACCENT } else { SUB },
        );
        p.text(
            r.right_center() - vec2(16., 0.),
            Align2::RIGHT_CENTER,
            &time,
            FontId::proportional(14.),
            SUB,
        );
    }
    let meta = if compact {
        format!("{time}    ·    {}", save.head.map_name)
    } else if save.head.description.is_empty() {
        save.head.map_name.clone()
    } else {
        format!("{}    ·    {}", save.head.description, save.head.map_name)
    };
    let mid = r.center().y;
    clipped(
        p,
        area(x, mid - 23., width, 24.),
        &name,
        bold(15.),
        if active { ACCENT } else { TEXT },
    );
    clipped(
        p,
        area(x, mid + 1., width, 21.),
        &meta,
        FontId::proportional(13.),
        SUB,
    );
    response.clicked()
}
