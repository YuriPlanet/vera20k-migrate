use eframe::egui::{self, *};
use std::path::Path;

pub const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const BG: Color32 = rgb(0x101824);
pub const SURFACE: Color32 = rgb(0x182332);
pub const HOVER: Color32 = rgb(0x223244);
pub const EDGE: Color32 = rgb(0x304054);
pub const TEXT: Color32 = rgb(0xf1f5fb);
pub const SUB: Color32 = rgb(0xa5b4c9);
pub const ACCENT: Color32 = rgb(0xffab75);
pub const SUCCESS: Color32 = rgb(0x77dbb5);
pub const WARN: Color32 = rgb(0xffc480);

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn theme(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let windows = std::env::var_os("WINDIR").unwrap_or_else(|| "C:/Windows".into());
    let dir = Path::new(&windows).join("Fonts");
    let mut regular = fonts.families[&FontFamily::Proportional].clone();
    let mut strong = regular.clone();
    for (name, heavy, paths) in [
        (
            "chinese",
            false,
            vec![
                dir.join("msyh.ttc"),
                dir.join("simhei.ttf"),
                "/System/Library/Fonts/PingFang.ttc".into(),
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc".into(),
                "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc".into(),
            ],
        ),
        (
            "chinese-bold",
            true,
            vec![
                dir.join("msyhbd.ttc"),
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc".into(),
            ],
        ),
        ("latin", false, vec![dir.join("segoeui.ttf")]),
        ("latin-bold", true, vec![dir.join("seguisb.ttf")]),
    ] {
        if let Some(bytes) = paths.iter().find_map(|path| std::fs::read(path).ok()) {
            fonts
                .font_data
                .insert(name.into(), FontData::from_owned(bytes).into());
            let names = if heavy { &mut strong } else { &mut regular };
            names.insert(0, name.into());
        }
    }
    if !fonts.font_data.contains_key("chinese-bold") {
        strong = regular.clone();
    }
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(bold(12.).family, strong);
    ctx.set_fonts(fonts);
    ctx.set_theme(ThemePreference::Dark);
    ctx.global_style_mut(|s| {
        s.visuals.panel_fill = BG;
        s.visuals.window_fill = SURFACE;
        s.visuals.window_stroke = Stroke::new(1., EDGE);
        s.visuals.override_text_color = Some(TEXT);
        s.visuals.hyperlink_color = ACCENT;
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(14.));
        s.text_styles.insert(TextStyle::Button, bold(14.));
        s.spacing.item_spacing = vec2(8., 8.);
        s.spacing.button_padding = vec2(15., 9.);
    });
}

pub fn area(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

pub fn panel(p: &Painter, r: Rect, fill: Color32, edge: Color32) {
    p.rect(r, 9, fill, Stroke::new(1., edge), StrokeKind::Inside);
}

pub fn label(p: &Painter, origin: Pos2, text: &str, font: FontId, color: Color32) {
    p.text(origin, Align2::LEFT_CENTER, text, font, color);
}

pub fn center(p: &Painter, origin: Pos2, text: &str, font: FontId, color: Color32) {
    p.text(origin, Align2::CENTER_CENTER, text, font, color);
}

/// User-provided names and paths must stay on one line even when they
/// contain line breaks or many more characters than fit in this window.
pub fn clipped(p: &Painter, r: Rect, text: &str, font: FontId, color: Color32) {
    let line: String = text
        .chars()
        .take(512)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut job = egui::text::LayoutJob::simple_singleline(line, font, color);
    job.wrap.max_width = r.width();
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = p.layout_job(job);
    p.with_clip_rect(p.clip_rect().intersect(r)).galley(
        r.left_center() - vec2(0., galley.size().y / 2.),
        galley,
        color,
    );
}

pub fn action(ui: &Ui, r: Rect, name: &str, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(r, ui.make_persistent_id(name), sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
    if enabled {
        if response.has_focus() {
            ui.painter().rect_stroke(
                r.expand(3.),
                10,
                Stroke::new(1., ACCENT),
                StrokeKind::Outside,
            );
        }
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

#[derive(Clone, Copy)]
pub enum Icon {
    Folder,
    File,
    Shield,
    Check,
    Arrow,
    Info,
    Help,
    Close,
    Alert,
}

pub fn icon(p: &Painter, at: Pos2, icon: Icon, size: f32, color: Color32) {
    let scale = size / 24.;
    let pt = |x, y| at + vec2(x - 12., y - 12.) * scale;
    let stroke = Stroke::new(1.9 * scale, color);
    let path = |points: &[(f32, f32)]| {
        p.add(Shape::line(
            points.iter().map(|&(x, y)| pt(x, y)).collect(),
            stroke,
        ));
    };
    match icon {
        Icon::Folder => {
            path(&[
                (2., 18.),
                (2., 5.),
                (3., 4.),
                (9., 4.),
                (12., 7.),
                (19., 7.),
                (20., 8.),
                (20., 10.),
            ]);
            path(&[
                (2., 19.),
                (5., 10.),
                (22., 10.),
                (19., 20.),
                (3., 20.),
                (2., 19.),
            ]);
        }
        Icon::File => {
            path(&[
                (14., 2.),
                (5., 2.),
                (5., 22.),
                (20., 22.),
                (20., 8.),
                (14., 2.),
                (14., 8.),
                (20., 8.),
            ]);
            path(&[(9., 13.), (16., 13.)]);
            path(&[(9., 17.), (14., 17.)]);
        }
        Icon::Shield => {
            path(&[
                (12., 2.),
                (21., 5.5),
                (20., 14.),
                (17., 19.),
                (12., 22.),
                (7., 19.),
                (4., 14.),
                (3., 5.5),
                (12., 2.),
            ]);
            path(&[(8., 12.), (11., 15.), (16., 9.)]);
        }
        Icon::Check => path(&[(4., 12.), (10., 18.), (20., 6.)]),
        Icon::Arrow => {
            path(&[(3., 12.), (21., 12.)]);
            path(&[(14., 5.), (21., 12.), (14., 19.)]);
        }
        Icon::Info | Icon::Help | Icon::Alert => {
            p.circle_stroke(at, 10. * scale, stroke);
            if matches!(icon, Icon::Info) {
                p.circle_filled(pt(12., 7.), 1.25 * scale, color);
                path(&[(12., 11.), (12., 17.)]);
            } else {
                p.circle_filled(pt(12., 17.), 1.25 * scale, color);
                if matches!(icon, Icon::Help) {
                    path(&[
                        (9., 9.),
                        (10., 7.),
                        (12., 6.5),
                        (14., 7.),
                        (15., 9.),
                        (14., 11.),
                        (12., 12.5),
                        (12., 13.5),
                    ]);
                } else {
                    path(&[(12., 7.), (12., 13.)]);
                }
            }
        }
        Icon::Close => {
            path(&[(5., 5.), (19., 19.)]);
            path(&[(5., 19.), (19., 5.)]);
        }
    }
}

/// Keep the native window icon and the drop target in sync.
fn disk_pixels(background: Color32, mut row: impl FnMut(i32, i32, i32, i32, Color32)) {
    row(1, 3, 14, 14, rgb(0xb96248));
    row(2, 2, 12, 1, ACCENT);
    row(1, 3, 14, 13, ACCENT);
    row(15, 4, 1, 12, ACCENT);
    row(4, 2, 8, 5, BG);
    row(8, 2, 3, 4, rgb(0x98aac1));
    row(4, 10, 9, 6, rgb(0xffe3c2));
    row(5, 12, 6, 1, rgb(0xc98e6e));
    row(5, 14, 4, 1, rgb(0xc98e6e));
    row(12, 0, 6, 8, background);
    row(14, 0, 2, 6, TEXT);
    row(12, 3, 6, 1, TEXT);
    row(13, 4, 4, 1, TEXT);
}

pub fn disk(p: &Painter, at: Pos2, background: Color32) {
    disk_pixels(background, |x, y, w, h, color| {
        let origin = at + vec2((x - 9) as f32, (y - 9) as f32) * 3.;
        p.rect_filled(
            Rect::from_min_size(origin, vec2(w as f32, h as f32) * 3.),
            0,
            color,
        );
    });
}

pub fn window_icon() -> IconData {
    let mut image = image::RgbaImage::new(18, 18);
    disk_pixels(Color32::TRANSPARENT, |x, y, w, h, color| {
        for j in y..y + h {
            for i in x..x + w {
                image.put_pixel(i as u32, j as u32, image::Rgba(color.to_array()));
            }
        }
    });
    let scaled = image::imageops::resize(&image, 72, 72, image::imageops::FilterType::Nearest);
    IconData {
        rgba: scaled.into_raw(),
        width: 72,
        height: 72,
    }
}
