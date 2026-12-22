#pragma once
// Lo que cxx-qt-lib no expone de QtGui: metadatos de escritorio (Wayland:
// desktopFileName = app id) y el portapapeles con datos ya codificados.
#include <QtCore/QString>

#include <cstdint>

#include "rust/cxx.h"

void imedit_init_app_metadata(const QString& display_name, const QString& desktop_file,
                              const QString& version);

// Pone `png` (un PNG ya codificado fuera del hilo de Qt) en el portapapeles
// como `image/png`. `false` si no hay portapapeles o no hay datos.
bool imedit_copy_png(rust::Slice<const std::uint8_t> png);
