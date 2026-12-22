//! Formato de salida: texto legible (es_ES) o JSON (una línea por resultado).

use std::path::Path;

use imedit_core::{CoreError, ExportFormat, ExportReport, Format, ImageInfo, Size};
use serde_json::json;

/// `1,5 MiB`, `812 B`… con coma decimal.
pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 4] = ["KiB", "MiB", "GiB", "TiB"];
    if n < 1024 {
        return format!("{n} B");
    }
    let mut v = n as f64 / 1024.0;
    let mut unit = UNITS[0];
    for u in &UNITS[1..] {
        if v < 1024.0 {
            break;
        }
        v /= 1024.0;
        unit = u;
    }
    format!("{v:.1} {unit}").replace('.', ",")
}

pub fn size(s: Size) -> String {
    format!("{}×{}", s.width, s.height)
}

fn format_name(f: ExportFormat) -> String {
    match f {
        ExportFormat::Png => "png".into(),
        ExportFormat::PngFast => "png (rápido)".into(),
        ExportFormat::Jpeg { quality } => format!("jpeg (calidad {quality})"),
        ExportFormat::WebpLossless => "webp (sin pérdida)".into(),
    }
}

pub fn info(path: &Path, info: &ImageInfo, as_json: bool) {
    if as_json {
        println!(
            "{}",
            json!({
                "path": path.display().to_string(),
                "format": info.format.name(),
                "width": info.oriented_size.width,
                "height": info.oriented_size.height,
                "header_width": info.size.width,
                "header_height": info.size.height,
                "rotated": info.size != info.oriented_size,
                "bytes": info.file_len,
            })
        );
    } else {
        let rotated = if info.size != info.oriented_size {
            " (orientada por EXIF)"
        } else {
            ""
        };
        println!(
            "{}\t{}\t{}{rotated}\t{}",
            path.display(),
            info.format,
            size(info.oriented_size),
            bytes(info.file_len)
        );
    }
}

pub fn exported(rep: &ExportReport, as_json: bool) {
    if as_json {
        println!(
            "{}",
            json!({
                "path": rep.path.display().to_string(),
                "width": rep.size.width,
                "height": rep.size.height,
                "format": rep.format.extension(),
                "bytes": rep.bytes,
            })
        );
    } else {
        println!(
            "{}\t{}\t{}\t{}",
            rep.path.display(),
            size(rep.size),
            format_name(rep.format),
            bytes(rep.bytes)
        );
    }
}

pub fn formats(list: &[Format], as_json: bool) {
    if as_json {
        let names: Vec<_> = list.iter().map(|f| f.name()).collect();
        println!("{}", json!({ "read": names, "write": ["png", "jpeg", "webp"] }));
    } else {
        let names: Vec<_> = list.iter().map(|f| f.name()).collect();
        println!("lectura:   {}", names.join(", "));
        println!("escritura: png, jpeg, webp (sin pérdida)");
    }
}

/// Error de un elemento (p. ej. un archivo de `info`) sin abortar el resto.
pub fn item_error(path: &Path, e: &CoreError, as_json: bool) {
    if as_json {
        println!(
            "{}",
            json!({ "path": path.display().to_string(), "error": e.to_string() })
        );
    } else {
        eprintln!("{}: {e}", path.display());
    }
}

pub fn error(e: &CoreError, as_json: bool) {
    if as_json {
        eprintln!("{}", json!({ "error": e.to_string() }));
    } else {
        eprintln!("error: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_bytes() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1023), "1023 B");
        assert_eq!(bytes(1536), "1,5 KiB");
        assert_eq!(bytes(5 << 20), "5,0 MiB");
    }
}
