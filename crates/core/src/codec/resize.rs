//! Redimensionado con `fast_image_resize` sobre buffers del [`BufferPool`].
//!
//! Portado de antea-view (`codec/resize.rs`): el destino sale del pool y la
//! imagen de origen nunca se copia.

use std::sync::Arc;

use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};

use crate::domain::{DecodedImage, PixelFormat, Size, expected_len};
use crate::error::{CoreError, Result};
use crate::pool::BufferPool;

/// Para qué es el redimensionado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResizeQuality {
    /// Vista previa: algoritmo según la reducción (rápido en reducciones grandes).
    #[default]
    Preview,
    /// Exportación: Lanczos3 siempre.
    Export,
}

fn pixel_type(f: PixelFormat) -> PixelType {
    match f {
        PixelFormat::Rgb8 => PixelType::U8x3,
        PixelFormat::Rgba8 => PixelType::U8x4,
    }
}

/// Alta calidad cerca de 1:1; super-muestreo en reducciones grandes, donde la
/// convolución completa cuesta mucho y no se nota.
fn algorithm(src: Size, dst: Size, quality: ResizeQuality) -> ResizeAlg {
    if quality == ResizeQuality::Export {
        return ResizeAlg::Convolution(FilterType::Lanczos3);
    }
    let ratio = (f64::from(src.width) / f64::from(dst.width.max(1)))
        .max(f64::from(src.height) / f64::from(dst.height.max(1)));
    if ratio <= 2.0 {
        ResizeAlg::Convolution(FilterType::Lanczos3)
    } else if ratio <= 8.0 {
        ResizeAlg::Convolution(FilterType::CatmullRom)
    } else {
        ResizeAlg::SuperSampling(FilterType::CatmullRom, 3)
    }
}

/// Redimensiona a exactamente `dst` (también amplía) sobre un buffer del pool.
pub fn resize_into(
    src: &DecodedImage,
    dst: Size,
    quality: ResizeQuality,
    pool: &dyn BufferPool,
) -> Result<DecodedImage> {
    let src_size = src.size();
    if dst.is_empty() || src_size.is_empty() {
        return Err(CoreError::InvalidArgument(
            "redimensionado a/desde tamaño nulo".into(),
        ));
    }
    let format = src.format();
    let pt = pixel_type(format);
    let src_view = ImageRef::new(src_size.width, src_size.height, src.pixels(), pt)
        .map_err(|e| CoreError::Internal(format!("vista de origen: {e}")))?;
    let mut buf = pool.take(expected_len(dst, format)?);
    {
        let mut out = Image::from_slice_u8(dst.width, dst.height, &mut buf, pt)
            .map_err(|e| CoreError::Internal(format!("buffer de destino: {e}")))?;
        // `mul_div_alpha` (por defecto) premultiplica el alfa: sin halos en RGBA.
        let opts = ResizeOptions::new().resize_alg(algorithm(src_size, dst, quality));
        Resizer::new()
            .resize(&src_view, &mut out, &opts)
            .map_err(|e| CoreError::Internal(format!("redimensionado: {e}")))?;
    }
    DecodedImage::new(dst, format, buf)
}

/// Vista previa que cabe en `bounds`. **Nunca amplía**: si la imagen ya cabe,
/// devuelve el mismo `Arc` (cero copias).
pub fn preview(src: &Arc<DecodedImage>, bounds: Size, pool: &dyn BufferPool) -> Result<Arc<DecodedImage>> {
    let target = src.size().fit_within(bounds);
    if target == src.size() {
        return Ok(Arc::clone(src));
    }
    if target.is_empty() {
        return Err(CoreError::InvalidArgument("vista previa de tamaño nulo".into()));
    }
    resize_into(src, target, ResizeQuality::Preview, pool).map(Arc::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::{BoundedPool, BufferPool};

    fn solid(size: Size, format: PixelFormat, v: u8) -> DecodedImage {
        DecodedImage::new(size, format, vec![v; expected_len(size, format).unwrap()]).unwrap()
    }

    #[test]
    fn downscale_keeps_color_and_size() {
        let pool = BoundedPool::default();
        let src = Arc::new(solid(Size::new(1000, 500), PixelFormat::Rgb8, 200));
        let r = preview(&src, Size::new(128, 128), &pool).unwrap();
        assert_eq!(r.size(), Size::new(128, 64));
        assert_eq!(r.byte_len(), 128 * 64 * 3);
        assert!(r.pixels().iter().all(|&v| (199..=201).contains(&v)));
    }

    #[test]
    fn rgba_extreme_ratio() {
        let pool = BoundedPool::default();
        let src = Arc::new(solid(Size::new(5000, 3), PixelFormat::Rgba8, 255));
        let r = preview(&src, Size::new(128, 128), &pool).unwrap();
        assert_eq!(r.size(), Size::new(128, 1));
    }

    #[test]
    fn preview_never_upscales_nor_copies() {
        let pool = BoundedPool::default();
        let src = Arc::new(solid(Size::new(10, 10), PixelFormat::Rgb8, 1));
        let r = preview(&src, Size::new(128, 128), &pool).unwrap();
        assert!(Arc::ptr_eq(&r, &src));
    }

    #[test]
    fn export_can_upscale_exactly() {
        let pool = BoundedPool::default();
        let src = solid(Size::new(10, 10), PixelFormat::Rgba8, 9);
        let r = resize_into(&src, Size::new(25, 40), ResizeQuality::Export, &pool).unwrap();
        assert_eq!(r.size(), Size::new(25, 40));
    }

    #[test]
    fn destination_comes_from_pool() {
        let pool = BoundedPool::default();
        pool.give(Vec::with_capacity(64 * 32 * 3));
        let src = solid(Size::new(640, 320), PixelFormat::Rgb8, 50);
        let r = resize_into(&src, Size::new(64, 32), ResizeQuality::Preview, &pool).unwrap();
        assert_eq!(pool.stats().hits, 1);
        pool.give(r.into_pixels());
        assert_eq!(pool.stats().retained_buffers, 1, "vuelve al pool al terminar");
    }

    #[test]
    fn rejects_empty() {
        let pool = BoundedPool::default();
        let src = solid(Size::new(10, 10), PixelFormat::Rgb8, 1);
        assert!(resize_into(&src, Size::new(0, 5), ResizeQuality::Export, &pool).is_err());
    }
}
