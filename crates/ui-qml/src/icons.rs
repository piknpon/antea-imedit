//! Iconos monocromáticos teñidos sin efectos gráficos.
//!
//! Los SVG (24×24, trazo blanco de 1,75) van embebidos; para cada color se
//! sustituye el trazo y se entrega como URL `data:` (base64). Qt cachea la
//! imagen por URL: ni sombreadores ni pasadas extra por icono.

/// `(nombre, SVG)` de todos los `qml/icons/*.svg` (lista generada por build.rs).
const ICONS: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/icons.rs"));

/// URL `data:` del icono `name` con trazo `#rrggbb`. Vacía si no existe.
pub fn icon_url(name: &str, rgb: (i32, i32, i32)) -> String {
    let Some((_, svg)) = ICONS.iter().find(|(n, _)| *n == name) else {
        return String::new();
    };
    let hex = format!(
        "#{:02x}{:02x}{:02x}",
        rgb.0.clamp(0, 255),
        rgb.1.clamp(0, 255),
        rgb.2.clamp(0, 255)
    );
    let colored = svg.replace("stroke=\"#ffffff\"", &format!("stroke=\"{hex}\""));
    format!("data:image/svg+xml;base64,{}", base64(colored.as_bytes()))
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_known_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn every_icon_is_white_stroke_and_recolorable() {
        for (name, svg) in ICONS {
            assert!(
                svg.contains("stroke=\"#ffffff\""),
                "{name} debe tener trazo blanco"
            );
            assert!(svg.contains("viewBox=\"0 0 24 24\""), "{name} debe ser 24×24");
            assert!(icon_url(name, (217, 122, 88)).starts_with("data:image/svg+xml;base64,"));
        }
        assert_eq!(icon_url("no-existe", (0, 0, 0)), "");
    }
}
