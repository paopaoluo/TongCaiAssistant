//! Rebuild the original pipe/coupling Windows icon using supersampling.
use std::io;
fn pixel(x: f64, y: f64) -> [u8; 4] {
    let mut result = [0u8; 4];
    if (x >= 2. && x < 28. && y >= 7. && y < 15.)
        || (x >= 11. && x < 19. && y >= 14. && y < 33.)
        || (x >= 8. && x < 22. && y >= 30. && y < 35.)
    {
        result = [79, 100, 150, 255]
    }
    if x >= 1. && x < 5. && y >= 4. && y < 18. {
        result = [37, 54, 87, 255]
    }
    if y >= 4. && y < 19. && (32.0..39.0).contains(&(x + (y - 4.) * 7. / 15.)) {
        result = [242, 147, 18, 255]
    }
    result
}
fn bitmap(size: usize) -> Vec<u8> {
    let mut result = vec![0; 40];
    result[..4].copy_from_slice(&40u32.to_le_bytes());
    result[4..8].copy_from_slice(&(size as u32).to_le_bytes());
    result[8..12].copy_from_slice(&(size as u32 * 2).to_le_bytes());
    result[12..16].copy_from_slice(&[1, 0, 32, 0]);
    let stride = size.div_ceil(32) * 4;
    let mut mask = vec![0; stride * size];
    for row in 0..size {
        for col in 0..size {
            let mut a = 0;
            let mut rgb = [0u32; 3];
            for i in 0..8 {
                for j in 0..8 {
                    let point = |n, k| 40. * (n as f64 + (k as f64 + 0.5) / 8.) / size as f64;
                    let c = pixel(point(col, i), point(size - row - 1, j));
                    if c[3] > 0 {
                        a += 1;
                        for k in 0..3 {
                            rgb[k] += c[k] as u32
                        }
                    }
                }
            }
            if a == 0 {
                mask[row * stride + col / 8] |= 128 >> (col % 8)
            }
            for k in (0..3).rev() {
                result.push((rgb[k] / a.max(1)) as u8)
            }
            result.push(((a * 255 + 32) / 64) as u8);
        }
    }
    result.extend(mask);
    result
}
fn main() -> io::Result<()> {
    let sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256];
    let mut out = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut data = vec![];
    let mut off = 6 + sizes.len() * 16;
    for size in sizes {
        let picture = bitmap(size);
        out.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        out.extend((picture.len() as u32).to_le_bytes());
        out.extend((off as u32).to_le_bytes());
        off += picture.len();
        data.extend(picture);
    }
    out.extend(data);
    std::fs::write("assets/tongcai.ico", out)
}
