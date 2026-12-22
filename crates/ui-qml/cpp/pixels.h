#pragma once
// QImage sin copia sobre píxeles del core (ver src/pixels.rs). Portado de antea-view.
#include <QtGui/QImage>
#include <cstdint>
#include "rust/cxx.h"

struct PixelHold;

// Envuelve `data` (filas empaquetadas, stride = bytes_per_line) sin copiar.
// `hold` mantiene vivo el `Arc` de Rust dueño de los píxeles; Qt lo libera
// con la función de limpieza cuando muere la última copia del QImage.
QImage imedit_wrap_pixels(const std::uint8_t* data, std::int32_t width, std::int32_t height,
                          std::int32_t bytes_per_line, std::int32_t format,
                          rust::Box<PixelHold> hold);
