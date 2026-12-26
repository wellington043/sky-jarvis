//! Rounded glass surfaces rendered with ordinary egui meshes.
use eframe::egui::{epaint::Vertex, *};
use std::f32::consts::FRAC_PI_2;

#[derive(Clone, Copy)]
pub enum Surface {
    Frost,
    Bar,
    Lens,
    Field,
    Button,
    Bright,
}

/// Sample progressively farther into the scene across the curved lip.
/// The inner loops converge at a flat, undistorted face.
pub fn pane(ui: &Ui, rect: Rect, radius: f32, kind: Surface, hot: f32) {
    let p = ui.painter();
    let radius = radius.min(rect.height() * 0.5).min(rect.width() * 0.5);
    let alpha = Color32::from_rgba_unmultiplied;
    let (base, edge, scene) = match kind {
        Surface::Frost => (alpha(17, 30, 57, 153), 0.62, true),
        Surface::Bar => (alpha(20, 35, 63, 150), 0.54, true),
        Surface::Lens => (alpha(177, 212, 255, 53), 0.81, false),
        Surface::Button => (alpha(140, 184, 239, 27), 0.58, false),
        Surface::Bright => (alpha(224, 242, 255, 246), 0.97, false),
        Surface::Field => (alpha(2, 10, 29, 103), 0.28, false),
    };
    if scene || matches!(kind, Surface::Bright | Surface::Lens) {
        let shadow = epaint::Shadow {
            offset: [0, 5],
            blur: 20,
            spread: 0,
            color: Color32::from_black_alpha(46),
        };
        p.add(shadow.as_shape(rect, radius as u8));
    }
    let source = ui.data(|d| d.get_temp::<(TextureId, Rect)>(Id::new("glass-source")));
    let mut mesh = Mesh::default();
    let mut optics = Mesh::default();
    let pointer = ui
        .input(|i| i.pointer.hover_pos())
        .unwrap_or(rect.left_top());
    let under = source.filter(|_| scene);
    if let Some((id, _)) = under {
        optics.texture_id = id;
    }
    let corners = rect.shrink(radius);
    let mut points = Vec::with_capacity(80);
    for (k, center) in [
        corners.right_bottom(),
        corners.left_bottom(),
        corners.left_top(),
        corners.right_top(),
    ]
    .iter()
    .enumerate()
    {
        for j in 0..=12 {
            let normal = Vec2::angled((k as f32 + j as f32 / 12.) * FRAC_PI_2);
            points.push((*center, normal));
        }
    }
    let steps = points.len() as u32;
    let join = |m: &mut Mesh, i: u32, layer: u32| {
        let a = (layer - 1) * steps + i;
        let b = (layer - 1) * steps + (i + 1) % steps;
        m.add_triangle(a, b, a + steps);
        m.add_triangle(b, b + steps, a + steps);
    };
    let width = (radius * 0.38).min(10.);
    for (layer, (inset, bend)) in [
        (-0.5, 0.),
        (0.48, 0.22),
        (1.32, 1.),
        (3.0, 0.34),
        (width, 0.),
    ]
    .into_iter()
    .enumerate()
    {
        for (i, (center, n)) in points.iter().copied().enumerate() {
            let pos = center + n * (radius - inset);
            let lit = (n.x * 0.53 + n.y * 0.85).abs().powi(4);
            let shine = (1. - pos.distance(pointer) / 165.).max(0.) * hot;
            let weighted = |v: f32| Color32::from_white_alpha((v.clamp(0., 1.) * 255.) as u8);
            let a = edge + 0.2 * hot;
            let tint = match layer {
                0 => Color32::TRANSPARENT,
                1 => weighted(a * (0.24 + 0.67 * lit) + shine * 0.44),
                2 => weighted(a * (0.07 + 0.18 * lit) + shine * 0.23),
                3 => weighted(a * (0.01 + 0.065 * lit) + shine * 0.13),
                _ => Color32::TRANSPARENT,
            };
            mesh.colored_vertex(pos, tint);
            if layer > 0 {
                join(&mut mesh, i as u32, layer as u32);
            }
            if let Some((_, area)) = under {
                let sample = pos - n * bend * width * 2.25;
                let uv = ((sample - area.min) / area.size()).to_pos2();
                optics.vertices.push(Vertex {
                    pos,
                    uv,
                    color: if layer == 0 {
                        Color32::TRANSPARENT
                    } else {
                        Color32::WHITE
                    },
                });
                if layer > 0 {
                    join(&mut optics, i as u32, layer as u32);
                }
            }
        }
    }
    if under.is_some() {
        let start = steps * 4;
        for i in 1..steps - 1 {
            optics.add_triangle(start, start + i, start + i + 1);
        }
        p.add(Shape::mesh(optics));
    }
    p.rect_filled(rect.shrink(0.4), radius as u8, base);
    if hot > 0.001 {
        p.rect_filled(
            rect,
            radius as u8,
            Color32::from_white_alpha((24. * hot) as u8),
        );
    }
    p.add(Shape::mesh(mesh));
}
