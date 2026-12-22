import QtQuick

// Texto base: fuente del tema, renderizado nativo (nítido en la interfaz).
// El texto anotado sobre la imagen usa QtRendering (ver Workspace.qml).
Text {
    color: Theme.fg
    font.family: Theme.font
    font.pixelSize: Theme.fontSize
    renderType: Text.NativeRendering
    elide: Text.ElideRight
    verticalAlignment: Text.AlignVCenter
}
