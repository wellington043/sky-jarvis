//! Render synthetic sound envelopes with exactly the same mesh as the desktop Orb.
use sky_orb::mesh::{Canvas, Pulse};
use std::{fs::File, io::BufWriter, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let folder = PathBuf::from(std::env::args_os().nth(1).expect("output folder"));
    let turn = std::env::args().any(|s| s == "--turn");
    let animated = turn || std::env::args().any(|arg| arg == "--animate");
    let n = if turn {
        224
    } else if animated {
        372
    } else if std::env::args().any(|s| s == "--compact") {
        156
    } else {
        600
    };
    let backdrop = std::env::args().any(|s| s == "--backdrop");
    let mut scene = Canvas::new(n);
    let mut animation = if animated {
        let mut enc = gif::Encoder::new(
            BufWriter::new(File::create(folder.join("orb.gif"))?),
            n as u16,
            n as u16,
            &[],
        )?;
        enc.set_repeat(gif::Repeat::Infinite)?;
        Some(enc)
    } else {
        None
    };
    let mut rgb = vec![0u8; n * n * 3];
    for f in 0..if turn {
        750
    } else if animated {
        120
    } else {
        4
    } {
        let t = if turn {
            f as f32 * 0.08
        } else if animated {
            f as f32 / 20.
        } else {
            [0., 1.13, 3.95, 5.22][f]
        };
        let pulse = if turn && t % 30. >= 6. {
            Pulse::default()
        } else {
            Pulse::demo(t)
        };
        let data = scene.draw(
            t * std::f32::consts::TAU / if turn { 20. } else { 6. },
            pulse,
            sky_orb::mesh::DEFAULT_TRANSPARENCY,
            t as f64,
        );
        for (idx, (px, output)) in data
            .as_chunks::<4>()
            .0
            .iter()
            .zip(rgb.as_chunks_mut::<3>().0.iter_mut())
            .enumerate()
        {
            let u = (idx % n) as f32 / n as f32;
            let v = (idx / n) as f32 / n as f32;
            let bg = if backdrop {
                let a = (v * 20. + u * 6.).sin() * 0.5 + 0.5;
                [
                    18. + 32. * a + 124. * u * u,
                    24. + 50. * a + 74. * u * u,
                    54. + 72. * a + 51. * u * u,
                ]
            } else {
                [2. + 16. * u + 6. * v, 4. + 4. * u, 17. + 17. * v + 11. * u]
            };
            for c in 0..3 {
                output[c] = px[2 - c].saturating_add((bg[c] * (1. - px[3] as f32 / 255.)) as u8);
            }
        }
        if let Some(encoder) = animation.as_mut() {
            let mut frame = gif::Frame::from_rgb_speed(n as u16, n as u16, &rgb, 12);
            frame.delay = if turn { 8 } else { 5 };
            encoder.write_frame(&frame)?;
        } else {
            let mut encoder = png::Encoder::new(
                BufWriter::new(File::create(folder.join(format!("orb{f}.png")))?),
                n as u32,
                n as u32,
            );
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header()?.write_image_data(&rgb)?;
        }
    }
    Ok(())
}
