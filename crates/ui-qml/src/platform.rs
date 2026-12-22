//! Puente mínimo a QtGui: metadatos de escritorio (app id en Wayland) y portapapeles.

#[cxx_qt::bridge]
pub mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;

        include!("platform.h");
        fn imedit_init_app_metadata(display_name: &QString, desktop_file: &QString, version: &QString);
        fn imedit_copy_png(png: &[u8]) -> bool;
    }
}

use cxx_qt_lib::QString;

pub fn init_app_metadata(display_name: &str, desktop_file: &str, version: &str) {
    ffi::imedit_init_app_metadata(
        &QString::from(display_name),
        &QString::from(desktop_file),
        &QString::from(version),
    );
}

/// Pone un PNG ya codificado en el portapapeles (`image/png`). Solo en el hilo de Qt.
pub fn copy_png(png: &[u8]) -> bool {
    ffi::imedit_copy_png(png)
}
