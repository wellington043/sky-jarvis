use crate::glass::{Surface, pane};
use eframe::egui::*;
pub const INK: Color32 = Color32::from_rgb(247, 251, 255);
pub const MUTED: Color32 = Color32::from_rgb(194, 210, 234);
pub const ACCENT: Color32 = Color32::from_rgb(153, 223, 255);
pub const PALE: Color32 = Color32::from_rgba_premultiplied(24, 24, 24, 24);
pub const BG: Color32 = Color32::from_rgb(9, 18, 38);
pub const LINE: Color32 = Color32::from_rgba_premultiplied(35, 35, 35, 35);
pub const GREEN: Color32 = Color32::from_rgb(110, 248, 201);
pub const WHITE: Color32 = Color32::WHITE;
pub const RED: Color32 = Color32::from_rgb(255, 160, 166);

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
                    46 + y as u8,
                    184 - y as u8 * 2,
                    246,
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
        visuals: Visuals::dark(),
        ..Default::default()
    };
    style.visuals.override_text_color = Some(INK);
    style.visuals.selection.bg_fill = Color32::from_rgb(40, 104, 172);
    style.visuals.window_corner_radius = CornerRadius::same(20);
    style.visuals.window_fill = Color32::from_rgb(20, 36, 64);
    style.visuals.window_stroke = Stroke::new(1_f32, Color32::from_white_alpha(80));
    style.visuals.faint_bg_color = PALE;
    style.visuals.text_cursor.stroke.color = ACCENT;
    style.visuals.weak_text_alpha = 0.78;
    style.spacing.window_margin = Margin::same(20);
    style.visuals.widgets.inactive.corner_radius = CornerRadius::same(14);
    style.visuals.widgets.hovered.corner_radius = CornerRadius::same(14);
    style.visuals.widgets.active.corner_radius = CornerRadius::same(14);
    style.visuals.widgets.open.corner_radius = CornerRadius::same(14);
    style.visuals.widgets.open.weak_bg_fill = PALE;
    style.visuals.widgets.active.weak_bg_fill = PALE;
    style.visuals.widgets.inactive.fg_stroke.color = MUTED;
    style.visuals.selection.stroke.color = WHITE;
    style.visuals.widgets.inactive.bg_fill = BG;
    style.visuals.widgets.inactive.weak_bg_fill = Color32::from_black_alpha(60);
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
    pane(ui, rect, 26., Surface::Frost, 0.);
}
pub fn line(ui: &Ui, x: f32, y: f32, w: f32) {
    ui.painter().hline(x..=x + w, y, Stroke::new(1_f32, LINE));
}

#[derive(Copy, Clone)]
pub enum Icon {
    Chat,
    List,
    Plus,
    Up,
    Down,
    Clock,
    Cloud,
    Chart,
    Wave,
    Home,
    Mic,
    Sound,
    Sliders,
    Shield,
    Play,
    Pause,
    Mute,
    Chevron,
    Reset,
    Delete,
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
        Icon::Chat => {
            path(&[
                (6., 4.),
                (18., 4.),
                (21., 7.),
                (21., 15.),
                (18., 18.),
                (11., 18.),
                (5., 21.),
                (5., 17.),
                (3., 15.),
                (3., 7.),
                (6., 4.),
            ]);
            seg(7., 9., 17., 9.);
            seg(7., 13., 14., 13.);
        }
        Icon::List => {
            for y in [6., 12., 18.] {
                p.circle_filled(point(4., y), 1.4 * k, col);
                seg(9., y, 21., y);
            }
        }
        Icon::Plus => {
            seg(4., 12., 20., 12.);
            seg(12., 4., 12., 20.);
        }
        Icon::Up => path(&[(5., 15.), (12., 8.), (19., 15.)]),
        Icon::Down => path(&[(5., 9.), (12., 16.), (19., 9.)]),
        Icon::Clock => {
            p.circle_stroke(c, 9. * k, s);
            path(&[(12., 6.), (12., 12.), (16., 14.)]);
        }

        Icon::Cloud => {
            let mut points = Vec::new();
            for (x, y, r, start, end) in [
                (6., 14., 4., 90., 264.),
                (11., 10., 6., 181., 350.),
                (17.5, 13.5, 4.5, 260., 450.),
            ] {
                for j in 0..=16 {
                    let t: f32 = start + (end - start) * j as f32 / 16.;
                    points.push((x + r * t.to_radians().cos(), y + r * t.to_radians().sin()));
                }
            }
            points.push((6., 18.));
            path(&points);
        }
        Icon::Chart => {
            path(&[(2., 17.), (9., 10.), (13., 14.), (22., 5.)]);
            path(&[(15., 5.), (22., 5.), (22., 12.)]);
        }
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
        Icon::Mute => {
            path(&[
                (9., 5.),
                (9., 4.),
                (10., 2.5),
                (12., 2.),
                (14., 2.5),
                (15., 4.),
                (15., 10.),
            ]);
            path(&[(9., 9.), (9., 12.), (10., 14.), (12., 15.), (14., 14.)]);
            path(&[
                (5., 10.),
                (5., 13.),
                (6., 15.),
                (8., 17.),
                (11., 18.),
                (13., 18.),
                (16., 17.),
            ]);
            seg(19., 10., 19., 13.);
            seg(12., 18., 12., 22.);
            seg(8., 22., 16., 22.);
            seg(2., 2., 22., 22.);
        }
        Icon::Chevron => path(&[(9., 5.), (16., 12.), (9., 19.)]),
        Icon::Reset => {
            path(&[(3., 4.), (3., 10.), (9., 10.)]);
            arc(8.5, -2.85, 2.58);
        }
        Icon::Delete => {
            seg(3., 6., 21., 6.);
            seg(9., 3., 15., 3.);
            path(&[(5., 6.), (6., 21.), (18., 21.), (19., 6.)]);
            seg(10., 10., 10., 17.);
            seg(14., 10., 14., 17.);
        }
        Icon::Sound => {
            path(&[
                (12., 4.),
                (6.5, 9.),
                (3., 9.),
                (3., 15.),
                (6.5, 15.),
                (12., 20.),
                (12., 4.),
            ]);
            arc(5., -0.8, 0.8);
            arc(9., -0.8, 0.8);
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

pub fn focus_ring(ui: &Ui, rect: Rect, radius: f32, response: &Response) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.),
            (radius + 2.) as u8,
            Stroke::new(2_f32, ACCENT),
            StrokeKind::Outside,
        );
    }
}
pub fn button(ui: &mut Ui, rect: Rect, label: &str, glyph: Icon, bg: Color32, fg: Color32) -> bool {
    let id = ui.id().with(("button", label));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    let p = ui.painter();
    let hot = ui
        .ctx()
        .animate_bool_with_time(id.with("hover"), response.hovered(), 0.16);
    let down = ui.ctx().animate_bool_with_time(
        id.with("pressed"),
        response.is_pointer_button_down_on(),
        0.08,
    );
    let rect = rect.expand(hot * 1.55 - down * 2.9);
    let primary = bg == ACCENT;
    let fg = if primary { BG } else { fg };
    let surface = if matches!(glyph, Icon::Mute | Icon::Shield) && !primary {
        Surface::Bar
    } else if primary {
        Surface::Bright
    } else if bg == BG {
        Surface::Field
    } else {
        Surface::Button
    };
    pane(ui, rect, rect.height() / 2., surface, hot);
    focus_ring(ui, rect, rect.height() / 2., &response);
    let galley = p.layout_no_wrap(label.to_string(), strong(15.), fg);
    let left = rect.center().x - (galley.size().x + 26.) / 2.;
    let trailing = matches!(glyph, Icon::Chevron);
    let symbol = if trailing {
        left + galley.size().x + 16.
    } else {
        left + 9.
    };
    icon(p, pos2(symbol, rect.center().y), glyph, 18., fg);
    p.galley(
        pos2(
            if trailing { left } else { left + 26. },
            rect.center().y - galley.size().y / 2.,
        ),
        galley,
        fg,
    );
    response.clicked()
}

pub fn tabs(ui: &mut Ui, id: &str, rect: Rect, items: &[(&str, Icon)], selected: &mut usize) {
    let uid = ui.id().with(id);
    let w = (rect.width() - 10.) / items.len() as f32;
    let slot = |index: f32| {
        r(
            rect.left() + 5. + w * index,
            rect.top() + 5.,
            w,
            rect.height() - 10.,
        )
    };
    let mut actions = Vec::new();
    let mut drag = None;
    let mut focus = None;
    for (i, (label, _)) in items.iter().enumerate() {
        let response = ui
            .interact(slot(i as f32), uid.with(i), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| {
            WidgetInfo::selected(WidgetType::SelectableLabel, true, *selected == i, label)
        });
        if response.clicked() {
            *selected = i;
        }
        if response.has_focus() {
            let dir = ui.input(|input| {
                input.key_pressed(Key::ArrowRight) as isize
                    - input.key_pressed(Key::ArrowLeft) as isize
            });
            if dir != 0 {
                *selected = (*selected as isize + dir).rem_euclid(items.len() as isize) as usize;
                focus = Some(uid.with(*selected));
            }
        }
        if (response.dragged() || response.drag_stopped())
            && let Some(pos) = response.interact_pointer_pos()
        {
            let value = ((pos.x - slot(0.).center().x) / w).clamp(0., items.len() as f32 - 1.);
            if response.drag_stopped() {
                *selected = value.round() as usize;
            } else {
                drag = Some(value);
            }
        }
        actions.push(response);
    }
    if let Some(target) = focus {
        ui.memory_mut(|m| m.request_focus(target));
    }
    pane(
        ui,
        rect,
        rect.height() / 2.,
        if id == "nav" {
            Surface::Bar
        } else {
            Surface::Field
        },
        0.,
    );
    let pos = ui.ctx().animate_value_with_time(
        uid.with("lens"),
        drag.unwrap_or(*selected as f32),
        if drag.is_some() { 0.025 } else { 0.19 },
    );
    let lens = slot(pos).expand2(vec2(4. * (pos - *selected as f32).abs().min(1.), 0.));
    pane(ui, lens, lens.height() / 2., Surface::Lens, 0.35);
    let p = ui.painter();
    for (i, ((label, glyph), response)) in items.iter().zip(actions).enumerate() {
        let bounds = slot(i as f32);
        focus_ring(ui, bounds, bounds.height() / 2., &response);
        let lit = (pos - i as f32).abs() < 0.52;
        let col = if lit || response.hovered() {
            WHITE
        } else {
            MUTED
        };
        let size = if id == "nav" && rect.width() < 600. {
            14.
        } else if lit {
            15.5
        } else {
            15.
        };
        let galley = p.layout_no_wrap(label.to_string(), strong(size), col);
        if id == "nav" && rect.width() < 765. {
            p.galley(bounds.center() - galley.size() * 0.5, galley, col);
            continue;
        }
        let left = bounds.center().x - (galley.size().x + 26.) * 0.5;
        icon(p, pos2(left + 9., bounds.center().y), *glyph, 18., col);
        p.galley(
            pos2(left + 26., bounds.center().y - galley.size().y / 2.),
            galley,
            col,
        );
    }
}

pub fn toggle(ui: &mut Ui, rect: Rect, label: &str, value: &mut bool) {
    let id = ui.id().with(("toggle", label));
    let mut response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response
        .widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), *value, label));
    txt(ui, rect.left(), rect.center().y, label, 15.5, INK);
    let t = ui.ctx().animate_bool_with_time(id, *value, 0.19);
    let track = Rect::from_center_size(pos2(rect.right() - 24., rect.center().y), vec2(48., 28.));
    let p = ui.painter();
    p.rect_filled(track, 14, Color32::from_white_alpha(45));
    p.rect_filled(
        track,
        14,
        Color32::from_rgba_unmultiplied(42, 179, 164, (t * 255.) as u8),
    );
    let lift = 4. * t * (1. - t) + if response.hovered() { 0.45 } else { 0. };
    let handle = Rect::from_center_size(
        track.center() + vec2(20. * t - 10., 0.),
        vec2(22. + lift * 7., 22. + lift * 3.),
    );
    pane(
        ui,
        handle,
        14.,
        if lift > 0.55 {
            Surface::Lens
        } else {
            Surface::Bright
        },
        lift,
    );
    focus_ring(ui, track, 14., &response);
}
pub fn slider<T: emath::Numeric>(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    value: &mut T,
    limits: std::ops::RangeInclusive<T>,
    step: f64,
    suffix: &str,
) {
    let id = ui.id().with(("slider", label));
    let (lo, hi) = (limits.start().to_f64(), limits.end().to_f64());
    let field = r(rect.right() - 67., rect.top(), 67., rect.height());
    let bounds = r(rect.left(), rect.top(), rect.width() - 80., rect.height());
    let track = bounds.shrink2(vec2(13., 0.));
    let mut resp = ui
        .interact(bounds, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::PointingHand);
    let mut v = value.to_f64();
    if let Some(pos) = resp.interact_pointer_pos() {
        v = lo + (hi - lo) * ((pos.x - track.left()) / track.width()) as f64;
    }
    if resp.has_focus() {
        let count = ui.input(|i| {
            i.num_presses(Key::ArrowRight) as f64 - i.num_presses(Key::ArrowLeft) as f64
        });
        v += count * step;
    }
    if v != value.to_f64() {
        *value = T::from_f64(((v / step).round() * step).clamp(lo, hi));
        resp.mark_changed();
    }
    resp.widget_info(|| WidgetInfo::slider(ui.is_enabled(), value.to_f64(), label));
    let p = ui.painter();
    let center = track.center();
    let x = track.left() + track.width() * ((value.to_f64() - lo) / (hi - lo)) as f32;
    p.rect_filled(
        r(track.left(), center.y - 3., track.width(), 6.),
        3,
        Color32::from_white_alpha(59),
    );
    p.rect_filled(
        r(track.left(), center.y - 3., x - track.left(), 6.),
        3,
        ACCENT,
    );
    let t =
        ui.ctx()
            .animate_bool_with_time(id.with("drag"), resp.dragged() || resp.hovered(), 0.13);
    let thumb = Rect::from_center_size(pos2(x, center.y), vec2(29. + 12. * t, 22. + 5. * t));
    pane(
        ui,
        thumb,
        14.,
        if t > 0.65 {
            Surface::Lens
        } else {
            Surface::Bright
        },
        t,
    );
    focus_ring(ui, thumb, 14., &resp);
    let decimals = if step >= 1. {
        0
    } else if step >= 0.01 {
        2
    } else {
        3
    };
    ui.put(
        field,
        DragValue::new(value)
            .speed(step)
            .range(limits)
            .fixed_decimals(decimals)
            .suffix(suffix),
    );
}

pub fn field(ui: &mut Ui, rect: Rect, edit: TextEdit<'_>) -> Response {
    pane(ui, rect, 14., Surface::Field, 0.);
    let response = ui.put(
        rect,
        edit.frame(false)
            .margin(Margin::symmetric(13, 9))
            .desired_width(rect.width() - 26.),
    );
    focus_ring(ui, rect, 14., &response);
    response
}
/// Keep one reusable surface for the visible panel view. The tray-sized
/// routine indicator and the larger home view share the same motion.
#[derive(Default)]
pub struct VoiceOrb {
    mesh: Option<(usize, sky_orb::mesh::Canvas)>,
    texture: Option<TextureHandle>,
    motion: sky_orb::mesh::Motion,
    last: Option<std::time::Instant>,
}
impl VoiceOrb {
    pub fn draw(&mut self, ui: &Ui, center: Pos2, diameter: f32) {
        if ui.input(|i| i.viewport().minimized == Some(true)) {
            return;
        }
        let size = diameter * 1.32;
        let n = (size * ui.ctx().pixels_per_point())
            .round()
            .clamp(128., 288.) as usize;
        let now = std::time::Instant::now();
        let peak = sky_orb::speech_level();
        let dt = self
            .last
            .map_or(0., |stamp| now.duration_since(stamp).as_secs_f32());
        let interval = if peak > 0. || self.motion.tail > 0.018 {
            0.030
        } else {
            0.057
        };
        if self.mesh.as_ref().is_none_or(|(old, _)| *old != n) {
            self.mesh = Some((n, sky_orb::mesh::Canvas::new(n)));
            self.last = None;
        }
        if self.last.is_none() || dt >= interval {
            if dt > 0.75 {
                self.motion = sky_orb::mesh::Motion::default();
            }
            self.motion.tick(dt, peak, true);
            let raw = self
                .mesh
                .as_mut()
                .unwrap()
                .1
                .frame(self.motion, sky_orb::mesh::DEFAULT_TRANSPARENCY);
            let pixels = raw
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&[b, g, r, a]| Color32::from_rgba_premultiplied(r, g, b, a))
                .collect();
            let image = ColorImage::new([n, n], pixels);
            if let Some(texture) = self.texture.as_mut() {
                texture.set(image, TextureOptions::LINEAR);
            } else {
                self.texture = Some(ui.ctx().load_texture(
                    "voice-orb",
                    image,
                    TextureOptions::LINEAR,
                ));
            }
            self.last = Some(now);
        }
        if let Some(texture) = &self.texture {
            ui.painter().image(
                texture.id(),
                Rect::from_center_size(center, Vec2::splat(size)),
                r(0., 0., 1., 1.),
                WHITE,
            );
        }
        let remaining = interval - self.last.map_or(0., |stamp| stamp.elapsed().as_secs_f32());
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f32(remaining.max(0.001)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Controls {
        choice: usize,
        enabled: bool,
        volume: u16,
        locked: bool,
        ctx: Context,
    }

    impl Controls {
        fn frame(&mut self, events: Vec<Event>) {
            let _ = self.ctx.run(
                RawInput {
                    screen_rect: Some(r(0., 0., 600., 300.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        if self.locked {
                            ui.disable();
                        }
                        tabs(
                            ui,
                            "nav",
                            r(10., 10., 550., 50.),
                            &[
                                ("Um", Icon::Home),
                                ("Dois", Icon::Mic),
                                ("Três", Icon::Sound),
                                ("Quatro", Icon::Sliders),
                            ],
                            &mut self.choice,
                        );
                        toggle(ui, r(20., 85., 360., 36.), "Leitura", &mut self.enabled);
                        slider(
                            ui,
                            r(20., 145., 360., 34.),
                            "Volume",
                            &mut self.volume,
                            0..=100,
                            1.,
                            "%",
                        );
                    });
                },
            );
        }

        fn pointer(&mut self, pos: Pos2, pressed: bool) {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        fn click(&mut self, x: f32, y: f32) {
            self.pointer(pos2(x, y), true);
            self.pointer(pos2(x, y), false);
        }
    }
    fn controls() -> Controls {
        let mut c = Controls::default();
        theme(&c.ctx);
        c.frame(vec![]);
        c
    }
    #[test]
    fn tabs_follow_clicks_and_drag_release() {
        let mut c = controls();
        c.click(214., 34.);
        assert_eq!(c.choice, 1);
        c.pointer(pos2(212., 34.), true);
        c.frame(vec![Event::PointerMoved(pos2(487., 34.))]);
        c.pointer(pos2(487., 34.), false);
        assert_eq!(c.choice, 3);
    }
    #[test]
    fn switch_and_volume_follow_pointer_and_respect_lock() {
        let mut c = controls();
        c.click(47., 106.);
        assert!(c.enabled);
        c.click(160., 160.);
        assert_eq!(c.volume, 50);
        c.pointer(pos2(160., 160.), true);
        c.frame(vec![Event::PointerMoved(pos2(490., 160.))]);
        c.pointer(pos2(490., 160.), false);
        assert_eq!(c.volume, 100);
        c.locked = true;
        c.frame(vec![]);
        c.click(47., 106.);
        c.click(37., 160.);
        c.click(330., 31.);
        assert!(c.enabled);
        assert_eq!(c.volume, 100);
        assert_eq!(c.choice, 0);
    }
    #[test]
    fn keyboard_moves_one_tab_at_a_time() {
        let mut c = controls();
        let key = |key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        c.frame(vec![key(Key::Tab)]);
        c.frame(vec![key(Key::ArrowRight)]);
        assert_eq!(c.choice, 1);
        c.frame(vec![key(Key::ArrowLeft)]);
        assert_eq!(c.choice, 0);
    }
}
