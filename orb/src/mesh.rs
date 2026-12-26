//! CPU rasterizer for a curved 3D wire surface, with a separate light buffer.
//! Coordinates and colours are independent of the desktop and the user image.
use std::f32::consts::{PI, TAU};

pub const DEFAULT_TRANSPARENCY: u8 = 80;

#[derive(Clone, Copy, Default, Debug)]
pub struct Pulse {
    pub input: f32,
    pub output: f32,
}

impl Pulse {
    pub fn demo(t: f32) -> Self {
        let t = t.rem_euclid(6.);
        let beat = |start: f32| {
            let x = t - start;
            [
                (0.28, 0.13, 0.73),
                (0.58, 0.15, 0.36),
                (0.93, 0.10, 0.88),
                (1.27, 0.18, 0.63),
                (1.78, 0.1, 0.54),
                (2.04, 0.15, 0.95),
                (2.27, 0.09, 0.24),
            ]
            .iter()
            .map(|&(at, w, h)| h * (-((x - at) / w).powi(2)).exp())
            .sum::<f32>()
            .min(1.)
        };
        Self {
            input: beat(0.2),
            output: beat(3.04),
        }
    }
    pub fn strength(self) -> f32 {
        self.input.max(self.output)
    }
}
#[derive(Clone, Copy, Default)]
struct Vertex {
    x: f32,
    y: f32,
    light: f32,
}

/// Clockwise turn about an axis tilted slightly toward the viewer.
/// Keep this on the wall clock, separate from the audio-driven wave phase.
fn rotation(seconds: f64) -> (f32, f32) {
    (TAU * (seconds.rem_euclid(60.) / 60.) as f32).sin_cos()
}
struct Surface {
    spin: (f32, f32),
    time: f32,
    pulse: Pulse,
    radius: f32,
    center: f32,
}
impl Surface {
    // Both families of lines share this map, so the grid stays attached
    // while the lobes inflate, twist and recede. z controls perspective.
    fn project(&self, a: f32, v: f32) -> Vertex {
        let t = self.time;
        let voice = self.pulse.strength();
        let (s, u) = v.sin_cos();
        let wave = 0.48 * (3. * a + 2. * t + 3.1 * u).sin()
            + 0.32 * (5. * a - 2. * t + 1.6 * u).cos()
            + 0.2 * (8. * a + t - 4.1 * u).sin();
        // Move the wires along a sphere. The silhouette changes size with the
        // envelope but the travelling folds live mainly on the front face.
        let (latitude, depth) = (v + s * wave * (0.14 + 0.12 * voice)).sin_cos();
        let (sb, cb) = (a
            + 0.46 * u
            + 0.32 * (3.8 * u + t + 0.7 * a.sin()).sin()
            + 0.1 * voice * a.cos()
            + 0.22 * t.sin())
        .sin_cos();
        let (pitch, cp) = (0.52 + 0.09 * t.cos()).sin_cos();
        let (yaw, cy) = (0.29 + 0.10 * t.sin()).sin_cos();
        let x = latitude * cb;
        let y = latitude * sb * cp - depth * pitch;
        let depth = depth * cp + latitude * sb * pitch;
        let (x, z) = (x * cy + depth * yaw, depth * cy - x * yaw);
        // Tilt into the rotation plane, turn the whole grid and its particles,
        // then project back. Highlights stay fixed to the observer.
        let (sn, cs) = self.spin;
        const C: f32 = 0.9848077;
        const S: f32 = 0.17364818;
        let (row, deep) = (y * C - z * S, y * S + z * C);
        let (x, row) = (x * cs - row * sn, x * sn + row * cs);
        let (y, z) = (row * C + deep * S, deep * C - row * S);
        let perspective = 0.14_f32;
        let scale = (1. - perspective * perspective).sqrt() / (1. - perspective * z);
        let fold = wave * s * s * (0.011 + voice * 0.018 + 0.15 * (z - perspective).powi(2));
        let r = self.radius * (0.948 + 0.127 * voice + 0.012 * (2. * t).sin()) * (1. + fold);
        let rim = (1. - (z - perspective).abs()).max(0.).powi(4);
        let shine = (0.5 + 0.5 * (4. * a - 3. * t + 5.2 * u).sin()).powi(4);
        let light = (0.53 + 0.23 * rim + shine * (0.39 + 0.3 * voice))
            * (0.09 + 0.91 * ((z + 0.14) * 3.6).clamp(0., 1.))
            * (0.13 + 0.87 * s.max(0.).sqrt())
            * (1. + 0.15 * voice);
        Vertex {
            x: self.center + r * x * scale,
            y: self.center + r * y * scale,
            light,
        }
    }
}

pub struct Canvas {
    size: usize,
    grid: Vec<f32>,
    glow: Vec<f32>,
    tmp: Vec<f32>,
    frame: Vec<u8>,
}
impl Canvas {
    pub fn new(size: usize) -> Self {
        let n = size * size;
        Self {
            size,
            grid: vec![0.; n],
            glow: vec![0.; n],
            tmp: vec![0.; n],
            frame: vec![0; n * 4],
        }
    }
    fn dot(&mut self, x: f32, y: f32, value: f32) {
        if x < 0. || y < 0. || x >= self.size as f32 - 1. || y >= self.size as f32 - 1. {
            return;
        }
        let i = x as usize + y as usize * self.size;
        let (u, v) = (x.fract(), y.fract());
        self.grid[i] += (1. - u) * (1. - v) * value;
        self.grid[i + 1] += u * (1. - v) * value;
        self.grid[i + self.size] += (1. - u) * v * value;
        self.grid[i + self.size + 1] += u * v * value;
    }
    fn line(&mut self, a: Vertex, b: Vertex, power: f32) {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let length = (dx * dx + dy * dy).sqrt();
        let n = (length * 1.45).ceil().max(1.);
        let lum = (a.light + b.light) * 0.5 * power * length / n;
        for i in 0..n as usize {
            let t = (i as f32 + 0.5) / n;
            self.dot(a.x + t * dx, a.y + t * dy, lum);
        }
    }
    fn draw_curve(&mut self, count: usize, power: f32, at: impl Fn(f32) -> Vertex) {
        let mut a = at(0.);
        for i in 1..=count {
            let b = at(i as f32 / count as f32);
            self.line(a, b, power);
            a = b;
        }
    }
    fn dust(&mut self, surface: &Surface) {
        let t = surface.time;
        let voice = surface.pulse.strength();
        let count = (self.size * 2).min(690);
        for i in 0..count {
            let k = i as f32;
            let a = k * 2.3999631 + 0.21 * t.sin();
            let z = 2. * (k / count as f32) - 1.;
            let pos = surface.project(a, z.acos());
            let jump = 1.11 + 0.07 * (k * 37.17 + 2. * t).sin() + voice * 0.038;
            let x = surface.center + (pos.x - surface.center) * jump;
            let y = surface.center + (pos.y - surface.center) * jump;
            let alpha = (0.5 + 0.5 * (k * 5.1 + 3. * t).cos()).powi(2);
            let light = (0.89 + alpha * 2.12) * (1. - z.abs() * 0.83);
            self.dot(x, y, light);
            if self.size >= 260 {
                for (dx, dy) in [(-0.8, 0.), (0.8, 0.), (0., 0.8), (0., -0.8)] {
                    self.dot(x + dx, y + dy, light * 0.36);
                }
            }
        }
    }
    /// Returns premultiplied BGRA as required by UpdateLayeredWindow.
    pub fn draw(&mut self, time: f32, pulse: Pulse, transparency: u8, spin_seconds: f64) -> &[u8] {
        self.grid.fill(0.);
        let n = self.size;
        let d = n as f32;
        let surface = Surface {
            spin: rotation(spin_seconds),
            time,
            pulse,
            radius: d * 0.343,
            center: d * 0.5,
        };
        let longitudes = (n / 4).clamp(32, 88);
        let latitudes = (n / 6).clamp(24, 64);
        let power = (d / 320.).clamp(0.54, 1.37);
        for k in 0..longitudes {
            let a = k as f32 * TAU / longitudes as f32;
            self.draw_curve(52, power, |u| surface.project(a, u * PI));
        }
        for k in 1..latitudes {
            let v = k as f32 * PI / latitudes as f32;
            self.draw_curve(144, power, |u| surface.project(u * TAU, v));
        }
        self.dust(&surface);
        let blur = (n / 38).max(2);
        blur_pass(&self.grid, &mut self.tmp, n, blur);
        blur_pass(&self.tmp, &mut self.glow, n, blur);
        let voice = pulse.strength();
        let density = power * (longitudes as f32 / d) * 3.;
        // Attenuate the body independently of the bright threads. A uniform
        // window opacity would fade the projected wire image into the wallpaper.
        let veil = 1. - transparency.min(100) as f32 / 100.;
        let energy = 0.76 + 0.24 * veil;
        let radius = 0.948 + 0.127 * voice + 0.012 * (2. * time).sin();
        for y in 0..n {
            let fy = (y as f32 - surface.center) / surface.radius;
            let sweep = (-((fy + 0.82 * time.sin()) * 7.).powi(2)).exp();
            let scan = 0.955 + 0.045 * (y as f32 * 2.1 + 3. * time).cos() + 0.17 * sweep;
            for x in 0..n {
                let i = x + y * n;
                let fx = (x as f32 - surface.center) / surface.radius;
                let rr = fx * fx + fy * fy;
                let vignette = ((1.96 - rr) * 1.8).clamp(0., 1.);
                let shell = ((radius * radius - rr) * 5.).clamp(0., 1.);
                let core = (1. - rr).max(0.) * (veil + 0.13);
                let neon = self.glow[i] / density;
                let filaments = self.grid[i];
                let haze = neon * (0.28 + 0.08 * voice + 0.12 * veil);
                let shade = (0.55 + 0.35 * fx + 0.34 * fy + 0.085 * time.sin()
                    - 0.41 * pulse.input
                    + 0.39 * pulse.output)
                    .clamp(0., 1.);
                let white = (filaments * 0.46 + neon * 0.12 - 0.18).max(0.);
                let base = (filaments * 0.86 + haze) * scan;
                let blue = if shade > 0.55 {
                    1.49 - 0.52 * shade
                } else {
                    1.2
                };
                let rgb = [
                    22. * core + 216. * (blue * base + white),
                    5. * core + 220. * ((0.78 * (1. - shade).powi(3) + 0.075) * base + white),
                    8. * core + 225. * ((0.06 + 1.19 * shade * shade) * base + white),
                ];
                let ink = (filaments * 0.72 + neon * 0.28).min(1.) * energy;
                let alpha = (ink + (1. - ink) * shell * veil) * vignette;
                let pixel = &mut self.frame[i * 4..i * 4 + 4];
                let mut a = (alpha * 255.) as u8;
                for (c, val) in rgb.into_iter().enumerate() {
                    pixel[c] = (val.min(255.) * energy * vignette) as u8;
                    a = a.max(pixel[c]);
                }
                pixel[3] = a;
            }
        }
        &self.frame
    }
}
/// Sliding box filter, transposing each pass to keep the reads contiguous.
fn blur_pass(src: &[f32], dst: &mut [f32], n: usize, r: usize) {
    let divisor = 1. / (2 * r + 1) as f32;
    for (y, row) in src.chunks_exact(n).enumerate() {
        let mut sum = row[..r].iter().sum::<f32>();
        for x in 0..n {
            if x + r < n {
                sum += row[x + r];
            }
            if x > r {
                sum -= row[x - r - 1];
            }
            dst[x * n + y] = sum.max(0.) * divisor;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slow_turn_takes_sixty_seconds_independent_of_voice() {
        assert_eq!(rotation(0.), rotation(60.));
        assert!((rotation(15.).0 - 1.).abs() < 1e-5);
        assert!((rotation(30.).1 + 1.).abs() < 1e-5);
        let mut mesh = Canvas::new(156);
        for audio in [
            Pulse::default(),
            Pulse {
                input: 0.95,
                output: 0.,
            },
        ] {
            let frame = mesh.draw(0., audio, 80, 0.).to_owned();
            assert_ne!(frame, mesh.draw(0., audio, 80, 15.));
            assert_eq!(frame, mesh.draw(0., audio, 80, 60.));
        }
    }
    #[test]
    fn silhouette_stays_round_even_at_peak_volume() {
        for i in 0..16 {
            let time = i as f32 * TAU / 16.;
            let surface = Surface {
                spin: rotation(i as f64 * 3.75),
                radius: 1.,
                center: 0.,
                time,
                pulse: Pulse {
                    input: 1.,
                    output: 0.,
                },
            };
            let mut rim = [0.0_f32; 48];
            for u in 0..144 {
                for v in 0..=72 {
                    let p = surface.project(TAU * u as f32 / 144., PI * v as f32 / 72.);
                    assert!(p.light.is_finite());
                    let bin = ((p.y.atan2(p.x) + PI) * 48. / TAU) as usize % 48;
                    rim[bin] = rim[bin].max(p.x.hypot(p.y));
                }
            }
            let max = rim.iter().copied().fold(0.0, f32::max);
            let min = rim.iter().copied().fold(f32::MAX, f32::min);
            assert!(max / min < 1.07, "{min} to {max}");
        }
    }
    #[test]
    fn hologram_keeps_the_center_translucent_and_the_wires_visible() {
        let mut canvas = Canvas::new(224);
        let mut previous = 256.;
        for preset in [40, 60, 80, 95] {
            let data = canvas.draw(0., Pulse::default(), preset, 0.);
            let alpha: Vec<_> = data
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .filter(|(i, _)| {
                    let x = (i % 224) as i32 - 112;
                    let y = (i / 224) as i32 - 112;
                    x * x + y * y < 40 * 40
                })
                .map(|(_, p)| p[3] as f32)
                .collect();
            let mean = alpha.iter().sum::<f32>() / alpha.len() as f32;
            assert!(mean < previous);
            if preset >= 80 {
                assert!(mean < 115.);
            }
            assert!(data.as_chunks::<4>().0.iter().any(|p| p[0] > 190));
            previous = mean;
        }
    }

    #[test]
    fn transparent_edges_and_premultiplied_pixels() {
        for size in [112, 156, 224, 480] {
            let mut mesh = Canvas::new(size);
            for t in [0., 0.44, 1.08, 3.98, 4.45] {
                let pixels = mesh.draw(t, Pulse::demo(t), DEFAULT_TRANSPARENCY, t as f64 * 10.);
                assert!(
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|p| p[..3].iter().all(|c| *c <= p[3]))
                );
                assert!(pixels[..4 * size].iter().all(|v| *v == 0));
                assert!(
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .filter(|p| p[3] > 170)
                        .count()
                        > size * size / 50
                );
            }
        }
    }
}
