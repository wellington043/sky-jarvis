//! Procedural wallpaper and voice lens. Rasterize once, then reuse the GPU textures.
//! The only scene sampled by the glass is the app's own landscape.
use eframe::egui::*;

#[derive(Clone)]
pub struct Sky {
    pub clear: TextureHandle,
    pub mist: TextureHandle,
    pub orb: TextureHandle,
}

type Rgb = [f32; 3];
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0., 1.);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
fn light(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + t * b[i])
}
fn color(c: Rgb, alpha: f32) -> Color32 {
    let [r, g, b] = c.map(|v| v.clamp(0., 255.) as u8);
    Color32::from_rgba_unmultiplied(r, g, b, (255. * alpha.clamp(0., 1.)) as u8)
}
fn rand(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9e3779b9) ^ (y as u32).wrapping_mul(0x85ebca6b);
    h = (h ^ (h >> 16)).wrapping_mul(0x7feb352d);
    h = (h ^ (h >> 15)).wrapping_mul(0x846ca68b);
    (h ^ (h >> 16)) as f32 / u32::MAX as f32
}
fn noise(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let smooth = |t: f32| t * t * (3. - 2. * t);
    let (u, v) = (smooth(x - i as f32), smooth(y - j as f32));
    (rand(i, j) * (1. - u) + rand(i + 1, j) * u) * (1. - v)
        + (rand(i, j + 1) * (1. - u) + rand(i + 1, j + 1) * u) * v
}
fn glow(x: f32) -> f32 {
    (-x * x).exp()
}

const W: usize = 1620;
const H: usize = 1080;
const HORIZON: f32 = 0.653;

fn ridge(x: f32, layer: i32) -> f32 {
    let z = layer as f32;
    let mut height = 0.;
    let mut scale = 4.;
    let mut weight = 0.121;
    for _ in 0..9 {
        height += weight * (noise(x * scale, 13.5 + z * 12.73) - 0.5);
        scale *= 2.13;
        weight *= 0.56;
    }
    let edge = (2. * x - 1.).abs();
    let valleys = 0.056 * (x * 18. + z * 3.6).cos();
    0.572 + z * 0.039 - (edge.powf(1.65) * (0.20 + valleys) + height) * (0.28 + edge)
}

fn landscape() -> ColorImage {
    let mut img = ColorImage::filled([W, H], Color32::BLACK);
    let horizon = (HORIZON * H as f32) as usize;
    for i in 0..W {
        let x = i as f32 / W as f32;
        let dx = x - 0.5;
        let warm = glow((x - 0.83) * 4.6);
        let peaks: [f32; 5] = std::array::from_fn(|k| ridge(x, k as i32));
        let low = glow((x - 0.44) * 3.);
        let stream = 0.17 + 0.17 * (x * 4.5 + 0.3).cos() + 0.015 * (13. * x).sin();
        for j in 0..=horizon {
            let y = j as f32 / H as f32;
            let mut c = mix([5., 12., 31.], [41., 78., 148.], y * 1.65);
            c = light(
                c,
                [2., 81., 95.],
                glow((x - 0.10) * 3.2) * glow((y - 0.37) * 4.3),
            );
            c = light(
                c,
                [74., 38., 106.],
                glow((x - 0.86) * 3.9) * glow((y - 0.26) * 3.7),
            );
            let cloud = noise(5. * x, 24. * y)
                + 0.36 * noise(x * 14., y * 60.)
                + 0.12 * noise(x * 28., y * 140.);
            c = light(
                c,
                [18., 54., 57.],
                glow((y - stream) * 12.) * (0.19 + cloud * 0.54),
            );
            c = light(
                c,
                [22., 62., 108.],
                glow((y - 0.55 + 0.13 * dx.abs()) * 6.8) * (0.68 + 0.45 * cloud),
            );
            c = light(
                c,
                [140., 63., 16.],
                warm * glow((y - 0.51 + 0.09 * dx) * 8.) * (0.7 + cloud * 0.52),
            );
            c = light(c, [52., 42., 52.], glow(dx * 4.6) * glow((y - 0.28) * 7.));
            let star = rand(i as i32, j as i32);
            if star > 0.9983 && y < 0.46 {
                c = light(
                    c,
                    [174., 214., 242.],
                    (star - 0.9983) * 536. * (1. - y * 1.9),
                );
            }
            for (k, &top) in peaks.iter().enumerate() {
                if y < top {
                    continue;
                }
                let z = k as f32;
                let d = y - top;
                let fog = (0.65 - z * 0.135 + 0.2 * glow((y - 0.61) * 22.)).max(0.);
                let mut rock = mix(
                    [7., 15., 36.],
                    mix([52., 141., 204.], [153., 120., 196.], warm),
                    fog,
                );
                let u = (x + d * dx * 0.86) * 54.;
                let shade = noise(u, top * 8. + z * 4.)
                    + 0.45 * noise(u * 3.2, y * 31.)
                    + 0.24 * noise(u * 11.5, y * 97.);
                let ice = ((shade - 0.71) * 1.7 - d * 8.).clamp(0., 1.);
                rock = light(
                    rock,
                    mix([79., 149., 186.], [184., 153., 205.], warm),
                    ice * (0.85 - 0.2 * z).max(0.),
                );
                c = light(rock, [4., 15., 23.], shade * 0.6);
            }
            c = mix(c, [9., 18., 45.], low * glow((y - 0.51) * 7.) * 0.87);
            img[(i, j)] = color(
                light(c, [1.; 3], (rand(i as i32, j as i32 + 49) - 0.5) * 3.),
                1.,
            );
        }
    }
    for j in horizon + 1..H {
        let y = (j - horizon) as f32 / H as f32;
        for i in 0..W {
            let x = i as f32 / W as f32;
            let ripple = noise(x * 43., y * 800.) + noise(x * 10., y * 280.) - 1.;
            let h = (horizon as f32 - (y * (1.0 + 0.19 * ripple) + 0.014 * ripple).abs() * H as f32)
                as usize;
            let [r, g, b, _] = img[(i, h)].to_array();
            let reflected = [r as f32, g as f32, b as f32];
            let c = mix([5., 12., 29.], reflected, 0.4 + 0.22 * ripple - y);
            let sheen = glow((x - 0.45) * 4.) * glow(y * 5.) * (0.42 + ripple * 0.32);
            img[(i, j)] = color(light(c, [20., 82., 135.], sheen), 1.);
        }
    }
    img
}

/// Downsample the wallpaper before filtering. No framebuffer readbacks on redraw.
fn frosted(image: &ColorImage) -> ColorImage {
    let (w, h) = (W / 6, H / 6);
    let mut out = ColorImage::filled([w, h], Color32::BLACK);
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0.; 3];
            let mut total = 0.;
            for i in -5i32..=5 {
                for j in -5i32..=5 {
                    let weight = (6 - i.abs()) * (6 - j.abs());
                    let pos = |p: usize, d: i32, n: usize| {
                        ((p as i32 + d).clamp(0, n as i32 - 1) as usize) * 6 + 3
                    };
                    let c = image[(pos(x, i, w), pos(y, j, h))];
                    sum = light(
                        sum,
                        [c.r() as f32, c.g() as f32, c.b() as f32],
                        weight as f32,
                    );
                    total += weight as f32;
                }
            }
            out[(x, y)] = color(sum.map(|s| s / total), 1.);
        }
    }
    out
}

fn lens() -> ColorImage {
    const S: usize = 512;
    let mut img = ColorImage::filled([S, S], Color32::TRANSPARENT);
    for j in 0..S {
        for i in 0..S {
            let x = (i as f32 + 0.5) / 200. - 1.28;
            let y = (j as f32 + 0.5) / 200. - 1.28;
            let r = x.hypot(y);
            let a = y.atan2(x);
            let l = (0.53 * x + 0.85 * y).abs();
            let edge = glow((1. - r) * 6.);
            let rainbow = mix(
                [48., 216., 255.],
                [179., 114., 255.],
                0.52 + 0.53 * x + 0.18 * y,
            );
            if r > 1. {
                img[(i, j)] = color(rainbow, 0.36 * glow((r - 1.) * 8.));
                continue;
            }
            let mut c = mix([9., 24., 79.], [42., 95., 195.], r * r);
            c = light(c, rainbow, 0.16 + edge * 0.27);
            c = light(
                c,
                [6., 78., 128.],
                glow((x + 0.57) * 2.7) * glow((y + 0.46) * 2.5),
            );
            c = light(
                c,
                [97., 37., 126.],
                glow((x - 0.44) * 2.1) * glow((y - 0.63) * 3.9),
            );
            // Thin, curling interference bands along the inner surface.
            for k in 0..3 {
                let phase = k as f32 * 2.09;
                let band =
                    r - 0.79 - 0.148 * (2. * a + phase).sin() - 0.046 * (5. * a + phase).cos();
                let arc = (0.5 + 0.5 * (a * 3. + phase).sin()).powi(2);
                c = light(
                    c,
                    rainbow,
                    arc * (0.34 * glow(band * 13.) + 0.41 * glow(band * 90.)),
                );
            }
            c = light(
                c,
                [151., 199., 246.],
                glow((r - 0.962) * 58.) * (l * 0.61 + 0.07),
            );
            c = light(
                c,
                [238., 246., 255.],
                glow((r - 0.992) * 139.) * (l * 0.88 + 0.28),
            );
            c = light(
                c,
                [160., 246., 253.],
                glow((r - 0.91) * 21.) * glow((a + 2.33) * 3.7),
            );
            c = light(
                c,
                [178., 215., 251.],
                glow((r - 0.93) * 37.) * glow((a - 0.68) * 4.),
            );
            img[(i, j)] = color(c, ((1. - r) * 160. + 0.35).max(0.5));
        }
    }
    img
}
impl Sky {
    pub fn new(ctx: &Context) -> Self {
        let image = landscape();
        let mist = frosted(&image);
        let tex = |name, img| ctx.load_texture(name, img, TextureOptions::LINEAR);
        Self {
            clear: tex("horizon", image),
            mist: tex("mist", mist),
            orb: tex("lens", lens()),
        }
    }
    pub fn background(&self, ui: &Ui) {
        let area = ui.max_rect();
        ui.painter().image(
            self.clear.id(),
            area,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        ui.data_mut(|d| d.insert_temp(Id::new("glass-source"), (self.mist.id(), area)));
    }
}
