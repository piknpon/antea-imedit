//! Anotaciones como comandos vectoriales ligeros.
//!
//! Un `DrawCommand` ocupa bytes o kilobytes, nunca un bitmap: la UI los pinta
//! como overlay declarativo y el núcleo solo los rasteriza al exportar.
//! Todas las coordenadas van en **píxeles de imagen base** (antes del recorte).

use std::fmt;

use crate::domain::{PointF, RectF};
use crate::error::{CoreError, Result};

/// Color RGBA de 8 bits por canal, sin premultiplicar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const BLACK: Color = Color::rgb(0, 0, 0);
    pub const WHITE: Color = Color::rgb(255, 255, 255);

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::rgba(r, g, b, 255)
    }

    /// Lee `#RRGGBB` o `#RRGGBBAA` (el `#` es opcional; mayúsculas o minúsculas).
    pub fn from_hex(s: &str) -> Result<Self> {
        let hex = s.strip_prefix('#').unwrap_or(s);
        let invalid = || CoreError::InvalidArgument(format!("color «{s}»: se espera #RRGGBB o #RRGGBBAA"));
        if !(hex.len() == 6 || hex.len() == 8) || !hex.is_ascii() {
            return Err(invalid());
        }
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| invalid());
        let a = if hex.len() == 8 { byte(6)? } else { 255 };
        Ok(Self::rgba(byte(0)?, byte(2)?, byte(4)?, a))
    }

    /// `#rrggbbaa` en minúsculas.
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// Contorno de una forma.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrokeStyle {
    pub width: f32,
    pub color: Color,
}

/// Avance aproximado de un carácter, en «em», para la caja de un texto sin fuente.
pub const TEXT_ADVANCE_EM: f32 = 0.6;
/// Alto aproximado de una línea, en «em».
pub const TEXT_LINE_HEIGHT_EM: f32 = 1.2;

/// Una anotación.
#[derive(Debug, Clone, PartialEq)]
pub enum DrawCommand {
    /// Trazo a mano alzada. Un solo punto es un «toque» (se pinta un disco).
    Stroke {
        points: Vec<PointF>,
        width: f32,
        color: Color,
    },
    Rect {
        rect: RectF,
        stroke: Option<StrokeStyle>,
        fill: Option<Color>,
    },
    /// Elipse inscrita en `rect`.
    Ellipse {
        rect: RectF,
        stroke: Option<StrokeStyle>,
        fill: Option<Color>,
    },
    /// Texto; `origin` es la esquina superior izquierda de la primera línea.
    Text {
        origin: PointF,
        size_px: f32,
        color: Color,
        text: String,
    },
}

impl DrawCommand {
    /// Caja que cubre todo lo que pinta el comando (incluida la mitad del grosor).
    ///
    /// Para `Text` es aproximada ([`TEXT_ADVANCE_EM`], [`TEXT_LINE_HEIGHT_EM`]);
    /// la exacta depende de la fuente y se calcula al rasterizar.
    pub fn bounds(&self) -> RectF {
        match self {
            Self::Stroke { points, width, .. } => RectF::bounding(points)
                .map(|r| r.inflate(width / 2.0))
                .unwrap_or_default(),
            Self::Rect { rect, stroke, .. } | Self::Ellipse { rect, stroke, .. } => {
                rect.inflate(stroke.map_or(0.0, |s| s.width / 2.0))
            }
            Self::Text {
                origin,
                size_px,
                text,
                ..
            } => {
                let (lines, longest) = text.split('\n').fold((0usize, 0usize), |(n, max), l| {
                    (n + 1, max.max(l.chars().count()))
                });
                RectF::new(
                    origin.x,
                    origin.y,
                    longest as f32 * size_px * TEXT_ADVANCE_EM,
                    lines as f32 * size_px * TEXT_LINE_HEIGHT_EM,
                )
            }
        }
    }

    /// ¿Pinta algo dentro de `area`? (Se usa para descartar lo que queda fuera del recorte.)
    pub fn intersects(&self, area: &RectF) -> bool {
        self.bounds().intersects(area)
    }

    /// Caja que seguro contiene lo pintado aunque no se conozca la fuente: para
    /// `Text`, la aproximada ampliada un em por cada lado (glifos anchos,
    /// cursivas, acentos); para el resto, [`DrawCommand::bounds`].
    pub fn conservative_bounds(&self) -> RectF {
        match self {
            Self::Text { size_px, .. } => self.bounds().inflate(*size_px),
            _ => self.bounds(),
        }
    }

    /// Desplaza el comando en su sitio (p. ej. para pasar a coordenadas del recorte).
    pub fn translate(&mut self, dx: f32, dy: f32) {
        let shift = |p: &mut PointF| {
            p.x += dx;
            p.y += dy;
        };
        match self {
            Self::Stroke { points, .. } => points.iter_mut().for_each(shift),
            Self::Rect { rect, .. } | Self::Ellipse { rect, .. } => *rect = rect.translated(dx, dy),
            Self::Text { origin, .. } => shift(origin),
        }
    }

    /// Copia desplazada (los comandos son datos vectoriales, no píxeles).
    pub fn translated(&self, dx: f32, dy: f32) -> Self {
        let mut cmd = self.clone();
        cmd.translate(dx, dy);
        cmd
    }

    /// Comprueba que el comando tiene sentido: coordenadas finitas, grosores y
    /// tamaños positivos, al menos un punto, una forma con contorno o relleno, y
    /// un texto no vacío. La usan los adaptadores con la entrada del usuario.
    pub fn validate(&self) -> Result<()> {
        let bad = |msg: &str| Err(CoreError::InvalidArgument(msg.to_owned()));
        let positive = |v: f32| v.is_finite() && v > 0.0;
        match self {
            Self::Stroke { points, width, .. } => {
                if points.is_empty() {
                    return bad("trazo sin puntos");
                }
                if !positive(*width) {
                    return bad("grosor del trazo no positivo");
                }
                if !points.iter().all(|p| p.is_finite()) {
                    return bad("trazo con coordenadas no finitas");
                }
            }
            Self::Rect { rect, stroke, fill } | Self::Ellipse { rect, stroke, fill } => {
                if !rect.is_finite() || rect.is_empty() {
                    return bad("forma vacía o con coordenadas no finitas");
                }
                if stroke.is_none() && fill.is_none() {
                    return bad("forma sin contorno ni relleno");
                }
                if stroke.is_some_and(|s| !positive(s.width)) {
                    return bad("grosor del contorno no positivo");
                }
            }
            Self::Text {
                origin,
                size_px,
                text,
                ..
            } => {
                if text.is_empty() {
                    return bad("texto vacío");
                }
                if !positive(*size_px) || !origin.is_finite() {
                    return bad("texto con tamaño o posición inválidos");
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(points: &[(f32, f32)], width: f32) -> DrawCommand {
        DrawCommand::Stroke {
            points: points.iter().map(|&(x, y)| PointF::new(x, y)).collect(),
            width,
            color: Color::BLACK,
        }
    }

    #[test]
    fn command_size_is_small() {
        // Kilobytes por anotación, nunca megabytes: el enum en sí cabe en 64 B.
        assert!(
            std::mem::size_of::<DrawCommand>() <= 64,
            "{}",
            std::mem::size_of::<DrawCommand>()
        );
    }

    #[test]
    fn hex_roundtrip() {
        assert_eq!(Color::from_hex("#FF8000").unwrap(), Color::rgb(255, 128, 0));
        assert_eq!(
            Color::from_hex("ff800080").unwrap(),
            Color::rgba(255, 128, 0, 128)
        );
        assert_eq!(Color::rgba(1, 2, 3, 4).to_hex(), "#01020304");
        assert!(Color::from_hex("#12345").is_err());
        assert!(Color::from_hex("#gg0000").is_err());
        assert!(Color::from_hex("#ñ00000").is_err());
    }

    #[test]
    fn stroke_bounds_include_half_width() {
        let s = stroke(&[(10.0, 10.0), (30.0, 20.0)], 4.0);
        assert_eq!(s.bounds(), RectF::new(8.0, 8.0, 24.0, 14.0));
        // Un solo punto: disco del diámetro del grosor.
        assert_eq!(
            stroke(&[(5.0, 5.0)], 2.0).bounds(),
            RectF::new(4.0, 4.0, 2.0, 2.0)
        );
    }

    #[test]
    fn shape_bounds() {
        let rect = RectF::new(0.0, 0.0, 10.0, 10.0);
        let filled = DrawCommand::Rect {
            rect,
            stroke: None,
            fill: Some(Color::WHITE),
        };
        assert_eq!(filled.bounds(), rect);
        let outlined = DrawCommand::Ellipse {
            rect,
            stroke: Some(StrokeStyle {
                width: 2.0,
                color: Color::BLACK,
            }),
            fill: None,
        };
        assert_eq!(outlined.bounds(), RectF::new(-1.0, -1.0, 12.0, 12.0));
    }

    #[test]
    fn text_bounds_are_approximate_by_lines() {
        let t = DrawCommand::Text {
            origin: PointF::new(1.0, 2.0),
            size_px: 10.0,
            color: Color::BLACK,
            text: "ab\nabcd".into(),
        };
        let b = t.bounds();
        assert_eq!((b.x, b.y), (1.0, 2.0));
        assert!((b.w - 4.0 * 10.0 * TEXT_ADVANCE_EM).abs() < 1e-4);
        assert!((b.h - 2.0 * 10.0 * TEXT_LINE_HEIGHT_EM).abs() < 1e-4);
    }

    #[test]
    fn translated_moves_everything() {
        let s = stroke(&[(10.0, 10.0), (20.0, 30.0)], 2.0);
        let moved = s.translated(-10.0, -5.0);
        assert_eq!(moved, stroke(&[(0.0, 5.0), (10.0, 25.0)], 2.0));
        assert_eq!(moved.bounds(), s.bounds().translated(-10.0, -5.0));
        let mut r = DrawCommand::Rect {
            rect: RectF::new(5.0, 5.0, 1.0, 1.0),
            stroke: None,
            fill: Some(Color::BLACK),
        };
        r.translate(1.0, 2.0);
        assert_eq!(r.bounds(), RectF::new(6.0, 7.0, 1.0, 1.0));
    }

    #[test]
    fn intersects_crop_area() {
        let crop = RectF::new(100.0, 100.0, 50.0, 50.0);
        assert!(!stroke(&[(0.0, 0.0), (50.0, 50.0)], 2.0).intersects(&crop));
        assert!(stroke(&[(0.0, 0.0), (120.0, 120.0)], 2.0).intersects(&crop));
    }

    #[test]
    fn validate_rejects_nonsense() {
        assert!(stroke(&[(0.0, 0.0)], 1.0).validate().is_ok());
        assert!(stroke(&[], 1.0).validate().is_err());
        assert!(stroke(&[(0.0, 0.0)], 0.0).validate().is_err());
        assert!(stroke(&[(f32::NAN, 0.0)], 1.0).validate().is_err());
        let naked = DrawCommand::Rect {
            rect: RectF::new(0.0, 0.0, 5.0, 5.0),
            stroke: None,
            fill: None,
        };
        assert!(naked.validate().is_err());
        let empty_text = DrawCommand::Text {
            origin: PointF::default(),
            size_px: 12.0,
            color: Color::BLACK,
            text: String::new(),
        };
        assert!(empty_text.validate().is_err());
    }
}
