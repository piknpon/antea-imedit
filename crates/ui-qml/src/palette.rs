//! `PaletteSource`: colores de Antea desde `antea-colors` (portado de antea-view).
//!
//! Lee `$XDG_CACHE_HOME/antea/colors/current.json` (el mismo archivo que usa
//! antea-shell). Sin sondeo: `refresh()` se llama por evento (al activarse la
//! ventana) y solo relee si cambió la fecha del archivo.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qcolor.h");
        type QColor = cxx_qt_lib::QColor;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QColor, bg)]
        #[qproperty(QColor, surface)]
        #[qproperty(QColor, surface_high)]
        #[qproperty(QColor, outline)]
        #[qproperty(QColor, fg)]
        #[qproperty(QColor, fg_muted)]
        #[qproperty(QColor, primary)]
        #[qproperty(QColor, primary_content)]
        #[qproperty(QColor, secondary)]
        #[qproperty(QColor, tertiary)]
        #[qproperty(QColor, info)]
        #[qproperty(QColor, warning)]
        #[qproperty(QColor, success)]
        #[qproperty(QColor, error)]
        type PaletteSource = super::PaletteSourceRust;

        /// Relee la paleta si el archivo cambió desde la última lectura.
        #[qinvokable]
        fn refresh(self: Pin<&mut PaletteSource>);

        /// URL `data:` del icono `name` teñido con `color` (sin efectos gráficos).
        #[qinvokable]
        fn icon_url(self: &PaletteSource, name: &QString, color: &QColor) -> QString;
    }

    impl cxx_qt::Initialize for PaletteSource {}
}

use std::collections::HashMap;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Mutex;
use std::time::SystemTime;

use cxx_qt::CxxQtType;
use cxx_qt_lib::{QColor, QString};

/// (clave en current.json, color de respaldo). Respaldo = valores por defecto
/// de antea-shell (`shell/theme/Theme.qml`) hasta que exista la paleta.
const DEFAULTS: [(&str, &str); 14] = [
    ("bg", "#0d0d0d"),
    ("surface", "#161616"),
    ("surface_high", "#222222"),
    ("outline", "#3a3a3a"),
    ("fg", "#e6e6e6"),
    ("fg_muted", "#8a8a8a"),
    ("primary", "#7aa2f7"),
    ("on_primary", "#0d0d0d"),
    ("secondary", "#bb9af7"),
    ("tertiary", "#e0af68"),
    ("info", "#7aa2f7"),
    ("warning", "#e0af68"),
    ("success", "#9ece6a"),
    ("error", "#f7768e"),
];

type IconKey = (String, (i32, i32, i32));

pub struct PaletteSourceRust {
    bg: QColor,
    surface: QColor,
    surface_high: QColor,
    outline: QColor,
    fg: QColor,
    fg_muted: QColor,
    primary: QColor,
    primary_content: QColor,
    secondary: QColor,
    tertiary: QColor,
    info: QColor,
    warning: QColor,
    success: QColor,
    error: QColor,
    loaded_mtime: Option<SystemTime>,
    /// Caché `(nombre, (r,g,b)) → URL data:` (hallazgo B6: evita re-codificar base64).
    icon_cache: Mutex<HashMap<IconKey, QString>>,
}

impl Default for PaletteSourceRust {
    fn default() -> Self {
        let c = |k: &str| hex(DEFAULTS.iter().find(|(n, _)| *n == k).map_or("#ff00ff", |d| d.1));
        Self {
            bg: c("bg"),
            surface: c("surface"),
            surface_high: c("surface_high"),
            outline: c("outline"),
            fg: c("fg"),
            fg_muted: c("fg_muted"),
            primary: c("primary"),
            primary_content: c("on_primary"),
            secondary: c("secondary"),
            tertiary: c("tertiary"),
            info: c("info"),
            warning: c("warning"),
            success: c("success"),
            error: c("error"),
            loaded_mtime: None,
            icon_cache: Mutex::new(HashMap::new()),
        }
    }
}

/// "#rrggbb" → QColor (magenta si es inválido: se nota en pantalla).
fn hex(s: &str) -> QColor {
    parse_hex(s).map_or_else(
        || QColor::from_rgb(255, 0, 255),
        |(r, g, b)| QColor::from_rgb(r, g, b),
    )
}

pub fn parse_hex(s: &str) -> Option<(i32, i32, i32)> {
    let s = s.strip_prefix('#')?;
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let n = |i: usize| i32::from_str_radix(&s[i..i + 2], 16).ok();
    Some((n(0)?, n(2)?, n(4)?))
}

fn palette_path() -> Option<PathBuf> {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    env("XDG_CACHE_HOME")
        .or_else(|| env("HOME").map(|h| h.join(".cache")))
        .map(|c| c.join("antea/colors/current.json"))
}

impl cxx_qt::Initialize for qobject::PaletteSource {
    fn initialize(self: Pin<&mut Self>) {
        self.refresh();
    }
}

impl qobject::PaletteSource {
    pub fn icon_url(&self, name: &QString, color: &QColor) -> QString {
        let key = (name.to_string(), (color.red(), color.green(), color.blue()));
        let mut cache = self.icon_cache.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(cached) = cache.get(&key) {
            return cached.clone();
        }
        let url = QString::from(&crate::icons::icon_url(&key.0, key.1));
        cache.insert(key, url.clone());
        url
    }

    pub fn refresh(mut self: Pin<&mut Self>) {
        let Some(path) = palette_path() else { return };
        let Ok(mtime) = std::fs::metadata(&path).and_then(|m| m.modified()) else {
            return;
        };
        if Some(mtime) == self.loaded_mtime {
            return;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
            return;
        };
        let Some(colors) = json.get("colors") else { return };
        let get = |k: &str| colors.get(k).and_then(|v| v.as_str()).and_then(parse_hex);
        macro_rules! apply {
            ($($key:literal => $setter:ident),* $(,)?) => {$(
                if let Some((r, g, b)) = get($key) {
                    self.as_mut().$setter(QColor::from_rgb(r, g, b));
                }
            )*};
        }
        apply!(
            "bg" => set_bg, "surface" => set_surface, "surface_high" => set_surface_high,
            "outline" => set_outline, "fg" => set_fg, "fg_muted" => set_fg_muted,
            "primary" => set_primary, "on_primary" => set_primary_content, "secondary" => set_secondary,
            "tertiary" => set_tertiary, "info" => set_info, "warning" => set_warning,
            "success" => set_success, "error" => set_error,
        );
        self.icon_cache.lock().unwrap_or_else(|p| p.into_inner()).clear();
        self.as_mut().rust_mut().loaded_mtime = Some(mtime);
    }
}

#[cfg(test)]
mod tests {
    use super::parse_hex;

    #[test]
    fn hex_parsing() {
        assert_eq!(parse_hex("#d97a58"), Some((0xd9, 0x7a, 0x58)));
        assert_eq!(parse_hex("d97a58"), None);
        assert_eq!(parse_hex("#d97a5"), None);
        assert_eq!(parse_hex("#ñ97a58"), None);
    }
}
