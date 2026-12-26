use eframe::egui::*;
use std::f32::consts::TAU;
pub const INK: Color32 = Color32::from_rgb(27, 32, 55);
pub const MUTED: Color32 = Color32::from_rgb(99, 107, 135);
pub const ACCENT: Color32 = Color32::from_rgb(93, 70, 210);
pub const PALE: Color32 = Color32::from_rgb(240, 237, 255);
pub const BG: Color32 = Color32::from_rgb(246, 247, 252);
pub const LINE: Color32 = Color32::from_rgb(227, 230, 241);
pub const GREEN: Color32 = Color32::from_rgb(19, 145, 109);
pub const WHITE: Color32 = Color32::WHITE;
pub const TINT: Color32 = Color32::from_rgb(202, 205, 241);
pub const RED: Color32 = Color32::from_rgb(179, 51, 74);

pub fn app_icon() -> IconData {
    let mut rgba = vec![];
    for y in 0..64i32 {
        for x in 0..64i32 {
            let inner = (x - 32).abs().saturating_sub(16).max(0).pow(2)
                + (y - 32).abs().saturating_sub(16).max(0).pow(2)
                < 255;
            let bar = [6, 13, 20, 10, 5]
                .iter()
                .enumerate()
                .any(|(i, h)| (x - 16 - i as i32 * 8).abs() < 3 && (y - 32).abs() <= *h);
            rgba.extend_from_slice(&if bar {
                [255; 4]
            } else {
                [
                    115 - y as u8 / 2,
                    86 - y as u8 / 3,
                    225,
                    if inner { 255 } else { 0 },
                ]
            });
        }
    }
    IconData {
        rgba,
        width: 64,
        height: 64,
    }
}
pub fn theme(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let windows =
        std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_default()).join("Fonts");
    for (name, file) in [("regular", "segoeui.ttf"), ("semibold", "seguisb.ttf")] {
        let mut family = fonts.families[&FontFamily::Proportional].clone();
        if let Ok(data) = std::fs::read(windows.join(file)) {
            fonts
                .font_data
                .insert(name.into(), FontData::from_owned(data).into());
            family.insert(0, name.into());
        }
        let key = if name == "regular" {
            FontFamily::Proportional
        } else {
            FontFamily::Name("strong".into())
        };
        fonts.families.insert(key, family);
    }
    ctx.set_fonts(fonts);
    let mut style = Style {
        visuals: Visuals::light(),
        ..Default::default()
    };
    style.visuals.override_text_color = Some(INK);
    style.visuals.selection.bg_fill = ACCENT;
    style.visuals.selection.stroke.color = WHITE;
    style.visuals.widgets.inactive.bg_fill = BG;
    style.visuals.widgets.inactive.weak_bg_fill = BG;
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1_f32, LINE);
    style.visuals.widgets.hovered.weak_bg_fill = PALE;
    style.visuals.widgets.hovered.bg_stroke.color = ACCENT;
    style.visuals.extreme_bg_color = BG;
    style.spacing.interact_size.y = 34.;
    style.spacing.button_padding = vec2(12., 6.);
    style.spacing.slider_width = 190.;
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(15.));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(15.));
    ctx.set_style(style);
}
pub fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}
pub fn txt(ui: &Ui, x: f32, y: f32, t: impl ToString, size: f32, color: Color32) {
    ui.painter().text(
        pos2(x, y),
        Align2::LEFT_CENTER,
        t,
        FontId::proportional(size),
        color,
    );
}
pub fn title(ui: &Ui, x: f32, y: f32, t: impl ToString, size: f32, color: Color32) {
    ui.painter()
        .text(pos2(x, y), Align2::LEFT_CENTER, t, strong(size), color);
}
pub fn card(ui: &Ui, rect: Rect) {
    let p = ui.painter();
    p.rect_filled(
        rect.translate(vec2(0., 2.)),
        16,
        Color32::from_black_alpha(4),
    );
    p.rect(
        rect,
        16,
        WHITE,
        Stroke::new(1_f32, LINE),
        StrokeKind::Inside,
    );
}
pub fn line(ui: &Ui, x: f32, y: f32, w: f32) {
    ui.painter().hline(x..=x + w, y, Stroke::new(1_f32, LINE));
}

#[derive(Copy, Clone)]
pub enum Icon {
    Wave,
    Home,
    Mic,
    Sound,
    Sliders,
    Shield,
    Play,
    Pause,
    Mute,
    Arrow,
    Info,
    Check,
    Download,
    Stop,
}
pub fn icon(p: &Painter, c: Pos2, which: Icon, size: f32, col: Color32) {
    let k = size / 24.;
    let point = |x: f32, y: f32| c + vec2(x - 12., y - 12.) * k;
    let s = Stroke::new(1.85 * k, col);
    let seg = |x, y, a, b| {
        p.line_segment([point(x, y), point(a, b)], s);
    };
    let path = |v: &[(f32, f32)]| {
        p.add(Shape::line(
            v.iter().map(|(x, y)| point(*x, *y)).collect(),
            s,
        ));
    };
    let arc = |radius: f32, start: f32, end: f32| {
        p.add(Shape::line(
            (0..=24)
                .map(|i| c + Vec2::angled(start + (end - start) * i as f32 / 24.) * radius * k)
                .collect(),
            s,
        ));
    };
    match which {
        Icon::Wave => {
            for (i, h) in [3., 6.5, 10., 5., 2.5].iter().enumerate() {
                let x = 2. + i as f32 * 5.;
                p.rect_filled(
                    Rect::from_min_max(point(x - 1.5, 12. - h), point(x + 1.5, 12. + h)),
                    3,
                    col,
                );
            }
        }
        Icon::Home => {
            for x in [3., 13.5] {
                for y in [3., 13.5] {
                    p.rect_stroke(
                        Rect::from_min_size(point(x, y), vec2(7.5, 7.5) * k),
                        2,
                        s,
                        StrokeKind::Middle,
                    );
                }
            }
        }
        Icon::Mic => {
            p.rect_stroke(
                Rect::from_min_max(point(8., 2.), point(16., 15.)),
                5,
                s,
                StrokeKind::Middle,
            );
            path(&[
                (4., 11.),
                (4.8, 14.5),
                (7., 17.),
                (10., 18.5),
                (14., 18.5),
                (17., 17.),
                (19.2, 14.5),
                (20., 11.),
            ]);
            seg(12., 19., 12., 22.);
            seg(8., 22., 16., 22.);
        }
        Icon::Sound | Icon::Mute => {
            path(&[
                (12., 4.),
                (6.5, 9.),
                (3., 9.),
                (3., 15.),
                (6.5, 15.),
                (12., 20.),
                (12., 4.),
            ]);
            if matches!(which, Icon::Mute) {
                seg(16., 9., 22., 15.);
                seg(16., 15., 22., 9.)
            } else {
                arc(5., -0.8, 0.8);
                arc(9., -0.8, 0.8);
            }
        }
        Icon::Sliders => {
            for (x, y) in [(8., 5.), (16., 12.), (9., 19.)] {
                seg(2., y, x - 3., y);
                seg(x + 3., y, 22., y);
                p.circle_stroke(point(x, y), 2.6 * k, s);
            }
        }
        Icon::Shield => {
            path(&[
                (12., 2.),
                (20., 5.),
                (20., 12.),
                (18., 17.),
                (12., 22.),
                (6., 17.),
                (4., 12.),
                (4., 5.),
                (12., 2.),
            ]);
            path(&[(8., 11.), (11., 14.), (16., 9.)]);
        }
        Icon::Check => path(&[(4., 12.), (9., 17.), (20., 6.)]),
        Icon::Play => {
            p.add(Shape::convex_polygon(
                vec![point(6., 3.), point(21., 12.), point(6., 21.)],
                col,
                Stroke::NONE,
            ));
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_center_size(c, vec2(14., 14.) * k), 2, col);
        }
        Icon::Pause => {
            for x in [8., 16.] {
                p.rect_filled(
                    Rect::from_center_size(point(x, 12.), vec2(4.5, 17.) * k),
                    2,
                    col,
                );
            }
        }
        Icon::Arrow => {
            seg(3., 12., 20., 12.);
            path(&[(14., 5.), (21., 12.), (14., 19.)]);
        }
        Icon::Download => {
            seg(12., 2., 12., 15.);
            path(&[(6., 10.), (12., 16.), (18., 10.)]);
            path(&[(3., 16.), (3., 21.), (21., 21.), (21., 16.)]);
        }
        Icon::Info => {
            p.circle_stroke(c, 9. * k, s);
            seg(12., 10., 12., 17.);
            p.circle_filled(point(12., 7.), 1.15 * k, col);
        }
    }
}
pub fn button(ui: &mut Ui, rect: Rect, label: &str, glyph: Icon, bg: Color32, fg: Color32) -> bool {
    let response = ui
        .interact(
            rect,
            ui.id().with((label, rect.min.y.to_bits())),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    let p = ui.painter();
    let fill = if response.hovered() {
        bg.gamma_multiply(0.94)
    } else {
        bg
    };
    p.rect_filled(rect, 10, fill);
    if response.has_focus() {
        p.rect_stroke(
            rect.expand(2.),
            11,
            Stroke::new(2_f32, ACCENT),
            StrokeKind::Outside,
        );
    }
    let galley = p.layout_no_wrap(label.to_string(), strong(15.), fg);
    let left = rect.center().x - (galley.size().x + 26.) / 2.;
    icon(p, pos2(left + 9., rect.center().y), glyph, 18., fg);
    p.galley(
        pos2(left + 26., rect.center().y - galley.size().y / 2.),
        galley,
        fg,
    );
    response.clicked()
}

pub fn hero(ui: &Ui, rect: Rect, level: f32, live: bool) {
    let p = ui.painter();
    let mut mesh = Mesh::default();
    let nx = 52;
    let ny = 160;
    for iy in 0..=ny {
        for ix in 0..=nx {
            let x = ix as f32 / nx as f32;
            let y = iy as f32 / ny as f32;
            let t = (1. - ((x - 0.79) * 2.5).powi(2) - ((y - 0.54) * 1.14).powi(2))
                .max(0.)
                .powi(2);
            let shade = Color32::from_rgb(
                (27. + 12. * x + 33. * t) as u8,
                (30. + 4. * x + 19. * t) as u8,
                (67. + 28. * x + 73. * t) as u8,
            );
            let dy = (18. - (y * rect.height()).min((1. - y) * rect.height())).max(0.);
            let inset = 18. - (324. - dy * dy).sqrt();
            mesh.colored_vertex(
                pos2(
                    rect.left() + inset + x * (rect.width() - inset * 2.),
                    rect.top() + y * rect.height(),
                ),
                shade,
            );
            if ix > 0 && iy > 0 {
                let i = iy * (nx + 1) + ix;
                mesh.add_triangle(i - nx - 2, i - nx - 1, i);
                mesh.add_triangle(i - nx - 2, i, i - 1);
            }
        }
    }
    p.add(Shape::mesh(mesh));
    let t = if live {
        ui.input(|i| i.time as f32) * 2.
    } else {
        0.
    };
    let left = rect.left() + rect.width() * 0.52;
    let width = rect.width() * 0.48;
    let mid = rect.center().y;
    for j in 0..25 {
        let z = j as f32 / 24.;
        let pts = (0..=140)
            .map(|i| {
                let u = i as f32 / 140.;
                let amplitude = (u * TAU * 0.5).sin().powi(2) * (52. + level * 35.);
                pos2(
                    left + u * width,
                    mid + amplitude
                        * ((u * TAU * 1.58 + z * 3.3 + t).sin() * 0.9 + 0.6 * (z - 0.5)),
                )
            })
            .collect();
        p.add(Shape::line(
            pts,
            Stroke::new(1_f32, Color32::from_rgba_unmultiplied(157, 134, 255, 52)),
        ));
    }
    for i in 0..=52 {
        let u = i as f32 / 52.;
        let x = left + width * (0.06 + 0.88 * u);
        let envelope = (u * TAU * 0.5).sin().powf(1.45);
        let h = 1.7
            + envelope
                * (7.
                    + (16. + 48. * level) * (0.45 + 0.55 * (u * TAU * 4. + t).sin())
                    + 32. * (u * TAU * 2.45 - t).cos().powi(6));
        let color = Color32::from_rgb((179. - 72. * u) as u8, (146. + 89. * u) as u8, 255);
        p.rect_filled(r(x - 1.65, mid - h, 3.3, 2. * h), 2, color);
    }
}
