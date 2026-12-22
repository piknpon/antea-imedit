//! Puente mínimo a QtGui para los metadatos de escritorio (app id en Wayland).

#[cxx_qt::bridge]
pub mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;

        include!("platform.h");
        fn imedit_init_app_metadata(display_name: &QString, desktop_file: &QString, version: &QString);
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
