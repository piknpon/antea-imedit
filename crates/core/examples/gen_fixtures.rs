//! Genera imágenes sintéticas para benchmarks y pruebas manuales.
//!
//! Uso: cargo run --release -p imedit-core --example gen_fixtures -- <dir> [n] [ancho] [alto] [jpg|png]
//!
//! Portado de antea-view: gradientes + ruido pseudoaleatorio, para que comprima
//! como una foto y no como un color plano.

use std::path::PathBuf;
use std::process::ExitCode;

use image::{ImageFormat, Rgb, RgbImage};
use rayon::prelude::*;

fn arg<T: std::str::FromStr>(v: Option<String>, default: T, name: &str) -> Result<T, String> {
    v.map_or(Ok(default), |s| {
        s.parse().map_err(|_| format!("{name} inválido: «{s}»"))
    })
}

fn main() -> ExitCode {
    let mut a = std::env::args().skip(1);
    let Some(dir) = a.next().map(PathBuf::from) else {
        eprintln!("uso: gen_fixtures <dir> [n] [ancho] [alto] [jpg|png]");
        return ExitCode::from(2);
    };
    let parsed = (|| {
        Ok::<_, String>((
            arg(a.next(), 20usize, "n")?,
            arg(a.next(), 4000u32, "ancho")?,
            arg(a.next(), 3000u32, "alto")?,
            a.next().unwrap_or_else(|| "jpg".into()),
        ))
    })();
    let (n, w, h, ext) = match parsed {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let format = match ext.as_str() {
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "png" => ImageFormat::Png,
        other => {
            eprintln!("formato «{other}»: usa jpg o png");
            return ExitCode::from(2);
        }
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("{}: {e}", dir.display());
        return ExitCode::from(3);
    }
    let failed = (0..n)
        .into_par_iter()
        .filter(|&i| {
            let mut s = (i as u32).wrapping_mul(2_654_435_761) | 1;
            let img = RgbImage::from_fn(w, h, |x, y| {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                let n = (s & 31) as u8;
                Rgb([
                    ((x * 255 / w.max(1)) as u8).wrapping_add(n),
                    ((y * 255 / h.max(1)) as u8).wrapping_add(n),
                    ((i * 37) as u8).wrapping_add(n),
                ])
            });
            let p = dir.join(format!("foto_{i:04}.{ext}"));
            img.save_with_format(&p, format).is_err()
        })
        .count();
    println!("{} imágenes {w}×{h} en {}", n - failed, dir.display());
    if failed > 0 {
        ExitCode::from(3)
    } else {
        ExitCode::SUCCESS
    }
}
