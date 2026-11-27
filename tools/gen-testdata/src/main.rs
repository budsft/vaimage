//! Generate a synthetic test/benchmark set:
//!   cargo run --release --manifest-path tools/gen-testdata/Cargo.toml -- <out-dir>
//! Produces large and small JPEGs, PNGs with alpha and a tall "manga" page.

use std::path::PathBuf;

fn render(w: usize, h: usize, seed: u32, alpha: bool) -> Vec<u8> {
    let ch = if alpha { 4 } else { 3 };
    let mut px = vec![0u8; w * h * ch];
    let mut rng = seed.wrapping_mul(2654435761) | 1;
    let (fx, fy) = (1.0 + (seed % 5) as f32, 1.0 + (seed % 3) as f32);
    for y in 0..h {
        let v = y as f32 / h as f32;
        for x in 0..w {
            let u = x as f32 / w as f32;
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            let n = (rng & 15) as f32;
            let ring = ((u - 0.5).hypot(v - 0.5) * 40.0 * fy).sin() * 0.5 + 0.5;
            let i = (y * w + x) * ch;
            px[i] = (255.0 * u * ring + n) as u8;
            px[i + 1] = (255.0 * v * (1.0 - ring * 0.5) + n) as u8;
            px[i + 2] = (255.0 * ((u * fx * 6.0).sin() * 0.5 + 0.5) + n) as u8;
            if alpha {
                let a = (1.0 - ((u - 0.5).hypot(v - 0.5) * 2.0).min(1.0)) * 255.0;
                px[i + 3] = a as u8;
            }
        }
    }
    px
}

fn jpeg(path: PathBuf, w: usize, h: usize, seed: u32) {
    let px = render(w, h, seed, false);
    let img = turbojpeg::Image { pixels: &px[..], width: w, pitch: w * 3, height: h, format: turbojpeg::PixelFormat::RGB };
    let mut c = turbojpeg::Compressor::new().unwrap();
    c.set_quality(90).unwrap();
    std::fs::write(path, c.compress_to_vec(img).unwrap()).unwrap();
}

fn png(path: PathBuf, w: usize, h: usize, seed: u32) {
    let px = render(w, h, seed, true);
    image::RgbaImage::from_raw(w as u32, h as u32, px).unwrap().save(path).unwrap();
}

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).expect("usage: gen_testdata <out-dir>"));
    let (big, small, misc) = (out.join("big"), out.join("small"), out.join("misc"));
    for d in [&big, &small, &misc] {
        std::fs::create_dir_all(d).unwrap();
    }
    for i in 1..=10 {
        jpeg(big.join(format!("photo{i}.jpg")), 6000, 4000, i);
    }
    for i in 1..=30 {
        jpeg(small.join(format!("page{i}.jpg")), 1600, 2400, 100 + i);
    }
    for i in 1..=3 {
        png(misc.join(format!("alpha{i}.png")), 900, 700, 200 + i);
    }
    jpeg(misc.join("tall.jpg"), 1200, 9000, 300);
    jpeg(misc.join("tiny.jpg"), 64, 48, 301);
    println!("wrote {}", out.display());
}
