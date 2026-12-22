//! antea-imedit: interfaz QML sobre `imedit-core`.
//!
//! Este crate es el **puente**: tipos QML que traducen el estado del core y
//! capturan eventos. Ninguna decodificación, redimensionado ni escritura ocurre
//! en el hilo de Qt.

mod canvas;
mod cli;
mod engine;
mod fonts;
mod format;
mod icons;
mod palette;
mod pixels;
mod platform;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};

fn main() {
    match cli::parse_args(std::env::args_os().skip(1)) {
        cli::Action::Help => {
            print!("{}", cli::help_text());
            return;
        }
        cli::Action::Version => {
            println!("{}", cli::version_text());
            return;
        }
        cli::Action::Run(path) => cli::set_initial_path(path),
    }

    let mut app = QGuiApplication::new();
    if let Some(a) = app.as_mut() {
        a.set_application_name(&QString::from("antea-imedit"));
    }
    platform::init_app_metadata("Antea imedit", "antea-imedit", env!("CARGO_PKG_VERSION"));

    let mut qml = QQmlApplicationEngine::new();
    if let Some(e) = qml.as_mut() {
        e.load(&QUrl::from("qrc:/qt/qml/com/antea/imedit/qml/Main.qml"));
    }
    if let Some(a) = app.as_mut() {
        a.exec();
    }
    drop(qml);
    engine::shutdown();
}
