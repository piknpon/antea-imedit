import QtQuick
import QtQuick.Layouts
import com.antea.imedit

// Panel de exportar (Docs/guia/ui-spec.md §5, modelo TimeoutPanel): capa con
// velo y marco centrado de min(680, ancho − 120) con 3 px primary. Formato,
// calidad (JPEG), tamaño (nunca amplía) y destino; píldora EXPORTAR /
// EXPORTANDO / CONFIRMAR. Sobrescribir (el original o un archivo que ya
// existe) pide confirmar. Toda la E/S la hace el core fuera de la GUI.
Item {
    id: root
    required property EditorCanvas canvas
    property bool open: false
    property int format: 0                 // 0 PNG · 1 JPEG · 2 WebP
    property int qualityIndex: 8           // 90
    property int sizeIndex: 0              // == sides.length → ORIGINAL
    property int row: 0                    // 0 calidad · 1 tamaño · 2 destino
    property string dest: ""
    property bool destEdited: false
    property bool editingPath: false
    property bool confirming: false
    property bool waiting: false
    property string error: ""
    /// Enter llegó antes de saber si el destino existe: exportar al saberlo.
    property bool startWhenChecked: false

    readonly property var qualities: [30, 40, 50, 60, 70, 75, 80, 85, 90, 93, 95, 100]
    readonly property var exts: ["png", "jpg", "webp"]
    readonly property int outW: canvas.hasCrop ? canvas.cropW : canvas.imageWidth
    readonly property int outH: canvas.hasCrop ? canvas.cropH : canvas.imageHeight
    /// Lados largos menores que el original, de menor a mayor (equivale a `--fit`:
    /// nunca amplía). A la derecha de la escalera, ORIGINAL (más grande = más a la derecha).
    readonly property var sides: [800, 1024, 1280, 1600, 1920, 2560, 3840].filter(s => s < Math.max(outW, outH))
    readonly property bool original: sizeIndex >= sides.length
    readonly property var targetSize: {
        if (original) return [outW, outH]
        const l = sides[sizeIndex]
        return outW >= outH ? [l, Math.max(1, Math.round(outH * l / outW))] : [Math.max(1, Math.round(outW * l / outH)), l]
    }
    readonly property bool isOriginal: canvas.isSource(dest)
    readonly property bool overwrites: isOriginal || canvas.destExists
    readonly property bool busy: canvas.exporting
    readonly property var rows: format === 1 ? [0, 1, 2] : [1, 2]
    readonly property string destName: dest.substring(dest.lastIndexOf("/") + 1)

    visible: open

    function show() {
        error = ""; confirming = false; editingPath = false
        if (!destEdited) dest = canvas.defaultExportPath(exts[format])
        sizeIndex = sides.length
        canvas.probeDest(dest)
        row = rows[0]
        open = true
    }
    function close() { open = false; confirming = false; editingPath = false; startWhenChecked = false }

    function setFormat(f) {
        format = f
        if (!destEdited) { dest = canvas.defaultExportPath(exts[f]); canvas.probeDest(dest) }
        if (rows.indexOf(row) < 0) row = rows[0]
    }

    function start() {
        if (busy) return
        if (canvas.destChecking) { startWhenChecked = true; return }
        if (overwrites && !confirming) { confirming = true; confirmTimer.restart(); return }
        confirming = false
        error = ""
        waiting = true
        canvas.exportTo(dest, format, qualities[qualityIndex],
                        original ? 0 : targetSize[0], original ? 0 : targetSize[1], isOriginal)
    }

    // La confirmación caduca sola a los 3 s (un disparo, sin animación).
    Timer { id: confirmTimer; interval: 3000; onTriggered: root.confirming = false }

    Connections {
        target: root.canvas
        function onDestCheckingChanged() {
            if (!root.canvas.destChecking && root.startWhenChecked) { root.startWhenChecked = false; root.start() }
        }
        function onExportingChanged() {
            if (root.canvas.exporting || !root.waiting) return
            root.waiting = false
            if (root.canvas.messageKind === 1) root.close()
            else root.error = root.canvas.message
        }
    }

    /// Teclado del panel (Docs/guia/ui-spec.md §5). Consume todas las teclas.
    function handleKey(e) {
        if (editingPath) return true     // las teclas son del campo de la ruta
        const k = e.key
        if (k === Qt.Key_Escape || k === Qt.Key_Q) {
            if (confirming) { confirming = false; return true }
            if (busy) { if (k === Qt.Key_Escape) { canvas.cancelExport(); waiting = false } return true }
            close(); return true
        }
        if (busy) return true
        if (confirming) {
            if (k === Qt.Key_Return || k === Qt.Key_Enter) start()
            else confirming = false      // cualquier otra tecla cancela la confirmación
            return true
        }
        const i = rows.indexOf(row)
        switch (k) {
        case Qt.Key_Return: case Qt.Key_Enter: start(); return true
        case Qt.Key_J: case Qt.Key_Down: row = rows[Math.min(rows.length - 1, i + 1)]; return true
        case Qt.Key_K: case Qt.Key_Up: row = rows[Math.max(0, i - 1)]; return true
        case Qt.Key_H: case Qt.Key_Left: step(-1); return true
        case Qt.Key_L: case Qt.Key_Right: step(1); return true
        case Qt.Key_F: setFormat((format + 1) % 3); return true
        case Qt.Key_E: beginPath(); return true
        }
        return true
    }
    function step(d) {
        if (row === 0) qualityIndex = Math.max(0, Math.min(qualities.length - 1, qualityIndex + d))
        else if (row === 1) sizeIndex = Math.max(0, Math.min(sides.length, sizeIndex + d))
    }
    function beginPath() {
        row = 2
        editingPath = true
        pathInput.text = dest
        pathInput.forceActiveFocus()
    }
    function endPath(commit) {
        if (commit && pathInput.text.trim() !== "") {
            dest = pathInput.text.trim()
            destEdited = true
            canvas.probeDest(dest)
        }
        editingPath = false
        root.forceActiveFocus()
    }

    // Velo: clic fuera = cerrar.
    Rectangle {
        anchors.fill: parent
        color: Theme.veil
        MouseArea { anchors.fill: parent; onClicked: if (!root.busy) root.close() }
    }

    Rectangle {
        id: frame
        anchors.centerIn: parent
        width: Math.min(Theme.panelW, root.width - 120)
        height: body.implicitHeight + 2 * Theme.panelPad
        color: Theme.bg
        border.width: Theme.accentW
        border.color: Theme.primary
        MouseArea { anchors.fill: parent }   // dentro no se propaga

        ColumnLayout {
            id: body
            anchors.fill: parent
            anchors.margins: Theme.panelPad
            spacing: Theme.panelGap

            // Cabecera: icono + EXPORTAR + píldora de estado/acción (TimeoutPanel).
            RowLayout {
                Layout.fillWidth: true
                spacing: Theme.headerGap
                Icon { name: "download"; size: Theme.iconHeader; color: Theme.primary }
                Label {
                    Layout.fillWidth: true
                    text: "EXPORTAR"
                    color: Theme.primary
                    font.pixelSize: Theme.fontTitle
                    font.bold: true
                    font.letterSpacing: Theme.titleSpacing
                }
                Rectangle {
                    readonly property color tone: root.busy || root.confirming ? Theme.tertiary : Theme.primary
                    implicitHeight: Theme.pillH
                    implicitWidth: pillText.implicitWidth + Theme.pillPad + 4
                    color: pillArea.containsMouse && !root.busy ? Theme.surfaceHigh : "transparent"
                    border.width: 2
                    border.color: tone
                    Label {
                        id: pillText
                        anchors.centerIn: parent
                        text: root.busy ? "EXPORTANDO" : root.confirming ? "CONFIRMAR" : "EXPORTAR"
                        color: parent.tone
                        font.pixelSize: Theme.fontSmall + 1
                        font.letterSpacing: Theme.labelSpacing
                    }
                    MouseArea {
                        id: pillArea
                        anchors.fill: parent
                        hoverEnabled: true
                        enabled: !root.busy
                        cursorShape: Qt.PointingHandCursor
                        onClicked: root.start()
                    }
                }
            }
            Label {
                Layout.fillWidth: true
                font.pixelSize: Theme.fontBody
                color: root.busy ? Theme.fgMuted : Theme.fg
                wrapMode: Text.WordWrap
                elide: Text.ElideNone
                text: {
                    if (root.busy) return "Componiendo y escribiendo…"
                    const n = root.canvas.commandCount
                    const notes = n === 0 ? "" : n + (n === 1 ? " anotación" : " anotaciones")
                    const extra = root.canvas.hasCrop ? ", con el recorte" + (notes !== "" ? " y " + notes : "")
                                : notes !== "" ? ", con " + notes : ""
                    return "Se guardará como " + root.destName + ": " + root.targetSize[0] + "×" + root.targetSize[1]
                         + ", " + ["PNG sin pérdida", "JPEG calidad " + root.qualities[root.qualityIndex], "WebP sin pérdida"][root.format]
                         + extra + "."
                }
            }
            Rectangle { Layout.fillWidth: true; Layout.preferredHeight: Theme.lineW; color: Theme.outline }

            Label {
                text: "FORMATO"
                color: Theme.fgMuted
                font.pixelSize: Theme.fontSmall
                font.letterSpacing: Theme.labelSpacing
            }
            RowLayout {
                Layout.fillWidth: true
                spacing: Theme.stackGap
                opacity: root.busy ? Theme.disabledOpacity : 1
                Repeater {
                    model: [["PNG", "sin pérdida"], ["JPEG", "con pérdida"], ["WEBP", "sin pérdida"]]
                    Rectangle {
                        required property var modelData
                        required property int index
                        readonly property bool active: root.format === index
                        Layout.fillWidth: true
                        implicitHeight: Theme.formatChipH
                        color: active ? Theme.surfaceHigh : fArea.containsMouse ? Theme.surface : "transparent"
                        border.width: active ? 2 : Theme.lineW
                        border.color: active ? Theme.primary : Theme.outline
                        Column {
                            anchors.centerIn: parent
                            Label { anchors.horizontalCenter: parent.horizontalCenter; text: modelData[0]; font.pixelSize: Theme.fontValue; font.bold: true }
                            Label { anchors.horizontalCenter: parent.horizontalCenter; text: modelData[1]; color: Theme.fgMuted; font.pixelSize: Theme.fontSmall }
                        }
                        MouseArea { id: fArea; anchors.fill: parent; hoverEnabled: true; enabled: !root.busy; cursorShape: Qt.PointingHandCursor; onClicked: root.setFormat(index) }
                    }
                }
            }

            Label {
                text: "AJUSTES"
                color: Theme.fgMuted
                font.pixelSize: Theme.fontSmall
                font.letterSpacing: Theme.labelSpacing
            }

            component SettingRow: Rectangle {
                id: settingRow
                property int rowId: 0
                property string icon
                property string label
                property string value
                property color valueColor: Theme.fg
                property bool disabled: false
                default property alias control: holder.data
                readonly property bool current: root.row === rowId && !disabled
                Layout.fillWidth: true
                implicitHeight: Theme.settingRowH
                opacity: disabled || root.busy ? Theme.disabledOpacity : 1
                color: current ? Theme.surfaceHigh : "transparent"
                border.width: Theme.lineW
                border.color: current ? Theme.primary : Theme.outline
                MouseArea { anchors.fill: parent; enabled: !settingRow.disabled && !root.busy; onClicked: root.row = settingRow.rowId }
                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: Theme.headerPad
                    anchors.rightMargin: Theme.headerPad
                    spacing: Theme.headerGap
                    Icon { name: settingRow.icon; size: Theme.iconCell; color: settingRow.current ? Theme.primary : Theme.fgMuted }
                    Label { Layout.preferredWidth: Theme.settingLabelW - Theme.iconCell - Theme.headerGap; text: settingRow.label; font.pixelSize: Theme.fontValue }
                    Item { id: holder; Layout.fillWidth: true; Layout.fillHeight: true }
                    Label {
                        Layout.preferredWidth: Theme.settingValueW
                        horizontalAlignment: Text.AlignRight
                        text: settingRow.value
                        color: settingRow.valueColor
                        font.pixelSize: Theme.fontSetting
                        font.bold: true
                    }
                }
            }

            // Escalera de tramos (TimeoutPanel): llena el hueco de la fila.
            component Ladder: Row {
                id: ladder
                property int count: 0
                property int current: 0
                signal picked(int i)
                width: parent ? parent.width : 0
                anchors.verticalCenter: parent ? parent.verticalCenter : undefined
                spacing: Theme.ladderGap
                Repeater {
                    model: ladder.count
                    Rectangle {
                        required property int index
                        anchors.verticalCenter: parent.verticalCenter
                        width: Math.max(Theme.ladderMinW, (ladder.width - Theme.ladderGap * (ladder.count - 1)) / Math.max(1, ladder.count))
                        height: index === ladder.current ? Theme.ladderOnH : Theme.ladderH
                        color: index === ladder.current ? Theme.primary : index < ladder.current ? Theme.fgMuted : Theme.outline
                        MouseArea { anchors.fill: parent; anchors.margins: -2; cursorShape: Qt.PointingHandCursor; onClicked: ladder.picked(index) }
                    }
                }
            }

            SettingRow {
                rowId: 0
                icon: "gauge"
                label: "Calidad"
                disabled: root.format !== 1
                value: root.format === 1 ? String(root.qualities[root.qualityIndex]) : "sin pérdida"
                valueColor: root.format === 1 ? Theme.fg : Theme.fgMuted
                Ladder { count: root.qualities.length; current: root.qualityIndex; onPicked: i => root.qualityIndex = i }
            }
            SettingRow {
                rowId: 1
                icon: "maximize"
                label: "Tamaño"
                value: root.original ? "ORIGINAL" : root.targetSize[0] + "×" + root.targetSize[1]
                Ladder { count: root.sides.length + 1; current: root.sizeIndex; onPicked: i => root.sizeIndex = i }
            }
            SettingRow {
                rowId: 2
                icon: "folder"
                label: "Destino"
                value: root.isOriginal ? "ORIGINAL" : root.canvas.destExists ? "EXISTE" : ""
                valueColor: root.isOriginal ? Theme.error : Theme.tertiary
                Label {
                    visible: !root.editingPath
                    anchors.fill: parent
                    text: root.dest.replace(/^\/home\/[^/]+/, "~")
                    font.pixelSize: Theme.fontBody
                    elide: Text.ElideMiddle
                }
                Row {
                    visible: root.editingPath
                    anchors.fill: parent
                    spacing: Theme.pillGap
                    Label { id: pathPrompt; anchors.verticalCenter: parent.verticalCenter; text: "ruta ›"; color: Theme.primary; font.pixelSize: Theme.fontBody }
                    TextInput {
                        id: pathInput
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width - pathPrompt.width - Theme.pillGap
                        color: Theme.fg
                        font.family: Theme.font
                        font.pixelSize: Theme.fontBody
                        clip: true
                        cursorDelegate: Rectangle { width: Theme.cursorW; color: Theme.primary }
                        Keys.onPressed: e => {
                            if (e.key === Qt.Key_Return || e.key === Qt.Key_Enter) root.endPath(true)
                            else if (e.key === Qt.Key_Escape) root.endPath(false)
                            else if (e.key === Qt.Key_U && (e.modifiers & Qt.ControlModifier)) pathInput.text = ""
                            else return
                            e.accepted = true
                        }
                    }
                }
            }

            // Aviso: confirmación (tertiary) o error (error). Las teclas, en el pie.
            Label {
                visible: root.confirming || root.error !== ""
                Layout.fillWidth: true
                wrapMode: Text.WordWrap
                elide: Text.ElideNone
                font.pixelSize: Theme.fontBody
                color: root.confirming ? Theme.tertiary : Theme.error
                text: root.confirming
                      ? "Sobrescribir " + root.destName + (root.isOriginal ? " (el original)" : " (ya existe)")
                      : root.error
            }
            Label {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                font.pixelSize: Theme.fontSmall + 1
                color: Theme.fgMuted
                text: root.busy ? "esc cancelar"
                    : root.confirming ? "enter confirmar · esc cancelar"
                    : root.editingPath ? "enter confirmar · ctrl+u borrar · esc cancelar"
                    : (root.format === 1 ? "j k fila · h l valor" : "j k fila · h l tamaño") + " · f formato · e editar ruta · enter exportar · esc q volver"
            }
        }
    }
}
