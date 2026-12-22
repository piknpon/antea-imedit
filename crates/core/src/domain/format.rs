use std::ffi::OsStr;
use std::fmt;
use std::path::Path;

/// Formatos de imagen que el núcleo sabe decodificar (sin JXL ni HDR en el MVP).
///
/// La detección real se hace por **firma de bytes** ([`Format::sniff`]); la
/// extensión es solo una pista rápida y el último recurso (TGA no tiene firma).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    Jpeg,
    Png,
    Gif,
    WebP,
    Bmp,
    Ico,
    Tiff,
    Tga,
    Pnm,
    Qoi,
}

impl Format {
    const ALL: [Format; 10] = [
        Format::Jpeg,
        Format::Png,
        Format::Gif,
        Format::WebP,
        Format::Bmp,
        Format::Ico,
        Format::Tiff,
        Format::Tga,
        Format::Pnm,
        Format::Qoi,
    ];

    /// Todos los formatos de entrada compilados en este binario.
    pub fn supported() -> &'static [Format] {
        &Self::ALL
    }

    pub const fn name(self) -> &'static str {
        match self {
            Format::Jpeg => "jpeg",
            Format::Png => "png",
            Format::Gif => "gif",
            Format::WebP => "webp",
            Format::Bmp => "bmp",
            Format::Ico => "ico",
            Format::Tiff => "tiff",
            Format::Tga => "tga",
            Format::Pnm => "pnm",
            Format::Qoi => "qoi",
        }
    }

    pub const fn extensions(self) -> &'static [&'static str] {
        match self {
            Format::Jpeg => &["jpg", "jpeg", "jpe", "jfif"],
            Format::Png => &["png", "apng"],
            Format::Gif => &["gif"],
            Format::WebP => &["webp"],
            Format::Bmp => &["bmp", "dib"],
            Format::Ico => &["ico", "cur"],
            Format::Tiff => &["tif", "tiff"],
            Format::Tga => &["tga", "icb", "vda", "vst"],
            Format::Pnm => &["pbm", "pgm", "ppm", "pnm", "pam"],
            Format::Qoi => &["qoi"],
        }
    }

    /// Formato por extensión (insensible a mayúsculas, sin asignar memoria).
    pub fn from_extension(ext: &OsStr) -> Option<Format> {
        let ext = ext.to_str()?;
        if ext.len() > 5 {
            return None;
        }
        Self::ALL
            .into_iter()
            .find(|f| f.extensions().iter().any(|e| e.eq_ignore_ascii_case(ext)))
    }

    pub fn from_path(path: &Path) -> Option<Format> {
        path.extension().and_then(Self::from_extension)
    }

    pub fn from_name(name: &str) -> Option<Format> {
        Self::ALL.into_iter().find(|f| f.name() == name)
    }

    /// Detección por firma. `head` debería traer al menos 32 bytes.
    pub fn sniff(head: &[u8]) -> Option<Format> {
        let starts = |sig: &[u8]| head.starts_with(sig);
        if starts(&[0xFF, 0xD8, 0xFF]) {
            Some(Format::Jpeg)
        } else if starts(b"\x89PNG\r\n\x1a\n") {
            Some(Format::Png)
        } else if starts(b"GIF87a") || starts(b"GIF89a") {
            Some(Format::Gif)
        } else if head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP" {
            Some(Format::WebP)
        } else if starts(b"qoif") {
            Some(Format::Qoi)
        } else if starts(b"II*\0") || starts(b"MM\0*") || starts(b"II+\0") || starts(b"MM\0+") {
            Some(Format::Tiff)
        } else if starts(b"BM") {
            Some(Format::Bmp)
        } else if starts(&[0, 0, 1, 0]) || starts(&[0, 0, 2, 0]) {
            Some(Format::Ico)
        } else if head.len() >= 2 && head[0] == b'P' && (b'1'..=b'7').contains(&head[1]) {
            Some(Format::Pnm)
        } else {
            None
        }
    }
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_case_insensitive() {
        assert_eq!(Format::from_extension(OsStr::new("JPG")), Some(Format::Jpeg));
        assert_eq!(Format::from_extension(OsStr::new("WebP")), Some(Format::WebP));
        assert_eq!(Format::from_extension(OsStr::new("jxl")), None);
        assert_eq!(Format::from_extension(OsStr::new("txt")), None);
        assert_eq!(Format::from_extension(OsStr::new("")), None);
        assert_eq!(Format::from_extension(OsStr::new("jpegxxxxxx")), None);
    }

    #[test]
    fn from_path() {
        assert_eq!(Format::from_path(Path::new("/a/b.PNG")), Some(Format::Png));
        assert_eq!(Format::from_path(Path::new("/a/sin_extension")), None);
    }

    #[test]
    fn sniff_signatures() {
        assert_eq!(Format::sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), Some(Format::Jpeg));
        assert_eq!(Format::sniff(b"\x89PNG\r\n\x1a\n...."), Some(Format::Png));
        assert_eq!(Format::sniff(b"RIFF\0\0\0\0WEBPVP8 "), Some(Format::WebP));
        assert_eq!(Format::sniff(b"qoif...."), Some(Format::Qoi));
        assert_eq!(Format::sniff(b"P6\n"), Some(Format::Pnm));
        assert_eq!(Format::sniff(b""), None);
        assert_eq!(Format::sniff(b"hola mundo"), None);
        // "RIFF" sin "WEBP" no es WebP (p. ej. WAV).
        assert_eq!(Format::sniff(b"RIFF\0\0\0\0WAVEfmt "), None);
    }

    #[test]
    fn name_roundtrip() {
        for f in Format::supported() {
            assert_eq!(Format::from_name(f.name()), Some(*f));
        }
    }
}
