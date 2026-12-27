use super::Layout;

pub fn gradient(theme: &str, active: bool) -> Option<impl Iterator<Item = u32>> {
    let stops: &[(f64, u32)] = match (theme, active) {
        ("xp", true) => &[
            (0., 0x3c8cf6),
            (0.08, 0x2d74ea),
            (0.18, 0x1462dd),
            (0.55, 0x0a5ad8),
            (0.88, 0x0853cf),
            (1., 0x0640ae),
        ],
        ("xp", false) => &[(0., 0xa6b9ef), (0.2, 0x8fa6e6), (1., 0x7a96df)],
        ("macos", true) => &[(0., 0xe6e6e6), (0.06, 0xd2d2d2), (1., 0xaeaeae)],
        ("macos", false) => &[(0., 0xf4f4f4), (1., 0xdedede)],
        _ => return None,
    };
    let height = Layout::for_theme(theme).height;
    Some((0..height).map(move |y| {
        let center = (f64::from(y) + 0.5) / f64::from(height);
        let sample = ((center * 1023.).round() + 0.5) / 1024.;
        let end = stops.partition_point(|&(pos, _)| pos < sample);
        let (left, a) = stops[end - 1];
        let (right, b) = stops[end];
        let weight = ((sample - left) * 256. / (right - left)).round() as u32;
        blend_rgb64(a, b, weight)
    }))
}

fn blend_rgb64(a: u32, b: u32, weight: u32) -> u32 {
    let channel = |shift: u32| {
        let scaled = |color: u32, factor: u32| ((color >> shift) & 255) * 257 * factor / 256;
        let value = scaled(a, 256 - weight) + scaled(b, weight);
        ((value + 128) / 257) << shift
    };
    channel(16) | channel(8) | channel(0)
}
