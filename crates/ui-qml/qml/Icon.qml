import QtQuick

// Icono monocromático (24×24, trazo 1,75) teñido con un color del tema
// (DESIGN §6). El puente entrega el SVG ya coloreado: sin efectos gráficos.
// Rasterizado a 2× del tamaño mostrado (DESIGN §10).
Item {
    id: root
    property string name
    property int size: 16
    property color color: Theme.fg

    implicitWidth: size
    implicitHeight: size

    Image {
        anchors.fill: parent
        sourceSize: Qt.size(root.size * 2, root.size * 2)
        smooth: true
        source: root.name === "" ? "" : Theme.iconUrl(root.name, root.color)
    }
}
