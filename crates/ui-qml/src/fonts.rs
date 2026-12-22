//! Fuente de los textos anotados: la misma familia que la interfaz (`Theme.font`),
//! resuelta con fontconfig (`fc-match`) **dentro** de la carga asíncrona del core
//! (pool de bloqueo de tokio), nunca en el hilo de la GUI. Así el texto exportado
//! usa la fuente que se ve en el overlay.

use std::path::PathBuf;

use ab_glyph::FontArc;
use imedit_core::{BoxFuture, CoreError, FontSource, StaticFont};

/// Familia de `Theme.font` (qml/Theme.qml).
pub const UI_FONT_FAMILY: &str = "JetBrainsMono Nerd Font";

#[derive(Debug)]
pub struct FcFontSource {
    family: &'static str,
    cell: tokio::sync::OnceCell<FontArc>,
}

impl FcFontSource {
    pub fn new(family: &'static str) -> Self {
        Self {
            family,
            cell: tokio::sync::OnceCell::new(),
        }
    }
}

/// Ruta del archivo de la familia según fontconfig (TTF u OTF).
fn resolve(family: &str) -> Option<PathBuf> {
    let out = std::process::Command::new("fc-match")
        .args(["-f", "%{file}", family])
        .output()
        .ok()?;
    let path = String::from_utf8(out.stdout).ok()?;
    let ok = out.status.success() && (path.ends_with(".ttf") || path.ends_with(".otf"));
    ok.then(|| PathBuf::from(path))
}

impl FontSource for FcFontSource {
    fn load(&self) -> BoxFuture<'_, imedit_core::Result<FontArc>> {
        Box::pin(async move {
            self.cell
                .get_or_try_init(|| async {
                    let family = self.family;
                    let bytes = tokio::task::spawn_blocking(move || {
                        let path = resolve(family).ok_or_else(|| {
                            CoreError::Unsupported(format!("sin archivo para la fuente «{family}»"))
                        })?;
                        std::fs::read(&path).map_err(|e| CoreError::io(&path, &e))
                    })
                    .await
                    .map_err(|e| CoreError::Internal(format!("fuente: {e}")))??;
                    let font = StaticFont::from_bytes(bytes)?;
                    font.load().await
                })
                .await
                .cloned()
        })
    }
}
