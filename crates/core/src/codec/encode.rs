//! Codificación de exportación: PNG, JPEG (calidad configurable) y WebP sin pérdida.
//!
//! El crate `image` solo codifica WebP **sin pérdida**; es lo que ofrece el MVP.

use std::path::Path;

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::codecs::webp::WebPEncoder;
use image::{ExtendedColorType, ImageEncoder};

use crate::domain::{DecodedImage, PixelFormat};
use crate::error::{CoreError, Result};
use crate::pool::BufferPool;

/// Calidad JPEG por defecto.
pub const DEFAULT_JPEG_QUALITY: u8 = 90;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Png,
    /// PNG con compresión rápida: varias veces más rápido y algo más grande. Para el
    /// portapapeles, donde el archivo es de paso; `from_path` nunca lo elige.
    PngFast,
    Jpeg {
        quality: u8,
    },
    WebpLossless,
}

impl ExportFormat {
    /// Formato por la extensión del destino (`png`, `jpg`/`jpeg`, `webp`).
    pub fn from_path(path: &Path, jpeg_quality: u8) -> Result<Self> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        match ext.as_str() {
            "png" => Ok(Self::Png),
            "jpg" | "jpeg" => Self::jpeg(jpeg_quality),
            "webp" => Ok(Self::WebpLossless),
            other => Err(CoreError::Unsupported(format!(
                "exportar a «{other}» (usa .png, .jpg o .webp)"
            ))),
        }
    }

    /// JPEG con calidad 1-100.
    pub fn jpeg(quality: u8) -> Result<Self> {
        if (1..=100).contains(&quality) {
            Ok(Self::Jpeg { quality })
        } else {
            Err(CoreError::InvalidArgument(format!(
                "calidad JPEG {quality} fuera de 1-100"
            )))
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png | Self::PngFast => "png",
            Self::Jpeg { .. } => "jpg",
            Self::WebpLossless => "webp",
        }
    }
}

/// Codifica `img` en `out`. JPEG no tiene alfa: un RGBA se compone sobre blanco
/// en un buffer temporal del pool.
pub fn encode(img: &DecodedImage, fmt: ExportFormat, pool: &dyn BufferPool, out: &mut Vec<u8>) -> Result<()> {
    let size = img.size();
    let color = match img.format() {
        PixelFormat::Rgb8 => ExtendedColorType::Rgb8,
        PixelFormat::Rgba8 => ExtendedColorType::Rgba8,
    };
    let err = |e: image::ImageError| CoreError::Encode(e.to_string());
    match fmt {
        ExportFormat::Png => {
            PngEncoder::new_with_quality(out, CompressionType::Default, FilterType::Adaptive)
                .write_image(img.pixels(), size.width, size.height, color)
                .map_err(err)
        }
        ExportFormat::PngFast => {
            PngEncoder::new_with_quality(out, CompressionType::Fast, FilterType::Adaptive)
                .write_image(img.pixels(), size.width, size.height, color)
                .map_err(err)
        }
        ExportFormat::WebpLossless => WebPEncoder::new_lossless(out)
            .write_image(img.pixels(), size.width, size.height, color)
            .map_err(err),
        ExportFormat::Jpeg { quality } => {
            let enc = JpegEncoder::new_with_quality(out, quality);
            match img.format() {
                PixelFormat::Rgb8 => enc
                    .write_image(img.pixels(), size.width, size.height, ExtendedColorType::Rgb8)
                    .map_err(err),
                PixelFormat::Rgba8 => {
                    let mut rgb = pool.take(size.pixels() as usize * 3);
                    flatten_on_white(img.pixels(), &mut rgb);
                    let r = enc
                        .write_image(&rgb, size.width, size.height, ExtendedColorType::Rgb8)
                        .map_err(err);
                    pool.give(rgb);
                    r
                }
            }
        }
    }
}

/// RGBA → RGB componiendo sobre blanco (fondo de JPEG documentado).
fn flatten_on_white(rgba: &[u8], rgb: &mut [u8]) {
    for (src, dst) in rgba.as_chunks::<4>().0.iter().zip(rgb.as_chunks_mut::<3>().0) {
        let a = u32::from(src[3]);
        for c in 0..3 {
            dst[c] = ((u32::from(src[c]) * a + 255 * (255 - a) + 127) / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cancel::CancelToken;
    use crate::codec::{DecodeLimits, decode};
    use crate::domain::Size;
    use crate::pool::BoundedPool;

    fn rgba(w: u32, h: u32) -> DecodedImage {
        let px: Vec<u8> = (0..w * h).flat_map(|i| [(i % 251) as u8, 40, 200, 128]).collect();
        DecodedImage::new(Size::new(w, h), PixelFormat::Rgba8, px).unwrap()
    }

    fn roundtrip(img: &DecodedImage, fmt: ExportFormat) -> DecodedImage {
        let mut out = Vec::new();
        encode(img, fmt, &BoundedPool::default(), &mut out).unwrap();
        let name = format!("x.{}", fmt.extension());
        decode(
            Path::new(&name),
            &out,
            &DecodeLimits::default(),
            &CancelToken::new(),
        )
        .unwrap()
    }

    #[test]
    fn three_formats_roundtrip_with_dimensions() {
        let img = rgba(33, 17);
        for fmt in [
            ExportFormat::Png,
            ExportFormat::PngFast,
            ExportFormat::jpeg(80).unwrap(),
            ExportFormat::WebpLossless,
        ] {
            assert_eq!(roundtrip(&img, fmt).size(), Size::new(33, 17), "{fmt:?}");
        }
    }

    #[test]
    fn png_and_webp_are_lossless() {
        let img = rgba(20, 10);
        assert_eq!(roundtrip(&img, ExportFormat::Png).pixels(), img.pixels());
        assert_eq!(roundtrip(&img, ExportFormat::PngFast).pixels(), img.pixels());
        assert_eq!(roundtrip(&img, ExportFormat::WebpLossless).pixels(), img.pixels());
    }

    #[test]
    fn jpeg_flattens_alpha_on_white() {
        let px = vec![0, 0, 0, 0, 0, 0, 0, 255];
        let img = DecodedImage::new(Size::new(2, 1), PixelFormat::Rgba8, px).unwrap();
        let mut rgb = vec![0; 6];
        flatten_on_white(img.pixels(), &mut rgb);
        assert_eq!(rgb, [255, 255, 255, 0, 0, 0]);
        assert_eq!(
            roundtrip(&img, ExportFormat::jpeg(90).unwrap()).format(),
            PixelFormat::Rgb8
        );
    }

    #[test]
    fn format_from_extension() {
        assert_eq!(
            ExportFormat::from_path(Path::new("a.PNG"), 90).unwrap(),
            ExportFormat::Png
        );
        assert_eq!(
            ExportFormat::from_path(Path::new("a.jpeg"), 75).unwrap(),
            ExportFormat::Jpeg { quality: 75 }
        );
        assert_eq!(
            ExportFormat::from_path(Path::new("a.webp"), 90).unwrap(),
            ExportFormat::WebpLossless
        );
        assert!(ExportFormat::from_path(Path::new("a.gif"), 90).is_err());
        assert!(ExportFormat::from_path(Path::new("a"), 90).is_err());
        assert!(ExportFormat::jpeg(0).is_err());
        assert!(ExportFormat::jpeg(101).is_err());
    }
}
