import QtQuick
import QtQuick.Layouts
import QtQuick.Window
import com.antea.imedit

// Ventana de antea-imedit (Docs/guia/ui-spec.md §1): marco de acento (3 px
// primary con foco; outline sin foco o con el panel de exportar abierto),
// cabecera 56 · [barra lateral 56 | lienzo] · pie 38. Aquí vive el estado de
// presentación (herramienta, tinta, preajustes) y el teclado (§6); el estado
// del documento vive en Rust (EditorCanvas).
Window {
    id: win
    width: 1180
    height: 720
    minimumWidth: Theme.minWidth
    minimumHeight: Theme.minHeight
    visible: true
    color: Theme.bg
    title: canvas.fileName === "" ? "Antea Imedit"
         : canvas.fileName + (canvas.dirty ? " (editado)" : "") + " — Antea Imedit"

    readonly property EditorCanvas canvas: workspace.canvas
    readonly property bool ready: canvas.status === 2
    readonly property bool isFullScreen: win.visibility === Window.FullScreen

    // Estado de presentación.
    property int tool: 0
    property int inkIndex: 0
    property int sizePreset: 1
    property bool fillOn: false
    property int aspectIndex: 0
    property bool aspectSwap: false
    readonly property var aspect: {
        const base = [[0, 0], [1, 1], [4, 3], [16, 9]][aspectIndex]
        return aspectSwap ? [base[1], base[0]] : base
    }

    Component.onCompleted: canvas.openArgs()
    // `A` (orientación) solo hace algo con 4:3 y 16:9.
    Binding { target: win.canvas; property: "aspectOrientable"; value: win.aspectIndex >= 2 }
    // La paleta y el archivo se comprueban por evento (al recuperar el foco), nunca por sondeo.
    onActiveChanged: if (active) { Theme.refresh(); canvas.checkReload() }

    function setTool(t) {
        if (t === tool) return
        // Cambiar de herramienta aplica el recorte pendiente (C10).
        if (tool === 1) workspace.crop.apply()
        workspace.cancelGesture()
        tool = t
    }
    function cycleInk(d) { inkIndex = (inkIndex + d + Theme.ink.length) % Theme.ink.length }
    function cycleSize(d) { sizePreset = Math.max(0, Math.min(2, sizePreset + d)) }
    // Vías de salida (format::QUIT_BY_*): cada una confirma repitiendo su gesto.
    readonly property int quitByKey: 0
    readonly property int quitByEscape: 1
    readonly property int quitByClose: 2
    // Salida ya aprobada: `onClosing` no vuelve a preguntar.
    property bool quitting: false
    function quit(via) {
        if (!canvas.requestQuit(via)) return
        quitting = true
        Qt.quit()
    }
    // Cerrar desde el compositor (✕, atajo del gestor de ventanas) pasa por la misma
    // confirmación: con ediciones sin exportar, hay que cerrar otra vez antes de 3 s.
    onClosing: close => {
        if (quitting) return
        if (canvas.requestQuit(quitByClose)) quitting = true
        else close.accepted = false
    }
    function toggleFullScreen() { win.visibility = win.isFullScreen ? Window.Windowed : Window.FullScreen }
    function openExport() { if (win.ready) exportPanel.show() }

    /// Cadena de `Esc` por capas (Docs/guia/ui-spec.md §6): una capa por pulsación.
    function escapeLayer() {
        // Salir pedido con Esc: la 2.ª Esc confirma (DESIGN §8); el resto de confirmaciones se cancelan.
        if (canvas.quitPending()) { quit(quitByEscape); return }
        if (canvas.cancelConfirm()) return
        if (workspace.cancelGesture()) return
        if (tool === 1 && workspace.crop.discard()) return
        if (canvas.ignoreFileChange()) return
        if (tool !== 0) { setTool(0); return }
        if (canvas.zoomed) { canvas.zoomFit(); return }
        if (win.isFullScreen) { toggleFullScreen(); return }
        quit(quitByEscape)
    }

    /// Teclado global. `true` si consumió la tecla.
    function handleKey(e) {
        if (exportPanel.open) return exportPanel.handleKey(e)
        const k = e.key
        const ctrl = (e.modifiers & Qt.ControlModifier) !== 0
        const shift = (e.modifiers & Qt.ShiftModifier) !== 0
        if (k === Qt.Key_Escape) { escapeLayer(); return true }
        if (k === Qt.Key_F11) { toggleFullScreen(); return true }
        if (k === Qt.Key_Q && !ctrl) { quit(quitByKey); return true }
        if (!win.ready) return false
        // Durante una confirmación solo cuenta la tecla que confirma: cualquier otra la cancela.
        if (canvas.confirmKind !== 0) {
            const confirms = (canvas.confirmKind === 1 && k === Qt.Key_X && shift)
                          || (canvas.confirmKind === 3 && k === Qt.Key_R && shift)
            if (!confirms) canvas.cancelConfirm()
        }
        if (ctrl) {
            if (k === Qt.Key_S) { openExport(); return true }
            // Copia lo que se ve: un recorte pendiente se aplica antes (como al cambiar de herramienta).
            if (k === Qt.Key_C) { if (tool === 1) workspace.crop.apply(); canvas.copyResult(); return true }
            if (k === Qt.Key_Z) { shift ? canvas.redo() : canvas.undo(); return true }
            if (k === Qt.Key_Y) { canvas.redo(); return true }
            return false
        }
        const crop = tool === 1
        switch (k) {
        case Qt.Key_V: setTool(0); return true
        case Qt.Key_C: setTool(1); return true
        case Qt.Key_P: setTool(2); return true
        case Qt.Key_R: if (shift) canvas.requestReload(); else setTool(3); return true
        case Qt.Key_E: setTool(4); return true
        case Qt.Key_T: setTool(5); return true
        case Qt.Key_Plus: case Qt.Key_Equal: canvas.zoomStep(1); return true
        case Qt.Key_Minus: canvas.zoomStep(-1); return true
        case Qt.Key_1: canvas.zoomActual(); return true
        case Qt.Key_F: canvas.zoomFit(); return true
        case Qt.Key_U: shift ? canvas.redo() : canvas.undo(); return true
        case Qt.Key_X:
            if (shift) canvas.requestClear()
            else if (crop) workspace.crop.remove()
            return true
        case Qt.Key_Comma: cycleInk(-1); return true
        case Qt.Key_Period: cycleInk(1); return true
        case Qt.Key_BracketLeft: cycleSize(-1); return true
        case Qt.Key_BracketRight: cycleSize(1); return true
        case Qt.Key_S: if (tool === 3 || tool === 4) fillOn = !fillOn; return true
        case Qt.Key_I:
            if (tool === 5) workspace.beginText(Qt.point(canvas.width / 2, canvas.height / 2))
            return true
        case Qt.Key_A:
            if (crop) { if (shift) aspectSwap = !aspectSwap; else aspectIndex = (aspectIndex + 1) % 4 }
            return true
        case Qt.Key_Return: case Qt.Key_Enter:
            if (crop) workspace.crop.apply()
            return true
        }
        // Flechas y hjkl: el recorte se mueve (shift = tamaño); si no, desplazar con desborde.
        const dir = { [Qt.Key_H]: [-1, 0], [Qt.Key_Left]: [-1, 0], [Qt.Key_L]: [1, 0], [Qt.Key_Right]: [1, 0],
                      [Qt.Key_K]: [0, -1], [Qt.Key_Up]: [0, -1], [Qt.Key_J]: [0, 1], [Qt.Key_Down]: [0, 1] }[k]
        if (dir !== undefined) {
            if (crop) shift ? workspace.crop.resizeBy(dir[0], dir[1]) : workspace.crop.nudge(dir[0], dir[1])
            else canvas.panStep(dir[0], dir[1])
            return true
        }
        return false
    }

    Rectangle {
        anchors.fill: parent
        visible: !win.isFullScreen
        color: "transparent"
        border.width: Theme.accentW
        // Un solo borde primary a la vez: con el panel abierto, lo lleva el panel.
        border.color: win.active && !exportPanel.open ? Theme.primary : Theme.outline
        z: 10
    }

    DropArea {
        anchors.fill: parent
        z: 9
        onDropped: drop => {
            if (drop.hasUrls && drop.urls.length > 0) win.canvas.openUrl(drop.urls[0].toString())
        }
    }

    Item {
        id: keys
        anchors.fill: parent
        focus: true
        Keys.onPressed: e => {
            if (e.key === Qt.Key_Space && !e.isAutoRepeat) workspace.spaceHeld = true
            if (win.handleKey(e)) e.accepted = true
        }
        Keys.onReleased: e => { if (e.key === Qt.Key_Space && !e.isAutoRepeat) workspace.spaceHeld = false }

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: win.isFullScreen ? 0 : Theme.accentW
            spacing: 0

            Header {
                Layout.fillWidth: true
                canvas: win.canvas
                onCloseRequested: win.quit(win.quitByClose)
            }
            Rectangle { Layout.fillWidth: true; Layout.preferredHeight: Theme.lineW; color: Theme.outline }

            RowLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 0
                Rail {
                    Layout.fillHeight: true
                    canvas: win.canvas
                    tool: win.tool
                    inkIndex: win.inkIndex
                    sizePreset: win.sizePreset
                    fillOn: win.fillOn
                    aspectIndex: win.aspectIndex
                    aspectSwap: win.aspectSwap
                    onToolRequested: t => win.setTool(t)
                    onInkRequested: i => win.inkIndex = i
                    onSizeRequested: p => win.sizePreset = p
                    onFillToggled: win.fillOn = !win.fillOn
                    onAspectRequested: i => win.aspectIndex = i
                    onUndoRequested: win.canvas.undo()
                    onRedoRequested: win.canvas.redo()
                    onExportRequested: win.openExport()
                }
                Workspace {
                    id: workspace
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    tool: win.tool
                    ink: Theme.ink[win.inkIndex]
                    // Depende de ambas dimensiones: llegan por separado al abrir.
                    strokeWidth: win.canvas.imageWidth > 0 && win.canvas.imageHeight > 0 ? win.canvas.strokePreset(win.sizePreset) : 6
                    textSize: win.canvas.imageWidth > 0 && win.canvas.imageHeight > 0 ? win.canvas.textPreset(win.sizePreset) : 40
                    fillOn: win.fillOn
                    aspect: win.aspect
                }
            }

            Rectangle { Layout.fillWidth: true; Layout.preferredHeight: Theme.lineW; color: Theme.outline }
            Footer {
                Layout.fillWidth: true
                canvas: win.canvas
                // Con el panel abierto, sus teclas están en su propio pie.
                covered: exportPanel.open
            }
        }

        ExportPanel {
            id: exportPanel
            anchors.fill: parent
            canvas: win.canvas
            z: 20
            onOpenChanged: if (!open) keys.forceActiveFocus()
        }
    }

    Loader {
        active: Qt.application.arguments.indexOf("--shot") >= 0 || Qt.application.arguments.indexOf("--keys") >= 0
        sourceComponent: ShotHarness {
            target: win.contentItem
            ready: win.canvas.status === 2 || win.canvas.status === 3
            onKeyRequested: e => win.handleKey(e)
            onActionRequested: (name, a) => {
                const n = a.map(Number)
                const c = win.canvas
                if (name === "stroke") c.addStroke(n, workspace.strokeWidth, workspace.ink)
                else if (name === "rect" || name === "ellipse")
                    c.addShape(name === "rect" ? 1 : 2, n[0], n[1], n[2], n[3], workspace.strokeWidth, workspace.ink,
                               win.fillOn ? workspace.ink : "transparent")
                else if (name === "text") c.addText(n[0], n[1], workspace.textSize, workspace.ink, a[2])
                else if (name === "close") win.close()   // como el ✕ del compositor
            }
        }
    }
}
