//! One editable vector master supplies the shell, window and in-app brand mark.
//! Render in premultiplied form so transparent pixels do not muddy the edges.
type Color = [u8; 3];
type Pt = [f32; 2];

const MASTER: &str = include_str!("mark.svg");

fn point<'a>(fields: &mut impl Iterator<Item = &'a str>) -> Pt {
    std::array::from_fn(|_| fields.next().unwrap().parse().unwrap())
}

fn shapes() -> Vec<(Color, Vec<Pt>)> {
    // Intentionally small path reader: the master is restricted to one closed
    // contour with absolute M/L/C/Z per fill. Reject unrecognized source.
    MASTER
        .lines()
        .filter_map(|line| line.trim().strip_prefix("<path fill=\"#"))
        .map(|line| {
            let (color, path) = line.split_once("\" d=\"").unwrap();
            assert_eq!(color.len(), 6);
            let fill =
                std::array::from_fn(|i| u8::from_str_radix(&color[2 * i..2 * i + 2], 16).unwrap());
            let mut fields = path.strip_suffix("\"/>").unwrap().split_ascii_whitespace();
            assert_eq!(fields.next(), Some("M"));
            let mut vertices = vec![point(&mut fields)];
            loop {
                match fields.next() {
                    Some("L") => vertices.push(point(&mut fields)),
                    Some("C") => {
                        let a = *vertices.last().unwrap();
                        let b = point(&mut fields);
                        let c = point(&mut fields);
                        let d = point(&mut fields);
                        for j in 1..=32 {
                            let t = j as f32 / 32.;
                            let u = 1. - t;
                            vertices.push(std::array::from_fn(|i| {
                                u * u * u * a[i]
                                    + 3. * u * u * t * b[i]
                                    + 3. * u * t * t * c[i]
                                    + t * t * t * d[i]
                            }));
                        }
                    }
                    Some("Z") => {
                        assert!(fields.next().is_none());
                        break;
                    }
                    op => panic!("unsupported icon path operation: {op:?}"),
                }
            }
            assert!(vertices.len() >= 3);
            vertices.push(vertices[0]);
            (fill, vertices)
        })
        .collect()
}

pub fn rgba(size: usize) -> Vec<u8> {
    let aa = if size <= 64 { 8 } else { 4 };
    let side = size * aa;
    let scale = 64. / side as f32;
    let mut samples = vec![[0u8; 4]; side * side];
    let shapes = shapes();
    assert_eq!(shapes.len(), 9);
    let mut intersections = Vec::new();
    for (c, vertices) in &shapes {
        let c = [c[0], c[1], c[2], 255];
        for (y, row) in samples.chunks_exact_mut(side).enumerate() {
            let sy = (y as f32 + 0.5) * scale;
            intersections.clear();
            for e in vertices.windows(2) {
                let ([ax, ay], [bx, by]) = (e[0], e[1]);
                if (ay > sy) != (by > sy) {
                    intersections.push(ax + (bx - ax) * (sy - ay) / (by - ay));
                }
            }
            intersections.sort_unstable_by(f32::total_cmp);
            for span in intersections.chunks_exact(2) {
                let ix = |v: f32| (v / scale - 0.5).ceil().clamp(0., side as f32) as usize;
                row[ix(span[0])..ix(span[1])].fill(c);
            }
        }
    }
    let mut bytes = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let mut n = 0;
            let mut sum = [0usize; 3];
            for j in 0..aa {
                for i in 0..aa {
                    let c = samples[(y * aa + j) * side + x * aa + i];
                    if c[3] != 0 {
                        n += 1;
                        for k in 0..3 {
                            sum[k] += c[k] as usize;
                        }
                    }
                }
            }
            bytes.extend(sum.map(|v| ((v + n / 2) / n.max(1)) as u8));
            bytes.push(((255 * n + aa * aa / 2) / (aa * aa)) as u8);
        }
    }
    bytes
}
pub const SIZES: [usize; 8] = [16, 20, 24, 32, 40, 48, 64, 256];
fn dib(side: usize) -> Vec<u8> {
    let rgba = rgba(side);
    let stride = side.div_ceil(32) * 4;
    let mut data = Vec::new();
    // BITMAPINFOHEADER with a doubled height (XOR image plus 1-bpp AND mask).
    for word in [
        40,
        side,
        side * 2,
        (32 << 16) | 1,
        0,
        side * side * 4,
        0,
        0,
        0,
        0,
    ] {
        data.extend((word as u32).to_le_bytes());
    }
    let mut mask = vec![0u8; side * stride];
    for (y, row) in rgba.chunks_exact(4 * side).rev().enumerate() {
        for (x, px) in row.chunks_exact(4).enumerate() {
            data.extend([px[2], px[1], px[0], px[3]]);
            if px[3] == 0 {
                mask[y * stride + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    data.extend(mask);
    data
}
pub fn ico() -> Vec<u8> {
    let mut dirs = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut payload = Vec::new();
    for dim in SIZES {
        let image = dib(dim);
        dirs.extend([dim as u8, dim as u8, 0, 0, 1, 0, 32, 0]);
        dirs.extend((image.len() as u32).to_le_bytes());
        dirs.extend(((6 + 16 * SIZES.len() + payload.len()) as u32).to_le_bytes());
        payload.extend(image);
    }
    dirs.extend(payload);
    dirs
}
