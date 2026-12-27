//! Shrinking the embedded application icon to the sizes Windows and Linux
//! show in the title bar and the taskbar.
//!
//! Pure, so it is unit tested on every platform.

/// `rgba` (`width` x `height` pixels, 4 bytes each, alpha not premultiplied)
/// shrunk to `size` x `size`: each pixel averages the pixels it covers,
/// weighted by their alpha so transparent pixels do not darken the edges.
/// `None` when `rgba` does not hold `width` x `height` pixels, or when the
/// image is smaller than `size` in either direction.
pub fn downscale(rgba: &[u8], width: u32, height: u32, size: u32) -> Option<Vec<u8>> {
    let (width, height, size) = (width as usize, height as usize, size as usize);
    if size == 0 || width < size || height < size || rgba.len() != width * height * 4 {
        return None;
    }
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        let rows = y * height / size..(y + 1) * height / size;
        for x in 0..size {
            let columns = x * width / size..(x + 1) * width / size;
            // Red, green and blue weighted by alpha, then alpha.
            let mut sum = [0u64; 4];
            for row in rows.clone() {
                for column in columns.clone() {
                    let pixel = &rgba[(row * width + column) * 4..][..4];
                    let alpha = u64::from(pixel[3]);
                    for (total, &channel) in sum.iter_mut().zip(&pixel[..3]) {
                        *total += u64::from(channel) * alpha;
                    }
                    sum[3] += alpha;
                }
            }
            let count = (rows.len() * columns.len()) as u64;
            let alpha = sum[3];
            let color = |total: u64| (total + alpha / 2).checked_div(alpha).unwrap_or(0) as u8;
            out.extend([
                color(sum[0]),
                color(sum[1]),
                color(sum[2]),
                ((alpha + count / 2) / count) as u8,
            ]);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests;
