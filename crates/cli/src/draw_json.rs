//! Lectura de `--draw cmds.json`: DTO propios de la CLI (el core no depende de
//! `serde`) que se traducen a `DrawCommand` y se validan en el core.
//!
//! ```json
//! [
//!   {"type": "stroke", "points": [[10, 10], [200, 40]], "width": 4, "color": "#ff0000"},
//!   {"type": "rect", "rect": [20, 20, 100, 50], "stroke": {"width": 2, "color": "#000000"}, "fill": "#ffff0080"},
//!   {"type": "ellipse", "rect": [150, 80, 60, 60], "fill": "#00ff00"},
//!   {"type": "text", "origin": [30, 200], "size": 32, "color": "#ffffff", "text": "Hola"}
//! ]
//! ```

use imedit_core::{Color, CoreError, DrawCommand, PointF, RectF, StrokeStyle};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum CommandDto {
    Stroke {
        points: Vec<[f32; 2]>,
        width: f32,
        color: String,
    },
    Rect {
        rect: [f32; 4],
        #[serde(default)]
        stroke: Option<StrokeDto>,
        #[serde(default)]
        fill: Option<String>,
    },
    Ellipse {
        rect: [f32; 4],
        #[serde(default)]
        stroke: Option<StrokeDto>,
        #[serde(default)]
        fill: Option<String>,
    },
    Text {
        origin: [f32; 2],
        size: f32,
        color: String,
        text: String,
    },
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrokeDto {
    width: f32,
    color: String,
}

/// Interpreta el contenido de un `cmds.json`. Los errores dicen qué comando falla.
pub fn parse(json: &str) -> Result<Vec<DrawCommand>, CoreError> {
    let dtos: Vec<CommandDto> = serde_json::from_str(json).map_err(|e| {
        CoreError::InvalidArgument(format!(
            "--draw: JSON inválido (línea {}, columna {}): {e}",
            e.line(),
            e.column()
        ))
    })?;
    dtos.into_iter()
        .enumerate()
        .map(|(i, dto)| {
            let cmd = convert(dto)
                .map_err(|e| CoreError::InvalidArgument(format!("--draw: comando {}: {e}", i + 1)))?;
            cmd.validate()
                .map_err(|e| CoreError::InvalidArgument(format!("--draw: comando {}: {e}", i + 1)))?;
            Ok(cmd)
        })
        .collect()
}

fn convert(dto: CommandDto) -> Result<DrawCommand, CoreError> {
    let rect = |r: [f32; 4]| RectF::new(r[0], r[1], r[2], r[3]);
    let stroke = |s: Option<StrokeDto>| -> Result<Option<StrokeStyle>, CoreError> {
        s.map(|s| {
            Ok(StrokeStyle {
                width: s.width,
                color: Color::from_hex(&s.color)?,
            })
        })
        .transpose()
    };
    let fill = |f: Option<String>| f.as_deref().map(Color::from_hex).transpose();
    Ok(match dto {
        CommandDto::Stroke { points, width, color } => DrawCommand::Stroke {
            points: points.into_iter().map(|[x, y]| PointF::new(x, y)).collect(),
            width,
            color: Color::from_hex(&color)?,
        },
        CommandDto::Rect {
            rect: r,
            stroke: s,
            fill: f,
        } => DrawCommand::Rect {
            rect: rect(r),
            stroke: stroke(s)?,
            fill: fill(f)?,
        },
        CommandDto::Ellipse {
            rect: r,
            stroke: s,
            fill: f,
        } => DrawCommand::Ellipse {
            rect: rect(r),
            stroke: stroke(s)?,
            fill: fill(f)?,
        },
        CommandDto::Text {
            origin,
            size,
            color,
            text,
        } => DrawCommand::Text {
            origin: PointF::new(origin[0], origin[1]),
            size_px: size,
            color: Color::from_hex(&color)?,
            text,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_kinds() {
        let json = r##"[
            {"type": "stroke", "points": [[10, 10], [200, 40]], "width": 4, "color": "#ff0000"},
            {"type": "rect", "rect": [20, 20, 100, 50], "stroke": {"width": 2, "color": "#000000"}, "fill": "#ffff0080"},
            {"type": "ellipse", "rect": [150, 80, 60, 60], "fill": "#00ff00"},
            {"type": "text", "origin": [30, 200], "size": 32, "color": "#ffffff", "text": "Hola"}
        ]"##;
        let cmds = parse(json).unwrap();
        assert_eq!(cmds.len(), 4);
        assert!(matches!(&cmds[0], DrawCommand::Stroke { points, .. } if points.len() == 2));
        assert!(matches!(&cmds[1], DrawCommand::Rect { fill: Some(c), .. } if c.a == 0x80));
    }

    #[test]
    fn readable_errors() {
        let e = parse("[{").unwrap_err().to_string();
        assert!(e.contains("línea 1"), "{e}");
        let e = parse(r#"[{"type": "circle"}]"#).unwrap_err().to_string();
        assert!(e.contains("JSON inválido"), "{e}");
        let e = parse(r##"[{"type": "stroke", "points": [], "width": 1, "color": "#000000"}]"##)
            .unwrap_err()
            .to_string();
        assert!(e.contains("comando 1") && e.contains("sin puntos"), "{e}");
        let e = parse(r#"[{"type": "ellipse", "rect": [0, 0, 5, 5], "fill": "rojo"}]"#)
            .unwrap_err()
            .to_string();
        assert!(e.contains("comando 1") && e.contains("color"), "{e}");
    }
}
