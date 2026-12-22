import QtQuick
import com.antea.imedit

// Línea inferior única de 38 px (Docs/guia/ui-spec.md §2). Prioridad:
// confirmación (tertiary) > aviso temporal (success/error) > archivo cambiado
// (tertiary) > ayuda de teclas (fgMuted). Todos los textos los compone Rust;
// el pie le dice cuántos caracteres caben para que la ayuda no se corte.
Rectangle {
    id: root
    required property EditorCanvas canvas
    /// Una capa modal tapa la ventana (sus teclas están en su propio pie).
    property bool covered: false

    readonly property int kind: canvas.confirmText !== "" ? 3
                              : canvas.message !== "" ? (canvas.messageKind === 2 ? 2 : canvas.messageKind === 1 ? 1 : 0)
                              : canvas.fileChanged ? 3
                              : -1

    implicitHeight: Theme.footerH
    color: Theme.bg

    TextMetrics {
        id: charW
        text: "0"
        font.family: Theme.font
        font.pixelSize: Theme.fontSmall + 1
    }
    Binding {
        target: root.canvas
        property: "footerChars"
        value: Math.floor((root.width - 2 * Theme.headerPad) / Math.max(1, charW.advanceWidth))
    }

    Label {
        anchors.fill: parent
        anchors.leftMargin: Theme.headerPad
        anchors.rightMargin: Theme.headerPad
        horizontalAlignment: Text.AlignHCenter
        elide: Text.ElideRight
        font.pixelSize: Theme.fontSmall + 1
        text: root.covered ? ""
            : root.canvas.confirmText !== "" ? root.canvas.confirmText
            : root.canvas.message !== "" ? root.canvas.message
            : root.canvas.fileChanged ? "El archivo cambió en disco · R recargar (pierde la edición) · esc ignorar"
            : root.canvas.helpLabel
        color: root.kind === 3 ? Theme.tertiary
             : root.kind === 2 ? Theme.error
             : root.kind === 1 ? Theme.success
             : Theme.fgMuted
    }
}
