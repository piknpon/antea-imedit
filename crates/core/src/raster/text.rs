//! Texto: fuentes (`ab_glyph`), maquetación de una o varias líneas y rasterizado de glifos.
//!
//! `size_px` es el tamaño **em** en píxeles de imagen (como `font.pixelSize` en
//! QML), no la altura ascendente-descendente que usa `ab_glyph` por defecto.

use std::fmt;
use std::path::PathBuf;

use ab_glyph::{Font, FontArc, Glyph, PxScale, ScaleFont, point};

use super::{Region, Strip, blend};
use crate::domain::RectF;
use crate::draw::DrawCommand;
use crate::error::{CoreError, Result};
use crate::store::BoxFuture;

/// Puerto: de dónde sale la fuente de las anotaciones de texto.
pub trait FontSource: Send + Sync + fmt::Debug {
    /// Carga (una vez) la fuente. La E/S va por tokio, nunca en el hilo de la UI.
    fn load(&self) -> BoxFuture<'_, Result<FontArc>>;
}

/// Fuente ya cargada en memoria.
#[derive(Clone)]
pub struct StaticFont(FontArc);

impl StaticFont {
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self> {
        FontArc::try_from_vec(bytes)
            .map(Self)
            .map_err(|e| CoreError::Unsupported(format!("fuente inválida: {e}")))
    }
}

impl fmt::Debug for StaticFont {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StaticFont")
    }
}

impl FontSource for StaticFont {
    fn load(&self) -> BoxFuture<'_, Result<FontArc>> {
        let font = self.0.clone();
        Box::pin(async move { Ok(font) })
    }
}

/// Fuente TTF/OTF en disco (la ruta la elige el adaptador, p. ej. la de `Theme.font`).
#[derive(Debug)]
pub struct FileFontSource {
    path: PathBuf,
    cell: tokio::sync::OnceCell<FontArc>,
}

impl FileFontSource {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            cell: tokio::sync::OnceCell::new(),
        }
    }
}

impl FontSource for FileFontSource {
    fn load(&self) -> BoxFuture<'_, Result<FontArc>> {
        Box::pin(async move {
            self.cell
                .get_or_try_init(|| async {
                    let bytes = tokio::fs::read(&self.path)
                        .await
                        .map_err(|e| CoreError::io(&self.path, &e))?;
                    StaticFont::from_bytes(bytes).map(|f| f.0)
                })
                .await
                .cloned()
        })
    }
}

/// Escala de `ab_glyph` para que `size_px` sea el tamaño em.
fn px_scale(font: &FontArc, size_px: f32) -> PxScale {
    let height = font.height_unscaled();
    let em = font.units_per_em().unwrap_or(height);
    PxScale::from(size_px * height / em.max(1.0))
}

/// Glifos colocados (posición = origen en la línea base, en coordenadas de imagen).
fn layout(font: &FontArc, cmd: &DrawCommand) -> Vec<Glyph> {
    let DrawCommand::Text {
        origin,
        size_px,
        text,
        ..
    } = cmd
    else {
        return Vec::new();
    };
    let scale = px_scale(font, *size_px);
    let scaled = font.as_scaled(scale);
    let line_height = scaled.height() + scaled.line_gap();
    let mut glyphs = Vec::with_capacity(text.len());
    let mut baseline = origin.y + scaled.ascent();
    for line in text.split('\n') {
        let mut x = origin.x;
        let mut prev = None;
        for ch in line.chars() {
            let id = scaled.glyph_id(ch);
            if let Some(p) = prev {
                x += scaled.kern(p, id);
            }
            glyphs.push(id.with_scale_and_position(scale, point(x, baseline)));
            x += scaled.h_advance(id);
            prev = Some(id);
        }
        baseline += line_height;
    }
    glyphs
}

/// Caja exacta de lo que pinta un texto con `font` (en coordenadas de imagen).
/// Para otros comandos, su [`DrawCommand::bounds`].
pub fn text_bounds(font: &FontArc, cmd: &DrawCommand) -> RectF {
    let DrawCommand::Text { origin, .. } = cmd else {
        return cmd.bounds();
    };
    let mut acc: Option<(f32, f32, f32, f32)> = None;
    for g in layout(font, cmd) {
        if let Some(o) = font.outline_glyph(g) {
            let b = o.px_bounds();
            acc = Some(match acc {
                None => (b.min.x, b.min.y, b.max.x, b.max.y),
                Some((x0, y0, x1, y1)) => {
                    (x0.min(b.min.x), y0.min(b.min.y), x1.max(b.max.x), y1.max(b.max.y))
                }
            });
        }
    }
    // Solo espacios: no pinta nada (caja vacía en el origen).
    acc.map_or(RectF::new(origin.x, origin.y, 0.0, 0.0), |(x0, y0, x1, y1)| {
        RectF::new(x0, y0, x1 - x0, y1 - y0)
    })
}

/// Pinta los glifos de `cmd` que caen en la región de la franja.
pub(super) fn paint(strip: &mut Strip<'_>, region: Region, cmd: &DrawCommand, font: &FontArc) {
    let DrawCommand::Text { color, .. } = cmd else {
        return;
    };
    let bpp = strip.format.bytes_per_pixel();
    let (ox, oy) = (strip.origin.x, strip.origin.y);
    for g in layout(font, cmd) {
        let Some(outlined) = font.outline_glyph(g) else {
            continue;
        };
        let b = outlined.px_bounds();
        // `px_bounds` ya está alineado a píxeles enteros.
        let (gx0, gy0) = ((b.min.x - ox) as i64, (b.min.y - oy) as i64);
        if gy0 >= region.y1 as i64 || (b.max.y - oy) as i64 <= region.y0 as i64 {
            continue;
        }
        outlined.draw(|dx, dy, c| {
            let (x, y) = (gx0 + i64::from(dx), gy0 + i64::from(dy));
            if x < region.x0 as i64 || x >= region.x1 as i64 || y < region.y0 as i64 || y >= region.y1 as i64
            {
                return;
            }
            let i = ((y as usize - strip.y0) * strip.width + x as usize) * bpp;
            blend(&mut strip.data[i..i + bpp], strip.format, *color, c);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Canvas, draw};
    use super::*;
    use crate::domain::{PixelFormat, PointF, Size};
    use crate::draw::Color;

    /// Una fuente del sistema para los tests (`fc-match` o búsqueda en carpetas habituales).
    fn system_font() -> Option<Vec<u8>> {
        let from_fc = std::process::Command::new("fc-match")
            .args(["-f", "%{file}", "sans"])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .filter(|p| p.ends_with(".ttf") || p.ends_with(".otf"));
        if let Some(bytes) = from_fc.and_then(|p| std::fs::read(p).ok()) {
            return Some(bytes);
        }
        let dirs = ["/run/current-system/sw/share/X11/fonts", "/usr/share/fonts"];
        dirs.iter().find_map(|d| find_ttf(std::path::Path::new(d), 3))
    }

    fn find_ttf(dir: &std::path::Path, depth: u32) -> Option<Vec<u8>> {
        for e in std::fs::read_dir(dir).ok()?.flatten() {
            let p = e.path();
            if p.is_dir() && depth > 0 {
                if let Some(b) = find_ttf(&p, depth - 1) {
                    return Some(b);
                }
            } else if p.extension().is_some_and(|x| x == "ttf") {
                return std::fs::read(&p).ok();
            }
        }
        None
    }

    fn text(s: &str) -> DrawCommand {
        DrawCommand::Text {
            origin: PointF::new(10.0, 10.0),
            size_px: 32.0,
            color: Color::BLACK,
            text: s.into(),
        }
    }

    #[test]
    fn text_paints_inside_its_bounds_only() {
        let Some(bytes) = system_font() else {
            eprintln!("sin fuente del sistema: test omitido");
            return;
        };
        let font = StaticFont::from_bytes(bytes).unwrap().0;
        let cmd = text("Ab");
        let b = text_bounds(&font, &cmd);
        assert!(b.w > 10.0 && b.h > 10.0, "{b:?}");
        let (w, h) = (120u32, 80u32);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut c = Canvas::new(Size::new(w, h), PixelFormat::Rgba8, &mut buf).unwrap();
        draw(&mut c, std::slice::from_ref(&cmd), PointF::default(), Some(&font)).unwrap();
        let mut painted = 0;
        for y in 0..h {
            for x in 0..w {
                if buf[((y * w + x) * 4 + 3) as usize] > 0 {
                    painted += 1;
                    let (fx, fy) = (x as f32, y as f32);
                    assert!(
                        fx >= b.x.floor()
                            && fx < b.right().ceil()
                            && fy >= b.y.floor()
                            && fy < b.bottom().ceil(),
                        "píxel ({x}, {y}) fuera de {b:?}"
                    );
                }
            }
        }
        assert!(painted > 50, "{painted}");
        // Dos líneas ocupan más alto que una.
        assert!(text_bounds(&font, &text("Ab\nAb")).h > b.h * 1.5);
    }

    #[tokio::test]
    async fn file_font_source_loads_once_and_reports_errors() {
        let Some(bytes) = system_font() else { return };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.ttf");
        std::fs::write(&path, bytes).unwrap();
        let src = FileFontSource::new(&path);
        assert!(src.load().await.is_ok());
        std::fs::remove_file(&path).unwrap();
        assert!(src.load().await.is_ok(), "ya cargada");
        let missing = FileFontSource::new(dir.path().join("no.ttf"));
        assert!(matches!(missing.load().await, Err(CoreError::NotFound(_))));
        assert!(StaticFont::from_bytes(vec![1, 2, 3]).is_err());
    }
}
