import QtQuick
import QtQuick.Layouts
import com.antea.imedit

// Barra lateral de herramientas (56 px; Docs/guia/ui-spec.md §3). Arriba, en un
// Flickable: herramientas y opciones de la herramienta activa. Abajo, anclados:
// deshacer, rehacer y exportar. Solo presentación: el estado vive en Main.
Rectangle {
    id: root
    required property EditorCanvas canvas
    property int tool: 0
    property int inkIndex: 0
    property int sizePreset: 1
    property bool fillOn: false
    property int aspectIndex: 0
    property bool aspectSwap: false
    readonly property bool ready: canvas.status === 2
    readonly property bool inked: tool >= 2
    readonly property bool sized: tool >= 2

    signal toolRequested(int t)
    signal inkRequested(int i)
    signal sizeRequested(int p)
    signal fillToggled()
    signal aspectRequested(int i)
    signal undoRequested()
    signal redoRequested()
    signal exportRequested()

    implicitWidth: Theme.railW
    color: Theme.bg

    component Sep: Item {
        Layout.alignment: Qt.AlignHCenter
        implicitWidth: Theme.railSepW
        implicitHeight: 2 * Theme.railSepPad + Theme.lineW
        Rectangle { anchors.centerIn: parent; width: parent.width; height: Theme.lineW; color: Theme.outline }
    }

    Rectangle { anchors.right: parent.right; width: Theme.lineW; height: parent.height; color: Theme.outline }

    Flickable {
        id: flick
        anchors { left: parent.left; right: parent.right; top: parent.top; bottom: bottomGroup.top }
        anchors.rightMargin: Theme.lineW
        contentHeight: top.implicitHeight + 2 * Theme.railSepPad
        boundsBehavior: Flickable.StopAtBounds
        clip: true
        interactive: root.ready

        ColumnLayout {
            id: top
            y: Theme.railSepPad
            width: parent.width
            spacing: 0

            Repeater {
                model: [["hand", 0], ["crop", 1]]
                RailButton {
                    required property var modelData
                    icon: modelData[0]
                    active: root.tool === modelData[1]
                    enabledAction: root.ready
                    onClicked: root.toolRequested(modelData[1])
                }
            }
            Sep {}
            Repeater {
                model: [["pen", 2], ["square", 3], ["circle", 4], ["type", 5]]
                RailButton {
                    required property var modelData
                    icon: modelData[0]
                    active: root.tool === modelData[1]
                    enabledAction: root.ready
                    onClicked: root.toolRequested(modelData[1])
                }
            }
            Sep { visible: root.tool > 0 }

            // Tinta: rejilla 2×4 de muestras (roles + blanco y negro).
            Grid {
                visible: root.inked
                Layout.alignment: Qt.AlignHCenter
                columns: 2
                spacing: Theme.swatchGap
                Repeater {
                    model: Theme.ink.length
                    Item {
                        id: cell
                        required property int index
                        width: Theme.swatchRing
                        height: Theme.swatchRing
                        Rectangle {
                            anchors.fill: parent
                            color: "transparent"
                            border.width: root.inkIndex === cell.index ? 2 : swatchArea.containsMouse ? Theme.lineW : 0
                            border.color: root.inkIndex === cell.index ? Theme.primary : Theme.fgMuted
                        }
                        Rectangle {
                            anchors.centerIn: parent
                            width: Theme.swatch
                            height: Theme.swatch
                            color: Theme.ink[cell.index]
                            border.width: Theme.lineW
                            border.color: Theme.outline
                        }
                        MouseArea {
                            id: swatchArea
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: root.inkRequested(cell.index)
                        }
                    }
                }
            }
            Sep { visible: root.sized }

            // Grosor (lápiz y formas) o tamaño (texto): 3 chips.
            Repeater {
                model: root.sized ? 3 : 0
                Chip {
                    id: sizeChip
                    required property int index
                    Layout.alignment: Qt.AlignHCenter
                    Layout.bottomMargin: index < 2 ? Theme.chipGap : 0
                    active: root.sizePreset === index
                    onClicked: root.sizeRequested(index)
                    Rectangle {
                        visible: root.tool !== 5
                        anchors.centerIn: parent
                        width: Theme.sizeSampleW
                        height: Theme.sizeSampleH[sizeChip.index]
                        color: Theme.fg
                    }
                    Label {
                        visible: root.tool === 5
                        anchors.centerIn: parent
                        text: "a"
                        font.pixelSize: Theme.textSampleSize[sizeChip.index]
                    }
                }
            }
            // Relleno (formas).
            Chip {
                visible: root.tool === 3 || root.tool === 4
                Layout.topMargin: Theme.chipGap
                Layout.alignment: Qt.AlignHCenter
                active: root.fillOn
                onClicked: root.fillToggled()
                Icon {
                    anchors.centerIn: parent
                    name: "fill"
                    size: Theme.iconAction
                    color: root.fillOn ? Theme.primary : Theme.fgMuted
                }
            }
            // Relación de aspecto (recorte).
            Repeater {
                model: root.tool === 1 ? 4 : 0
                Chip {
                    id: aspectChip
                    required property int index
                    Layout.alignment: Qt.AlignHCenter
                    Layout.bottomMargin: index < 3 ? Theme.chipGap : 0
                    active: root.aspectIndex === index
                    onClicked: root.aspectRequested(index)
                    Label {
                        anchors.centerIn: parent
                        text: root.aspectSwap ? ["LIBRE", "1:1", "3:4", "9:16"][aspectChip.index]
                                              : ["LIBRE", "1:1", "4:3", "16:9"][aspectChip.index]
                        font.pixelSize: Theme.fontSmall
                        font.letterSpacing: 1
                        color: aspectChip.active ? Theme.fg : Theme.fgMuted
                    }
                }
            }
        }
    }

    // Tramo indicador de desplazamiento (como en el lienzo): solo si las opciones no caben.
    Rectangle {
        visible: flick.contentHeight > flick.height
        x: root.width - Theme.lineW - Theme.accentW
        y: flick.y + flick.visibleArea.yPosition * flick.height
        width: Theme.accentW
        height: Math.max(Theme.indicatorMin, flick.visibleArea.heightRatio * flick.height)
        color: Theme.fgMuted
    }

    ColumnLayout {
        id: bottomGroup
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        anchors.rightMargin: Theme.lineW
        anchors.bottomMargin: Theme.railSepPad
        spacing: 0
        Sep {}
        // Deshacer y rehacer en una fila: deja sitio a las opciones de la herramienta.
        RowLayout {
            spacing: 0
            RailButton {
                implicitWidth: Theme.railW / 2
                icon: "undo"
                enabledAction: root.ready && root.canvas.canUndo
                onClicked: root.undoRequested()
            }
            RailButton {
                implicitWidth: Theme.railW / 2
                icon: "redo"
                enabledAction: root.ready && root.canvas.canRedo
                onClicked: root.redoRequested()
            }
        }
        RailButton {
            icon: "download"
            enabledAction: root.ready
            restColor: root.canvas.dirty ? Theme.fg : Theme.fgMuted
            onClicked: root.exportRequested()
        }
    }
}
