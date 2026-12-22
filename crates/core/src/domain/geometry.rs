//! Geometría en coma flotante (píxeles de imagen base).

/// Punto en píxeles de imagen.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PointF {
    pub x: f32,
    pub y: f32,
}

impl PointF {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

/// Rectángulo en píxeles de imagen. Normalizado: `w >= 0` y `h >= 0`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// Rectángulo entre dos esquinas cualesquiera (normaliza el arrastre).
    pub fn from_points(a: PointF, b: PointF) -> Self {
        let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
        let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
        Self::new(x0, y0, x1 - x0, y1 - y0)
    }

    /// Caja mínima que contiene todos los puntos (`None` si no hay ninguno).
    pub fn bounding(points: &[PointF]) -> Option<Self> {
        let (first, rest) = points.split_first()?;
        let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.x, first.y);
        for p in rest {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            x1 = x1.max(p.x);
            y1 = y1.max(p.y);
        }
        Some(Self::new(x0, y0, x1 - x0, y1 - y0))
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn is_empty(&self) -> bool {
        !(self.w > 0.0 && self.h > 0.0)
    }

    pub fn is_finite(&self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.w.is_finite() && self.h.is_finite()
    }

    /// Agranda el rectángulo `d` píxeles por cada lado.
    pub fn inflate(self, d: f32) -> Self {
        Self::new(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d)
    }

    pub fn translated(self, dx: f32, dy: f32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.w, self.h)
    }

    /// Intersección con área (> 0). Bordes que solo se tocan no cuentan.
    pub fn intersects(&self, other: &RectF) -> bool {
        self.x < other.right() && other.x < self.right() && self.y < other.bottom() && other.y < self.bottom()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_points_normalizes() {
        let r = RectF::from_points(PointF::new(10.0, 8.0), PointF::new(2.0, 4.0));
        assert_eq!(r, RectF::new(2.0, 4.0, 8.0, 4.0));
    }

    #[test]
    fn bounding_of_points() {
        assert_eq!(RectF::bounding(&[]), None);
        let pts = [
            PointF::new(1.0, 5.0),
            PointF::new(-2.0, 3.0),
            PointF::new(4.0, 9.0),
        ];
        assert_eq!(RectF::bounding(&pts), Some(RectF::new(-2.0, 3.0, 6.0, 6.0)));
    }

    #[test]
    fn intersects_excludes_touching_edges() {
        let a = RectF::new(0.0, 0.0, 10.0, 10.0);
        assert!(a.intersects(&RectF::new(5.0, 5.0, 10.0, 10.0)));
        assert!(!a.intersects(&RectF::new(10.0, 0.0, 5.0, 5.0)));
        assert!(!a.intersects(&RectF::new(20.0, 20.0, 1.0, 1.0)));
    }
}
