#include "platform.h"

#include <QtCore/QByteArray>
#include <QtCore/QCoreApplication>
#include <QtCore/QMimeData>
#include <QtGui/QClipboard>
#include <QtGui/QGuiApplication>

void imedit_init_app_metadata(const QString& display_name, const QString& desktop_file,
                              const QString& version)
{
    QGuiApplication::setApplicationDisplayName(display_name);
    QGuiApplication::setDesktopFileName(desktop_file);
    QCoreApplication::setApplicationVersion(version);
}

bool imedit_copy_png(rust::Slice<const std::uint8_t> png)
{
    QClipboard* cb = QGuiApplication::clipboard();
    if (cb == nullptr || png.empty()) {
        return false;
    }
    // Bytes ya codificados: Qt no tiene que convertir nada al pegar (un QImage
    // haría que Qt codificase el PNG en el hilo principal en cada petición).
    auto* md = new QMimeData;
    md->setData(QStringLiteral("image/png"),
                QByteArray(reinterpret_cast<const char*>(png.data()), static_cast<qsizetype>(png.size())));
    cb->setMimeData(md); // el portapapeles pasa a ser su dueño
    return true;
}
