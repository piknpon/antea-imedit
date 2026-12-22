import QtQuick

// Estado especial del lienzo (vacío, cargando, error): columna centrada
// (portado de antea-view). Los textos se recortan al ancho disponible.
Column {
    id: root
    property string icon: ""
    property color iconColor: Theme.fgMuted
    property string title: ""
    property color titleColor: Theme.fg
    property string detail: ""
    property bool caps: false

    spacing: Theme.stackGap

    Icon {
        visible: root.icon !== ""
        anchors.horizontalCenter: parent.horizontalCenter
        name: root.icon
        size: Theme.iconState
        color: root.iconColor
    }
    Label {
        anchors.horizontalCenter: parent.horizontalCenter
        width: Math.min(implicitWidth, root.width)
        horizontalAlignment: Text.AlignHCenter
        elide: Text.ElideMiddle
        text: root.title
        color: root.titleColor
        font.pixelSize: root.caps ? Theme.fontLabel : Theme.fontEmpty
        font.letterSpacing: root.caps ? Theme.labelSpacing : 0
    }
    Label {
        visible: root.detail !== ""
        anchors.horizontalCenter: parent.horizontalCenter
        width: Math.min(implicitWidth, root.width)
        horizontalAlignment: Text.AlignHCenter
        elide: Text.ElideMiddle
        text: root.detail
        color: Theme.fgMuted
        font.pixelSize: Theme.fontBody
    }
}
