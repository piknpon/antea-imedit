//! Argumentos de `antea-imedit`, antes de levantar Qt.
//!
//! `-h`/`--help` y `-V`/`--version` salen sin abrir ventana; se omiten los pares
//! del arnés de capturas (`--shot <ruta>`, `--keys <seq>`) y las banderas de Qt;
//! las URI `file://` (gestores de archivos, `xdg-open`) se decodifican.

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Help,
    Version,
    Run(Option<PathBuf>),
}

static INITIAL_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();

pub fn set_initial_path(path: Option<PathBuf>) {
    let _ = INITIAL_PATH.set(path);
}

pub fn initial_path() -> Option<PathBuf> {
    INITIAL_PATH.get().cloned().flatten()
}

pub fn version_text() -> String {
    format!("antea-imedit {}", env!("CARGO_PKG_VERSION"))
}

pub fn help_text() -> &'static str {
    concat!(
        "antea-imedit ",
        env!("CARGO_PKG_VERSION"),
        " — Editor de imágenes ligero\n\n",
        "USO:\n",
        "    antea-imedit [OPCIONES] [IMAGEN | URI file://]\n\n",
        "OPCIONES:\n",
        "    -h, --help          Muestra esta ayuda y sale\n",
        "    -V, --version       Muestra la versión y sale\n",
    )
}

/// Parsea `args` (sin `argv[0]`). Puro: se prueba sin Qt.
pub fn parse_args<I>(args: I) -> Action
where
    I: IntoIterator<Item = OsString>,
{
    let mut it = args.into_iter();
    let mut path: Option<PathBuf> = None;
    let mut literal = false;
    while let Some(arg) = it.next() {
        if literal {
            path.get_or_insert_with(|| parse_open_arg(&arg));
            continue;
        }
        match arg.to_string_lossy().as_ref() {
            "-h" | "--help" => return Action::Help,
            "-V" | "--version" => return Action::Version,
            "--" => literal = true,
            // Arnés de capturas y banderas de Qt con valor.
            "--shot" | "--keys" | "-platform" | "--platform" | "-style" | "--style" | "-qmljsdebugger" => {
                let _ = it.next();
            }
            other if other.starts_with("--") => {}
            _ => {
                path.get_or_insert_with(|| parse_open_arg(&arg));
            }
        }
    }
    Action::Run(path)
}

/// Ruta o URI `file://` (con `%XX`) → ruta.
pub fn parse_open_arg(arg: &OsStr) -> PathBuf {
    let s = arg.to_string_lossy();
    let Some(rest) = s.strip_prefix("file://") else {
        return PathBuf::from(arg);
    };
    // `file://host/ruta`: nos quedamos con la ruta absoluta.
    let path = rest.find('/').map_or(rest, |i| &rest[i..]);
    PathBuf::from(percent_decode(path))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    #[test]
    fn help_and_version_short_circuit() {
        assert_eq!(parse_args(os(&["--help"])), Action::Help);
        assert_eq!(parse_args(os(&["a.png", "-V"])), Action::Version);
    }

    #[test]
    fn skips_harness_options() {
        assert_eq!(
            parse_args(os(&["--shot", "/tmp/o.png", "--keys", "c", "/f/a.png"])),
            Action::Run(Some(PathBuf::from("/f/a.png")))
        );
        assert_eq!(parse_args(os(&["--shot", "/tmp/o.png"])), Action::Run(None));
    }

    #[test]
    fn decodes_file_uri_and_double_dash() {
        assert_eq!(
            parse_args(os(&["file:///home/u/Mis%20Fotos/a%20b.png"])),
            Action::Run(Some(PathBuf::from("/home/u/Mis Fotos/a b.png")))
        );
        assert_eq!(
            parse_args(os(&["--", "--raro.png"])),
            Action::Run(Some(PathBuf::from("--raro.png")))
        );
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%C3%B1"), "ñ");
    }
}
