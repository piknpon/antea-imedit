#include "platform.h"

#include <QtCore/QCoreApplication>
#include <QtGui/QGuiApplication>

void imedit_init_app_metadata(const QString& display_name, const QString& desktop_file,
                              const QString& version)
{
    QGuiApplication::setApplicationDisplayName(display_name);
    QGuiApplication::setDesktopFileName(desktop_file);
    QCoreApplication::setApplicationVersion(version);
}
