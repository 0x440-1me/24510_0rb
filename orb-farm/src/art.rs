//! Hero artwork for ORB FARM: a small cluster of glowing orbs with halos and
//! orbit rings. Pure painter code, no textures or shaders.

use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use std::f32::consts::TAU;

const PINK: [u8; 3] = [193, 52, 130];
const MINT: [u8; 3] = [27, 148, 113];
const LAV: [u8; 3] = [123, 87, 199];

fn rgba(c: [u8; 3], a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], a)
}

fn glow(p: &Painter, center: Pos2, span: egui::Vec2, color: [u8; 3], intensity: u8) {
    const N: u32 = 28;
    let mut m = Mesh::default();
    m.colored_vertex(center, rgba(color, intensity));
    for (ring, opacity) in [(0.44, 0.36), (1., 0.)] {
        for i in 0..N {
            let a = i as f32 * TAU / N as f32;
            m.colored_vertex(
                center + vec2(a.cos() * span.x, a.sin() * span.y) * ring,
                rgba(color, (intensity as f32 * opacity) as u8),
            );
        }
    }
    for i in 0..N {
        let j = (i + 1) % N;
        m.add_triangle(0, 1 + i, 1 + j);
        m.add_triangle(1 + i, 1 + N + i, 1 + j);
        m.add_triangle(1 + j, 1 + N + i, 1 + N + j);
    }
    p.add(Shape::mesh(m));
}

fn ellipse(p: &Painter, center: Pos2, rx: f32, ry: f32, rot: f32, ink: Color32, width: f32) {
    let pts: Vec<Pos2> = (0..=48)
        .map(|i| {
            let a = i as f32 / 48. * TAU;
            let (x, y) = (a.cos() * rx, a.sin() * ry);
            center + vec2(x * rot.cos() - y * rot.sin(), x * rot.sin() + y * rot.cos())
        })
        .collect();
    p.add(Shape::line(pts, Stroke::new(width, ink)));
}

fn orb(p: &Painter, c: Pos2, r: f32, color: [u8; 3], alpha: u8) {
    glow(p, c, vec2(r * 2.4, r * 2.4), color, (alpha as f32 * 0.42) as u8);
    p.circle_filled(c, r, rgba(color, (alpha as f32 * 0.55) as u8));
    p.circle_stroke(c, r, Stroke::new(1.4_f32, rgba(color, alpha.min(220))));
    // specular highlight
    p.circle_filled(
        c + vec2(-r * 0.34, -r * 0.38),
        r * 0.24,
        Color32::from_rgba_unmultiplied(255, 255, 255, (alpha as f32 * 0.85) as u8),
    );
    // lower bounce light
    p.circle_filled(
        c + vec2(r * 0.30, r * 0.36),
        r * 0.13,
        rgba(color, (alpha as f32 * 0.75) as u8),
    );
}

/// Paint the orb field inside the right half of `r`.
pub fn orbs(p: &Painter, r: Rect, time: f32, pointer: f32, reveal: f32) {
    let field = Rect::from_min_max(pos2(r.left() + r.width() * 0.52, r.top()), r.right_bottom());
    let p = p.with_clip_rect(field);
    let center = pos2(
        r.right() - r.width().min(1010.) * 0.235 + pointer * 10.,
        r.center().y + 2.,
    );
    let size = r.width().min(1010.) * if r.width() < 700. { 0.115 } else { 0.155 };
    glow(&p, center + vec2(22., -26.), vec2(size * 2.1, 150.), PINK, (84. * reveal) as u8);
    glow(&p, center + vec2(-64., 52.), vec2(size * 1.6, 120.), MINT, (58. * reveal) as u8);
    glow(&p, center + vec2(112., 18.), vec2(size * 1.9, 150.), LAV, (60. * reveal) as u8);

    for i in 0_u32..120 {
        let at = r.min
            + vec2(
                ((i * 137 + 47) % 997) as f32 / 997. * r.width(),
                ((i * 311 + 101) % 991) as f32 / 991. * r.height(),
            );
        let opacity = ((15 + ((i * 29) % 31)) as f32 * reveal) as u8;
        p.circle_filled(at, if i % 23 == 0 { 1.25 } else { 0.55 }, rgba(LAV, opacity));
    }

    // orbit rings drift slowly around the cluster
    let spin = time * 0.32;
    ellipse(&p, center, size * 1.42, size * 0.52, spin.sin() * 0.32, rgba(LAV, (86. * reveal) as u8), 1.1);
    ellipse(&p, center + vec2(0., size * 0.1), size * 1.05, size * 0.92, -spin.cos() * 0.5, rgba(PINK, (64. * reveal) as u8), 1.0);

    // (dx, dy, radius, colour, alpha)
    let bodies: [(f32, f32, f32, [u8; 3], u8); 6] = [
        (-0.20, -0.06, 0.66, MINT, 196),
        (0.50, 0.34, 0.42, PINK, 178),
        (-0.74, 0.44, 0.30, LAV, 170),
        (0.30, -0.52, 0.22, MINT, 150),
        (0.88, -0.14, 0.15, PINK, 138),
        (-0.98, -0.34, 0.12, LAV, 120),
    ];
    for (i, (dx, dy, rad, color, alpha)) in bodies.into_iter().enumerate() {
        let bob = (time * 0.9 + i as f32 * 1.7).sin() * 3.2;
        let at = center + vec2(dx * size * 1.9, dy * size * 1.45 + bob);
        orb(&p, at, rad * size, color, (alpha as f32 * reveal) as u8);
    }

    // orbiting sparks
    for i in 0..12 {
        let a = i as f32 / 12. * TAU + time * 0.55;
        let at = center + vec2(a.cos() * size * 1.42, a.sin() * size * 0.52 + (i as f32 * 0.8).sin() * 4.);
        let bright = ((70. + 120. * ((time * 1.3 + i as f32).sin() * 0.5 + 0.5)) * reveal) as u8;
        let color = if i % 3 == 0 { MINT } else if i % 3 == 1 { PINK } else { LAV };
        p.circle_filled(at, 4.0, rgba(color, (bright as f32 * 0.22) as u8));
        p.circle_filled(at, 1.5, rgba(color, bright));
    }

    // viewfinder brackets around the field
    let frame = Stroke::new(1_f32, rgba(LAV, 90));
    let pr = Rect::from_center_size(center, vec2(size * 2.9, size * 2.5));
    for (c, x, y) in [
        (pr.left_top(), 1., 1.),
        (pr.right_top(), -1., 1.),
        (pr.left_bottom(), 1., -1.),
        (pr.right_bottom(), -1., -1.),
    ] {
        p.line_segment([c, c + vec2(x * 14., 0.)], frame);
        p.line_segment([c, c + vec2(0., y * 11.)], frame);
    }
}
