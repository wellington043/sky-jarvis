//! Projected light ribbons, a glass shell and orbiting particles.
use std::f32::consts::TAU;

pub const DEFAULT_TRANSPARENCY: u8 = 80;

#[derive(Clone, Copy, Default, Debug)]
pub struct Motion {
    pub time: f32,
    pub turn: f32,
    pub energy: f32,
    pub tail: f32,
    pub flash: f32,
}
impl Motion {
    pub fn tick(&mut self, dt: f32, peak: f32, rotate: bool) {
        let dt = dt.clamp(0., 0.1);
        let peak = if peak.is_finite() {
            peak.clamp(0., 1.)
        } else {
            0.
        };
        let value = ((peak - 0.002) / 0.34).clamp(0., 1.).sqrt();
        let approach = |a: f32, b: f32, attack: f32, decay: f32| {
            a + (b - a) * (1. - (-dt / if b > a { attack } else { decay }).exp())
        };
        self.energy = approach(self.energy, value, 0.032, 0.112);
        self.tail = approach(self.tail, self.energy, 0.118, 0.30);
        self.flash = approach(self.flash, (self.energy - self.tail).max(0.), 0.023, 0.14);
        self.time += dt * (if rotate { 0.45 } else { 0. } + 1.9 * self.tail);
        if rotate {
            self.turn += dt * (0.14 + 0.26 * self.tail);
        }
    }
}

type Rgb = [f32; 3];
fn sat(x: f32) -> f32 {
    x.clamp(0., 1.)
}
fn add(a: Rgb, b: Rgb) -> Rgb {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: Rgb, k: f32) -> Rgb {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    add(mul(a, 1. - k), mul(b, k))
}
fn sq(x: f32) -> f32 {
    x * x
}
fn glow(x: f32) -> f32 {
    let q = 1. + x * x;
    1. / (q * q)
}
fn ease(x: f32) -> f32 {
    let u = sat(x);
    u * u * (3. - 2. * u)
}
fn tint(v: f32) -> Rgb {
    let a = [0.018, 1.00, 0.98];
    let b = [0.045, 0.35, 1.45];
    let c = [0.49, 0.13, 1.27];
    let d = [1.11, 0.10, 0.61];
    let v = sat(v);
    if v < 0.39 {
        mix(a, b, ease((v + 0.04) / 0.43))
    } else if v < 0.68 {
        mix(b, c, ease((v - 0.39) / 0.29))
    } else {
        mix(c, d, ease((v - 0.68) / 0.32))
    }
}
fn noise(seed: u32) -> f32 {
    let mut h = seed.wrapping_mul(0x9e3779b9).wrapping_add(1549);
    h = (h ^ (h >> 16)).wrapping_mul(0x85ebca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2ae35);
    ((h ^ (h >> 16)) >> 8) as f32 / 16777216.
}
pub struct Canvas {
    n: usize,
    light: Vec<Rgb>,
    blur: Vec<Rgb>,
    scratch: Vec<Rgb>,
    pixels: Vec<u8>,
}
impl Canvas {
    pub fn new(n: usize) -> Self {
        Self {
            n,
            light: vec![[0.; 3]; n * n],
            blur: vec![[0.; 3]; n * n],
            scratch: vec![[0.; 3]; n * n],
            pixels: vec![0; n * n * 4],
        }
    }
    #[inline]
    fn point(&mut self, x: f32, y: f32, color: Rgb) {
        let n = self.n;
        if x < 0. || y < 0. || x >= n as f32 - 1. || y >= n as f32 - 1. {
            return;
        }
        let k = x as usize + n * (y as usize);
        let a = x.fract();
        let b = y.fract();
        let mut inc = |i: usize, t: f32| {
            self.light[i] = add(self.light[i], mul(color, t));
        };
        inc(k, (1. - a) * (1. - b));
        inc(k + 1, a * (1. - b));
        inc(k + n, (1. - a) * b);
        inc(k + n + 1, a * b);
    }
    fn star(&mut self, x: f32, y: f32, c: Rgb, size: f32) {
        self.point(x, y, mul(c, 1.8));
        let k = (size * 2.).ceil() as i32;
        for i in 1..=k {
            let v = i as f32;
            let lum = glow(v / size);
            let a = mul(c, lum * 0.68);
            let b = mul(a, 0.5);
            self.point(x + v, y, a);
            self.point(x - v, y, a);
            self.point(x, y + v, b);
            self.point(x, y - v, b);
        }
    }
    fn filament(&mut self, m: Motion, r: f32) {
        let center = (self.n - 1) as f32 * 0.5;
        let t = m.time;
        let ang = m.turn;
        let a = m.energy;
        let n = (r * 0.82).ceil().max(96.) as usize;
        let layers = if r < 92. {
            16
        } else if r < 145. {
            22
        } else {
            32
        };
        let gain = (r * 0.21).clamp(15., 42.) / layers as f32;
        let (sr, cr) = (-0.27 + 0.14 * (ang * 1.6).sin() + 0.05 * t.cos()).sin_cos();
        let (sp, cp) = (0.32 + 0.20 * (0.73 * t).sin()).sin_cos();
        for f in 0..3 {
            let g = f as f32;
            for row in 0..=layers {
                let v = row as f32 / layers as f32;
                let h = 2. * v - 1.;
                let edge = 0.13 + 0.38 * h.powi(4) + 0.53 * glow((v - 0.74) * 6.);
                let spread = 0.96 - 0.12 * sq(h);
                let mut last = None;
                for i in 0..=n {
                    let u = TAU * i as f32 / n as f32;
                    let (su, cu) = u.sin_cos();
                    let s1 = (2. * u - 0.79 * t + g * 2.14).sin();
                    let s2 = (3. * u + g * 2.32 + 0.85 * t + h * 0.7).sin();
                    let s3 = (5. * u + 1.65 * t + g + h).sin();
                    let w =
                        (0.30 + 0.17 * a) * s1 + (0.13 + 0.08 * a) * s2 + (0.032 + 0.057 * a) * s3;
                    let y0 = match f {
                        0 => w + 0.06 + 0.33 * h * (0.83 + 0.51 * (3. * u - t + 0.27).cos()),
                        1 => w * 0.89 - 0.04 + 0.23 * h * (0.91 + 0.58 * (u + t).sin()),
                        _ => w * 0.62 + 0.29 + 0.17 * h * (0.82 + 0.6 * (3. * u - t).cos()),
                    };
                    let (sy, cy) = y0.sin_cos();
                    let rad = match f {
                        0 => 0.95,
                        1 => 0.925,
                        _ => 0.87,
                    } + 0.036 * spread
                        + 0.035 * (s2 + 0.4 * s3);
                    let x0 = su * cy;
                    let z0 = cu * cy;
                    let yy = sy * cp + z0 * sp;
                    let z = z0 * cp - sy * sp;
                    let x = (x0 * cr - yy * sr) * rad;
                    let y = (x0 * sr + yy * cr) * rad;
                    let x1 = center + x * r;
                    let y1 = center + y * r;
                    let phase =
                        0.41 + 0.51 * x + 0.10 * y + 0.095 * (t * 0.55 + u + g * 1.6 + h).sin();
                    let c = tint(phase);
                    let light =
                        (0.44 + 0.35 * (u * 3. + t + g + v).sin() + 0.32 * sq(s1)).max(0.04);
                    let fade = (0.22 + 0.78 * ease(0.48 * z + 0.56)) * (1. - g * 0.145);
                    let amp = (1.06 + a * 0.85) * gain * fade * light;
                    let base = mul(c, amp * edge);
                    let col = if row == layers || row == 0 {
                        add(
                            base,
                            mul(mix(c, [0.9, 0.98, 1.], 0.36), amp * (1.25 + 0.68 * a)),
                        )
                    } else {
                        base
                    };
                    if let Some((xx, yy)) = last {
                        let dx: f32 = x1 - xx;
                        let dy: f32 = y1 - yy;
                        let len = (dx * dx + dy * dy).sqrt();
                        let ct = len.ceil().max(1.) as usize;
                        let power = len.max(0.36) / ct as f32;
                        for k in 0..ct {
                            let p = k as f32 / ct as f32;
                            self.point(xx + dx * p, yy + dy * p, mul(col, power));
                        }
                    }
                    last = Some((x1, y1));
                }
            }
        }
    }
    fn dust(&mut self, m: Motion, r: f32) {
        let center = (self.n - 1) as f32 * 0.5;
        let (a, t) = (m.energy, m.time);
        // Tilted orbits, attenuated behind the glass.
        for j in 0..3 {
            let f = j as f32;
            let (sn, cs) = (-0.38 + f * 0.86 + 0.18 * (m.turn + f).cos()).sin_cos();
            let rad = r * (1.073 + 0.025 * f + 0.04 * a);
            let span = 0.42 + 0.14 * (m.turn + f * 2.).cos();
            let amount = (r * 7.) as usize;
            let lead = t * (0.92 + 0.12 * f) + 2.09 * f;
            for i in 0..amount {
                let u = lead - TAU * i as f32 / amount as f32;
                let (s, c) = u.sin_cos();
                let x = cs * c - sn * s * span;
                let y = sn * c + cs * s * span;
                let front = if s > 0. || x * x + y * y > 0.9 {
                    1.
                } else {
                    0.15
                };
                let b = 1. - i as f32 / amount as f32;
                let color = tint(0.515 + 0.50 * x + 0.13 * y);
                let (px, py) = (center + x * rad, center + y * rad);
                if i == 0 {
                    self.star(
                        px,
                        py,
                        mul(mix(color, [1.; 3], 0.35), 1.45 * front),
                        r * 0.014 + 0.65,
                    );
                }
                let power = (0.044 + 0.4 * b.powi(4) + 0.65 * b.powi(52)) * front;
                self.point(px, py, mul(color, power));
            }
        }
        for i in 0..1350 {
            let h = i * 17;
            let u = TAU * noise(h)
                + m.turn * (0.7 + noise(h + 1))
                + 0.04 * (t + noise(h + 2) * 6.).sin();
            let k = if i < 840 {
                0.98 - 0.92 * noise(h + 3).powi(2)
            } else {
                1.015 + (0.18 + 0.1 * a) * noise(h + 3).powi(2)
            };
            let (s, c) = u.sin_cos();
            let x = center + c * k * r;
            let y = center + s * k * r;
            let b = (0.12 + noise(h + 4).powi(4))
                * (0.52 + 0.48 * sq((u * 2. + t * 0.9 + i as f32).cos()))
                * (1. + 1.35 * a);
            let tone = tint(0.53 + 0.36 * c + 0.23 * s);
            let color = mul(
                mix(tone, [0.65, 0.82, 1.], 0.21),
                b * (r / 125.).clamp(0.28, 1.75),
            );
            if i % 43 == 0 {
                self.star(x, y, mul(color, 1.7), 0.9 + r * 0.008);
            } else {
                self.point(x, y, color);
            }
        }
    }
    // A separable box filter with transposed output. Two passes per axis
    // approximate a Gaussian without a large per-pixel kernel.
    fn blur_axis(src: &[Rgb], dst: &mut [Rgb], n: usize, k: usize) {
        let scale = 1. / (2 * k + 1) as f32;
        for y in 0..n {
            let row = &src[y * n..(y + 1) * n];
            let mut sum = [0.; 3];
            for x in row.iter().take(k) {
                sum = add(sum, *x);
            }
            for x in 0..n {
                if x + k < n {
                    sum = add(sum, row[x + k]);
                }
                if x > k {
                    sum = add(sum, mul(row[x - k - 1], -1.));
                }
                dst[x * n + y] = mul(sum, scale);
            }
        }
    }
    /// Render premultiplied BGRA for both the layered window and egui.
    pub fn frame(&mut self, m: Motion, transparency: u8) -> &[u8] {
        // At 80% preserve the approved preview. Vary the backing glass,
        // leaving the luminous ribbons and particles readable on light wallpaper.
        let glass = (0.63 * ((100 - transparency.min(100)) as f32 / 20.).sqrt()).min(0.95);
        self.light.fill([0.; 3]);
        let n = self.n;
        let center = (n - 1) as f32 * 0.5;
        let r = n as f32 * (0.339 + 0.016 * m.tail + 0.011 * m.energy + 0.015 * m.flash);
        self.filament(m, r);
        self.dust(m, r);
        let k = (r * 0.044).max(1.) as usize;
        Self::blur_axis(&self.light, &mut self.scratch, n, k);
        Self::blur_axis(&self.scratch, &mut self.blur, n, k);
        Self::blur_axis(&self.blur, &mut self.scratch, n, k);
        Self::blur_axis(&self.scratch, &mut self.blur, n, k);
        let inv = 1. / r;
        let (d1, d2) = (-0.67 + 0.26 * (m.turn * 1.5).sin()).sin_cos();
        let energy = m.energy;
        let edge_px = 0.75 * inv;
        for (i, p) in self.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = ((i % n) as f32 - center) * inv;
            let y = ((i / n) as f32 - center) * inv;
            let rad = (x * x + y * y).sqrt();
            let depth = 1. - rad;
            let inside = ease(0.5 + depth / edge_px * 0.5);
            let cyan = tint(0.495 + 0.46 * x + 0.26 * y + 0.064 * (m.turn * 1.8).sin());
            let q = 1. - rad * rad;
            let intercept = x * d2 + y * d1;
            let glint = glow((intercept + 0.50) * 4.2) * sat(-y * 1.7)
                + 0.84 * glow((intercept - 0.52) * 6.4) * sat(y * 1.6);
            let rim = glow(depth / (edge_px + 0.003));
            let fresnel = glow(depth * 11.);
            let glow_size = 0.12 + 0.09 * energy;
            let light = self.light[i];
            let fog = self.blur[i];
            let spec = glint * (0.28 + rim * 0.56) * glow((depth - 0.023) * 31.);
            let halo = glow(depth / glow_size) * (0.13 + 0.22 * energy) + glow(depth * 3.) * 0.034;
            let shell = mul(
                cyan,
                halo + 0.24 * fresnel + 0.75 * rim + inside * (0.035 + 0.042 * sq(1. - q)),
            );
            let mut col = add(shell, mul([0.54, 0.85, 1.03], spec + 0.245 * rim));
            let pole = glow((intercept + 0.24) * 2.3) * glow((y + 0.80) * 9.);
            col = add(col, mul([0.32, 0.59, 0.99], inside * pole * 0.17));
            let core = glow(rad * 2.1) * inside * (0.055 + energy * 0.20);
            col = add(col, mul([0.12, 0.40, 1.2], core));
            col = add(col, add(mul(light, 1.05), mul(fog, 1.55 + 0.68 * energy)));
            let shine =
                glow((depth - 0.036 - 0.017 * x) * 65.) * glow((x + 0.39) * 1.95) * sat(-y * 1.05)
                    + glow((depth - 0.028) * 83.) * glow((x - 0.79) * 3.75) * sat(y * 1.26);
            col = add(col, mul([0.65, 0.90, 1.2], shine * (0.39 + 0.19 * energy)));
            let heat = ((col[0] + col[1] + col[2]) - 1.24).max(0.) * 0.135;
            col = add(col, [heat * 0.75, heat * 0.83, heat]);
            let map = |x: f32| {
                let v = x.max(0.);
                1. - 1. / (1. + v + 0.40 * v * v)
            };
            let mapped = [map(col[0]), map(col[1]), map(col[2])];
            let alpha = (inside * (glass + 0.15 * energy) + 0.17 * fresnel + 0.30 * rim)
                .max(mapped[0])
                .max(mapped[1])
                .max(mapped[2])
                .min(1.);
            p[0] = (mapped[2] * 255. + 0.5) as u8;
            p[1] = (mapped[1] * 255. + 0.5) as u8;
            p[2] = (mapped[0] * 255. + 0.5) as u8;
            p[3] = (alpha * 255. + 0.5) as u8;
        }
        &self.pixels
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_orb_can_rotate_but_pulses_only_with_speech() {
        let mut m = Motion::default();
        for _ in 0..50 {
            m.tick(0.04, 0., true);
        }
        assert!(m.turn > 0. && m.time > 0.);
        assert_eq!((m.energy, m.tail, m.flash), (0., 0., 0.));
        let still = (m.time, m.turn);
        m.tick(0.04, 0., false);
        assert_eq!((m.time, m.turn), still);
        for _ in 0..5 {
            m.tick(0.033, 0.4, false);
        }
        assert!(m.energy > 0.95 && m.tail > 0.4 && m.time > still.0);
        assert_eq!(m.turn, still.1);
        for _ in 0..80 {
            m.tick(0.033, 0., true);
        }
        assert!(m.energy < 0.001 && m.tail < 0.001);
    }

    #[test]
    fn transparency_presets_preserve_luminous_filaments() {
        let mut canvas = Canvas::new(156);
        let mut last = u64::MAX;
        for preset in [40, 60, 80, 95] {
            let pixels = canvas.frame(Motion::default(), preset).as_chunks::<4>().0;
            let sum = pixels.iter().map(|c| u64::from(c[3])).sum::<u64>();
            assert!(sum < last);
            assert!(pixels.iter().any(|p| p[0] > 190));
            last = sum;
        }
    }

    #[test]
    fn premultiplied_bgra_and_clear_corners_at_every_size() {
        for size in [112, 156, 224, 448] {
            let mut canvas = Canvas::new(size);
            for energy in [0., 0.45, 1.] {
                let m = Motion {
                    energy,
                    tail: energy,
                    flash: energy * 0.32,
                    turn: 0.68,
                    time: 2.26,
                };
                let data = canvas.frame(m, DEFAULT_TRANSPARENCY);
                let pixels = data.as_chunks::<4>().0;
                assert_eq!(pixels.len(), size * size);
                assert!(pixels.iter().all(|p| p[..3].iter().all(|v| *v <= p[3])));
                assert_eq!(pixels[0], [0; 4]);
                assert!(pixels[size / 2 * (size + 1)][3] > 125);
                assert!(pixels.iter().filter(|p| p[3] > 160).count() > size * size / 5);
            }
        }
    }
}
