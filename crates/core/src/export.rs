//! Caso de uso «exportar»: componer → codificar (planificador) → escribir (tokio, atómico).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::cancel::CancelToken;
use crate::codec::{ExportFormat, encode};
use crate::compose::{RenderInput, RenderOpts, render};
use crate::domain::{RectF, Size};
use crate::draw::DrawCommand;
use crate::error::{CoreError, Result};
use crate::pool::BufferPool;
use crate::raster::FontSource;
use crate::sched::{Priority, Scheduler};
use crate::store::ImageStore;

/// Qué exportar y adónde.
#[derive(Debug, Clone)]
pub struct ExportRequest {
    pub input: RenderInput,
    pub dest: PathBuf,
    pub format: ExportFormat,
    /// Tamaño final exacto (tras el recorte).
    pub resize: Option<Size>,
    /// Archivo original del documento: no se sobrescribe salvo con `overwrite`.
    pub source: Option<PathBuf>,
    pub overwrite: bool,
}

/// Resultado de una exportación.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportReport {
    pub path: PathBuf,
    pub size: Size,
    pub bytes: u64,
    pub format: ExportFormat,
}

/// Dependencias que necesita la exportación.
#[derive(Debug, Clone, Copy)]
pub struct ExportDeps<'a> {
    pub sched: &'a Scheduler,
    pub store: &'a dyn ImageStore,
    pub pool: &'a Arc<dyn BufferPool>,
    pub fonts: Option<&'a dyn FontSource>,
}

pub async fn export(deps: ExportDeps<'_>, req: ExportRequest, token: CancelToken) -> Result<ExportReport> {
    if !req.overwrite
        && let Some(src) = &req.source
        && same_file(src, &req.dest).await
    {
        return Err(CoreError::InvalidArgument(format!(
            "{} es el original: exporta a otra ruta o permite sobrescribir",
            req.dest.display()
        )));
    }
    let Encoded { bytes, size, format } =
        encode_document(deps, req.input, req.format, req.resize, token.clone()).await?;
    token.check()?;
    let len = bytes.len() as u64;
    deps.store.write_atomic(&req.dest, bytes).await?;
    Ok(ExportReport {
        path: req.dest,
        size,
        bytes: len,
        format,
    })
}

/// Documento compuesto y codificado en memoria (sin escribir a disco).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encoded {
    pub bytes: Vec<u8>,
    pub size: Size,
    pub format: ExportFormat,
}

/// Compone el documento (recorte, anotaciones y tamaño final) y lo codifica en
/// memoria, en el planificador. Es la mitad de [`export`]; la otra mitad escribe.
/// Lo usa también el portapapeles de la UI.
pub async fn encode_document(
    deps: ExportDeps<'_>,
    input: RenderInput,
    format: ExportFormat,
    resize: Option<Size>,
    token: CancelToken,
) -> Result<Encoded> {
    // La fuente solo hace falta si algún texto queda dentro del resultado.
    let font = if has_visible_text(&input) {
        let src = deps
            .fonts
            .ok_or_else(|| CoreError::Unsupported("sin fuente para el texto".into()))?;
        Some(src.load().await?)
    } else {
        None
    };
    token.check()?;

    let pool = Arc::clone(deps.pool);
    let (bytes, size) = deps
        .sched
        .run(Priority::Visible, token.clone(), move |ctx| {
            let img = render(&input, &RenderOpts { resize, font }, pool.as_ref(), ctx.token())?;
            ctx.check()?;
            let mut out = Vec::with_capacity(img.byte_len() / 4);
            encode(&img, format, pool.as_ref(), &mut out)?;
            let size = img.size();
            drop(input);
            // El buffer compuesto vuelve al pool (si no era la propia base).
            if let Ok(owned) = Arc::try_unwrap(img) {
                pool.give(owned.into_pixels());
            }
            Ok((out, size))
        })
        .await?;
    token.check()?;
    Ok(Encoded { bytes, size, format })
}

fn has_visible_text(input: &RenderInput) -> bool {
    let size = input.base.size();
    let area = input
        .crop
        .map_or(RectF::new(0.0, 0.0, size.width as f32, size.height as f32), |c| {
            RectF::new(c.x as f32, c.y as f32, c.w as f32, c.h as f32)
        });
    input
        .commands
        .iter()
        .any(|c| matches!(c, DrawCommand::Text { .. }) && c.conservative_bounds().intersects(&area))
}

/// ¿Apuntan `a` y `b` al mismo archivo? `b` puede no existir todavía.
async fn same_file(a: &Path, b: &Path) -> bool {
    let Ok(ca) = tokio::fs::canonicalize(a).await else {
        return false;
    };
    let cb = match tokio::fs::canonicalize(b).await {
        Ok(p) => p,
        Err(_) => {
            let (Some(parent), Some(name)) = (b.parent(), b.file_name()) else {
                return false;
            };
            let parent = if parent.as_os_str().is_empty() {
                Path::new(".")
            } else {
                parent
            };
            match tokio::fs::canonicalize(parent).await {
                Ok(p) => p.join(name),
                Err(_) => return false,
            }
        }
    };
    ca == cb
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::{ImageCache, LruBytes};
    use crate::codec::DecodeLimits;
    use crate::domain::{CropRect, DecodedImage, PixelFormat, PointF};
    use crate::draw::Color;
    use crate::pool::BoundedPool;
    use crate::store::FsImageStore;

    struct Fixture {
        sched: Arc<Scheduler>,
        store: FsImageStore,
        pool: Arc<dyn BufferPool>,
    }

    fn fixture() -> Fixture {
        let sched = Arc::new(Scheduler::new(2));
        let pool: Arc<dyn BufferPool> = Arc::new(BoundedPool::default());
        let cache: Arc<dyn ImageCache> = Arc::new(LruBytes::new(64 << 20));
        let store = FsImageStore::new(
            Arc::clone(&sched),
            cache,
            Arc::clone(&pool),
            DecodeLimits::default(),
        );
        Fixture { sched, store, pool }
    }

    fn deps(f: &Fixture) -> ExportDeps<'_> {
        ExportDeps {
            sched: &f.sched,
            store: &f.store,
            pool: &f.pool,
            fonts: None,
        }
    }

    fn input(commands: Vec<DrawCommand>) -> RenderInput {
        let px = vec![90; 64 * 48 * 3];
        RenderInput {
            base: Arc::new(DecodedImage::new(Size::new(64, 48), PixelFormat::Rgb8, px).unwrap()),
            crop: Some(CropRect {
                x: 4,
                y: 4,
                w: 32,
                h: 20,
            }),
            commands,
        }
    }

    fn request(dest: PathBuf, format: ExportFormat) -> ExportRequest {
        ExportRequest {
            input: input(vec![]),
            dest,
            format,
            resize: None,
            source: None,
            overwrite: false,
        }
    }

    #[tokio::test]
    async fn exports_three_formats_readable_back() {
        let f = fixture();
        let dir = tempfile::tempdir().unwrap();
        for fmt in [
            ExportFormat::Png,
            ExportFormat::jpeg(85).unwrap(),
            ExportFormat::WebpLossless,
        ] {
            let dest = dir.path().join(format!("out.{}", fmt.extension()));
            let rep = export(deps(&f), request(dest.clone(), fmt), CancelToken::new())
                .await
                .unwrap();
            assert_eq!(rep.size, Size::new(32, 20));
            assert_eq!(rep.bytes, std::fs::metadata(&dest).unwrap().len());
            let (info, _) = f.store.info(&dest).await.unwrap();
            assert_eq!(info.size, Size::new(32, 20), "{fmt:?}");
        }
    }

    #[tokio::test]
    async fn refuses_to_overwrite_the_original_without_flag() {
        let f = fixture();
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("foto.png");
        std::fs::write(&original, b"original").unwrap();
        let mut req = request(original.clone(), ExportFormat::Png);
        req.source = Some(original.clone());
        // Misma ruta escrita de otra forma.
        req.dest = dir.path().join(".").join("foto.png");
        let r = export(deps(&f), req.clone(), CancelToken::new()).await;
        assert!(matches!(r, Err(CoreError::InvalidArgument(_))), "{r:?}");
        assert_eq!(std::fs::read(&original).unwrap(), b"original");
        req.overwrite = true;
        export(deps(&f), req, CancelToken::new()).await.unwrap();
        assert_ne!(std::fs::read(&original).unwrap(), b"original");
    }

    #[tokio::test]
    async fn text_without_font_fails_before_writing() {
        let f = fixture();
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("t.png");
        let mut req = request(dest.clone(), ExportFormat::Png);
        req.input = input(vec![DrawCommand::Text {
            origin: PointF::new(10.0, 10.0),
            size_px: 12.0,
            color: Color::BLACK,
            text: "hola".into(),
        }]);
        assert!(matches!(
            export(deps(&f), req, CancelToken::new()).await,
            Err(CoreError::Unsupported(_))
        ));
        assert!(!dest.exists());
    }

    #[tokio::test]
    async fn cancelled_export_writes_nothing() {
        let f = fixture();
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("c.png");
        let t = CancelToken::new();
        t.cancel();
        let r = export(deps(&f), request(dest.clone(), ExportFormat::Png), t).await;
        assert_eq!(r.unwrap_err(), CoreError::Cancelled);
        assert!(!dest.exists());
    }
}
