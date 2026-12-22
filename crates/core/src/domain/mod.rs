//! Tipos de valor del dominio. Sin E/S y sin dependencias pesadas.

mod crop;
mod format;
mod geometry;

pub use crop::{Anchor, CropRect};
pub use format::Format;
pub use geometry::{PointF, RectF};

use std::fs::Metadata;
use std::time::UNIX_EPOCH;

use crate::error::{CoreError, Result};

/// Dimensiones en píxeles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    pub const fn pixels(self) -> u64 {
        self.width as u64 * self.height as u64
    }

    /// Tamaño que cabe dentro de `bounds` conservando la proporción.
    /// **Nunca amplía**: si ya cabe, devuelve `self`. Garantiza lados >= 1.
    pub fn fit_within(self, bounds: Size) -> Size {
        if self.is_empty() || bounds.is_empty() {
            return Size::new(0, 0);
        }
        if self.width <= bounds.width && self.height <= bounds.height {
            return self;
        }
        let sx = f64::from(bounds.width) / f64::from(self.width);
        let sy = f64::from(bounds.height) / f64::from(self.height);
        let s = sx.min(sy);
        let w = ((f64::from(self.width) * s).round() as u32).clamp(1, bounds.width);
        let h = ((f64::from(self.height) * s).round() as u32).clamp(1, bounds.height);
        Size::new(w, h)
    }
}

/// Huella barata de un archivo (sin leer su contenido): tamaño + mtime (+ inodo en Unix).
///
/// Si cambia, el archivo se considera modificado (recarga perezosa).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Fingerprint {
    pub len: u64,
    /// Nanosegundos desde UNIX_EPOCH (negativo si es anterior).
    pub mtime_ns: i64,
    /// Inodo (0 donde no aplica).
    pub ino: u64,
}

impl Fingerprint {
    pub fn from_metadata(md: &Metadata) -> Self {
        let mtime_ns = md
            .modified()
            .ok()
            .map(|t| match t.duration_since(UNIX_EPOCH) {
                Ok(d) => i64::try_from(d.as_nanos()).unwrap_or(i64::MAX),
                Err(e) => -i64::try_from(e.duration().as_nanos()).unwrap_or(i64::MAX),
            })
            .unwrap_or(0);
        Self {
            len: md.len(),
            mtime_ns,
            ino: inode(md),
        }
    }
}

#[cfg(unix)]
fn inode(md: &Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    md.ino()
}

#[cfg(not(unix))]
fn inode(_md: &Metadata) -> u64 {
    0
}

/// Disposición de píxeles que entrega el núcleo: siempre 8 bits por canal,
/// empaquetado **sin relleno** (stride = width × bpp). Así la UI puede crear
/// una `QImage` sin copia con `bytesPerLine = width × bpp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PixelFormat {
    Rgb8,
    Rgba8,
}

impl PixelFormat {
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Rgb8 => 3,
            Self::Rgba8 => 4,
        }
    }
}

/// Imagen decodificada.
///
/// Se comparte **siempre** como `Arc<DecodedImage>`: una imagen vive en un único
/// sitio (la caché o el documento) y nadie copia sus píxeles. Por eso no es
/// `Clone`. Los píxeles son un `Vec<u8>` para que un buffer del `BufferPool`
/// se convierta en imagen (y vuelva al pool) sin copiarse.
#[derive(PartialEq, Eq)]
pub struct DecodedImage {
    size: Size,
    format: PixelFormat,
    pixels: Vec<u8>,
}

impl DecodedImage {
    /// Envuelve `pixels` comprobando que su longitud es `width × height × bpp`.
    pub fn new(size: Size, format: PixelFormat, pixels: Vec<u8>) -> Result<Self> {
        let expected = expected_len(size, format)?;
        if pixels.len() != expected {
            return Err(CoreError::InvalidArgument(format!(
                "buffer de {} bytes para {}×{} {:?} (se esperaban {expected})",
                pixels.len(),
                size.width,
                size.height,
                format
            )));
        }
        Ok(Self { size, format, pixels })
    }

    pub fn size(&self) -> Size {
        self.size
    }

    pub fn format(&self) -> PixelFormat {
        self.format
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Bytes por fila (sin relleno).
    pub fn stride(&self) -> usize {
        self.size.width as usize * self.format.bytes_per_pixel()
    }

    pub fn byte_len(&self) -> usize {
        self.pixels.len()
    }

    /// Recupera el buffer (p. ej. para devolverlo al `BufferPool`).
    pub fn into_pixels(self) -> Vec<u8> {
        self.pixels
    }
}

impl std::fmt::Debug for DecodedImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DecodedImage")
            .field("size", &self.size)
            .field("format", &self.format)
            .field("bytes", &self.pixels.len())
            .finish()
    }
}

/// Bytes que ocupa una imagen de `size` en `format`, sin desbordar `usize`.
pub fn expected_len(size: Size, format: PixelFormat) -> Result<usize> {
    (size.width as usize)
        .checked_mul(size.height as usize)
        .and_then(|n| n.checked_mul(format.bytes_per_pixel()))
        .ok_or_else(|| CoreError::InvalidArgument(format!("{}×{} desborda", size.width, size.height)))
}

/// Información de cabecera (sin decodificar píxeles).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageInfo {
    pub format: Format,
    /// Dimensiones tal como vienen en la cabecera (antes de aplicar la orientación EXIF).
    pub size: Size,
    /// Dimensiones ya orientadas (las que tendrá la imagen decodificada).
    pub oriented_size: Size,
    pub file_len: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_never_upscales() {
        assert_eq!(
            Size::new(100, 50).fit_within(Size::new(256, 256)),
            Size::new(100, 50)
        );
    }

    #[test]
    fn fit_keeps_aspect_and_min_one() {
        assert_eq!(
            Size::new(4000, 2000).fit_within(Size::new(256, 256)),
            Size::new(256, 128)
        );
        assert_eq!(
            Size::new(2000, 4000).fit_within(Size::new(256, 256)),
            Size::new(128, 256)
        );
        // Panorámica extrema: el lado corto nunca llega a 0.
        assert_eq!(
            Size::new(100_000, 10).fit_within(Size::new(128, 128)),
            Size::new(128, 1)
        );
    }

    #[test]
    fn fit_empty() {
        assert!(Size::new(0, 10).fit_within(Size::new(128, 128)).is_empty());
        assert!(Size::new(10, 10).fit_within(Size::new(0, 128)).is_empty());
    }

    #[test]
    fn decoded_byte_len_and_stride() {
        let img = DecodedImage::new(Size::new(3, 2), PixelFormat::Rgba8, vec![0; 24]).unwrap();
        assert_eq!(img.byte_len(), 24);
        assert_eq!(img.stride(), 12);
        let rgb = DecodedImage::new(Size::new(3, 2), PixelFormat::Rgb8, vec![0; 18]).unwrap();
        assert_eq!(rgb.byte_len(), 18);
    }

    #[test]
    fn decoded_rejects_wrong_len() {
        let err = DecodedImage::new(Size::new(3, 2), PixelFormat::Rgba8, vec![0; 23]).unwrap_err();
        assert!(matches!(err, CoreError::InvalidArgument(_)));
    }

    #[test]
    fn into_pixels_returns_same_buffer() {
        let buf = vec![7u8; 16];
        let ptr = buf.as_ptr();
        let img = DecodedImage::new(Size::new(2, 2), PixelFormat::Rgba8, buf).unwrap();
        let back = img.into_pixels();
        assert_eq!(back.as_ptr(), ptr, "sin copia");
    }

    #[test]
    fn decoded_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<DecodedImage>();
        assert_send_sync::<std::sync::Arc<DecodedImage>>();
    }
}
