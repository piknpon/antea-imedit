//! Píxeles del core → `QImage` **sin copia** (portado de antea-view).
//!
//! El `QImage` se construye sobre el búfer del `Arc<DecodedImage>` con
//! `bytesPerLine = ancho × bpp` (filas empaquetadas) y retiene el `Arc` hasta
//! que Qt suelta la imagen.

#[cxx_qt::bridge]
pub mod ffi {
    extern "Rust" {
        type PixelHold;
    }

    unsafe extern "C++" {
        include!("cxx-qt-lib/qimage.h");
        type QImage = cxx_qt_lib::QImage;

        include!("pixels.h");
        /// # Safety
        /// `data` debe apuntar a `height × bytes_per_line` bytes válidos del
        /// formato `format`, que `hold` mantiene vivos e inmutables.
        unsafe fn imedit_wrap_pixels(
            data: *const u8,
            width: i32,
            height: i32,
            bytes_per_line: i32,
            format: i32,
            hold: Box<PixelHold>,
        ) -> QImage;
    }
}

use std::sync::Arc;

use cxx_qt_lib::{QImage, QImageFormat};
use imedit_core::{DecodedImage, PixelFormat, Size};

/// Dueño de los píxeles mientras Qt use el `QImage` (el `Arc` no se mueve ni muta).
pub struct PixelHold(
    // Solo se retiene: soltarlo (cuando Qt suelta el QImage) libera los píxeles.
    #[allow(dead_code)] Arc<DecodedImage>,
);

/// Comprueba que el búfer describe exactamente la imagen. Puro: testeable.
pub fn layout(size: Size, format: PixelFormat, len: usize) -> Option<(i32, i32, i32)> {
    let row = (size.width as usize).checked_mul(format.bytes_per_pixel())?;
    if row == 0 || size.height == 0 || row.checked_mul(size.height as usize)? != len {
        return None;
    }
    Some((
        i32::try_from(size.width).ok()?,
        i32::try_from(size.height).ok()?,
        i32::try_from(row).ok()?,
    ))
}

pub fn wrap(img: Arc<DecodedImage>) -> Option<QImage> {
    let (w, h, bpl) = layout(img.size(), img.format(), img.byte_len())?;
    let qf = match img.format() {
        PixelFormat::Rgb8 => QImageFormat::Format_RGB888,
        PixelFormat::Rgba8 => QImageFormat::Format_RGBA8888,
    };
    let ptr = img.pixels().as_ptr();
    // SAFETY: `layout` garantiza que `ptr` apunta a `h × bpl` bytes del formato
    // indicado. Los píxeles viven en el `Arc` que `PixelHold` retiene hasta que
    // Qt llama a la función de limpieza; `DecodedImage` es inmutable y el
    // `QImage` se construye en modo solo lectura (`const uchar*`).
    Some(unsafe { ffi::imedit_wrap_pixels(ptr, w, h, bpl, qf.repr, Box::new(PixelHold(img))) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_accepts_packed_rows_of_any_width() {
        assert_eq!(layout(Size::new(3, 2), PixelFormat::Rgb8, 18), Some((3, 2, 9)));
        assert_eq!(layout(Size::new(3, 2), PixelFormat::Rgba8, 24), Some((3, 2, 12)));
    }

    #[test]
    fn layout_rejects_inconsistent_buffers() {
        assert_eq!(layout(Size::new(3, 2), PixelFormat::Rgb8, 17), None);
        assert_eq!(layout(Size::new(0, 2), PixelFormat::Rgb8, 0), None);
        assert_eq!(layout(Size::new(u32::MAX, u32::MAX), PixelFormat::Rgba8, 4), None);
    }
}
