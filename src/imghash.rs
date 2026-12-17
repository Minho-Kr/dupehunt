//! Perceptual image hashes implemented from scratch on top of the `image` crate.
//!
//! * dHash: 9x8 grayscale thumbnail, one bit per horizontal gradient sign.
//! * pHash: 32x32 grayscale, 2-D DCT-II, top-left 8x8 low frequencies
//!   compared against their median (DC term excluded from the median).

use image::imageops::FilterType;
use image::DynamicImage;

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Algo {
    Dhash,
    Phash,
}

pub fn hamming(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

pub fn dhash(img: &DynamicImage) -> u64 {
    let g = img.resize_exact(9, 8, FilterType::Triangle).to_luma8();
    let mut h = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            let l = g.get_pixel(x, y)[0];
            let r = g.get_pixel(x + 1, y)[0];
            h = (h << 1) | u64::from(l < r);
        }
    }
    h
}

/// 1-D DCT-II of length 32 (unnormalised; scale does not matter for a median test).
fn dct32(input: &[f64; 32], cos: &[[f64; 32]; 32], out: &mut [f64; 32]) {
    for (k, o) in out.iter_mut().enumerate() {
        let mut s = 0.0;
        for (n, v) in input.iter().enumerate() {
            s += v * cos[k][n];
        }
        *o = s;
    }
}

pub fn phash(img: &DynamicImage) -> u64 {
    const N: usize = 32;
    let g = img.resize_exact(N as u32, N as u32, FilterType::Triangle).to_luma8();
    let mut cos = [[0f64; N]; N];
    for (k, row) in cos.iter_mut().enumerate() {
        for (n, c) in row.iter_mut().enumerate() {
            *c = (std::f64::consts::PI / N as f64 * (n as f64 + 0.5) * k as f64).cos();
        }
    }
    // Rows then columns (separable 2-D DCT).
    let mut rows = [[0f64; N]; N];
    for (y, row) in rows.iter_mut().enumerate() {
        let mut line = [0f64; N];
        for (x, v) in line.iter_mut().enumerate() {
            *v = g.get_pixel(x as u32, y as u32)[0] as f64;
        }
        dct32(&line, &cos, row);
    }
    let mut coeffs = [[0f64; N]; N];
    for x in 0..N {
        let mut col = [0f64; N];
        for y in 0..N {
            col[y] = rows[y][x];
        }
        let mut o = [0f64; N];
        dct32(&col, &cos, &mut o);
        for y in 0..N {
            coeffs[y][x] = o[y];
        }
    }
    let mut low = Vec::with_capacity(64);
    for row in coeffs.iter().take(8) {
        low.extend_from_slice(&row[..8]);
    }
    let mut sorted: Vec<f64> = low[1..].to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = (sorted[31] + sorted[32]) / 2.0;
    low.iter().fold(0u64, |h, &v| (h << 1) | u64::from(v > median))
}

pub fn hash(img: &DynamicImage, algo: Algo) -> u64 {
    match algo {
        Algo::Dhash => dhash(img),
        Algo::Phash => phash(img),
    }
}

#[cfg(test)]
pub(crate) fn test_image(seed: u32, w: u32, h: u32) -> DynamicImage {
    // A smooth synthetic "photo": blobs whose position depends on the seed.
    let cx = (seed * 37 % 100) as f32 / 100.0;
    let cy = (seed * 61 % 100) as f32 / 100.0;
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        let fx = x as f32 / w as f32;
        let fy = y as f32 / h as f32;
        let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
        let v = (255.0 * (1.0 - d).clamp(0.0, 1.0)) as u8;
        let s = ((fx * (3 + seed % 5) as f32 * std::f32::consts::TAU).sin() * 60.0 + 128.0) as u8;
        image::Rgb([v, s, 255 - v / 2])
    });
    DynamicImage::ImageRgb8(img)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resized_and_recompressed_images_stay_close() {
        let a = test_image(3, 640, 480);
        let small = a.resize(200, 150, FilterType::Lanczos3);
        let mut jpg = Vec::new();
        a.write_to(&mut std::io::Cursor::new(&mut jpg), image::ImageFormat::Jpeg).unwrap();
        let rejpg = image::load_from_memory(&jpg).unwrap();
        let other = test_image(11, 640, 480);
        for algo in [Algo::Dhash, Algo::Phash] {
            let ha = hash(&a, algo);
            assert!(hamming(ha, hash(&small, algo)) <= 6, "{algo:?} resize");
            assert!(hamming(ha, hash(&rejpg, algo)) <= 6, "{algo:?} jpeg");
            assert!(hamming(ha, hash(&other, algo)) > 12, "{algo:?} different image");
        }
    }

    #[test]
    fn hamming_counts_bits() {
        assert_eq!(hamming(0, 0), 0);
        assert_eq!(hamming(0b1011, 0b0001), 2);
        assert_eq!(hamming(u64::MAX, 0), 64);
    }
}
