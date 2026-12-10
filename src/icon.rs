//! Procedurally drawn application icon - no external image assets.

/// RGBA8 pixels for a clock icon of `size` x `size`.
pub fn clock_icon_rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let center = s / 2.0;
    let radius = s / 2.0 - s * 0.02;
    let rim = (s * 0.07).max(1.5);
    let navy = [0x0A_u8, 0x24, 0x6A, 0xFF];
    let mut pixels = vec![0_u8; (size * size * 4) as usize];

    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 + 0.5 - center;
            let dy = y as f32 + 0.5 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = ((y * size + x) * 4) as usize;
            let color = if dist <= radius - rim {
                let shade = 0xF6_u8.saturating_sub((dist / radius * 12.0) as u8);
                [shade, shade, shade.saturating_sub(2), 0xFF]
            } else if dist <= radius {
                navy
            } else {
                [0, 0, 0, 0]
            };
            pixels[idx..idx + 4].copy_from_slice(&color);
        }
    }

    let thickness = (s * 0.055).max(1.0);
    // Minute hand pointing up, hour hand to the right.
    paint_segment(
        &mut pixels,
        size,
        (center, center),
        (center, center - radius * 0.55),
        thickness,
        navy,
    );
    paint_segment(
        &mut pixels,
        size,
        (center, center),
        (center + radius * 0.38, center + radius * 0.10),
        thickness,
        navy,
    );
    paint_segment(
        &mut pixels,
        size,
        (center, center),
        (center, center + radius * 0.30),
        thickness * 0.7,
        navy,
    );
    // Center dot.
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 + 0.5 - center;
            let dy = y as f32 + 0.5 - center;
            if dx * dx + dy * dy <= (thickness * 0.9).powi(2) {
                let idx = ((y * size + x) * 4) as usize;
                pixels[idx..idx + 4].copy_from_slice(&navy);
            }
        }
    }
    pixels
}

fn paint_segment(
    pixels: &mut [u8],
    size: u32,
    a: (f32, f32),
    b: (f32, f32),
    thickness: f32,
    color: [u8; 4],
) {
    let half = thickness / 2.0;
    let min_x = (a.0.min(b.0) - half).floor().max(0.0) as u32;
    let max_x = ((a.0.max(b.0) + half).ceil() as u32).min(size.saturating_sub(1));
    let min_y = (a.1.min(b.1) - half).floor().max(0.0) as u32;
    let max_y = ((a.1.max(b.1) + half).ceil() as u32).min(size.saturating_sub(1));
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let p = (x as f32 + 0.5, y as f32 + 0.5);
            if point_segment_distance(p, a, b) <= half {
                let idx = ((y * size + x) * 4) as usize;
                pixels[idx..idx + 4].copy_from_slice(&color);
            }
        }
    }
}

fn point_segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let ab = (b.0 - a.0, b.1 - a.1);
    let ap = (p.0 - a.0, p.1 - a.1);
    let len_sq = ab.0 * ab.0 + ab.1 * ab.1;
    let t = if len_sq <= f32::EPSILON {
        0.0
    } else {
        ((ap.0 * ab.0 + ap.1 * ab.1) / len_sq).clamp(0.0, 1.0)
    };
    let proj = (a.0 + ab.0 * t, a.1 + ab.1 * t);
    ((p.0 - proj.0).powi(2) + (p.1 - proj.1).powi(2)).sqrt()
}

/// Convert RGBA to the ARGB32 network-byte-order buffer used by StatusNotifierItem.
pub fn rgba_to_argb32_network(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for px in rgba.as_chunks::<4>().0 {
        out.extend_from_slice(&[px[3], px[0], px[1], px[2]]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_has_expected_shape() {
        let size = 32;
        let rgba = clock_icon_rgba(size);
        assert_eq!(rgba.len(), (size * size * 4) as usize);
    }

    #[test]
    fn icon_center_is_opaque_and_corners_transparent() {
        let size = 32;
        let rgba = clock_icon_rgba(size);
        let center = (((size / 2) * size + size / 2) * 4) as usize;
        assert_eq!(rgba[center + 3], 255, "center must be opaque");
        assert_eq!(rgba[3], 0, "top-left corner must be transparent");
        let bottom_right = (((size - 1) * size + (size - 1)) * 4) as usize;
        assert_eq!(rgba[bottom_right + 3], 0, "corner must be transparent");
    }

    #[test]
    fn icon_is_deterministic() {
        assert_eq!(clock_icon_rgba(16), clock_icon_rgba(16));
    }

    #[test]
    fn argb_conversion_reorders_channels() {
        let rgba = [1_u8, 2, 3, 4, 5, 6, 7, 8];
        assert_eq!(rgba_to_argb32_network(&rgba), vec![4, 1, 2, 3, 8, 5, 6, 7]);
    }

    #[test]
    fn point_segment_distance_is_sane() {
        let d = point_segment_distance((0.0, 5.0), (0.0, 0.0), (0.0, 10.0));
        assert!(d.abs() < 1e-4);
        let d = point_segment_distance((3.0, 0.0), (0.0, 0.0), (0.0, 10.0));
        assert!((d - 3.0).abs() < 1e-4);
        let d = point_segment_distance((3.0, 3.0), (0.0, 0.0), (0.0, 10.0));
        assert!((d - 3.0).abs() < 1e-4);
        let d = point_segment_distance((3.0, 13.0), (0.0, 0.0), (0.0, 10.0));
        assert!((d - (9.0_f32 + 9.0).sqrt()).abs() < 1e-4);
    }
}
