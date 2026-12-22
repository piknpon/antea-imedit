//! Recorte como valor puro, siempre válido respecto a la imagen base.

use super::Size;
use crate::error::{CoreError, Result};

/// Rectángulo de recorte en píxeles enteros de la imagen base.
///
/// Los constructores públicos garantizan `w >= 1`, `h >= 1` y que el rectángulo
/// cabe dentro de los límites que se les pasan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CropRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Punto que se mantiene fijo al imponer una relación de aspecto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Anchor {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    #[default]
    Center,
}

impl CropRect {
    /// Recorte que cubre toda la imagen.
    pub const fn full(size: Size) -> Self {
        Self {
            x: 0,
            y: 0,
            w: size.width,
            h: size.height,
        }
    }

    /// Recorte a partir de dos esquinas de un arrastre (en cualquier dirección,
    /// también fuera de la imagen), acotado a `bounds`.
    pub fn from_corners(a: (i64, i64), b: (i64, i64), bounds: Size) -> Result<Self> {
        let clamp_x = |v: i64| v.clamp(0, i64::from(bounds.width));
        let clamp_y = |v: i64| v.clamp(0, i64::from(bounds.height));
        let (x0, x1) = (clamp_x(a.0.min(b.0)), clamp_x(a.0.max(b.0)));
        let (y0, y1) = (clamp_y(a.1.min(b.1)), clamp_y(a.1.max(b.1)));
        // Tras acotar a [0, u32::MAX] las conversiones no pueden fallar.
        let rect = Self {
            x: x0 as u32,
            y: y0 as u32,
            w: (x1 - x0) as u32,
            h: (y1 - y0) as u32,
        };
        rect.ensure_not_empty()
    }

    /// Acota el recorte a la imagen. Error si queda vacío (0 px de ancho o alto).
    pub fn clamp_to(self, bounds: Size) -> Result<Self> {
        let x = self.x.min(bounds.width);
        let y = self.y.min(bounds.height);
        let w = self.w.min(bounds.width - x);
        let h = self.h.min(bounds.height - y);
        Self { x, y, w, h }.ensure_not_empty()
    }

    /// Ajusta el recorte a la relación `num:den` **encogiendo** un lado, de modo
    /// que el resultado cabe dentro del recorte actual (y por tanto de la imagen).
    /// `anchor` es el punto que no se mueve.
    pub fn with_aspect(self, num: u32, den: u32, anchor: Anchor) -> Result<Self> {
        if num == 0 || den == 0 {
            return Err(CoreError::InvalidArgument(format!(
                "relación de aspecto {num}:{den}"
            )));
        }
        let (w, h) = (u64::from(self.w), u64::from(self.h));
        let (num, den) = (u64::from(num), u64::from(den));
        // Demasiado ancho si w/h > num/den.
        let (nw, nh) = if w * den > h * num {
            (((h * num + den / 2) / den).clamp(1, w), h)
        } else {
            (w, ((w * den + num / 2) / num).clamp(1, h))
        };
        // nw <= w y nh <= h, que vienen de u32.
        let (nw, nh) = (nw as u32, nh as u32);
        let (dx, dy) = (self.w - nw, self.h - nh);
        let (x, y) = match anchor {
            Anchor::TopLeft => (self.x, self.y),
            Anchor::TopRight => (self.x + dx, self.y),
            Anchor::BottomLeft => (self.x, self.y + dy),
            Anchor::BottomRight => (self.x + dx, self.y + dy),
            Anchor::Center => (self.x + dx / 2, self.y + dy / 2),
        };
        Self { x, y, w: nw, h: nh }.ensure_not_empty()
    }

    /// `true` si el recorte cubre toda la imagen (equivale a «sin recorte»).
    pub fn is_full(&self, size: Size) -> bool {
        *self == Self::full(size)
    }

    pub const fn size(&self) -> Size {
        Size::new(self.w, self.h)
    }

    /// `true` si cabe entero dentro de `bounds`.
    pub fn fits_in(&self, bounds: Size) -> bool {
        u64::from(self.x) + u64::from(self.w) <= u64::from(bounds.width)
            && u64::from(self.y) + u64::from(self.h) <= u64::from(bounds.height)
    }

    fn ensure_not_empty(self) -> Result<Self> {
        if self.w == 0 || self.h == 0 {
            Err(CoreError::InvalidCrop(format!(
                "{}×{} en ({}, {}) queda vacío",
                self.w, self.h, self.x, self.y
            )))
        } else {
            Ok(self)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMG: Size = Size::new(400, 300);

    fn rect(x: u32, y: u32, w: u32, h: u32) -> CropRect {
        CropRect { x, y, w, h }
    }

    #[test]
    fn inverted_drag_is_normalized() {
        let r = CropRect::from_corners((300, 250), (100, 50), IMG).unwrap();
        assert_eq!(r, rect(100, 50, 200, 200));
    }

    #[test]
    fn drag_outside_is_clamped() {
        let r = CropRect::from_corners((-50, -20), (1000, 120), IMG).unwrap();
        assert_eq!(r, rect(0, 0, 400, 120));
        assert!(r.fits_in(IMG));
    }

    #[test]
    fn zero_px_crop_is_rejected() {
        let err = CropRect::from_corners((10, 10), (10, 200), IMG).unwrap_err();
        assert!(matches!(err, CoreError::InvalidCrop(_)));
        // Arrastre completamente fuera de la imagen.
        assert!(CropRect::from_corners((500, 0), (600, 100), IMG).is_err());
    }

    #[test]
    fn clamp_to_overflowing_rect() {
        assert_eq!(
            rect(350, 250, 100, 100).clamp_to(IMG).unwrap(),
            rect(350, 250, 50, 50)
        );
        assert_eq!(
            rect(0, 0, u32::MAX, u32::MAX).clamp_to(IMG).unwrap(),
            CropRect::full(IMG)
        );
        assert!(rect(400, 0, 10, 10).clamp_to(IMG).is_err());
        assert!(rect(0, 0, 0, 10).clamp_to(IMG).is_err());
    }

    #[test]
    fn aspect_16_9_on_portrait_image() {
        let portrait = Size::new(1080, 1920);
        let r = CropRect::full(portrait)
            .with_aspect(16, 9, Anchor::Center)
            .unwrap();
        // El ancho se mantiene y el alto encoge: 1080 × 9/16 = 607,5 → 608.
        assert_eq!((r.w, r.h), (1080, 608));
        assert_eq!(r.x, 0);
        assert_eq!(r.y, (1920 - 608) / 2);
        assert!(r.fits_in(portrait));
    }

    #[test]
    fn aspect_square_with_anchors() {
        let base = rect(10, 20, 200, 100);
        assert_eq!(
            base.with_aspect(1, 1, Anchor::TopLeft).unwrap(),
            rect(10, 20, 100, 100)
        );
        assert_eq!(
            base.with_aspect(1, 1, Anchor::TopRight).unwrap(),
            rect(110, 20, 100, 100)
        );
        assert_eq!(
            base.with_aspect(1, 1, Anchor::BottomRight).unwrap(),
            rect(110, 20, 100, 100)
        );
        assert_eq!(
            base.with_aspect(1, 1, Anchor::Center).unwrap(),
            rect(60, 20, 100, 100)
        );
    }

    #[test]
    fn aspect_never_grows_and_min_one() {
        let thin = rect(0, 0, 1000, 1);
        let r = thin.with_aspect(1, 1000, Anchor::TopLeft).unwrap();
        assert_eq!((r.w, r.h), (1, 1));
        assert!(thin.with_aspect(0, 1, Anchor::Center).is_err());
    }

    #[test]
    fn is_full() {
        assert!(CropRect::full(IMG).is_full(IMG));
        assert!(!rect(0, 0, 399, 300).is_full(IMG));
    }
}
