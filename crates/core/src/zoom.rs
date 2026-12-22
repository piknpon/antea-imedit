//! Zoom y desplazamiento del lienzo: **máquina de estados pura** (sin E/S,
//! sin Qt). La UI traduce teclas/rueda/arrastre a [`ZoomCommand`] y pinta la
//! [`ZoomView`] resultante; toda la aritmética (escalones, anclaje, límites)
//! vive aquí. Las herramientas convierten coordenadas con
//! [`ZoomView::view_to_image`] / [`ZoomView::image_to_view`].
//!
//! Portado de antea-view (`antea-core/src/zoom.rs`).
//!
//! Unidades: la vista y los desplazamientos en **píxeles de dispositivo**; la
//! escala en píxeles de dispositivo por píxel del original (orientado).
//!
//! Invariantes (comprobadas en tests):
//! * `fit_scale <= scale <= MAX_SCALE` (o `scale == fit_scale` si la imagen ya
//!   no cabe ampliada: nunca por debajo de ajustar).
//! * En cada eje, si la imagen escalada cabe en la vista queda centrada; si no,
//!   cubre la vista entera (sin bordes vacíos al desplazar).
//! * Anclar un zoom en un punto deja bajo ese punto el mismo píxel del original
//!   (salvo que el límite de bordes lo impida).

use crate::domain::{PointF, Size};

/// Escalones de acercar/alejar (teclado). El ajuste se intercala en su sitio.
pub const ZOOM_STOPS: [f64; 13] = [
    0.25,
    1.0 / 3.0,
    0.5,
    2.0 / 3.0,
    1.0,
    1.5,
    2.0,
    3.0,
    4.0,
    6.0,
    8.0,
    12.0,
    16.0,
];
/// Escala máxima (1600 %).
pub const MAX_SCALE: f64 = 16.0;
/// Desplazamiento por pulsación (hjkl/flechas), en fracción de la vista.
pub const PAN_STEP: f64 = 0.1;
/// Desplazamiento por página (ctrl+d/u, AvPág/RePág), en fracción de la vista.
pub const PAN_PAGE: f64 = 0.9;
/// Desplazamiento por muesca de rueda (120 = 15°), en fracción de la vista.
pub const PAN_WHEEL: f64 = 0.1;
/// Factor de zoom por muesca de Ctrl+rueda.
pub const ZOOM_WHEEL_BASE: f64 = 1.25;

/// Parte visible de la imagen: `target` en px de dispositivo de la vista
/// (recortado a ella) y `source` como fracción `0..1` del original. Es la
/// **única** geometría del foco: la UI la usa para pintar (en AJUSTAR también)
/// y para los indicadores de posición.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub target: [f64; 4],
    pub source: [f64; 4],
}
/// Tolerancia relativa para comparar escalas.
const EPS: f64 = 1e-6;

/// Punto de la vista (px de dispositivo); `None` = centro de la vista.
pub type ZoomAnchor = Option<(f64, f64)>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ZoomCommand {
    /// Imagen nueva (tamaño del original orientado): vuelve a ajustar.
    SetImage(Size),
    /// Tamaño de la vista en px de dispositivo. Conserva el punto central.
    SetViewport(Size),
    /// Siguiente escalón.
    ZoomIn(ZoomAnchor),
    /// Escalón anterior (al llegar al ajuste, ajusta).
    ZoomOut(ZoomAnchor),
    /// Multiplica la escala (rueda, pinza), acotada a `[ajuste, MAX_SCALE]`.
    ZoomBy { factor: f64, anchor: ZoomAnchor },
    /// Ajustar a la vista (sin ampliar sobre 1:1).
    Fit,
    /// Un píxel del original por píxel de dispositivo.
    OneToOne(ZoomAnchor),
    /// Ajustar ↔ 1:1 (doble clic). Si la imagen cabe a 1:1, no hace nada.
    ToggleFit(ZoomAnchor),
    /// Desplaza la imagen (arrastre: el contenido sigue al cursor).
    Pan { dx: f64, dy: f64 },
    /// Mueve la ventana de visión una fracción de la vista (teclas, rueda):
    /// `fx > 0` = ver más a la derecha (el contenido va a la izquierda).
    PanFraction { fx: f64, fy: f64 },
}

/// Qué pintar: la imagen escalada por `scale` con su esquina superior
/// izquierda en `(x, y)` de la vista (puede ser negativa al desplazar).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZoomView {
    pub scale: f64,
    pub x: f64,
    pub y: f64,
    /// Escala de ajuste para esta imagen y vista.
    pub fit_scale: f64,
    /// Modo ajustar (sigue a la vista al redimensionar).
    pub fitted: bool,
}

impl ZoomView {
    /// ¿Hace falta la imagen a resolución completa? (ampliada por encima del
    /// ajuste: la versión ajustada se vería borrosa).
    pub fn needs_full_resolution(&self) -> bool {
        self.scale > self.fit_scale * (1.0 + EPS)
    }

    /// Porcentaje redondeado (p. ej. 200).
    pub fn percent(&self) -> u32 {
        (self.scale * 100.0).round().clamp(0.0, f64::from(u32::MAX)) as u32
    }

    /// Punto de la vista (px de dispositivo) → píxeles de imagen base. Puede
    /// caer fuera de la imagen (un arrastre que se sale); el recorte lo acota.
    pub fn view_to_image(&self, vx: f64, vy: f64) -> PointF {
        PointF::new(
            ((vx - self.x) / self.scale) as f32,
            ((vy - self.y) / self.scale) as f32,
        )
    }

    /// Píxeles de imagen base → punto de la vista (px de dispositivo), para el overlay.
    pub fn image_to_view(&self, p: PointF) -> (f64, f64) {
        (
            f64::from(p.x) * self.scale + self.x,
            f64::from(p.y) * self.scale + self.y,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Zoom {
    image: Option<Size>,
    viewport: Option<Size>,
    /// `None` = ajustar.
    scale: Option<f64>,
    x: f64,
    y: f64,
}

impl Zoom {
    pub fn new() -> Self {
        Self::default()
    }

    /// Tamaño del original fijado con `SetImage` (para no reiniciar el zoom
    /// si llega otra vez la misma imagen, p. ej. al recargar).
    pub fn image(&self) -> Option<Size> {
        self.image
    }

    /// Estado actual; `None` mientras falte la imagen o la vista.
    pub fn view(&self) -> Option<ZoomView> {
        let (img, vp) = self.sizes()?;
        let fit = fit_scale(img, vp);
        Some(ZoomView {
            scale: self.scale.unwrap_or(fit),
            x: self.x,
            y: self.y,
            fit_scale: fit,
            fitted: self.scale.is_none(),
        })
    }

    /// ¿Hay algo que desplazar? (la imagen escalada no cabe en algún eje).
    /// La UI lo usa para decidir si hjkl/arrastre desplazan o pasan de imagen.
    pub fn pannable(&self) -> bool {
        let (x, y) = self.overflow();
        x || y
    }

    /// Desborde por eje `(horizontal, vertical)`: la imagen escalada no cabe.
    /// No coincide con «ampliada»: una imagen pequeña a 150 % puede caber.
    pub fn overflow(&self) -> (bool, bool) {
        let (Some((img, vp)), Some(s)) = (self.sizes(), self.scale) else {
            return (false, false);
        };
        (
            f64::from(img.width) * s > f64::from(vp.width) + EPS,
            f64::from(img.height) * s > f64::from(vp.height) + EPS,
        )
    }

    /// Parte visible de la imagen, normalizada a `0..1`: `[x, y, ancho, alto]`
    /// (para indicadores de posición). `None` mientras falte imagen o vista.
    pub fn visible_region(&self) -> Option<[f64; 4]> {
        self.placement().map(|p| p.source)
    }

    /// Geometría de lo que se ve (ver [`Placement`]). `None` mientras falte
    /// imagen o vista.
    pub fn placement(&self) -> Option<Placement> {
        let (img, vp) = self.sizes()?;
        let v = self.view()?;
        // Un eje: [inicio, largo] en la vista y fracción visible del original.
        let axis = |pos: f64, len: f64, view: f64| {
            let content = len * v.scale;
            let a = pos.max(0.0);
            let b = (pos + content).min(view).max(a);
            ((a, b - a), ((a - pos) / content, (b - a) / content))
        };
        let ((tx, tw), (sx, sw)) = axis(v.x, f64::from(img.width), f64::from(vp.width));
        let ((ty, th), (sy, sh)) = axis(v.y, f64::from(img.height), f64::from(vp.height));
        Some(Placement {
            target: [tx, ty, tw, th],
            source: [sx, sy, sw, sh],
        })
    }

    /// Aplica `cmd`; devuelve `true` si cambió lo que hay que pintar.
    pub fn apply(&mut self, cmd: ZoomCommand) -> bool {
        let before = self.view();
        match cmd {
            ZoomCommand::SetImage(size) => {
                self.image = (!size.is_empty()).then_some(size);
                self.scale = None;
            }
            ZoomCommand::SetViewport(size) => {
                let new = (!size.is_empty()).then_some(size);
                // Conserva el píxel del original que había en el centro.
                if let (Some(old), Some(new), Some(s)) = (self.viewport, new, self.scale) {
                    let (cx, cy) = (
                        (f64::from(old.width) / 2.0 - self.x) / s,
                        (f64::from(old.height) / 2.0 - self.y) / s,
                    );
                    self.x = f64::from(new.width) / 2.0 - cx * s;
                    self.y = f64::from(new.height) / 2.0 - cy * s;
                }
                self.viewport = new;
            }
            ZoomCommand::ZoomIn(anchor) => {
                if let Some(v) = before {
                    let next = ZOOM_STOPS
                        .iter()
                        .copied()
                        .find(|s| *s > v.scale * (1.0 + EPS))
                        .unwrap_or(MAX_SCALE);
                    self.zoom_to(next, anchor);
                }
            }
            ZoomCommand::ZoomOut(anchor) => {
                if let Some(v) = before {
                    let prev = ZOOM_STOPS
                        .iter()
                        .rev()
                        .copied()
                        .find(|s| *s < v.scale * (1.0 - EPS))
                        .unwrap_or(0.0);
                    self.zoom_to(prev, anchor);
                }
            }
            ZoomCommand::ZoomBy { factor, anchor } => {
                if let Some(v) = before
                    && factor.is_finite()
                    && factor > 0.0
                {
                    self.zoom_to(v.scale * factor, anchor);
                }
            }
            ZoomCommand::Fit => self.scale = None,
            ZoomCommand::OneToOne(anchor) => self.zoom_to(1.0, anchor),
            ZoomCommand::ToggleFit(anchor) => {
                if let Some(v) = before {
                    if v.fitted && v.fit_scale < 1.0 - EPS {
                        self.zoom_to(1.0, anchor);
                    } else {
                        self.scale = None;
                    }
                }
            }
            ZoomCommand::PanFraction { fx, fy } => {
                if let (Some(vp), Some(_)) = (self.viewport, self.scale)
                    && fx.is_finite()
                    && fy.is_finite()
                {
                    self.x -= fx * f64::from(vp.width);
                    self.y -= fy * f64::from(vp.height);
                }
            }
            ZoomCommand::Pan { dx, dy } => {
                if self.scale.is_some() && dx.is_finite() && dy.is_finite() {
                    self.x += dx;
                    self.y += dy;
                }
            }
        }
        self.normalize();
        self.view() != before
    }

    fn sizes(&self) -> Option<(Size, Size)> {
        Some((self.image?, self.viewport?))
    }

    /// Cambia la escala manteniendo fijo el píxel del original bajo `anchor`.
    fn zoom_to(&mut self, target: f64, anchor: ZoomAnchor) {
        let Some((img, vp)) = self.sizes() else { return };
        let fit = fit_scale(img, vp);
        let current = self.scale.unwrap_or(fit);
        if self.scale.is_none() {
            // Partimos del ajuste: posición centrada.
            (self.x, self.y) = centered(img, vp, fit);
        }
        let target = target.min(MAX_SCALE);
        if target <= fit * (1.0 + EPS) {
            self.scale = None;
            return;
        }
        let (ax, ay) = anchor
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .unwrap_or((f64::from(vp.width) / 2.0, f64::from(vp.height) / 2.0));
        let k = target / current;
        self.x = ax - (ax - self.x) * k;
        self.y = ay - (ay - self.y) * k;
        self.scale = Some(target);
    }

    /// Ajuste centrado o, con escala libre, posición acotada a los bordes.
    fn normalize(&mut self) {
        let Some((img, vp)) = self.sizes() else { return };
        let fit = fit_scale(img, vp);
        match self.scale {
            Some(s) if s > fit * (1.0 + EPS) => {
                self.x = clamp_axis(self.x, f64::from(img.width) * s, f64::from(vp.width));
                self.y = clamp_axis(self.y, f64::from(img.height) * s, f64::from(vp.height));
            }
            // La vista creció y el ajuste supera la escala libre: ajustar.
            _ => {
                self.scale = None;
                (self.x, self.y) = centered(img, vp, fit);
            }
        }
    }
}

/// Escala que hace caber la imagen en la vista, sin ampliar sobre 1:1.
pub fn fit_scale(img: Size, vp: Size) -> f64 {
    if img.is_empty() || vp.is_empty() {
        return 1.0;
    }
    let sx = f64::from(vp.width) / f64::from(img.width);
    let sy = f64::from(vp.height) / f64::from(img.height);
    sx.min(sy).min(1.0)
}

fn centered(img: Size, vp: Size, s: f64) -> (f64, f64) {
    (
        (f64::from(vp.width) - f64::from(img.width) * s) / 2.0,
        (f64::from(vp.height) - f64::from(img.height) * s) / 2.0,
    )
}

/// Un eje: centrado si cabe; si no, la imagen cubre la vista entera.
fn clamp_axis(pos: f64, content: f64, view: f64) -> f64 {
    if content <= view {
        (view - content) / 2.0
    } else {
        pos.clamp(view - content, 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn z(img: (u32, u32), vp: (u32, u32)) -> Zoom {
        let mut z = Zoom::new();
        z.apply(ZoomCommand::SetViewport(Size::new(vp.0, vp.1)));
        z.apply(ZoomCommand::SetImage(Size::new(img.0, img.1)));
        z
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    /// Píxel del original bajo el punto `p` de la vista.
    fn image_point(v: ZoomView, p: (f64, f64)) -> (f64, f64) {
        ((p.0 - v.x) / v.scale, (p.1 - v.y) / v.scale)
    }

    fn assert_invariants(z: &Zoom) {
        let (Some(img), Some(vp)) = (z.image, z.viewport) else {
            return;
        };
        let v = z.view().unwrap();
        // La geometría queda dentro de la vista y del original, y es coherente
        // (largo en pantalla = fracción visible × tamaño escalado).
        let p = z.placement().unwrap();
        for i in 0..2 {
            let (view, len) = if i == 0 {
                (f64::from(vp.width), f64::from(img.width))
            } else {
                (f64::from(vp.height), f64::from(img.height))
            };
            let (t0, tl, s0, sl) = (p.target[i], p.target[i + 2], p.source[i], p.source[i + 2]);
            assert!(t0 >= -1e-9 && t0 + tl <= view + 1e-6, "target fuera: {p:?}");
            assert!(s0 >= -1e-9 && s0 + sl <= 1.0 + 1e-9, "source fuera: {p:?}");
            assert!((tl - sl * len * v.scale).abs() < 1e-6, "incoherente: {p:?}");
        }
        assert!(v.scale >= v.fit_scale * (1.0 - EPS) && v.scale <= MAX_SCALE * (1.0 + EPS));
        for (pos, len, view) in [
            (v.x, f64::from(img.width) * v.scale, f64::from(vp.width)),
            (v.y, f64::from(img.height) * v.scale, f64::from(vp.height)),
        ] {
            if len <= view + 1e-9 {
                assert!(close(pos, (view - len) / 2.0), "no centrada: {pos} {len} {view}");
            } else {
                assert!(
                    pos <= 1e-9 && pos + len >= view - 1e-9,
                    "borde vacío: {pos} {len} {view}"
                );
            }
        }
    }

    #[test]
    fn starts_fitted_and_centered() {
        let z = z((4000, 3000), (1000, 1000));
        let v = z.view().unwrap();
        assert!(v.fitted && close(v.scale, 0.25) && close(v.fit_scale, 0.25));
        assert!(close(v.x, 0.0) && close(v.y, 125.0));
        assert!(!v.needs_full_resolution());
        assert_eq!(v.percent(), 25);
    }

    #[test]
    fn small_image_fits_at_one_to_one_and_cannot_zoom_out() {
        let mut z = z((200, 100), (1000, 1000));
        assert!(close(z.view().unwrap().scale, 1.0));
        assert!(!z.apply(ZoomCommand::ZoomOut(None)));
        assert!(z.apply(ZoomCommand::ZoomIn(None)));
        assert!(close(z.view().unwrap().scale, 1.5));
        // Doble clic: ya cabe a 1:1 → vuelve a ajustar.
        z.apply(ZoomCommand::ToggleFit(None));
        assert!(z.view().unwrap().fitted);
    }

    #[test]
    fn stops_up_and_back_to_fit() {
        let mut z = z((4000, 3000), (1000, 1000)); // ajuste 0,25
        let mut seen = vec![];
        while z.apply(ZoomCommand::ZoomIn(None)) {
            seen.push(z.view().unwrap().percent());
        }
        assert_eq!(seen, [33, 50, 67, 100, 150, 200, 300, 400, 600, 800, 1200, 1600]);
        while z.apply(ZoomCommand::ZoomOut(None)) {}
        assert!(z.view().unwrap().fitted);
    }

    #[test]
    fn fit_between_stops_is_respected() {
        let mut z = z((4000, 3000), (1200, 1200)); // ajuste 0,3
        z.apply(ZoomCommand::ZoomIn(None));
        assert_eq!(z.view().unwrap().percent(), 33);
        z.apply(ZoomCommand::ZoomOut(None));
        assert!(z.view().unwrap().fitted); // 25 % quedaría por debajo del ajuste
    }

    #[test]
    fn anchored_zoom_keeps_point_under_cursor() {
        let mut z = z((4000, 3000), (1000, 1000));
        let p = (700.0, 400.0);
        let before = image_point(z.view().unwrap(), p);
        z.apply(ZoomCommand::ZoomBy {
            factor: 2.0,
            anchor: Some(p),
        });
        let after = image_point(z.view().unwrap(), p);
        assert!(close(before.0, after.0) && close(before.1, after.1));
        assert!(z.view().unwrap().needs_full_resolution());
    }

    #[test]
    fn pan_is_clamped_to_edges() {
        let mut z = z((4000, 3000), (1000, 1000));
        z.apply(ZoomCommand::OneToOne(None));
        z.apply(ZoomCommand::Pan { dx: 1e6, dy: 1e6 });
        let v = z.view().unwrap();
        assert!(close(v.x, 0.0) && close(v.y, 0.0));
        z.apply(ZoomCommand::Pan { dx: -1e9, dy: -1e9 });
        let v = z.view().unwrap();
        assert!(close(v.x, -3000.0) && close(v.y, -2000.0));
        assert_invariants(&z);
        assert!(z.pannable());
        // Abajo a la derecha del todo: se ve el último cuarto × tercio.
        let r = z.visible_region().unwrap();
        assert!(close(r[0], 0.75) && close(r[1], 2.0 / 3.0) && close(r[2], 0.25) && close(r[3], 1.0 / 3.0));
        z.apply(ZoomCommand::Fit);
        assert!(!z.pannable());
        assert_eq!(z.visible_region(), Some([0.0, 0.0, 1.0, 1.0]));
    }

    #[test]
    fn overflow_is_per_axis_and_not_the_same_as_zoomed() {
        // Panorámica 400×100 en 1000×1000: a 200 % (800×200) sigue cabiendo.
        let mut z = z((400, 100), (1000, 1000));
        z.apply(ZoomCommand::ZoomBy {
            factor: 2.0,
            anchor: None,
        });
        assert!(!z.view().unwrap().fitted);
        assert_eq!(z.overflow(), (false, false));
        // A 400 %: 1600×400 → desborda en horizontal.
        z.apply(ZoomCommand::ZoomBy {
            factor: 2.0,
            anchor: None,
        });
        assert_eq!(z.overflow(), (true, false));
    }

    #[test]
    fn placement_fit_and_zoomed() {
        let mut z = z((4000, 3000), (1000, 1000));
        // AJUSTAR: 1000×750 centrada, se ve todo el original.
        let p = z.placement().unwrap();
        assert_eq!(p.target, [0.0, 125.0, 1000.0, 750.0]);
        assert_eq!(p.source, [0.0, 0.0, 1.0, 1.0]);
        // 100 % desplazada a (−500, −200): ventana de 1000×1000 del original.
        z.apply(ZoomCommand::OneToOne(None));
        z.apply(ZoomCommand::Pan { dx: 1e9, dy: 1e9 });
        z.apply(ZoomCommand::Pan {
            dx: -500.0,
            dy: -200.0,
        });
        let p = z.placement().unwrap();
        assert_eq!(p.target, [0.0, 0.0, 1000.0, 1000.0]);
        assert!(close(p.source[0], 500.0 / 4000.0) && close(p.source[1], 200.0 / 3000.0));
        assert!(close(p.source[2], 0.25) && close(p.source[3], 1000.0 / 3000.0));
    }

    #[test]
    fn pan_fraction_moves_the_view_window() {
        let mut z = z((4000, 3000), (1000, 1000));
        z.apply(ZoomCommand::OneToOne(None));
        let before = image_point(z.view().unwrap(), (500.0, 500.0));
        z.apply(ZoomCommand::PanFraction {
            fx: PAN_STEP,
            fy: -PAN_STEP,
        });
        let after = image_point(z.view().unwrap(), (500.0, 500.0));
        // Ver más a la derecha y más arriba: 100 px de la vista a 100 %.
        assert!(close(after.0 - before.0, 100.0) && close(after.1 - before.1, -100.0));
        z.apply(ZoomCommand::Fit);
        assert!(!z.apply(ZoomCommand::PanFraction { fx: 1.0, fy: 1.0 }));
    }

    #[test]
    fn pan_does_nothing_when_fitted() {
        let mut z = z((4000, 3000), (1000, 1000));
        assert!(!z.apply(ZoomCommand::Pan { dx: 50.0, dy: 50.0 }));
    }

    #[test]
    fn new_image_resets_to_fit() {
        let mut z = z((4000, 3000), (1000, 1000));
        z.apply(ZoomCommand::OneToOne(None));
        z.apply(ZoomCommand::SetImage(Size::new(1600, 900)));
        assert!(z.view().unwrap().fitted);
    }

    #[test]
    fn resize_keeps_center_and_snaps_to_fit_when_larger() {
        let mut z = z((4000, 3000), (1000, 1000));
        z.apply(ZoomCommand::OneToOne(Some((100.0, 100.0))));
        let c = image_point(z.view().unwrap(), (500.0, 500.0));
        z.apply(ZoomCommand::SetViewport(Size::new(1200, 800)));
        let c2 = image_point(z.view().unwrap(), (600.0, 400.0));
        assert!(close(c.0, c2.0) && close(c.1, c2.1));
        assert_invariants(&z);
        // Ventana enorme: el ajuste (1:1) alcanza la escala libre → ajustar.
        z.apply(ZoomCommand::SetViewport(Size::new(8000, 8000)));
        assert!(z.view().unwrap().fitted);
    }

    #[test]
    fn degenerate_inputs_are_ignored() {
        let mut z = Zoom::new();
        assert!(z.view().is_none());
        assert!(!z.apply(ZoomCommand::ZoomIn(None)));
        z.apply(ZoomCommand::SetViewport(Size::new(0, 100)));
        z.apply(ZoomCommand::SetImage(Size::new(100, 100)));
        assert!(z.view().is_none());
        let mut z = super::tests::z((100, 100), (100, 100));
        for f in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(!z.apply(ZoomCommand::ZoomBy {
                factor: f,
                anchor: None
            }));
        }
        assert!(!z.apply(ZoomCommand::Pan {
            dx: f64::NAN,
            dy: 1.0
        }));
        // Anclas no finitas caen al centro: nunca envenenan x/y con NaN.
        let mut z = super::tests::z((4000, 3000), (1000, 1000));
        for anchor in [
            Some((f64::NAN, 0.0)),
            Some((0.0, f64::INFINITY)),
            Some((f64::NEG_INFINITY, f64::NAN)),
        ] {
            z.apply(ZoomCommand::ZoomIn(anchor));
            assert_invariants(&z);
            z.apply(ZoomCommand::OneToOne(anchor));
            assert_invariants(&z);
            z.apply(ZoomCommand::Fit);
        }
    }

    #[test]
    fn view_image_roundtrip_with_zoom_and_pan() {
        let mut z = z((4000, 3000), (1000, 800));
        z.apply(ZoomCommand::ZoomBy {
            factor: 3.0,
            anchor: Some((300.0, 200.0)),
        });
        z.apply(ZoomCommand::Pan { dx: -120.0, dy: 75.0 });
        let v = z.view().unwrap();
        for p in [(0.0, 0.0), (123.5, 456.25), (999.0, 799.0)] {
            let img = v.view_to_image(p.0, p.1);
            let back = v.image_to_view(img);
            assert!(
                (back.0 - p.0).abs() < 1e-3 && (back.1 - p.1).abs() < 1e-3,
                "{p:?} → {back:?}"
            );
        }
        // En AJUSTAR, la esquina de la imagen cae en el borde de la vista ocupada.
        z.apply(ZoomCommand::Fit);
        let v = z.view().unwrap();
        let corner = v.view_to_image(v.x, v.y);
        assert!(corner.x.abs() < 1e-3 && corner.y.abs() < 1e-3);
    }

    #[test]
    fn random_sequences_hold_invariants() {
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut z = z((3000, 2000), (900, 700));
        for _ in 0..2000 {
            let p = Some(((rnd() % 900) as f64, (rnd() % 700) as f64));
            let cmd = match rnd() % 10 {
                0 => ZoomCommand::ZoomIn(p),
                1 => ZoomCommand::ZoomOut(p),
                2 => ZoomCommand::ZoomBy {
                    factor: 0.5 + (rnd() % 100) as f64 / 50.0,
                    anchor: p,
                },
                3 => ZoomCommand::Pan {
                    dx: (rnd() % 400) as f64 - 200.0,
                    dy: (rnd() % 400) as f64 - 200.0,
                },
                4 => ZoomCommand::OneToOne(p),
                5 => ZoomCommand::ToggleFit(p),
                6 => ZoomCommand::SetViewport(Size::new(
                    200 + (rnd() % 1500) as u32,
                    200 + (rnd() % 1000) as u32,
                )),
                7 => ZoomCommand::Fit,
                8 => ZoomCommand::PanFraction {
                    fx: (rnd() % 21) as f64 / 10.0 - 1.0,
                    fy: (rnd() % 21) as f64 / 10.0 - 1.0,
                },
                _ => ZoomCommand::SetImage(Size::new(1 + (rnd() % 6000) as u32, 1 + (rnd() % 6000) as u32)),
            };
            z.apply(cmd);
            assert_invariants(&z);
        }
    }
}
