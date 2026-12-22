//! Tests extremo a extremo del binario `imedit` (siempre en carpetas temporales).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use image::{Rgb, RgbImage};

fn imedit(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_imedit"))
        .args(args)
        .output()
        .expect("ejecutar imedit")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

/// Carpeta temporal con `foto.png` (800×600) y `roto.png`.
fn setup() -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let foto = t.path().join("foto.png");
    RgbImage::from_fn(800, 600, |x, y| Rgb([(x % 256) as u8, (y % 256) as u8, 40]))
        .save(&foto)
        .unwrap();
    std::fs::write(t.path().join("roto.png"), b"\x89PNG\r\n\x1a\nbasura").unwrap();
    (t, foto)
}

fn dims(path: &Path) -> (u32, u32) {
    image::image_dimensions(path).unwrap()
}

#[test]
fn info_reports_header_and_json() {
    let (_t, foto) = setup();
    let o = imedit(&["info", s(&foto)]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("800×600"), "{}", stdout(&o));
    let o = imedit(&["--json", "info", s(&foto)]);
    let v: serde_json::Value = serde_json::from_str(stdout(&o).trim()).unwrap();
    assert_eq!(
        (v["width"].as_u64(), v["height"].as_u64()),
        (Some(800), Some(600))
    );
    assert_eq!(v["format"], "png");
}

#[test]
fn info_continues_after_a_bad_file() {
    let (t, foto) = setup();
    let roto = t.path().join("roto.png");
    let o = imedit(&["info", s(&roto), s(&foto)]);
    assert_eq!(o.status.code(), Some(4), "contenido inválido");
    assert!(stdout(&o).contains("800×600"), "el segundo sí se lista");
    let missing = t.path().join("no.png");
    assert_eq!(imedit(&["info", s(&missing)]).status.code(), Some(3), "E/S");
}

#[test]
fn edit_crop_produces_exact_dimensions_in_each_format() {
    let (t, foto) = setup();
    for ext in ["png", "jpg", "webp"] {
        let out = t.path().join(format!("recorte.{ext}"));
        let o = imedit(&["edit", s(&foto), "--crop", "100,50,320,240", "-o", s(&out)]);
        assert!(o.status.success(), "{ext}: {}", stderr(&o));
        assert_eq!(dims(&out), (320, 240), "{ext}");
    }
}

#[test]
fn edit_resize_and_fit() {
    let (t, foto) = setup();
    let out = t.path().join("r.png");
    assert!(
        imedit(&["edit", s(&foto), "--resize", "200x100", "-o", s(&out)])
            .status
            .success()
    );
    assert_eq!(dims(&out), (200, 100));
    let fit = t.path().join("f.png");
    let o = imedit(&[
        "edit",
        s(&foto),
        "--crop",
        "0,0,400,300",
        "--fit",
        "100x100",
        "-o",
        s(&fit),
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(dims(&fit), (100, 75), "conserva la proporción del recorte");
}

#[test]
fn edit_draw_paints_annotations() {
    let (t, foto) = setup();
    let cmds = t.path().join("cmds.json");
    std::fs::write(
        &cmds,
        r##"[{"type": "rect", "rect": [10, 10, 50, 50], "fill": "#ff00ff"},
             {"type": "stroke", "points": [[100, 100], [300, 100]], "width": 8, "color": "#00ff00"}]"##,
    )
    .unwrap();
    let out = t.path().join("anotada.png");
    let o = imedit(&["edit", s(&foto), "--draw", s(&cmds), "-o", s(&out)]);
    assert!(o.status.success(), "{}", stderr(&o));
    let img = image::open(&out).unwrap().to_rgb8();
    assert_eq!(img.get_pixel(30, 30).0, [255, 0, 255]);
    assert_eq!(img.get_pixel(200, 100).0, [0, 255, 0]);
    assert_eq!(
        img.get_pixel(700, 500).0,
        [(700 % 256) as u8, (500 % 256) as u8, 40],
        "intacto"
    );
}

#[test]
fn refuses_to_overwrite_input_without_flag() {
    let (_t, foto) = setup();
    let before = std::fs::read(&foto).unwrap();
    let o = imedit(&["edit", s(&foto), "--crop", "0,0,10,10", "-o", s(&foto)]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("original"), "{}", stderr(&o));
    assert_eq!(std::fs::read(&foto).unwrap(), before);
    let o = imedit(&[
        "edit",
        s(&foto),
        "--crop",
        "0,0,10,10",
        "-o",
        s(&foto),
        "--overwrite",
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(dims(&foto), (10, 10));
}

#[test]
fn bad_arguments_give_readable_errors() {
    let (t, foto) = setup();
    let out = t.path().join("x.png");
    // Recorte fuera de la imagen.
    let o = imedit(&["edit", s(&foto), "--crop", "700,500,200,200", "-o", s(&out)]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("recorte"), "{}", stderr(&o));
    // JSON de anotaciones mal formado.
    let bad = t.path().join("bad.json");
    std::fs::write(&bad, "[{\"type\": \"stroke\",").unwrap();
    let o = imedit(&["edit", s(&foto), "--draw", s(&bad), "-o", s(&out)]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("JSON inválido"), "{}", stderr(&o));
    // --quality con salida PNG.
    let o = imedit(&["edit", s(&foto), "--quality", "80", "-o", s(&out)]);
    assert_eq!(o.status.code(), Some(2));
    // Extensión de salida desconocida.
    let gif = t.path().join("x.gif");
    assert_eq!(imedit(&["edit", s(&foto), "-o", s(&gif)]).status.code(), Some(4));
    // Textos sin --font: error de uso antes de decodificar nada.
    let txt = t.path().join("txt.json");
    std::fs::write(
        &txt,
        r##"[{"type": "text", "origin": [5, 5], "size": 20, "color": "#ffffff", "text": "a"}]"##,
    )
    .unwrap();
    let o = imedit(&["edit", s(&foto), "--draw", s(&txt), "-o", s(&out)]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("--font"), "{}", stderr(&o));
    // Argumentos inválidos para clap.
    assert_eq!(
        imedit(&["edit", s(&foto), "--crop", "1,2", "-o", s(&out)])
            .status
            .code(),
        Some(2)
    );
    assert!(!out.exists(), "ningún error deja salida");
}

#[test]
fn edit_json_output() {
    let (t, foto) = setup();
    let out = t.path().join("j.webp");
    let o = imedit(&["--json", "edit", s(&foto), "--crop", "0,0,64,32", "-o", s(&out)]);
    assert!(o.status.success(), "{}", stderr(&o));
    let v: serde_json::Value = serde_json::from_str(stdout(&o).trim()).unwrap();
    assert_eq!((v["width"].as_u64(), v["height"].as_u64()), (Some(64), Some(32)));
    assert_eq!(v["format"], "webp");
    assert_eq!(v["bytes"].as_u64(), Some(std::fs::metadata(&out).unwrap().len()));
}

#[test]
fn formats_lists_read_and_write() {
    let o = imedit(&["formats"]);
    assert!(o.status.success());
    assert!(stdout(&o).contains("webp"));
}
