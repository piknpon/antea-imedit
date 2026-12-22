//! Decodificación y lectura de cabeceras.
//!
//! Portado de antea-view (`codec/decode.rs`) sin JXL, HDR ni la ruta JPEG reducida
//! (`zune-jpeg` no está entre los crates permitidos).
//!
//! * [`probe`] lee solo la cabecera (formato, dimensiones, orientación): barato.
//! * [`decode`] decodifica el primer fotograma, aplica la orientación EXIF y
//!   reserva antes sus bytes en el [`ByteBudget`].
//!
//! Todo es síncrono y CPU-bound: se ejecuta en el planificador, nunca en el reactor.

use std::io::{BufRead, Cursor, Seek};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageError, ImageReader};

use super::budget::ByteBudget;
use crate::cancel::CancelToken;
use crate::domain::{DecodedImage, Format, ImageInfo, PixelFormat, Size};
use crate::error::{CoreError, Result};

/// Límites contra bombas de descompresión.
#[derive(Debug, Clone)]
pub struct DecodeLimits {
    /// Máximo de bytes que puede reservar el decodificador para los píxeles.
    pub max_bytes: u64,
    /// Lado máximo (ancho o alto) aceptado.
    pub max_side: u32,
    /// Presupuesto global compartido entre decodificaciones simultáneas.
    pub budget: Option<Arc<ByteBudget>>,
}

impl Default for DecodeLimits {
    fn default() -> Self {
        Self {
            max_bytes: 1 << 30,
            max_side: 65_535,
            budget: None,
        }
    }
}

/// Lee la cabecera de `bytes` (contenido completo o un prefijo suficiente).
pub fn probe(path: &Path, bytes: &[u8]) -> Result<ImageInfo> {
    probe_reader(path, Cursor::new(bytes), bytes.len() as u64)
}

/// Como [`probe`], leyendo de un `BufRead + Seek` (p. ej. un `BufReader<File>`).
pub fn probe_reader<R: BufRead + Seek>(path: &Path, mut reader: R, file_len: u64) -> Result<ImageInfo> {
    guard(path, || {
        let format = detect(path, &mut reader)?;
        let mut dec = image_reader(reader, format, &DecodeLimits::default())
            .into_decoder()
            .map_err(|e| map_image_err(path, e))?;
        let (w, h) = dec.dimensions();
        let size = Size::new(w, h);
        let orientation = dec.orientation().unwrap_or(Orientation::NoTransforms);
        Ok(ImageInfo {
            format,
            size,
            oriented_size: oriented(size, orientation),
            file_len,
        })
    })
}

/// Decodifica `bytes` a resolución completa, ya orientada.
///
/// Opacos → [`PixelFormat::Rgb8`]; con transparencia → [`PixelFormat::Rgba8`].
/// Si `token` se cancela mientras espera presupuesto, devuelve `Cancelled`.
pub fn decode(path: &Path, bytes: &[u8], limits: &DecodeLimits, token: &CancelToken) -> Result<DecodedImage> {
    guard(path, || {
        let mut reader = Cursor::new(bytes);
        let format = detect(path, &mut reader)?;
        let mut dec = image_reader(reader, format, limits)
            .into_decoder()
            .map_err(|e| map_image_err(path, e))?;
        let (w, h) = dec.dimensions();
        if w == 0 || h == 0 {
            return Err(CoreError::Decode {
                path: path.to_path_buf(),
                msg: "dimensiones nulas".into(),
            });
        }
        if w.max(h) > limits.max_side {
            return Err(too_large(
                path,
                format!("{w}×{h} supera el lado máximo de {}", limits.max_side),
            ));
        }
        let needed = dec.total_bytes();
        if needed > limits.max_bytes {
            return Err(too_large(
                path,
                format!(
                    "necesita {} MiB, límite {} MiB",
                    needed >> 20,
                    limits.max_bytes >> 20
                ),
            ));
        }
        let _permit = match &limits.budget {
            Some(b) => Some(b.acquire_cancellable(needed, token)?),
            None => None,
        };
        token.check()?;
        let orientation = dec.orientation().unwrap_or(Orientation::NoTransforms);
        let mut img = DynamicImage::from_decoder(dec).map_err(|e| map_image_err(path, e))?;
        img.apply_orientation(orientation);
        into_decoded(img)
    })
}

/// Convierte a 8 bits por canal sin copia cuando ya lo es (RGB8/RGBA8).
fn into_decoded(img: DynamicImage) -> Result<DecodedImage> {
    let size = Size::new(img.width(), img.height());
    if img.color().has_alpha() {
        let data = img.into_rgba8().into_raw();
        let (format, data) = strip_opaque_alpha(data);
        DecodedImage::new(size, format, data)
    } else {
        DecodedImage::new(size, PixelFormat::Rgb8, img.into_rgb8().into_raw())
    }
}

/// Si un RGBA es totalmente opaco, descarta el alfa en sitio (25 % menos de memoria).
fn strip_opaque_alpha(mut data: Vec<u8>) -> (PixelFormat, Vec<u8>) {
    if !data.as_chunks::<4>().0.iter().all(|p| p[3] == 255) {
        return (PixelFormat::Rgba8, data);
    }
    let n = data.len() / 4;
    for i in 0..n {
        data.copy_within(i * 4..i * 4 + 3, i * 3);
    }
    data.truncate(n * 3);
    data.shrink_to_fit();
    (PixelFormat::Rgb8, data)
}

fn oriented(size: Size, o: Orientation) -> Size {
    let swaps = matches!(
        o,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    );
    if swaps {
        Size::new(size.height, size.width)
    } else {
        size
    }
}

/// La firma manda; la extensión solo se usa para TGA (no tiene firma).
fn detect<R: BufRead>(path: &Path, reader: &mut R) -> Result<Format> {
    let head = reader.fill_buf().map_err(|e| CoreError::io(path, &e))?;
    if head.is_empty() {
        return Err(CoreError::Decode {
            path: path.to_path_buf(),
            msg: "archivo vacío".into(),
        });
    }
    Format::sniff(head)
        .or_else(|| Format::from_path(path).filter(|f| *f == Format::Tga))
        .ok_or_else(|| CoreError::Unsupported(format!("formato de {}", path.display())))
}

fn image_reader<R: BufRead + Seek>(reader: R, format: Format, limits: &DecodeLimits) -> ImageReader<R> {
    let mut r = ImageReader::with_format(reader, as_image_format(format));
    let mut l = image::Limits::default();
    l.max_alloc = Some(limits.max_bytes);
    l.max_image_width = Some(limits.max_side);
    l.max_image_height = Some(limits.max_side);
    r.limits(l);
    r
}

pub(crate) fn as_image_format(f: Format) -> image::ImageFormat {
    use image::ImageFormat as F;
    match f {
        Format::Jpeg => F::Jpeg,
        Format::Png => F::Png,
        Format::Gif => F::Gif,
        Format::WebP => F::WebP,
        Format::Bmp => F::Bmp,
        Format::Ico => F::Ico,
        Format::Tiff => F::Tiff,
        Format::Tga => F::Tga,
        Format::Pnm => F::Pnm,
        Format::Qoi => F::Qoi,
    }
}

fn too_large(path: &Path, msg: String) -> CoreError {
    CoreError::TooLarge {
        path: path.to_path_buf(),
        msg,
    }
}

/// Un archivo malicioso no debe tumbar el proceso: los pánicos de los
/// decodificadores se convierten en error de decodificación.
fn guard<T>(path: &Path, f: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|p| {
        let msg = p
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| p.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "pánico en el decodificador".into());
        Err(CoreError::Decode {
            path: path.to_path_buf(),
            msg,
        })
    })
}

fn map_image_err(path: &Path, e: ImageError) -> CoreError {
    match e {
        ImageError::Limits(l) => too_large(path, l.to_string()),
        ImageError::Unsupported(u) => CoreError::Unsupported(format!("{}: {u}", path.display())),
        // Un archivo truncado se ve como fin de datos inesperado: es contenido roto, no E/S.
        ImageError::IoError(io) if io.kind() == std::io::ErrorKind::UnexpectedEof => CoreError::Decode {
            path: path.to_path_buf(),
            msg: "archivo truncado".into(),
        },
        ImageError::IoError(io) => CoreError::io(path, &io),
        other => {
            let msg = other.to_string();
            // Algunos decodificadores (BMP, ICO…) rechazan dimensiones enormes como
            // error de formato: para el usuario es un límite, no un archivo roto.
            let lower = msg.to_ascii_lowercase();
            if lower.contains("too large") || lower.contains("soft limit") {
                too_large(path, msg)
            } else {
                CoreError::Decode {
                    path: path.to_path_buf(),
                    msg,
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use image::{ImageEncoder, Rgb, RgbImage, Rgba, RgbaImage};

    pub(crate) fn png_rgb(w: u32, h: u32) -> Vec<u8> {
        let img = RgbImage::from_fn(w, h, |x, y| Rgb([x as u8, y as u8, 7]));
        let mut out = Vec::new();
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(img.as_raw(), w, h, image::ExtendedColorType::Rgb8)
            .unwrap();
        out
    }

    fn png_rgba(w: u32, h: u32, alpha: u8) -> Vec<u8> {
        let img = RgbaImage::from_pixel(w, h, Rgba([10, 20, 30, alpha]));
        let mut out = Vec::new();
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(img.as_raw(), w, h, image::ExtendedColorType::Rgba8)
            .unwrap();
        out
    }

    fn jpeg(w: u32, h: u32) -> Vec<u8> {
        let img = RgbImage::from_pixel(w, h, Rgb([200, 100, 50]));
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
            .write_image(img.as_raw(), w, h, image::ExtendedColorType::Rgb8)
            .unwrap();
        out
    }

    /// Inserta un segmento APP1 EXIF mínimo con la orientación dada.
    fn with_exif_orientation(jpeg: &[u8], orientation: u16) -> Vec<u8> {
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II*\0");
        tiff.extend_from_slice(&8u32.to_le_bytes()); // primer IFD
        tiff.extend_from_slice(&1u16.to_le_bytes()); // 1 entrada
        tiff.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation
        tiff.extend_from_slice(&3u16.to_le_bytes()); // SHORT
        tiff.extend_from_slice(&1u32.to_le_bytes()); // count
        tiff.extend_from_slice(&orientation.to_le_bytes());
        tiff.extend_from_slice(&[0, 0]); // relleno del valor
        tiff.extend_from_slice(&0u32.to_le_bytes()); // sin más IFD
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend_from_slice(&tiff);
        let len = (app1.len() + 2) as u16;
        let mut out = jpeg[..2].to_vec(); // SOI
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&app1);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    fn webp_lossless(w: u32, h: u32) -> Vec<u8> {
        let img = RgbaImage::from_pixel(w, h, Rgba([1, 2, 3, 128]));
        let mut out = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut out)
            .write_image(img.as_raw(), w, h, image::ExtendedColorType::Rgba8)
            .unwrap();
        out
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    fn p(name: &str) -> &Path {
        Path::new(name)
    }

    fn dec(name: &str, bytes: &[u8]) -> Result<DecodedImage> {
        decode(p(name), bytes, &DecodeLimits::default(), &CancelToken::new())
    }

    #[test]
    fn probe_reads_header_only() {
        let info = probe(p("a.png"), &png_rgb(40, 30)).unwrap();
        assert_eq!(info.format, Format::Png);
        assert_eq!(info.size, Size::new(40, 30));
        assert_eq!(info.oriented_size, Size::new(40, 30));
    }

    #[test]
    fn decodes_png_jpeg_webp() {
        let png = dec("a.png", &png_rgb(40, 30)).unwrap();
        assert_eq!((png.size(), png.format()), (Size::new(40, 30), PixelFormat::Rgb8));
        assert_eq!(&png.pixels()[..3], &[0, 0, 7]);
        let jpg = dec("a.jpg", &jpeg(16, 8)).unwrap();
        assert_eq!((jpg.size(), jpg.format()), (Size::new(16, 8), PixelFormat::Rgb8));
        let webp = dec("a.webp", &webp_lossless(5, 4)).unwrap();
        assert_eq!(
            (webp.size(), webp.format()),
            (Size::new(5, 4), PixelFormat::Rgba8)
        );
        assert_eq!(&webp.pixels()[..4], &[1, 2, 3, 128], "sin pérdida");
    }

    #[test]
    fn opaque_rgba_drops_alpha() {
        let img = dec("o.png", &png_rgba(4, 4, 255)).unwrap();
        assert_eq!(img.format(), PixelFormat::Rgb8);
        assert_eq!(img.byte_len(), 4 * 4 * 3);
        assert_eq!(&img.pixels()[..3], &[10, 20, 30]);
        let translucent = dec("t.png", &png_rgba(4, 4, 100)).unwrap();
        assert_eq!(translucent.format(), PixelFormat::Rgba8);
    }

    #[test]
    fn jpeg_orientation_6_swaps_axes() {
        let rotated = with_exif_orientation(&jpeg(32, 16), 6);
        let info = probe(p("r.jpg"), &rotated).unwrap();
        assert_eq!(info.size, Size::new(32, 16));
        assert_eq!(info.oriented_size, Size::new(16, 32));
        assert_eq!(dec("r.jpg", &rotated).unwrap().size(), Size::new(16, 32));
    }

    #[test]
    fn corrupt_and_empty_files_are_errors() {
        let mut broken = png_rgb(40, 30);
        broken.truncate(60);
        assert!(matches!(dec("b.png", &broken), Err(CoreError::Decode { .. })));
        assert!(matches!(dec("e.png", &[]), Err(CoreError::Decode { .. })));
        assert!(matches!(
            dec("x.txt", b"hola mundo"),
            Err(CoreError::Unsupported(_))
        ));
    }

    #[test]
    fn dimension_bomb_is_too_large() {
        // PNG válido de 1×1 con la cabecera reescrita a 60 000 × 60 000.
        let mut bomb = png_rgb(1, 1);
        bomb[16..20].copy_from_slice(&60_000u32.to_be_bytes());
        bomb[20..24].copy_from_slice(&60_000u32.to_be_bytes());
        // CRC del bloque IHDR (tipo + datos = bytes 12..29) recalculado.
        let crc = crc32(&bomb[12..29]);
        bomb[29..33].copy_from_slice(&crc.to_be_bytes());
        let limits = DecodeLimits {
            max_bytes: 64 << 20,
            ..DecodeLimits::default()
        };
        let r = decode(p("bomb.png"), &bomb, &limits, &CancelToken::new());
        assert!(matches!(r, Err(CoreError::TooLarge { .. })), "{r:?}");
    }

    #[test]
    fn cancelled_token_stops_before_decoding() {
        let t = CancelToken::new();
        t.cancel();
        let r = decode(p("a.png"), &png_rgb(8, 8), &DecodeLimits::default(), &t);
        assert_eq!(r.unwrap_err(), CoreError::Cancelled);
    }

    #[test]
    fn budget_is_released_after_decode() {
        let budget = ByteBudget::new(1 << 20);
        let limits = DecodeLimits {
            budget: Some(Arc::clone(&budget)),
            ..DecodeLimits::default()
        };
        decode(p("a.png"), &png_rgb(64, 64), &limits, &CancelToken::new()).unwrap();
        assert_eq!(budget.in_use(), 0);
    }
}
