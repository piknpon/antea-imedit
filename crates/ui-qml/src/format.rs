//! Textos ya formateados (es_ES) para QML y datos del overlay. Puro: se prueba sin Qt.

use std::fmt::Write as _;
use std::path::Path;

use imedit_core::{CoreError, DrawCommand, Size, ZoomView};

/// `4000×3000`.
pub fn dims_label(s: Size) -> String {
    format!("{}×{}", s.width, s.height)
}

/// `AJUSTAR` o `200 %`.
pub fn zoom_label(view: Option<ZoomView>) -> String {
    match view {
        Some(v) if !v.fitted => format!("{} %", v.percent()),
        _ => "AJUSTAR".into(),
    }
}

/// (etiqueta en MAYÚSCULAS, explicación) de un error al abrir.
pub fn error_labels(e: &CoreError) -> (&'static str, &'static str) {
    match e {
        CoreError::Unsupported(_) => ("NO SOPORTADO", "Este formato no se puede abrir"),
        CoreError::TooLarge { .. } => ("DEMASIADO GRANDE", "La imagen supera el límite de tamaño"),
        CoreError::NotFound(_) => ("NO ENCONTRADO", "El archivo no existe"),
        CoreError::NotAFile(_) => (
            "NO ES UN ARCHIVO",
            "La ruta es una carpeta u otro tipo de archivo",
        ),
        CoreError::Io { .. } => ("SIN ACCESO", "No se pudo leer el archivo"),
        CoreError::Cancelled | CoreError::ShutDown => ("", ""),
        _ => ("CORRUPTO", "El archivo está dañado o incompleto"),
    }
}

/// Ruta para mostrar, con `~` en lugar del directorio personal.
pub fn display_path(p: &Path) -> String {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    match home.as_deref().and_then(|h| p.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => p.display().to_string(),
    }
}

/// Destino por defecto al exportar: `<carpeta>/<nombre>-edit.<ext>`.
pub fn default_export_path(source: &Path, ext: &str) -> std::path::PathBuf {
    let stem = source
        .file_stem()
        .map_or_else(|| "imagen".into(), |s| s.to_string_lossy());
    source.with_file_name(format!("{stem}-edit.{ext}"))
}

/// Tipo de anotación para el delegado QML.
pub const KIND_STROKE: i32 = 0;
pub const KIND_RECT: i32 = 1;
pub const KIND_ELLIPSE: i32 = 2;
pub const KIND_TEXT: i32 = 3;

/// Trazado SVG (en píxeles de imagen) que dibuja QML con `PathSvg`.
/// Vacío para los textos.
pub fn svg_path(cmd: &DrawCommand) -> String {
    let mut s = String::new();
    match cmd {
        DrawCommand::Stroke { points, .. } => {
            for (i, p) in points.iter().enumerate() {
                let _ = write!(s, "{}{} {} ", if i == 0 { "M" } else { "L" }, p.x, p.y);
            }
            // Un solo punto: segmento nulo, la terminación redonda pinta el disco.
            if let [p] = points.as_slice() {
                let _ = write!(s, "L{} {}", p.x, p.y);
            }
        }
        DrawCommand::Rect { rect: r, .. } => {
            let _ = write!(s, "M{} {} H{} V{} H{} Z", r.x, r.y, r.right(), r.bottom(), r.x);
        }
        DrawCommand::Ellipse { rect: r, .. } => {
            let (rx, ry) = (r.w / 2.0, r.h / 2.0);
            let (cx, cy) = (r.x + rx, r.y + ry);
            let _ = write!(
                s,
                "M{} {cy} A{rx} {ry} 0 1 0 {} {cy} A{rx} {ry} 0 1 0 {} {cy} Z",
                cx - rx,
                cx + rx,
                cx - rx
            );
        }
        DrawCommand::Text { .. } => {}
    }
    s.trim_end().to_owned()
}

/// `1,5 MiB`, `812 B`… con coma decimal.
pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 4] = ["KiB", "MiB", "GiB", "TiB"];
    if n < 1024 {
        return format!("{n} B");
    }
    let mut v = n as f64 / 1024.0;
    let mut unit = UNITS[0];
    for u in &UNITS[1..] {
        if v < 1024.0 {
            break;
        }
        v /= 1024.0;
        unit = u;
    }
    format!("{v:.1} {unit}").replace('.', ",")
}

/// Por dónde se pide salir (cada vía confirma repitiendo el mismo gesto).
#[allow(dead_code)] // QML pasa 0 por la tecla `q` (la rama por defecto de `quit_prompt`)
pub const QUIT_BY_KEY: i32 = 0;
pub const QUIT_BY_ESCAPE: i32 = 1;
/// Cerrar la ventana: el botón de la cabecera o el compositor (✕, atajo del gestor de ventanas).
pub const QUIT_BY_CLOSE: i32 = 2;

/// Aviso al pedir salir con ediciones sin exportar.
pub fn quit_prompt(via: i32) -> &'static str {
    match via {
        QUIT_BY_ESCAPE => "Hay ediciones sin exportar · esc otra vez para salir · ctrl+s exportar",
        QUIT_BY_CLOSE => {
            "Hay ediciones sin exportar · cierra otra vez para salir · ctrl+s exportar · esc cancelar"
        }
        _ => "Hay ediciones sin exportar · q otra vez para salir · ctrl+s exportar · esc cancelar",
    }
}

/// Herramientas (mismo orden que la barra lateral).
#[allow(dead_code)] // documenta el valor 0 (la rama por defecto de `help_label`)
pub const TOOL_VIEW: i32 = 0;
pub const TOOL_CROP: i32 = 1;
pub const TOOL_PEN: i32 = 2;
pub const TOOL_RECT: i32 = 3;
pub const TOOL_ELLIPSE: i32 = 4;
pub const TOOL_TEXT: i32 = 5;

/// Estado mínimo del que depende la ayuda del pie.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HelpState {
    pub ready: bool,
    pub tool: i32,
    pub text_editing: bool,
    pub crop_pending: bool,
    pub has_crop: bool,
    /// La relación de aspecto elegida tiene orientación (`A` hace algo).
    pub aspect_orientable: bool,
    pub overflow: bool,
    pub zoomed: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub has_drawings: bool,
    pub file_changed: bool,
}

/// Prioridad de un segmento de la ayuda: al faltar ancho se descartan primero
/// los de menor prioridad. Los de `KEEP` (salir, cancelar) nunca se descartan.
const KEEP: u8 = 9;

/// Ayuda de teclas del pie (`Docs/guia/ui-spec.md` §2), igual en todas las
/// herramientas: [teclas de la herramienta] · zoom · desplazar · deshacer/rehacer ·
/// herramienta · exportar · salir/volver. Solo lo que hace algo ahora. Si no cabe
/// en `max_chars` (0 = sin límite), descarta segmentos por prioridad en vez de
/// cortar el texto (así nunca desaparecen `esc` ni `q`).
pub fn help_label(s: HelpState, max_chars: usize) -> String {
    if !s.ready {
        return "esc q salir".into();
    }
    if s.text_editing {
        return "enter confirmar · ctrl+u borrar · esc cancelar".into();
    }
    let mut segs: Vec<(&str, u8)> = Vec::new();
    match s.tool {
        TOOL_CROP => {
            segs.extend([("hjkl mover", 8), ("HJKL tamaño", 8), ("a relación", 8)]);
            if s.aspect_orientable {
                segs.push(("A orientación", 8));
            }
            if s.has_crop || s.crop_pending {
                segs.push(("x quitar recorte", 8));
            }
            if s.crop_pending {
                segs.push(("enter aplicar", 8));
            }
        }
        TOOL_PEN => segs.extend([(", . color", 8), ("[ ] grosor", 8)]),
        TOOL_RECT | TOOL_ELLIPSE => {
            segs.extend([(", . color", 8), ("[ ] grosor", 8), ("s relleno", 8)]);
            segs.push((
                if s.tool == TOOL_RECT {
                    "shift cuadrado"
                } else {
                    "shift círculo"
                },
                4,
            ));
        }
        TOOL_TEXT => segs.extend([
            ("i escribir en el centro", 8),
            (", . color", 8),
            ("[ ] tamaño", 8),
        ]),
        _ => {}
    }
    segs.push((if s.zoomed { "+ - 1 f zoom" } else { "+ - 1 zoom" }, 5));
    if s.overflow && s.tool != TOOL_CROP {
        segs.push(("hjkl desplazar", 5));
    }
    if s.can_undo {
        segs.push(("u deshacer", 6));
    }
    if s.can_redo {
        segs.push(("U rehacer", 6));
    }
    segs.push((
        match s.tool {
            TOOL_CROP => "v p r e t herramienta",
            TOOL_PEN => "v c r e t herramienta",
            TOOL_RECT => "v c p e t herramienta",
            TOOL_ELLIPSE => "v c p r t herramienta",
            TOOL_TEXT => "v c p r e herramienta",
            _ => "v c p r e t herramienta",
        },
        3,
    ));
    if s.tool != TOOL_CROP {
        if s.has_drawings {
            segs.push(("X borrar dibujos", 2));
        }
        segs.push(("R recargar", if s.file_changed { 7 } else { 2 }));
        segs.push(("ctrl+s exportar", 7));
        segs.push(("ctrl+c copiar", 6));
        segs.push(("F11 pantalla completa", 1));
    }
    if s.tool == TOOL_CROP {
        // Aplica el recorte pendiente y copia (Main.qml).
        segs.push(("ctrl+c copiar", 4));
    }
    if s.tool == 0 {
        segs.push(("q salir", KEEP));
    } else {
        let esc = if s.tool == TOOL_CROP && s.crop_pending {
            "esc cancelar"
        } else {
            "esc ver"
        };
        segs.extend([(esc, KEEP), ("q salir", 2)]);
    }
    fit(segs, max_chars)
}

/// Une los segmentos con « · » quitando los de menor prioridad (los últimos
/// primero, a igual prioridad) hasta que quepa en `max_chars`.
fn fit(mut segs: Vec<(&str, u8)>, max_chars: usize) -> String {
    let len = |s: &[(&str, u8)]| {
        s.iter().map(|(t, _)| t.chars().count()).sum::<usize>() + 3 * s.len().saturating_sub(1)
    };
    while max_chars > 0 && len(&segs) > max_chars {
        let Some(drop) = segs
            .iter()
            .enumerate()
            .filter(|(_, (_, p))| *p < KEEP)
            .min_by_key(|(i, (_, p))| (*p, usize::MAX - i))
            .map(|(i, _)| i)
        else {
            break;
        };
        segs.remove(drop);
    }
    segs.iter().map(|(t, _)| *t).collect::<Vec<_>>().join(" · ")
}

/// Preajustes de grosor (fino, medio, grueso) en px de imagen, según el lado corto.
pub fn stroke_preset(short_side: u32, preset: i32) -> f64 {
    let (pct, min) = match preset {
        0 => (0.003, 2.0),
        2 => (0.012, 5.0),
        _ => (0.006, 3.0),
    };
    (f64::from(short_side) * pct).round().max(min)
}

/// Preajustes de tamaño de texto (pequeño, medio, grande) en px de imagen.
pub fn text_preset(short_side: u32, preset: i32) -> f64 {
    let pct = match preset {
        0 => 0.025,
        2 => 0.06,
        _ => 0.04,
    };
    (f64::from(short_side) * pct).round().max(12.0)
}
#[cfg(test)]
mod tests {
    use super::*;
    use imedit_core::{Color, PointF, RectF};

    #[test]
    fn quit_prompt_names_the_gesture_that_confirms() {
        assert!(quit_prompt(QUIT_BY_KEY).contains("q otra vez"));
        assert!(quit_prompt(QUIT_BY_ESCAPE).contains("esc otra vez"));
        assert!(quit_prompt(QUIT_BY_CLOSE).contains("cierra otra vez"));
        assert!(quit_prompt(QUIT_BY_CLOSE).contains("esc cancelar"));
    }

    #[test]
    fn labels() {
        assert_eq!(dims_label(Size::new(4000, 3000)), "4000×3000");
        assert_eq!(zoom_label(None), "AJUSTAR");
        assert_eq!(error_labels(&CoreError::NotFound("/x".into())).0, "NO ENCONTRADO");
    }

    #[test]
    fn export_path_next_to_source() {
        assert_eq!(
            default_export_path(Path::new("/f/foto.jpg"), "webp"),
            std::path::PathBuf::from("/f/foto-edit.webp")
        );
    }

    #[test]
    fn help_lists_only_what_works_now() {
        let base = HelpState {
            ready: true,
            ..HelpState::default()
        };
        assert_eq!(
            help_label(base, 0),
            "+ - 1 zoom · v c p r e t herramienta · R recargar · ctrl+s exportar · ctrl+c copiar · F11 pantalla completa · q salir"
        );
        let busy = HelpState {
            overflow: true,
            zoomed: true,
            can_undo: true,
            has_drawings: true,
            ..base
        };
        let s = help_label(busy, 0);
        assert!(
            s.starts_with("+ - 1 f zoom · hjkl desplazar · u deshacer · v c p r e t"),
            "{s}"
        );
        assert!(s.contains("X borrar dibujos"), "{s}");
        let crop = help_label(
            HelpState {
                tool: TOOL_CROP,
                crop_pending: true,
                ..base
            },
            0,
        );
        assert!(
            !crop.contains("A orientación"),
            "LIBRE no tiene orientación: {crop}"
        );
        assert!(
            crop.ends_with(
                "enter aplicar · + - 1 zoom · v p r e t herramienta · ctrl+c copiar · esc cancelar · q salir"
            ),
            "{crop}"
        );
        let pen = help_label(
            HelpState {
                tool: TOOL_PEN,
                overflow: true,
                ..base
            },
            0,
        );
        assert!(
            pen.contains("hjkl desplazar") && pen.contains("esc ver") && pen.contains("q salir"),
            "{pen}"
        );
        assert_eq!(help_label(HelpState::default(), 0), "esc q salir");
        assert_eq!(
            help_label(
                HelpState {
                    tool: TOOL_TEXT,
                    text_editing: true,
                    ..base
                },
                0
            ),
            "enter confirmar · ctrl+u borrar · esc cancelar"
        );
    }

    #[test]
    fn narrow_footer_drops_low_priority_but_never_exit() {
        let busy = HelpState {
            ready: true,
            overflow: true,
            zoomed: true,
            can_undo: true,
            can_redo: true,
            has_drawings: true,
            ..HelpState::default()
        };
        let full = help_label(busy, 0);
        let narrow = help_label(busy, 60);
        assert!(narrow.chars().count() <= 60, "{narrow}");
        assert!(narrow.ends_with("q salir"), "{narrow}");
        assert!(!narrow.contains("F11"), "{narrow}");
        assert!(full.contains("F11"));
        // Aunque no quepa nada más, salir sigue.
        assert_eq!(help_label(busy, 5), "q salir");
        let pen = HelpState {
            tool: TOOL_PEN,
            ..busy
        };
        assert!(help_label(pen, 20).contains("esc ver"));
    }

    #[test]
    fn presets_follow_short_side() {
        assert_eq!(
            (
                stroke_preset(1080, 0),
                stroke_preset(1080, 1),
                stroke_preset(1080, 2)
            ),
            (3.0, 6.0, 13.0)
        );
        assert_eq!(
            (text_preset(1080, 0), text_preset(1080, 1), text_preset(1080, 2)),
            (27.0, 43.0, 65.0)
        );
        assert_eq!(stroke_preset(100, 0), 2.0, "mínimo");
    }

    #[test]
    fn svg_paths() {
        let stroke = DrawCommand::Stroke {
            points: vec![PointF::new(1.0, 2.0), PointF::new(3.5, 4.0)],
            width: 2.0,
            color: Color::BLACK,
        };
        assert_eq!(svg_path(&stroke), "M1 2 L3.5 4");
        let dot = DrawCommand::Stroke {
            points: vec![PointF::new(5.0, 5.0)],
            width: 2.0,
            color: Color::BLACK,
        };
        assert_eq!(svg_path(&dot), "M5 5 L5 5");
        let rect = DrawCommand::Rect {
            rect: RectF::new(0.0, 0.0, 10.0, 5.0),
            stroke: None,
            fill: Some(Color::WHITE),
        };
        assert_eq!(svg_path(&rect), "M0 0 H10 V5 H0 Z");
        let ellipse = DrawCommand::Ellipse {
            rect: RectF::new(0.0, 0.0, 10.0, 4.0),
            stroke: None,
            fill: Some(Color::WHITE),
        };
        assert_eq!(svg_path(&ellipse), "M0 2 A5 2 0 1 0 10 2 A5 2 0 1 0 0 2 Z");
    }
}
