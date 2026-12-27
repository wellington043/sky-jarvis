//! Per-pixel translucent routine card. The whole surface lets clicks through.
use crate::{
    anchor::{Anchor, Point},
    window::Dib,
};
use ab_glyph::{Font, FontArc, ScaleFont, point};
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};
use windows::{
    Win32::{Foundation::*, UI::WindowsAndMessaging::*},
    core::{Result, w},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub title: String,
    pub value: String,
    pub detail: String,
    pub stamp: String,
    pub step: usize,
    pub total: usize,
    pub preview: bool,
    pub failed: bool,
}

#[derive(Clone, Default)]
pub struct Feed(Arc<Mutex<Option<Arc<Card>>>>);
impl Feed {
    pub fn show(&self, card: Option<Card>) {
        *self.0.lock().unwrap() = card.map(Arc::new);
    }
}
struct Surface {
    pixels: Vec<u8>,
    w: i32,
    h: i32,
    scale: f32,
}
impl Surface {
    fn label(&mut self, font: &FontArc, text: &str, y: f32, points: f32, ink: [u8; 3]) {
        let text = text.trim();
        let width = |size: f32| {
            let scaled = font.as_scaled(size);
            text.chars()
                .map(|c| scaled.h_advance(scaled.glyph_id(c)))
                .sum::<f32>()
        };
        let size = points * self.scale;
        let factor = ((self.w as f32 - 44. * self.scale) / width(size).max(1.)).min(1.);
        let font = font.as_scaled(size * factor);
        let mut x = 21. * self.scale;
        let base = y * self.scale + (font.ascent() + font.descent()) * 0.5;
        for c in text.chars() {
            let id = font.glyph_id(c);
            let mut glyph = font.scaled_glyph(c);
            glyph.position = point(x, base);
            if let Some(g) = font.outline_glyph(glyph) {
                let start = g.px_bounds().min;
                g.draw(|dx, dy, k| {
                    let x = start.x as i32 + dx as i32;
                    let y = start.y as i32 + dy as i32;
                    if x < 0 || x >= self.w || y < 0 || y >= self.h {
                        return;
                    }
                    let i = ((y * self.w + x) * 4) as usize;
                    for (dst, src) in self.pixels[i..i + 4]
                        .iter_mut()
                        .zip([ink[2], ink[1], ink[0], 255])
                    {
                        *dst = (*dst as f32 * (1. - k) + src as f32 * k).round() as u8;
                    }
                });
            }
            x += font.h_advance(id);
        }
    }
    fn draw(c: &Card, dpi: i32, font: &FontArc) -> Self {
        let scale = dpi as f32 / 96.;
        let (w, h) = (344 * dpi / 96, 144 * dpi / 96);
        let mut s = Self {
            w,
            h,
            scale,
            pixels: vec![0; w as usize * h as usize * 4],
        };
        let progress = c.step as f32 / c.total.max(1) as f32;
        for y in 0..h {
            for x in 0..w {
                let (u, v) = (x as f32 / scale, y as f32 / scale);
                let (a, b) = ((u - 172.).abs() - 149., (v - 72.).abs() - 49.);
                let d = a.max(0.).hypot(b.max(0.)) + a.max(b).min(0.) - 20.;
                if d >= 1. {
                    continue;
                }
                let rim = (1. - d.abs()).max(0.);
                let glow = ((1. - u / 344.) * (1. - v / 144.)).powi(3);
                let halo = ((u / 344.) * (1. - v / 188.)).powi(3);
                let alpha = (0.88 + rim * 0.1) * (0.5 - d).clamp(0., 1.);
                let mut rgb = [
                    13. + rim * 103. + halo * 83.,
                    22. + rim * 167. + glow * 86.,
                    51. + rim * 195. + glow * 95. + halo * 127.,
                ];
                if (125.0..128.).contains(&v) && (22.0..322.).contains(&u) {
                    let pct = (u - 22.) / 300.;
                    rgb = if pct <= progress {
                        [96. + pct * 118., 234. - pct * 88., 255.]
                    } else {
                        [62., 79., 111.]
                    };
                }
                let i = ((y * w + x) * 4) as usize;
                for j in 0..3 {
                    s.pixels[i + j] = (rgb[2 - j].min(255.) * alpha) as u8;
                }
                s.pixels[i + 3] = (255. * alpha) as u8;
            }
        }
        let mode = if c.preview { "PRÉVIA" } else { "ROTINA" };
        let title = format!("{mode}    {}/{}    ·    {}", c.step, c.total, c.title);
        s.label(
            font,
            &title,
            24.,
            16.,
            if c.failed {
                [255, 178, 158]
            } else {
                [118, 230, 255]
            },
        );
        // Long headlines need multiple lines at a readable size, even at 100% DPI.
        let mut lines = vec![String::new()];
        let scaled = font.as_scaled(16.);
        for word in c.detail.split_whitespace() {
            let last = lines.last_mut().unwrap();
            let width = last
                .chars()
                .chain(" ".chars())
                .chain(word.chars())
                .map(|ch| scaled.h_advance(scaled.glyph_id(ch)))
                .sum::<f32>();
            if !last.is_empty() && width > 299. {
                lines.push(word.to_owned());
            } else {
                if !last.is_empty() {
                    last.push(' ');
                }
                last.push_str(word);
            }
        }
        if lines.len() > 3 {
            lines.truncate(3);
            lines[2].push('…');
        }
        let long = lines.len() > 1;
        s.label(
            font,
            &c.value,
            if long { 44. } else { 54. },
            if long { 23. } else { 30. },
            [251, 253, 255],
        );
        for (i, line) in lines.iter().enumerate() {
            s.label(
                font,
                line,
                if long { 64. + i as f32 * 16. } else { 82. },
                if long { 16. } else { 17. },
                [225, 238, 255],
            );
        }
        let stamp = if c.stamp.is_empty() && c.preview {
            "Dados de exemplo"
        } else {
            &c.stamp
        };
        s.label(
            font,
            stamp,
            if long { 113. } else { 106. },
            15.,
            [173, 192, 230],
        );
        s
    }
}
fn place(a: Anchor, p: Point, size: i32, w: i32, h: i32) -> Point {
    let gap = 8 * a.dpi / 96;
    let screen = a.work;
    let cx = p.x + size / 2;
    let cy = p.y + size / 2;
    let candidates = [
        (p.x + size + gap, cy - h / 2),
        (p.x - gap - w, cy - h / 2),
        (cx - w / 2, p.y + size + gap),
        (cx - w / 2, p.y - gap - h),
    ];
    let mut fallback = Point::default();
    for (x, y) in candidates {
        let pos = Point {
            x: x.clamp(screen.left, (screen.right - w).max(screen.left)),
            y: y.clamp(screen.top, (screen.bottom - h).max(screen.top)),
        };
        fallback = pos;
        let away =
            |x1, y1, x2, y2| pos.x + w <= x1 || pos.x >= x2 || pos.y + h <= y1 || pos.y >= y2;
        let b = a.input;
        if away(b.left, b.top, b.right, b.bottom) && away(p.x, p.y, p.x + size, p.y + size) {
            break;
        }
    }
    fallback
}
struct Frame {
    card: Arc<Card>,
    dpi: i32,
    surface: Surface,
    dib: Dib,
    start: Instant,
    at: Option<Point>,
}
pub(crate) struct Badge {
    hwnd: HWND,
    font: Option<FontArc>,
    frame: Option<Frame>,
}
impl Badge {
    pub fn new() -> Result<Self> {
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_LAYERED
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST,
                w!("STATIC"),
                w!("Sky Jarvis · Rotina"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )?
        };
        Ok(Self {
            hwnd,
            font: None,
            frame: None,
        })
    }
    pub fn hide(&mut self) {
        if self.frame.take().is_some() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }
    pub fn tick(&mut self, feed: &Feed, a: Anchor, p: Point, size: i32) -> Result<()> {
        let next = feed.0.lock().unwrap().clone();
        let Some(card) = next else {
            self.hide();
            return Ok(());
        };
        if self
            .frame
            .as_ref()
            .is_none_or(|f| !Arc::ptr_eq(&f.card, &card) || f.dpi != a.dpi)
        {
            if self.font.is_none() {
                let dir = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_default())
                    .join("Fonts");
                self.font = ["seguisb.ttf", "segoeui.ttf"]
                    .into_iter()
                    .find_map(|f| FontArc::try_from_vec(std::fs::read(dir.join(f)).ok()?).ok());
            }
            let Some(font) = &self.font else {
                return Ok(());
            };
            let surface = Surface::draw(&card, a.dpi, font);
            let dib = Dib::new(surface.w, surface.h)?;
            self.frame = Some(Frame {
                card,
                dpi: a.dpi,
                surface,
                dib,
                start: Instant::now(),
                at: None,
            });
        }
        let f = self.frame.as_mut().unwrap();
        let s = &f.surface;
        let mut pos = place(a, p, size, s.w, s.h);
        let k = (f.start.elapsed().as_secs_f32() * 4.).min(1.);
        if k == 1. && f.at == Some(pos) {
            return Ok(());
        }
        pos.y += ((1. - k).powi(2) * 7. * s.scale) as i32;
        f.dib.update(
            self.hwnd,
            pos,
            &s.pixels,
            RECT::default(),
            (70. + 185. * k) as u8,
        )?;
        if f.at.is_none() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
        if k == 1. {
            f.at = Some(pos);
        }
        Ok(())
    }
}
impl Drop for Badge {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn badge_moves_to_free_space_on_second_display() {
        let a = Anchor {
            skydive: 0,
            dpi: 96,
            work: RECT {
                left: -1920,
                top: 0,
                right: 0,
                bottom: 1040,
            },
            input: RECT {
                left: -1050,
                top: 10,
                right: -600,
                bottom: 110,
            },
        };
        let pos = place(a, Point { x: -600, y: 10 }, 200, 344, 144);
        assert!(pos.x >= -400 && pos.x + 344 <= 0);
        let pos = place(a, Point { x: -202, y: 10 }, 200, 344, 144);
        assert!(pos.x + 344 <= -202 && pos.x >= -600);
        let pos = place(a, Point { x: -1220, y: 0 }, 170, 344, 144);
        assert!(pos.x + 344 <= -1220 && pos.y >= 0);
    }
    #[test]
    #[ignore = "Render a sample using the installed Segoe UI font"]
    fn render_sample() {
        let card = Card {
            title: "Clima de hoje".into(),
            value: "22 °C".into(),
            detail: "Céu limpo · 17° a 27° · 10% de chuva".into(),
            stamp: "Dados de exemplo".into(),
            step: 3,
            total: 4,
            preview: true,
            failed: false,
        };
        let dir = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("Fonts");
        let font = FontArc::try_from_vec(std::fs::read(dir.join("seguisb.ttf")).unwrap()).unwrap();
        let mut s = Surface::draw(&card, 144, &font);
        for px in s.pixels.as_chunks_mut::<4>().0 {
            let a = px[3] as u16;
            for c in &mut px[..3] {
                assert!(*c as u16 <= a);
                *c = (*c as u16 * 255).checked_div(a).unwrap_or_default() as u8;
            }
            px.swap(0, 2);
        }
        let path = std::env::var_os("SKY_JARVIS_CARD_PNG").unwrap();
        let mut enc =
            png::Encoder::new(std::fs::File::create(path).unwrap(), s.w as u32, s.h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .unwrap()
            .write_image_data(&s.pixels)
            .unwrap();
    }
}
