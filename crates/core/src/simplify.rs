//! Simplificación de trazos a mano alzada (Ramer-Douglas-Peucker).
//!
//! El lápiz genera un punto por evento del ratón; antes de guardar el trazo en el
//! documento se reducen los puntos para que el historial y el overlay sigan siendo
//! ligeros. Se conservan siempre el primero y el último.

use crate::domain::PointF;

/// Tolerancia por defecto, en píxeles de imagen: menos de medio píxel de error
/// no se distingue al rasterizar.
pub const DEFAULT_EPSILON: f32 = 0.5;

/// Devuelve los puntos de `points` que hay que conservar para que ningún punto
/// descartado quede a más de `epsilon` del trazo simplificado.
///
/// Iterativo (pila explícita): un trazo largo no desborda la pila del hilo.
/// Coste O(n log n) típico y O(n²) en el peor caso (una espiral, donde cada
/// división deja casi todos los puntos en un lado). Un trazo real tiene unos
/// pocos miles de puntos (60-240 eventos/s), así que basta.
pub fn simplify(points: &[PointF], epsilon: f32) -> Vec<PointF> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let epsilon = if epsilon.is_finite() {
        epsilon.max(0.0)
    } else {
        0.0
    };
    let last = points.len() - 1;
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[last] = true;

    let mut stack = vec![(0usize, last)];
    while let Some((start, end)) = stack.pop() {
        if end <= start + 1 {
            continue;
        }
        let (a, b) = (points[start], points[end]);
        let mut farthest = (start, -1.0f32);
        for (i, &p) in points.iter().enumerate().take(end).skip(start + 1) {
            let d = segment_distance(p, a, b);
            if d > farthest.1 {
                farthest = (i, d);
            }
        }
        if farthest.1 > epsilon {
            keep[farthest.0] = true;
            stack.push((start, farthest.0));
            stack.push((farthest.0, end));
        }
    }

    points
        .iter()
        .zip(&keep)
        .filter_map(|(p, &k)| k.then_some(*p))
        .collect()
}

/// Distancia de `p` al **segmento** `a-b` (no a la recta: un trazo cerrado,
/// con `a == b`, también se simplifica bien).
pub(crate) fn segment_distance(p: PointF, a: PointF, b: PointF) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (cx, cy) = (a.x + t * dx, a.y + t * dy);
    ((p.x - cx).powi(2) + (p.y - cy).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pts(raw: &[(f32, f32)]) -> Vec<PointF> {
        raw.iter().map(|&(x, y)| PointF::new(x, y)).collect()
    }

    #[test]
    fn straight_line_collapses_to_endpoints() {
        let line: Vec<_> = (0..1000).map(|i| PointF::new(i as f32, i as f32 * 0.5)).collect();
        let out = simplify(&line, DEFAULT_EPSILON);
        assert_eq!(out, vec![line[0], line[999]]);
    }

    #[test]
    fn zigzag_keeps_vertices() {
        let zigzag = pts(&[(0.0, 0.0), (10.0, 10.0), (20.0, 0.0), (30.0, 10.0), (40.0, 0.0)]);
        assert_eq!(simplify(&zigzag, DEFAULT_EPSILON), zigzag);
    }

    #[test]
    fn small_noise_is_removed() {
        let noisy = pts(&[(0.0, 0.0), (5.0, 0.2), (10.0, -0.2), (15.0, 0.1), (20.0, 0.0)]);
        assert_eq!(simplify(&noisy, DEFAULT_EPSILON), pts(&[(0.0, 0.0), (20.0, 0.0)]));
    }

    #[test]
    fn degenerate_inputs() {
        assert!(simplify(&[], DEFAULT_EPSILON).is_empty());
        let one = pts(&[(3.0, 4.0)]);
        assert_eq!(simplify(&one, DEFAULT_EPSILON), one);
        let two = pts(&[(0.0, 0.0), (1.0, 1.0)]);
        assert_eq!(simplify(&two, DEFAULT_EPSILON), two);
    }

    #[test]
    fn closed_loop_keeps_its_shape() {
        // Cuadrado que vuelve al origen: con distancia a la recta (a == b) se perdería.
        let square = pts(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0), (0.0, 0.0)]);
        let out = simplify(&square, DEFAULT_EPSILON);
        assert!(out.len() >= 4, "{out:?}");
        assert!(out.contains(&PointF::new(10.0, 10.0)));
    }

    #[test]
    fn huge_stroke_does_not_overflow_stack() {
        let spiral: Vec<_> = (0..20_000)
            .map(|i| {
                let t = i as f32 * 0.01;
                PointF::new(t.cos() * t, t.sin() * t)
            })
            .collect();
        let out = simplify(&spiral, DEFAULT_EPSILON);
        assert!(out.len() < spiral.len());
        assert_eq!(out.first(), spiral.first());
        assert_eq!(out.last(), spiral.last());
    }
}
