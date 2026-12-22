//! Composición final del documento: recorte → anotaciones → redimensionado opcional.
//!
//! Se ejecuta en el planificador. La única copia de píxeles inevitable es la de
//! la región del recorte (la base es inmutable); los buffers salen del pool.

use std::sync::Arc;

use ab_glyph::FontArc;

use crate::cancel::CancelToken;
use crate::codec::{ResizeQuality, resize_into};
use crate::domain::{CropRect, DecodedImage, PointF, Size, expected_len};
use crate::draw::DrawCommand;
use crate::error::{CoreError, Result};
use crate::pool::BufferPool;
use crate::raster::{Canvas, draw};

/// Instantánea de un [`crate::EditDoc`] lista para componerse en otro hilo.
#[derive(Debug, Clone)]
pub struct RenderInput {
    pub base: Arc<DecodedImage>,
    pub crop: Option<CropRect>,
    pub commands: Vec<DrawCommand>,
}

/// Opciones de composición.
#[derive(Debug, Clone, Default)]
pub struct RenderOpts {
    /// Tamaño final exacto (tras el recorte). `None` = sin redimensionar.
    pub resize: Option<Size>,
    /// Fuente para los textos (obligatoria si hay alguno).
    pub font: Option<FontArc>,
}

/// Compone `input`. Sin recorte, sin anotaciones y sin redimensionado devuelve
/// el mismo `Arc` de la base (cero copias).
pub fn render(
    input: &RenderInput,
    opts: &RenderOpts,
    pool: &dyn BufferPool,
    token: &CancelToken,
) -> Result<Arc<DecodedImage>> {
    let base = &input.base;
    let base_size = base.size();
    let region = match input.crop {
        Some(c) if !c.fits_in(base_size) || c.w == 0 || c.h == 0 => {
            return Err(CoreError::InvalidCrop(format!(
                "{}×{} en ({}, {}) no cabe en {}×{}",
                c.w, c.h, c.x, c.y, base_size.width, base_size.height
            )));
        }
        Some(c) => c,
        None => CropRect::full(base_size),
    };
    let resize = opts.resize.filter(|s| *s != region.size());
    if let Some(s) = resize
        && s.is_empty()
    {
        return Err(CoreError::InvalidArgument("redimensionado a tamaño nulo".into()));
    }
    let origin = PointF::new(region.x as f32, region.y as f32);
    let area = crate::domain::RectF::new(origin.x, origin.y, region.w as f32, region.h as f32);
    let visible = input.commands.iter().any(|c| c.intersects(&area));
    if region.is_full(base_size) && !visible && resize.is_none() {
        return Ok(Arc::clone(base));
    }
    token.check()?;

    // 1. Región del recorte en un buffer del pool (sin anotaciones visibles ni
    //    redimensionado, sigue siendo necesaria: la base no se toca).
    let format = base.format();
    let bpp = format.bytes_per_pixel();
    let mut buf = pool.take(expected_len(region.size(), format)?);
    let (src_stride, row_len) = (base.stride(), region.w as usize * bpp);
    for (y, dst) in buf.chunks_exact_mut(row_len).enumerate() {
        let start = (region.y as usize + y) * src_stride + region.x as usize * bpp;
        dst.copy_from_slice(&base.pixels()[start..start + row_len]);
    }
    token.check()?;

    // 2. Anotaciones, en coordenadas del recorte.
    if visible {
        let mut canvas = Canvas::new(region.size(), format, &mut buf)?;
        draw(&mut canvas, &input.commands, origin, opts.font.as_ref())?;
        token.check()?;
    }
    let composed = DecodedImage::new(region.size(), format, buf)?;

    // 3. Redimensionado opcional; el buffer intermedio vuelve al pool.
    let out = match resize {
        Some(size) => {
            let resized = resize_into(&composed, size, ResizeQuality::Export, pool)?;
            pool.give(composed.into_pixels());
            resized
        }
        None => composed,
    };
    Ok(Arc::new(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::PixelFormat;
    use crate::draw::Color;
    use crate::pool::BoundedPool;

    /// Base RGB donde cada píxel codifica su posición: (x, y, 0).
    fn base(w: u32, h: u32) -> Arc<DecodedImage> {
        let mut px = Vec::with_capacity((w * h * 3) as usize);
        for y in 0..h {
            for x in 0..w {
                px.extend_from_slice(&[x as u8, y as u8, 0]);
            }
        }
        Arc::new(DecodedImage::new(Size::new(w, h), PixelFormat::Rgb8, px).unwrap())
    }

    fn dot(x: f32, y: f32) -> DrawCommand {
        DrawCommand::Stroke {
            points: vec![PointF::new(x, y)],
            width: 4.0,
            color: Color::rgb(255, 255, 255),
        }
    }

    fn input(crop: Option<CropRect>, commands: Vec<DrawCommand>) -> RenderInput {
        RenderInput {
            base: base(40, 30),
            crop,
            commands,
        }
    }

    fn run(i: &RenderInput, opts: &RenderOpts) -> Result<Arc<DecodedImage>> {
        render(i, opts, &BoundedPool::default(), &CancelToken::new())
    }

    #[test]
    fn untouched_document_is_the_same_arc() {
        let i = input(None, vec![]);
        let out = run(&i, &RenderOpts::default()).unwrap();
        assert!(Arc::ptr_eq(&out, &i.base));
    }

    #[test]
    fn crop_copies_the_right_region() {
        let crop = CropRect {
            x: 10,
            y: 5,
            w: 8,
            h: 4,
        };
        let out = run(&input(Some(crop), vec![]), &RenderOpts::default()).unwrap();
        assert_eq!(out.size(), Size::new(8, 4));
        assert_eq!(&out.pixels()[..3], &[10, 5, 0], "esquina del recorte");
        let last = out.byte_len() - 3;
        assert_eq!(&out.pixels()[last..], &[17, 8, 0]);
    }

    #[test]
    fn commands_outside_the_crop_do_not_appear() {
        let crop = CropRect {
            x: 0,
            y: 0,
            w: 10,
            h: 10,
        };
        let i = input(Some(crop), vec![dot(30.0, 20.0)]);
        let out = run(&i, &RenderOpts::default()).unwrap();
        let plain = run(&input(Some(crop), vec![]), &RenderOpts::default()).unwrap();
        assert_eq!(out.pixels(), plain.pixels());
    }

    #[test]
    fn commands_are_translated_into_the_crop() {
        let crop = CropRect {
            x: 10,
            y: 10,
            w: 10,
            h: 10,
        };
        let out = run(&input(Some(crop), vec![dot(15.0, 15.0)]), &RenderOpts::default()).unwrap();
        // El punto (15, 15) de la imagen es el (5, 5) del recorte.
        let i = (5 * 10 + 5) * 3;
        assert_eq!(&out.pixels()[i..i + 3], &[255, 255, 255]);
        assert_eq!(&out.pixels()[..3], &[10, 10, 0], "lejos del punto, intacto");
    }

    #[test]
    fn resize_after_compose() {
        let opts = RenderOpts {
            resize: Some(Size::new(20, 15)),
            font: None,
        };
        let out = run(&input(None, vec![dot(5.0, 5.0)]), &opts).unwrap();
        assert_eq!(out.size(), Size::new(20, 15));
    }

    #[test]
    fn base_is_never_modified() {
        let i = input(None, vec![dot(5.0, 5.0)]);
        let before = i.base.pixels().to_vec();
        let out = run(&i, &RenderOpts::default()).unwrap();
        assert!(!Arc::ptr_eq(&out, &i.base));
        assert_eq!(i.base.pixels(), before.as_slice());
    }

    #[test]
    fn text_outside_the_crop_needs_no_font() {
        let text = |y: f32| DrawCommand::Text {
            origin: PointF::new(2.0, y),
            size_px: 6.0,
            color: Color::BLACK,
            text: "fuera".into(),
        };
        let crop = CropRect {
            x: 0,
            y: 20,
            w: 40,
            h: 10,
        };
        // Muy por encima del recorte: se descarta sin pedir fuente.
        assert!(run(&input(Some(crop), vec![text(0.0)]), &RenderOpts::default()).is_ok());
        // Dentro del recorte sin fuente: error claro.
        assert!(matches!(
            run(&input(Some(crop), vec![text(21.0)]), &RenderOpts::default()),
            Err(CoreError::Unsupported(_))
        ));
    }

    #[test]
    fn invalid_crop_and_cancellation() {
        let bad = CropRect {
            x: 35,
            y: 0,
            w: 10,
            h: 10,
        };
        assert!(matches!(
            run(&input(Some(bad), vec![]), &RenderOpts::default()),
            Err(CoreError::InvalidCrop(_))
        ));
        let t = CancelToken::new();
        t.cancel();
        let crop = CropRect {
            x: 0,
            y: 0,
            w: 5,
            h: 5,
        };
        let r = render(
            &input(Some(crop), vec![]),
            &RenderOpts::default(),
            &BoundedPool::default(),
            &t,
        );
        assert_eq!(r.unwrap_err(), CoreError::Cancelled);
    }
}
