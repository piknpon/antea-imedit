import QtQuick

// Chip compacto (44×28) con las reglas de OptionChip: activo = surfaceHigh +
// 2 px primary; reposo = 1 px outline. El contenido lo pone quien lo usa.
Rectangle {
    id: root
    property bool active: false
    default property alias content: holder.data
    signal clicked()

    implicitWidth: Theme.chipW
    implicitHeight: Theme.chipH
    color: active ? Theme.surfaceHigh : area.containsMouse ? Theme.surface : "transparent"
    border.width: active ? 2 : Theme.lineW
    border.color: active ? Theme.primary : Theme.outline

    Item { id: holder; anchors.fill: parent }
    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: root.clicked()
    }
}
