#pragma once
// Metadatos de escritorio (Wayland: desktopFileName = app id) que cxx-qt-lib no expone.
#include <QtCore/QString>

void imedit_init_app_metadata(const QString& display_name, const QString& desktop_file,
                              const QString& version);
