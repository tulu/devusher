use super::*;

fn image(pixels: &[[u8; 4]]) -> Vec<u8> {
    pixels.iter().flatten().copied().collect()
}

#[test]
fn the_same_size_is_a_copy() {
    let rgba = image(&[
        [1, 2, 3, 4],
        [5, 6, 7, 8],
        [9, 10, 11, 12],
        [13, 14, 15, 255],
    ]);
    assert_eq!(downscale(&rgba, 2, 2, 2), Some(rgba));
}

#[test]
fn opaque_pixels_are_averaged() {
    let rgba = image(&[
        [0, 0, 0, 255],
        [100, 100, 100, 255],
        [200, 200, 200, 255],
        [100, 40, 0, 255],
    ]);
    assert_eq!(downscale(&rgba, 2, 2, 1), Some(vec![100, 85, 75, 255]));
}

#[test]
fn transparent_pixels_do_not_darken_the_color() {
    let rgba = image(&[[255, 0, 0, 255], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0]]);
    // Still pure red, a quarter as opaque.
    assert_eq!(downscale(&rgba, 2, 2, 1), Some(vec![255, 0, 0, 64]));
    let clear = image(&[[9, 9, 9, 0]; 4]);
    assert_eq!(downscale(&clear, 2, 2, 1), Some(vec![0, 0, 0, 0]));
}

#[test]
fn sizes_that_do_not_divide_still_cover_every_pixel() {
    // 3 x 3 grays 0, 10, ..., 80 in reading order, to 2 x 2: the first row
    // and column cover one source row or column, the second ones two.
    let pixels: Vec<[u8; 4]> = (0..9).map(|i| [i * 10, i * 10, i * 10, 255]).collect();
    let out = downscale(&image(&pixels), 3, 3, 2).unwrap();
    let gray = |value| [value, value, value, 255];
    assert_eq!(out, image(&[gray(0), gray(15), gray(45), gray(60)]));
}

#[test]
fn the_icon_sizes_come_out_whole() {
    let rgba = vec![200; 1024 * 1024 * 4];
    for size in [32, 64] {
        let out = downscale(&rgba, 1024, 1024, size).unwrap();
        assert_eq!(out.len(), (size * size * 4) as usize);
        assert!(out.iter().all(|&byte| byte == 200));
    }
}

#[test]
fn bad_input_gives_none() {
    let rgba = image(&[[0, 0, 0, 255]; 4]);
    assert_eq!(downscale(&rgba, 2, 2, 3), None);
    assert_eq!(downscale(&rgba, 2, 2, 0), None);
    assert_eq!(downscale(&rgba, 3, 2, 1), None);
    assert_eq!(downscale(&rgba[..15], 2, 2, 1), None);
}
