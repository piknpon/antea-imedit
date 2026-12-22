//! Rasterizador de anotaciones: el único sitio donde un [`DrawCommand`] se
//! convierte en píxeles (al exportar o refrescar la caché, nunca mientras se dibuja).
//!
//! * Mezcla *source-over* en RGB8 (destino opaco) y RGBA8 sin premultiplicar.
//! * Suavizado por cobertura: distancia al trazo/elipse y área exacta en rectángulos.
//! * Paralelismo por franjas horizontales con rayon; cada franja procesa los
//!   comandos **en orden** (el último pintado queda encima) y solo los que la tocan.
//!   Dentro del planificador, rayon usa el mismo pool de trabajo.

mod text;

pub use text::{FileFontSource, FontSource, StaticFont, text_bounds};

use ab_glyph::FontArc;
use rayon::prelude::*;

use crate::domain::{PixelFormat, PointF, RectF, Size, expected_len};
use crate::draw::{Color, DrawCommand};
use crate::error::{CoreError, Result};
use crate::simplify::segment_distance;

/// Filas por franja: suficientes para repartir trabajo sin multiplicar el recorrido de comandos.
const STRIP_ROWS: usize = 32;

/// Lienzo sobre el que se rasteriza (un buffer empaquetado sin relleno).
#[derive(Debug)]
pub struct Canvas<'a> {
    size: Size,
    format: PixelFormat,
    data: &'a mut [u8],
}

impl<'a> Canvas<'a> {
    pub fn new(size: Size, format: PixelFormat, data: &'a mut [u8]) -> Result<Self> {
        let expected = expected_len(size, format)?;
        if data.len() != expected {
            return Err(CoreError::InvalidArgument(format!(
                "lienzo de {} bytes para {}×{} (se esperaban {expected})",
                data.len(),
                size.width,
                size.height
            )));
        }
        Ok(Self { size, format, data })
    }
}

/// Pinta `cmds` sobre `canvas`. `origin` es la coordenada de imagen que
/// corresponde al píxel (0, 0) del lienzo (la esquina del recorte).
/// Los textos necesitan `font`; sin ella → `CoreError::Unsupported`.
pub fn draw(
    canvas: &mut Canvas<'_>,
    cmds: &[DrawCommand],
    origin: PointF,
    font: Option<&FontArc>,
) -> Result<()> {
    if canvas.size.is_empty() || cmds.is_empty() {
        return Ok(());
    }
    // Cajas en coordenadas del lienzo; las que no lo tocan se descartan ya.
    let full = RectF::new(0.0, 0.0, canvas.size.width as f32, canvas.size.height as f32);
    // Solo hace falta fuente si algún texto puede verse en el lienzo.
    let needs_font = cmds.iter().any(|c| {
        matches!(c, DrawCommand::Text { .. })
            && c.conservative_bounds()
                .translated(-origin.x, -origin.y)
                .intersects(&full)
    });
    if font.is_none() && needs_font {
        return Err(CoreError::Unsupported("sin fuente para el texto".into()));
    }
    let jobs: Vec<(&DrawCommand, RectF)> = cmds
        .iter()
        .filter_map(|cmd| {
            let b = match (cmd, font) {
                (DrawCommand::Text { .. }, Some(f)) => text_bounds(f, cmd),
                _ => cmd.bounds(),
            }
            .translated(-origin.x, -origin.y);
            b.intersects(&full).then_some((cmd, b))
        })
        .collect();
    if jobs.is_empty() {
        return Ok(());
    }
    let width = canvas.size.width as usize;
    let format = canvas.format;
    let stride = width * format.bytes_per_pixel();
    canvas
        .data
        .par_chunks_mut(stride * STRIP_ROWS)
        .enumerate()
        .for_each(|(i, rows)| {
            let row_count = rows.len() / stride;
            let mut strip = Strip {
                data: rows,
                y0: i * STRIP_ROWS,
                rows: row_count,
                width,
                format,
                origin,
            };
            let area = RectF::new(0.0, strip.y0 as f32, width as f32, strip.rows as f32);
            let mut scratch = Vec::new();
            for (cmd, b) in &jobs {
                if b.intersects(&area) {
                    strip.paint(cmd, *b, font, &mut scratch);
                }
            }
        });
    Ok(())
}

/// Tramo de filas de un lienzo.
struct Strip<'a> {
    data: &'a mut [u8],
    /// Fila del lienzo de la primera fila de la franja.
    y0: usize,
    rows: usize,
    width: usize,
    format: PixelFormat,
    origin: PointF,
}

/// Región de píxeles (columnas y filas absolutas del lienzo, extremo exclusivo).
#[derive(Debug, Clone, Copy)]
struct Region {
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
}

impl Region {
    fn width(&self) -> usize {
        self.x1 - self.x0
    }
}

impl Strip<'_> {
    /// Píxeles de la franja que toca `b` (en coordenadas del lienzo).
    fn region(&self, b: RectF) -> Option<Region> {
        let clamp = |v: f32, max: usize| (v.max(0.0) as usize).min(max);
        let x0 = clamp(b.x.floor(), self.width);
        let x1 = clamp(b.right().ceil(), self.width);
        let y0 = clamp(b.y.floor(), self.y0 + self.rows).max(self.y0);
        let y1 = clamp(b.bottom().ceil(), self.y0 + self.rows);
        (x0 < x1 && y0 < y1).then_some(Region { x0, x1, y0, y1 })
    }

    /// Centro del píxel (x, y) del lienzo en coordenadas de imagen.
    fn center(&self, x: usize, y: usize) -> PointF {
        PointF::new(x as f32 + 0.5 + self.origin.x, y as f32 + 0.5 + self.origin.y)
    }

    /// Mezcla `color` con la cobertura que devuelve `cov` (centro del píxel en coordenadas de imagen).
    fn fill(&mut self, r: Region, color: Color, mut cov: impl FnMut(PointF) -> f32) {
        let bpp = self.format.bytes_per_pixel();
        for y in r.y0..r.y1 {
            let row = (y - self.y0) * self.width * bpp;
            for x in r.x0..r.x1 {
                let c = cov(self.center(x, y));
                if c > 0.0 {
                    let i = row + x * bpp;
                    blend(&mut self.data[i..i + bpp], self.format, color, c);
                }
            }
        }
    }

    fn paint(&mut self, cmd: &DrawCommand, b: RectF, font: Option<&FontArc>, scratch: &mut Vec<f32>) {
        let Some(region) = self.region(b) else { return };
        match cmd {
            DrawCommand::Stroke { points, width, color } => {
                self.stroke(region, points, width / 2.0, *color, scratch);
            }
            DrawCommand::Rect { rect, stroke, fill } => {
                if let Some(fill) = fill {
                    self.fill(region, *fill, |p| rect_coverage(*rect, p));
                }
                if let Some(s) = stroke {
                    let outer = rect.inflate(s.width / 2.0);
                    let inner = rect.inflate(-s.width / 2.0);
                    self.fill(region, s.color, |p| {
                        let inside = if inner.is_empty() {
                            0.0
                        } else {
                            rect_coverage(inner, p)
                        };
                        rect_coverage(outer, p) - inside
                    });
                }
            }
            DrawCommand::Ellipse { rect, stroke, fill } => {
                if let Some(fill) = fill {
                    self.fill(region, *fill, |p| {
                        (0.5 - ellipse_distance(*rect, p)).clamp(0.0, 1.0)
                    });
                }
                if let Some(s) = stroke {
                    let half = s.width / 2.0;
                    self.fill(region, s.color, |p| {
                        (half + 0.5 - ellipse_distance(*rect, p).abs()).clamp(0.0, 1.0)
                    });
                }
            }
            DrawCommand::Text { .. } => {
                if let Some(font) = font {
                    text::paint(self, region, cmd, font);
                }
            }
        }
    }

    /// Trazo = unión de cápsulas. Se acumula la cobertura máxima por píxel y se
    /// mezcla una sola vez, para que los segmentos que se solapan no oscurezcan.
    fn stroke(&mut self, r: Region, points: &[PointF], radius: f32, color: Color, scratch: &mut Vec<f32>) {
        let w = r.width();
        scratch.clear();
        scratch.resize(w * (r.y1 - r.y0), 0.0);
        let mut capsule = |a: PointF, b: PointF| {
            let seg = RectF::from_points(a, b)
                .translated(-self.origin.x, -self.origin.y)
                .inflate(radius + 1.0);
            let Some(sr) = self.region(seg) else { return };
            let (sx0, sx1) = (sr.x0.max(r.x0), sr.x1.min(r.x1));
            let (sy0, sy1) = (sr.y0.max(r.y0), sr.y1.min(r.y1));
            for y in sy0..sy1 {
                for x in sx0..sx1 {
                    let d = segment_distance(self.center(x, y), a, b);
                    let c = (radius + 0.5 - d).clamp(0.0, 1.0);
                    let cell = &mut scratch[(y - r.y0) * w + (x - r.x0)];
                    *cell = cell.max(c);
                }
            }
        };
        match points {
            [] => return,
            [p] => capsule(*p, *p),
            _ => points.windows(2).for_each(|s| capsule(s[0], s[1])),
        }
        let mut i = 0;
        self.fill(r, color, |_| {
            let c = scratch[i];
            i += 1;
            c
        });
    }
}

/// Fracción del píxel centrado en `p` que cae dentro de `r` (exacta para rectángulos alineados).
fn rect_coverage(r: RectF, p: PointF) -> f32 {
    let overlap = |a0: f32, a1: f32, b0: f32, b1: f32| (a1.min(b1) - a0.max(b0)).clamp(0.0, 1.0);
    overlap(p.x - 0.5, p.x + 0.5, r.x, r.right()) * overlap(p.y - 0.5, p.y + 0.5, r.y, r.bottom())
}

/// Distancia con signo aproximada de `p` al borde de la elipse inscrita en `r`
/// (negativa dentro), por el gradiente de la ecuación implícita.
fn ellipse_distance(r: RectF, p: PointF) -> f32 {
    let (a, b) = (r.w / 2.0, r.h / 2.0);
    if a <= 0.0 || b <= 0.0 {
        return f32::INFINITY;
    }
    let (dx, dy) = (p.x - (r.x + a), p.y - (r.y + b));
    let k = ((dx / a).powi(2) + (dy / b).powi(2)).sqrt();
    if k == 0.0 {
        return -a.min(b);
    }
    let grad = ((dx / (a * a)).powi(2) + (dy / (b * b)).powi(2)).sqrt() / k;
    (k - 1.0) / grad
}

/// Mezcla *source-over* de `color` con cobertura `coverage` (0..1) sobre un píxel.
pub(crate) fn blend(px: &mut [u8], format: PixelFormat, color: Color, coverage: f32) {
    let sa = f32::from(color.a) / 255.0 * coverage.clamp(0.0, 1.0);
    if sa <= 0.0 {
        return;
    }
    let src = [f32::from(color.r), f32::from(color.g), f32::from(color.b)];
    let to_u8 = |v: f32| (v + 0.5).clamp(0.0, 255.0) as u8;
    match format {
        PixelFormat::Rgb8 => {
            for (d, s) in px.iter_mut().zip(src) {
                *d = to_u8(f32::from(*d) + (s - f32::from(*d)) * sa);
            }
        }
        PixelFormat::Rgba8 => {
            let da = f32::from(px[3]) / 255.0;
            let oa = sa + da * (1.0 - sa);
            for (d, s) in px[..3].iter_mut().zip(src) {
                *d = to_u8((s * sa + f32::from(*d) * da * (1.0 - sa)) / oa);
            }
            px[3] = to_u8(oa * 255.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::StrokeStyle;

    fn canvas_buf(w: u32, h: u32, format: PixelFormat, v: u8) -> Vec<u8> {
        vec![v; expected_len(Size::new(w, h), format).unwrap()]
    }

    fn render(w: u32, h: u32, format: PixelFormat, bg: u8, cmds: &[DrawCommand]) -> Vec<u8> {
        let mut buf = canvas_buf(w, h, format, bg);
        let mut c = Canvas::new(Size::new(w, h), format, &mut buf).unwrap();
        draw(&mut c, cmds, PointF::default(), None).unwrap();
        buf
    }

    fn alpha_at(buf: &[u8], w: u32, x: u32, y: u32) -> u8 {
        buf[((y * w + x) * 4 + 3) as usize]
    }

    fn line(y: f32, width: f32) -> DrawCommand {
        DrawCommand::Stroke {
            points: vec![PointF::new(4.0, y), PointF::new(18.0, y)],
            width,
            color: Color::BLACK,
        }
    }

    #[test]
    fn stroke_core_is_opaque_and_edge_is_soft() {
        let buf = render(20, 20, PixelFormat::Rgba8, 0, &[line(10.0, 3.0)]);
        assert_eq!(alpha_at(&buf, 20, 10, 9), 255, "centro del trazo");
        assert_eq!(alpha_at(&buf, 20, 10, 10), 255);
        // La fila 11 tiene su centro a 1,5 px del eje (radio 1,5): media cobertura.
        assert!(
            (100..=160).contains(&alpha_at(&buf, 20, 10, 11)),
            "{}",
            alpha_at(&buf, 20, 10, 11)
        );
        assert_eq!(alpha_at(&buf, 20, 10, 14), 0, "fuera del trazo");
        assert_eq!(alpha_at(&buf, 20, 0, 10), 0, "antes del inicio");
    }

    #[test]
    fn overlapping_segments_do_not_darken() {
        // Un trazo que vuelve sobre sí mismo cubre igual que uno simple.
        let there_and_back = DrawCommand::Stroke {
            points: vec![
                PointF::new(2.0, 10.0),
                PointF::new(18.0, 10.0),
                PointF::new(2.0, 10.0),
            ],
            width: 3.0,
            color: Color::rgba(0, 0, 0, 128),
        };
        let simple = DrawCommand::Stroke {
            points: vec![PointF::new(2.0, 10.0), PointF::new(18.0, 10.0)],
            width: 3.0,
            color: Color::rgba(0, 0, 0, 128),
        };
        assert_eq!(
            render(20, 20, PixelFormat::Rgba8, 0, &[there_and_back]),
            render(20, 20, PixelFormat::Rgba8, 0, &[simple])
        );
    }

    #[test]
    fn single_point_is_a_disc() {
        let dot = DrawCommand::Stroke {
            points: vec![PointF::new(10.0, 10.0)],
            width: 6.0,
            color: Color::BLACK,
        };
        let buf = render(20, 20, PixelFormat::Rgba8, 0, &[dot]);
        assert_eq!(alpha_at(&buf, 20, 9, 9), 255);
        assert_eq!(alpha_at(&buf, 20, 15, 15), 0);
    }

    #[test]
    fn half_alpha_blends_over_rgb() {
        let rect = DrawCommand::Rect {
            rect: RectF::new(0.0, 0.0, 4.0, 4.0),
            stroke: None,
            fill: Some(Color::rgba(0, 0, 0, 128)),
        };
        let buf = render(4, 4, PixelFormat::Rgb8, 255, &[rect]);
        assert!(buf.iter().all(|&v| (126..=128).contains(&v)), "{:?}", &buf[..6]);
    }

    #[test]
    fn rgba_over_rgba_composes_alpha() {
        let mut px = [255, 0, 0, 128];
        blend(&mut px, PixelFormat::Rgba8, Color::rgba(0, 0, 255, 128), 1.0);
        // α = 0,5 + 0,5 × 0,5 = 0,75; mitad rojo y mitad azul ponderados.
        assert!((191..=192).contains(&px[3]), "{px:?}");
        assert!(px[2] > px[0], "{px:?}");
    }

    #[test]
    fn rect_fill_has_exact_edges_and_stroke_ring() {
        let rect = DrawCommand::Rect {
            rect: RectF::new(2.5, 2.0, 5.0, 5.0),
            stroke: None,
            fill: Some(Color::BLACK),
        };
        let buf = render(10, 10, PixelFormat::Rgba8, 0, &[rect]);
        assert_eq!(alpha_at(&buf, 10, 2, 4), 128, "medio píxel cubierto");
        assert_eq!(alpha_at(&buf, 10, 4, 4), 255);
        let ring = DrawCommand::Rect {
            rect: RectF::new(2.0, 2.0, 6.0, 6.0),
            stroke: Some(StrokeStyle {
                width: 2.0,
                color: Color::BLACK,
            }),
            fill: None,
        };
        let buf = render(10, 10, PixelFormat::Rgba8, 0, &[ring]);
        assert_eq!(alpha_at(&buf, 10, 1, 4), 255, "borde");
        assert_eq!(alpha_at(&buf, 10, 5, 5), 0, "interior vacío");
    }

    #[test]
    fn ellipse_fill_and_outline() {
        let circle = |stroke, fill| DrawCommand::Ellipse {
            rect: RectF::new(5.0, 5.0, 10.0, 10.0),
            stroke,
            fill,
        };
        let filled = render(20, 20, PixelFormat::Rgba8, 0, &[circle(None, Some(Color::BLACK))]);
        assert_eq!(alpha_at(&filled, 20, 10, 10), 255);
        assert_eq!(alpha_at(&filled, 20, 1, 1), 0);
        let edge = alpha_at(&filled, 20, 14, 10);
        assert!(edge > 0 && edge < 255, "borde suavizado: {edge}");
        let outline = render(
            20,
            20,
            PixelFormat::Rgba8,
            0,
            &[circle(
                Some(StrokeStyle {
                    width: 1.0,
                    color: Color::BLACK,
                }),
                None,
            )],
        );
        assert_eq!(alpha_at(&outline, 20, 10, 10), 0, "centro vacío");
        assert!(alpha_at(&outline, 20, 10, 5) > 100, "contorno arriba");
    }

    #[test]
    fn shapes_outside_canvas_do_not_panic() {
        let far = [
            DrawCommand::Stroke {
                points: vec![PointF::new(-500.0, -500.0), PointF::new(-400.0, 1e6)],
                width: 3.0,
                color: Color::BLACK,
            },
            DrawCommand::Ellipse {
                rect: RectF::new(1e7, 1e7, 5.0, 5.0),
                stroke: None,
                fill: Some(Color::BLACK),
            },
        ];
        let buf = render(16, 16, PixelFormat::Rgba8, 0, &far);
        assert!(buf.iter().all(|&v| v == 0));
    }

    #[test]
    fn origin_shifts_to_crop_coordinates() {
        // El mismo trazo en una imagen de 40×40 recortada desde (20, 0).
        let cmd = DrawCommand::Stroke {
            points: vec![PointF::new(24.0, 10.0), PointF::new(38.0, 10.0)],
            width: 3.0,
            color: Color::BLACK,
        };
        let mut buf = canvas_buf(20, 20, PixelFormat::Rgba8, 0);
        let mut c = Canvas::new(Size::new(20, 20), PixelFormat::Rgba8, &mut buf).unwrap();
        draw(&mut c, &[cmd], PointF::new(20.0, 0.0), None).unwrap();
        assert_eq!(buf, render(20, 20, PixelFormat::Rgba8, 0, &[line(10.0, 3.0)]));
    }

    #[test]
    fn same_result_with_one_or_many_threads() {
        let cmds: Vec<_> = (0..40)
            .map(|i| DrawCommand::Stroke {
                points: vec![
                    PointF::new(0.0, i as f32 * 7.0),
                    PointF::new(300.0, 290.0 - i as f32 * 5.0),
                ],
                width: 1.0 + (i % 5) as f32,
                color: Color::rgba(i as u8 * 6, 80, 200, 150),
            })
            .collect();
        let run = |threads| {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap();
            pool.install(|| render(300, 300, PixelFormat::Rgba8, 30, &cmds))
        };
        assert_eq!(run(1), run(4));
    }

    #[test]
    fn text_without_font_is_unsupported() {
        let t = DrawCommand::Text {
            origin: PointF::default(),
            size_px: 12.0,
            color: Color::BLACK,
            text: "a".into(),
        };
        let mut buf = canvas_buf(8, 8, PixelFormat::Rgb8, 0);
        let mut c = Canvas::new(Size::new(8, 8), PixelFormat::Rgb8, &mut buf).unwrap();
        assert!(matches!(
            draw(&mut c, &[t], PointF::default(), None),
            Err(CoreError::Unsupported(_))
        ));
    }

    #[test]
    fn canvas_rejects_wrong_len() {
        let mut buf = vec![0u8; 10];
        assert!(Canvas::new(Size::new(4, 4), PixelFormat::Rgb8, &mut buf).is_err());
    }
}
