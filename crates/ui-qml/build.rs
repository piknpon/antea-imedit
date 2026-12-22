use std::fmt::Write as _;
use std::path::PathBuf;

use cxx_qt_build::{CxxQtBuilder, QmlFile, QmlModule};

/// Embebe todos los `qml/icons/*.svg` (src/icons.rs los incluye con `include!`).
fn embed_icons() {
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default()).join("qml/icons");
    println!("cargo::rerun-if-changed={}", dir.display());
    let mut icons: Vec<PathBuf> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "svg"))
        .collect();
    icons.sort();
    let mut out = String::from("&[\n");
    for p in &icons {
        println!("cargo::rerun-if-changed={}", p.display());
        let name = p
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "    ({name:?}, include_str!({:?})),",
            p.display().to_string()
        );
    }
    out.push(']');
    let dest = PathBuf::from(std::env::var("OUT_DIR").unwrap_or_default()).join("icons.rs");
    if let Err(e) = std::fs::write(&dest, out) {
        panic!("no se pudo escribir {}: {e}", dest.display());
    }
}

fn main() {
    embed_icons();
    println!("cargo::rerun-if-changed=cpp");
    println!("cargo::rerun-if-changed=qml");
    println!("cargo::rerun-if-changed=build.rs");
    CxxQtBuilder::new_qml_module(
        QmlModule::new("com.antea.imedit")
            .qml_file(QmlFile::from("qml/Theme.qml").singleton(true))
            .qml_files([
                "qml/Main.qml",
                "qml/Icon.qml",
                "qml/Label.qml",
                "qml/BodyState.qml",
                "qml/Header.qml",
                "qml/Footer.qml",
                "qml/RailButton.qml",
                "qml/Chip.qml",
                "qml/Rail.qml",
                "qml/Workspace.qml",
                "qml/CropOverlay.qml",
                "qml/ExportPanel.qml",
                "qml/ShotHarness.qml",
            ])
            .depend("QtQuick")
            .depend("QtQuick.Shapes"),
    )
    .files([
        "src/canvas.rs",
        "src/palette.rs",
        "src/pixels.rs",
        "src/platform.rs",
    ])
    .include_dir("cpp")
    // QImage sin copia sobre píxeles del core y nodo del grafo de escena del lienzo.
    .cpp_file("cpp/pixels.cpp")
    .cpp_file("cpp/scene.cpp")
    // Metadatos de escritorio (app id en Wayland).
    .cpp_file("cpp/platform.cpp")
    .qt_module("Quick")
    .build();
}
