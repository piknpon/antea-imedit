import QtQuick
import QtQuick.Layouts
import com.antea.imedit

// Cabecera de 56 px (Docs/guia/ui-spec.md §2): icono-estado · IMEDIT │ archivo ·
// estado · metadatos │ píldora de zoom · x (única acción).
Rectangle {
    id: root
    required property EditorCanvas canvas
    readonly property bool failed: canvas.status === 3
    readonly property bool ready: canvas.status === 2
    signal closeRequested()

    implicitHeight: Theme.headerH
    color: Theme.bg

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.headerPad
        anchors.rightMargin: Theme.headerPad
        spacing: Theme.headerGap

        Icon {
            name: "image"
            size: Theme.iconHeader
            // El color hace de punto de estado (DESIGN §3).
            color: root.failed ? Theme.error : root.canvas.status === 1 ? Theme.tertiary : Theme.primary
        }
        Label {
            text: "IMEDIT"
            color: root.failed ? Theme.fgMuted : Theme.primary
            font.pixelSize: Theme.fontTitle
            font.bold: true
            font.letterSpacing: Theme.titleSpacing
        }
        Rectangle {
            Layout.preferredWidth: Theme.lineW
            Layout.preferredHeight: Theme.sepH
            color: Theme.outline
        }
        Label {
            Layout.fillWidth: true
            text: root.canvas.fileName
            font.pixelSize: Theme.fontValue
            elide: Text.ElideMiddle
        }
        // EDITADO · EXPORTADO · CAMBIÓ EN DISCO (nada si no hay ediciones).
        Label {
            visible: root.ready && root.canvas.docState > 0
            text: ["", "EDITADO", "EXPORTADO", "CAMBIÓ EN DISCO"][root.canvas.docState]
            color: root.canvas.docState === 2 ? Theme.success : Theme.tertiary
            font.pixelSize: Theme.fontSmall
            font.letterSpacing: Theme.labelSpacing
        }
        Label {
            visible: text !== "" && !root.failed
            text: root.canvas.metaLabel
            color: Theme.fgMuted
            font.pixelSize: Theme.fontSmall + 1
        }
        Rectangle {
            visible: root.ready
            Layout.preferredWidth: Theme.lineW
            Layout.preferredHeight: Theme.sepH
            color: Theme.outline
        }
        // Píldora de zoom (antea-view): AJUSTAR sobre surface/outline; ampliada,
        // surfaceHigh + 1 px primary. Ancho fijo para que la cabecera no baile.
        Rectangle {
            visible: root.ready
            implicitHeight: Theme.pillH
            implicitWidth: zoomWide.width + Theme.iconPill + Theme.pillGap + Theme.pillPad
            color: root.canvas.zoomed || zoomArea.containsMouse ? Theme.surfaceHigh : Theme.surface
            border.width: Theme.lineW
            border.color: root.canvas.zoomed ? Theme.primary : Theme.outline
            TextMetrics {
                id: zoomWide
                text: "AJUSTAR"
                font.family: Theme.font
                font.pixelSize: Theme.fontSmall
                font.letterSpacing: Theme.labelSpacing
            }
            Row {
                anchors.centerIn: parent
                spacing: Theme.pillGap
                Icon {
                    anchors.verticalCenter: parent.verticalCenter
                    name: root.canvas.zoomed ? "zoom-in" : "scan"
                    size: Theme.iconPill
                    color: root.canvas.zoomed ? Theme.primary : Theme.tertiary
                }
                Label {
                    anchors.verticalCenter: parent.verticalCenter
                    text: root.canvas.zoomLabel
                    color: root.canvas.zoomed ? Theme.primary : Theme.fg
                    font.pixelSize: Theme.fontSmall
                    font.letterSpacing: Theme.labelSpacing
                }
            }
            MouseArea {
                id: zoomArea
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: root.canvas.zoomed ? root.canvas.zoomFit() : root.canvas.zoomActual()
            }
        }
        Icon {
            name: "x"
            size: Theme.iconAction
            color: Theme.fgMuted
            MouseArea {
                anchors.fill: parent
                anchors.margins: -Theme.hitPad
                cursorShape: Qt.PointingHandCursor
                onClicked: root.closeRequested()
            }
        }
    }
}
