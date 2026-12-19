use std::cmp::Ordering;
use std::path::Path;

use chrono::{DateTime, Local};
use eframe::egui::{self, *};
use rust_i18n::t;

use crate::controls::*;
use crate::{App, Dialog, Save, Version, open_directory};

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.2} MiB", bytes as f64 / 1048576.)
    } else {
        format!("{:.1} KiB", bytes as f64 / 1024.)
    }
}

fn heading(p: &Painter, at: Pos2, n: &str, name: &str) {
    label(p, at, n, bold(15.), ACCENT);
    label(p, at + vec2(30., 0.), name, bold(17.), TEXT);
}

impl App {
    pub fn page(&mut self, ui: &mut Ui) {
        let width = ui.available_width().min(1080.);
        let margin = (width * 0.045).round();
        let left = (ui.min_rect().left() + (ui.available_width() - width) * 0.5).round();
        let top = ui.min_rect().top();
        let banner_h = (width * 98. / 564.).round();
        let banner = area(left, top, width, banner_h);
        let x = left + margin;
        let w = width - 2. * margin;
        let gap = 32.;
        let column = ((w - gap) * 0.5).floor();
        let right = x + column + gap;
        let base = banner_h + 466. + if self.needs_reference() { 64. } else { 0. };
        // Scale row spacing before falling back to scrolling. Leave room
        // for the extra reference picker even in a small desktop window.
        let compact = ((base - ui.available_height()) / 112.).clamp(0., 1.);
        let extra = (ui.available_height() - base).clamp(0., 100.);
        let height = base + extra - compact * if self.needs_reference() { 112. } else { 102. };
        ui.set_min_size(vec2(width, height));
        self.header(ui, banner, margin);

        let p = ui.painter();
        let y = banner.bottom() + 14. - 4. * compact;
        heading(p, pos2(x, y), "01", &t!("source.heading"));
        self.library_button(ui, pos2(x + column, y));
        heading(p, pos2(right, y), "02", &t!("target.heading"));
        let note = match self.source.as_ref().map(|s| self.target.cmp(&s.version)) {
            Some(Ordering::Greater) => t!("target.upgrade"),
            Some(Ordering::Less) => t!("target.downgrade"),
            Some(Ordering::Equal) => t!("target.copy"),
            None => t!("target.hint"),
        };
        p.text(
            pos2(x + w, y),
            Align2::RIGHT_CENTER,
            note,
            FontId::proportional(13.),
            SUB,
        );
        let h = 190. + extra * 0.45 - 36. * compact;
        let source = area(x, y + 30. - 6. * compact, column, h);
        self.source_panel(ui, source);
        self.versions(ui, area(right, source.top(), x + w - right, h));
        let mut y = source.bottom() + 35. + extra * 0.2 - 9. * compact;
        if self.needs_reference() {
            self.reference_panel(ui, area(x, y - 16. + 3. * compact, w, 50. - 8. * compact));
            y += 64. - 10. * compact;
        }
        heading(p, pos2(x, y), "03", &t!("output.heading"));
        let out = area(x, y + 27. - 5. * compact, w, 56. - 6. * compact);
        self.output_panel(ui, out);
        let divider = out.bottom() + 26. + extra * 0.18 - 15. * compact;
        p.line_segment(
            [pos2(x, divider), pos2(x + w, divider)],
            Stroke::new(1., EDGE),
        );
        self.footer(
            ui,
            area(
                x,
                divider + 20. + extra * 0.09 - 11. * compact,
                w,
                52. - 8. * compact,
            ),
        );
    }

    fn header(&mut self, ui: &Ui, r: Rect, margin: f32) {
        let p = ui.painter();
        p.image(self.banner.id(), r, area(0., 0., 1., 1.), Color32::WHITE);
        let x = r.left() + margin;
        let mid = r.center().y;
        let y = mid - 40.;
        for i in 0..3 {
            let origin = pos2(x + 4. + i as f32 * 7., y - 6.);
            p.add(Shape::convex_polygon(
                vec![
                    origin,
                    origin + vec2(4., 0.),
                    origin + vec2(0., 12.),
                    origin + vec2(-4., 12.),
                ],
                ACCENT,
                Stroke::NONE,
            ));
        }
        label(p, pos2(x + 31., y), "VERA 20K", bold(15.), ACCENT);
        label(p, pos2(x - 1., mid), &t!("app.title"), bold(33.), TEXT);
        label(
            p,
            pos2(x, mid + 42.),
            &t!("app.subtitle", first = Version::FIRST, last = Version::LAST),
            FontId::proportional(14.),
            SUB,
        );
        let help = area(r.right() - margin - 80., r.top() + 14., 80., 32.);
        let buttons = crate::language::LANGUAGES.map(|(code, name)| {
            let width = p
                .layout_no_wrap(name.to_owned(), bold(13.), TEXT)
                .size()
                .x
                .ceil()
                + 24.;
            (code, name, width)
        });
        let width = buttons.iter().map(|(_, _, width)| width).sum::<f32>() + 6.;
        let language = area(help.left() - width - 10., help.top(), width, help.height());
        let fill = BG.gamma_multiply(0.90);
        let edge = Stroke::new(1., rgb(0x465468));
        p.rect(language, 16, fill, edge, StrokeKind::Inside);
        let locale = rust_i18n::locale();
        let mut left = language.left() + 3.;
        for (code, name, width) in buttons {
            let item = area(left, language.top() + 3., width, language.height() - 6.);
            left += width;
            let active = &*locale == code;
            let button = ui
                .interact(
                    item,
                    ui.make_persistent_id(("language", code)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(t!("app.language"));
            button.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, active, name));
            if active || button.hovered() || button.has_focus() {
                p.rect_filled(item, 13, if active { ACCENT } else { HOVER });
            }
            center(
                p,
                item.center(),
                name,
                bold(13.),
                if active { BG } else { TEXT },
            );
            if !active && button.clicked() {
                self.set_language(ui.ctx(), code);
            }
        }
        let res = action(ui, help, &t!("dialog.help"), true);
        p.rect(
            help,
            16,
            if res.hovered() { HOVER } else { fill },
            edge,
            StrokeKind::Inside,
        );
        icon(p, help.left_center() + vec2(20., 0.), Icon::Help, 17., TEXT);
        label(
            p,
            help.left_center() + vec2(35., 0.),
            &t!("app.help"),
            FontId::proportional(14.),
            TEXT,
        );
        if res.clicked() {
            self.dialog = Some(Dialog::Help);
        }
    }

    fn source_panel(&mut self, ui: &Ui, r: Rect) {
        let p = ui.painter();
        if let Some(src) = &self.source {
            panel(p, r, SURFACE, EDGE);
            let x = r.left() + 18.;
            let y = r.top() + 28.;
            icon(p, pos2(x + 10., y), Icon::File, 22., ACCENT);
            let file = area(x + 30., y - 16., r.width() - 165., 32.);
            clipped(p, file, &file_name(&src.path), bold(16.), TEXT);
            ui.interact(file, ui.scope_id().with("filename"), Sense::hover())
                .on_hover_text(src.path.display().to_string());
            let change = area(r.right() - 110., y - 16., 60., 32.);
            let res = action(ui, change, &t!("source.change"), true);
            center(
                p,
                change.center(),
                &t!("source.replace"),
                bold(13.),
                if res.hovered() { TEXT } else { ACCENT },
            );
            let clear = area(r.right() - 44., y - 15., 30., 30.);
            let remove =
                action(ui, clear, &t!("source.remove"), true).on_hover_text(t!("source.remove"));
            icon(
                p,
                clear.center(),
                Icon::Close,
                17.,
                if remove.hovered() { TEXT } else { SUB },
            );
            p.line_segment(
                [pos2(x, y + 24.), pos2(r.right() - 18., y + 24.)],
                Stroke::new(1., EDGE),
            );
            metadata(p, src, area(x, y + 31., r.width() - 36., r.height() - 68.));
            if res.clicked() {
                self.browse(false);
            }
            if remove.clicked() {
                self.source = None;
                self.reset_output();
            }
        } else if !self.library.catalog.saves.is_empty() {
            self.recent_saves(ui, r);
        } else {
            let res = action(ui, r, &t!("browser.pick_source"), true)
                .on_hover_text(t!("browser.pick_source_hint"));
            let edge = if res.hovered() { ACCENT } else { rgb(0x516781) };
            p.rect_filled(r, 10, if res.hovered() { HOVER } else { SURFACE });
            let mut points = Vec::new();
            for (corner, start) in [
                (r.left_top() + vec2(10., 10.), 2),
                (r.right_top() + vec2(-10., 10.), 3),
                (r.right_bottom() - vec2(10., 10.), 0),
                (r.left_bottom() + vec2(10., -10.), 1),
            ] {
                for i in 0..=6 {
                    let angle = (start as f32 + i as f32 / 6.) * std::f32::consts::FRAC_PI_2;
                    points.push(corner + Vec2::angled(angle) * 10.);
                }
            }
            points.push(points[0]);
            p.extend(Shape::dashed_line(&points, Stroke::new(1.25, edge), 6., 5.));
            let c = r.center();
            disk(
                p,
                c - vec2(0., 33.),
                if res.hovered() { HOVER } else { SURFACE },
            );
            center(p, c + vec2(0., 18.), &t!("source.drop"), bold(16.), TEXT);
            center(
                p,
                c + vec2(0., 49.),
                &if self.library.scanning() {
                    t!("source.search")
                } else if !self.library.catalog.errors.is_empty() {
                    t!("source.failed")
                } else if self.library.catalog.folders.is_empty() {
                    t!("source.missing")
                } else {
                    t!("source.empty")
                },
                FontId::proportional(14.),
                SUB,
            );
            if res.clicked() {
                self.browse(false);
            }
        }
    }

    fn versions(&mut self, ui: &Ui, r: Rect) {
        let p = ui.painter();
        let columns = 3;
        let rows = Version::all().len().div_ceil(columns);
        let w = (r.width() + 9.) / columns as f32;
        let h = (r.height() + 9.) / rows as f32;
        for (i, v) in Version::all().enumerate() {
            let b = area(
                r.left() + (i % columns) as f32 * w,
                r.top() + (i / columns) as f32 * h,
                w - 9.,
                h - 9.,
            )
            .round();
            let selected = v == self.target;
            let res = ui
                .interact(b, ui.make_persistent_id(v.name()), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            res.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, v.name()));
            let (fill, edge, color) = if selected {
                (rgb(0x3b2d2b), ACCENT, ACCENT)
            } else if res.hovered() || res.has_focus() {
                (HOVER, rgb(0x6983a3), TEXT)
            } else {
                (SURFACE, EDGE, rgb(0xdce6f3))
            };
            panel(p, b, fill, edge);
            center(p, b.center(), v.name(), bold(16.), color);
            if selected {
                icon(
                    p,
                    b.right_center() - vec2(17., 0.),
                    Icon::Check,
                    15.,
                    ACCENT,
                );
            }
            if res.clicked() && !selected {
                self.target = v;
                self.reset_output();
            }
        }
    }

    fn reference_panel(&mut self, ui: &Ui, r: Rect) {
        let p = ui.painter();
        let button = if self.reference.is_none() {
            t!("reference.choose")
        } else {
            t!("reference.change")
        };
        let res = action(ui, r, &button, true);
        let (color, text) = if let Some(other) = &self.reference {
            (
                SUCCESS,
                t!("reference.selected", name = file_name(&other.path)),
            )
        } else {
            (WARN, t!("reference.hint", version = self.target))
        };
        panel(p, r, if res.hovered() { HOVER } else { SURFACE }, EDGE);
        icon(
            p,
            r.left_center() + vec2(25., 0.),
            if self.reference.is_some() {
                Icon::Check
            } else {
                Icon::Info
            },
            19.,
            color,
        );
        clipped(
            p,
            area(r.left() + 45., r.top(), r.width() - 212., r.height()),
            &text,
            FontId::proportional(14.),
            color,
        );
        center(
            p,
            r.right_center() - vec2(82., 0.),
            &button,
            bold(14.),
            ACCENT,
        );
        if res.clicked() {
            if self.library.catalog.saves.is_empty() {
                self.browse(true);
            } else {
                self.dialog = Some(Dialog::Library { reference: true });
            }
        }
    }

    fn output_panel(&mut self, ui: &Ui, r: Rect) {
        let p = ui.painter();
        let enabled = self.source.is_some();
        let res = action(ui, r, &t!("output.choose"), enabled);
        panel(
            p,
            r,
            if res.hovered() && enabled {
                HOVER
            } else {
                SURFACE
            },
            EDGE,
        );
        icon(p, r.left_center() + vec2(28., 0.), Icon::Folder, 22., SUB);
        let text = area(r.left() + 50., r.top(), r.width() - 155., r.height());
        if enabled {
            clipped(
                p,
                text.with_max_y(text.top() + 32.),
                &file_name(&self.output),
                bold(15.),
                TEXT,
            );
            let parent = self
                .output
                .parent()
                .unwrap_or(Path::new("."))
                .display()
                .to_string();
            clipped(
                p,
                text.with_min_y(text.top() + 27.),
                &parent,
                FontId::proportional(13.),
                SUB,
            );
            res.clone().on_hover_text(self.output.display().to_string());
        } else {
            label(
                p,
                text.left_center(),
                &t!("output.hint"),
                FontId::proportional(14.),
                SUB,
            );
        }
        let x = r.right() - 84.;
        p.line_segment(
            [pos2(x, r.top() + 15.), pos2(x, r.bottom() - 15.)],
            Stroke::new(1., EDGE),
        );
        center(
            p,
            r.right_center() - vec2(42., 0.),
            &t!("output.change"),
            bold(14.),
            if enabled { ACCENT } else { SUB },
        );
        if enabled && res.clicked() {
            self.choose_output();
        }
    }

    fn footer(&mut self, ui: &Ui, r: Rect) {
        let p = ui.painter();
        let order = self.source.as_ref().map(|s| self.target.cmp(&s.version));
        let (symbol, color, message) = match order {
            Some(Ordering::Less) => (Icon::Alert, WARN, t!("footer.downgrade")),
            Some(Ordering::Equal) => (Icon::Info, SUB, t!("footer.copy")),
            _ => (Icon::Shield, SUB, t!("footer.local")),
        };
        icon(p, r.left_center() + vec2(10., 0.), symbol, 20., color);
        label(
            p,
            r.left_center() + vec2(30., 0.),
            &message,
            FontId::proportional(14.),
            color,
        );
        let b = r.with_min_x(r.right() - 196.);
        let enabled = self.ready();
        let title = if self.worker.is_some() {
            t!("footer.busy")
        } else if order == Some(Ordering::Equal) {
            t!("footer.duplicate")
        } else {
            t!("footer.start")
        };
        let res = action(ui, b, &title, enabled);
        let (fill, fg) = if enabled {
            (if res.hovered() { rgb(0xffc195) } else { ACCENT }, BG)
        } else {
            (rgb(0x2b394b), rgb(0x98aabe))
        };
        p.rect_filled(b, 10, fill);
        center(p, b.center() - vec2(16., 0.), &title, bold(17.), fg);
        if self.worker.is_some() {
            Spinner::new().color(fg).paint_at(
                ui,
                Rect::from_center_size(b.center() + vec2(56., 0.), vec2(18., 18.)),
            );
        } else {
            icon(p, b.center() + vec2(55., 0.), Icon::Arrow, 20., fg);
        }
        if res.clicked() && enabled {
            self.start(ui.ctx());
        }
    }
}

pub(crate) fn save_time(timestamp: u64) -> String {
    i64::try_from(timestamp)
        .ok()
        .filter(|t| *t > 0)
        .and_then(|t| DateTime::from_timestamp(t, 0))
        .map(|t| {
            t.with_timezone(&Local)
                .format("%Y-%m-%d  %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| t!("meta.no_time").into())
}

fn metadata(p: &Painter, src: &Save, r: Rect) {
    let h = &src.head;
    let time = save_time(h.timestamp);
    let storage = if h.compressed {
        t!("meta.compressed")
    } else {
        t!("meta.plain")
    };
    let desc = if h.description.is_empty() {
        t!("meta.untitled")
    } else {
        (&h.description).into()
    };
    let lines = [
        (
            t!("meta.version"),
            format!("{}  ·  {}  ·  {storage}", src.version, size(src.size)),
        ),
        (t!("meta.description"), desc.into_owned()),
        (t!("meta.map"), h.map_name.clone()),
        (
            t!("meta.progress"),
            t!("meta.tick", tick = h.tick, time = time).into_owned(),
        ),
    ];
    let h = r.height() / lines.len() as f32;
    let key_font = FontId::proportional(13.);
    let value_x = lines
        .iter()
        .map(|(name, _)| {
            p.layout_no_wrap(name.to_string(), key_font.clone(), SUB)
                .size()
                .x
                + 14.
        })
        .fold(55., f32::max);
    for (i, (name, value)) in lines.iter().enumerate() {
        let line = area(r.left(), r.top() + i as f32 * h, r.width(), h);
        label(p, line.left_center(), name, FontId::proportional(13.), SUB);
        let (font, color) = if i == 0 {
            (bold(14.), SUCCESS)
        } else {
            (FontId::proportional(14.), TEXT)
        };
        clipped(
            p,
            line.with_min_x(line.left() + value_x),
            value,
            font,
            color,
        );
    }
}

impl App {
    pub fn show_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &self.dialog else { return };
        let (title, color) = match dialog {
            Dialog::Library { reference } => return self.library_dialog(ctx, *reference),
            Dialog::Help => (t!("dialog.help"), ACCENT),
            Dialog::Done(_) => (t!("dialog.done"), SUCCESS),
            Dialog::Error(_) => (t!("dialog.error"), WARN),
        };
        let mut close = false;
        let mut folder_error = None;
        let modal = Modal::new(Id::unique(title.as_ref()))
            .frame(
                Frame::window(&ctx.global_style())
                    .inner_margin(25)
                    .corner_radius(16),
            )
            .backdrop_color(Color32::from_black_alpha(165))
            .show(ctx, |ui| {
                ui.set_width(460.);
                ui.label(RichText::new(title).font(bold(22.)).color(color));
                ui.add_space(6.);
                ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 195.).max(120.))
                    .show(ui, |ui| {
                        ui.set_min_width(440.);
                        match dialog {
                            Dialog::Library { .. } => unreachable!(),
                            Dialog::Help => {
                                for (heading, body) in [
                                    (t!("browser.title"), t!("help.find")),
                                    (t!("help.select"), t!("help.select_body")),
                                    (t!("help.target"), t!("help.target_body")),
                                    (t!("help.legacy"), t!("help.legacy_body")),
                                    (t!("help.load"), t!("help.load_body")),
                                ] {
                                    ui.label(RichText::new(heading).font(bold(15.)));
                                    ui.label(RichText::new(body).color(SUB));
                                    ui.add_space(5.);
                                }
                                ui.label(
                                    RichText::new(t!(
                                        "help.about",
                                        version = env!("CARGO_PKG_VERSION")
                                    ))
                                    .size(12.)
                                    .color(SUB),
                                );
                            }
                            Dialog::Error(message) => {
                                ui.label(message);
                                ui.label(RichText::new(t!("dialog.original")).color(SUB));
                            }
                            Dialog::Done(report) => {
                                ui.label(
                                    RichText::new(t!(
                                        "dialog.summary",
                                        version = self.target,
                                        size = size(report.size as u64)
                                    ))
                                    .color(SUB),
                                );
                                ui.label(report.path.display().to_string());
                                ui.add_space(4.);
                                if !report.omitted.is_empty() {
                                    ui.label(RichText::new(t!("dialog.omitted")).color(WARN));
                                    ui.collapsing(
                                        t!("dialog.fields", count = report.omitted.len()),
                                        |ui| {
                                            for name in &report.omitted {
                                                ui.monospace(*name);
                                            }
                                        },
                                    );
                                } else {
                                    ui.label(RichText::new(t!("dialog.validated")).color(SUCCESS));
                                }
                            }
                        }
                    });
                ui.add_space(8.);
                ui.horizontal(|ui| {
                    if let Dialog::Done(report) = dialog {
                        if ui.button(t!("dialog.open")).clicked()
                            && let Err(e) = open_directory(&report.path)
                        {
                            folder_error = Some(format!("{e:#}"));
                        }
                        if ui.button(t!("dialog.copy")).clicked() {
                            ctx.copy_text(report.path.display().to_string());
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = ui
                            .add(
                                Button::new(
                                    RichText::new(t!("dialog.ok")).font(bold(14.)).color(BG),
                                )
                                .fill(ACCENT)
                                .min_size(vec2(82., 36.))
                                .corner_radius(7),
                            )
                            .clicked();
                    });
                });
            });
        if close || modal.should_close() {
            self.dialog = None;
        }
        if let Some(e) = folder_error {
            self.dialog = Some(Dialog::Error(e));
        }
    }
}
