#include "pixels.h"
#include "imedit-qml/src/pixels.cxx.h"

namespace {
void release_hold(void* raw)
{
    // Recupera la Box y la suelta: libera el Arc (y, si era la última
    // referencia, los píxeles). Qt garantiza una sola llamada.
    rust::Box<PixelHold>::from_raw(static_cast<PixelHold*>(raw));
}
} // namespace

QImage imedit_wrap_pixels(const std::uint8_t* data, std::int32_t width, std::int32_t height,
                          std::int32_t bytes_per_line, std::int32_t format,
                          rust::Box<PixelHold> hold)
{
    PixelHold* raw = hold.into_raw();
    return QImage(data, width, height, bytes_per_line, static_cast<QImage::Format>(format),
                  &release_hold, raw);
}
