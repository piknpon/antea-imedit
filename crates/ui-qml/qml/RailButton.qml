import QtQuick

// Botón de la barra lateral (56×36, icono 18). Activo: surfaceHigh + barra
// izquierda de 3 px primary + icono primary. Hover: surface + icono fg.
// Reposo: transparente + fgMuted. Sin efecto posible: opacidad 0,35.
// Sin transiciones ni tooltips: las teclas están en el pie.
Rectangle {
    id: root
    property string icon
    property bool active: false
    property bool enabledAction: true
    /// Color del icono en reposo (p. ej. exportar con ediciones: fg).
    property color restColor: Theme.fgMuted
    signal clicked()

    implicitWidth: Theme.railW
    implicitHeight: Theme.toolH
    opacity: enabledAction ? 1 : Theme.disabledOpacity
    color: active ? Theme.surfaceHigh : area.containsMouse && enabledAction ? Theme.surface : "transparent"

    Rectangle {
        visible: root.active
        width: Theme.accentW
        height: parent.height
        color: Theme.primary
    }
    Icon {
        anchors.centerIn: parent
        name: root.icon
        size: Theme.iconTool
        color: root.active ? Theme.primary : area.containsMouse && root.enabledAction ? Theme.fg : root.restColor
    }
    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        enabled: root.enabledAction
        cursorShape: Qt.PointingHandCursor
        onClicked: root.clicked()
    }
}
