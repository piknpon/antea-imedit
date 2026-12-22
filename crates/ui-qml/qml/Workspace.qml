import QtQuick
import QtQuick.Shapes
import QtQuick.Window
import com.antea.imedit

// Lienzo del editor (Docs/guia/ui-spec.md §1 y §4): fondo backdrop, imagen con
// marco de 1 px, overlay declarativo de anotaciones y gestos por herramienta.
//
// Coordenadas: el overlay confirmado vive en px de imagen dentro de `imageSpace`,
// que aplica UNA transformación (viewScale + viewX/Y del puente): el zoom no
// relaya nada. Los gestos en curso se dibujan en px de la vista y al soltar se
// envían al puente, que los convierte y los guarda en el documento.
Item {
    id: root
    property int tool: 0
    property color ink: Theme.ink[0]
    /// Grosor y tamaño de texto del preajuste, en px de imagen (los calcula el puente).
    property real strokeWidth: 6
    property real textSize: 40
    property bool fillOn: false
    /// Relación de aspecto del recorte ([num, den]; [0, 0] = libre).
    property var aspect: [0, 0]

    readonly property alias canvas: editor
    readonly property alias crop: cropOverlay
    readonly property bool ready: editor.status === 2
    readonly property bool textEditing: textBox.visible
    readonly property bool pannable: editor.overflowX || editor.overflowY
    /// Espacio pulsado: desplazar con el arrastre en cualquier herramienta.
    property bool spaceHeld: false

    Rectangle { anchors.fill: parent; color: Theme.backdrop }

    EditorCanvas {
        id: editor
        anchors.fill: parent
        anchors.margins: Theme.focusMargin
        dpr: Screen.devicePixelRatio
        viewWidth: Math.round(width * dpr)
        viewHeight: Math.round(height * dpr)
        tool: root.tool
        textEditing: textBox.visible
        cropPending: cropOverlay.pending
    }

    // Marco de 1 px outline alrededor de la imagen visible.
    Rectangle {
        visible: root.ready && editor.shownW > 0
        x: editor.x + editor.shownX - Theme.lineW
        y: editor.y + editor.shownY - Theme.lineW
        width: editor.shownW + 2 * Theme.lineW
        height: editor.shownH + 2 * Theme.lineW
        color: "transparent"
        border.width: Theme.lineW
        border.color: Theme.outline
    }

    // ---------------------------------------------------------------- anotaciones

    ListModel { id: commands }
    Connections {
        target: editor
        function onCommandInserted(index, kind, path, strokeWidth, strokeColor, fillColor, text, x, y, size) {
            commands.insert(index, { kind: kind, path: path, sw: strokeWidth, sc: strokeColor,
                                     fc: fillColor, txt: text, tx: x, ty: y, sz: size })
        }
        function onCommandRemoved(index) { commands.remove(index) }
        function onCommandsReset() { commands.clear() }
    }

    // Recortado a la imagen visible (con un recorte aplicado, lo de fuera no se ve).
    Item {
        x: editor.x + editor.shownX
        y: editor.y + editor.shownY
        width: editor.shownW
        height: editor.shownH
        clip: true
        visible: root.ready

        Item {
            id: imageSpace
            x: editor.viewX - editor.shownX
            y: editor.viewY - editor.shownY
            transform: Scale { xScale: editor.viewScale; yScale: editor.viewScale }

            Repeater {
                model: commands
                delegate: Item {
                    id: ann
                    required property int kind
                    required property string path
                    required property real sw
                    required property string sc
                    required property string fc
                    required property string txt
                    required property real tx
                    required property real ty
                    required property real sz

                    Shape {
                        visible: ann.kind !== 3
                        preferredRendererType: Shape.CurveRenderer
                        ShapePath {
                            strokeWidth: ann.sc === "transparent" ? -1 : ann.sw
                            strokeColor: ann.sc
                            fillColor: ann.kind === 0 ? "transparent" : ann.fc
                            capStyle: ShapePath.RoundCap
                            joinStyle: ShapePath.RoundJoin
                            PathSvg { path: ann.path }
                        }
                    }
                    // Texto anotado: QtRendering (escala con la transformación sin
                    // el hinting nativo, que no coincidiría con el exportado).
                    Label {
                        visible: ann.kind === 3
                        x: ann.tx
                        y: ann.ty
                        text: ann.txt
                        color: ann.sc
                        font.family: Theme.font
                        font.pixelSize: Math.max(1, ann.sz)
                        renderType: Text.QtRendering
                        elide: Text.ElideNone
                        verticalAlignment: Text.AlignTop
                    }
                }
            }
        }
    }

    // ---------------------------------------------------------------- gestos en curso

    /// Punto de la vista (coordenadas del lienzo) → px de imagen y viceversa.
    function toImage(p) { return Qt.point((p.x - editor.viewX) / editor.viewScale, (p.y - editor.viewY) / editor.viewScale) }
    function toView(p) { return Qt.point(p.x * editor.viewScale + editor.viewX, p.y * editor.viewScale + editor.viewY) }

    property var strokePoints: []
    property point shapeA: Qt.point(0, 0)
    property point shapeB: Qt.point(0, 0)
    property bool shaping: false
    readonly property bool gesture: strokePoints.length > 0 || shaping

    /// `Esc` durante un gesto: lo descarta. `true` si había uno.
    function cancelGesture() {
        if (!gesture) return false
        strokePoints = []
        shaping = false
        return true
    }

    /// Esquina final de la forma, con `shift` = cuadrado o círculo.
    function shapeEnd(p, square) {
        if (!square) return p
        const dx = p.x - shapeA.x, dy = p.y - shapeA.y
        const s = Math.max(Math.abs(dx), Math.abs(dy))
        return Qt.point(shapeA.x + Math.sign(dx || 1) * s, shapeA.y + Math.sign(dy || 1) * s)
    }

    function shapePath(a, b, kind) {
        const x = Math.min(a.x, b.x), y = Math.min(a.y, b.y)
        const w = Math.abs(b.x - a.x), h = Math.abs(b.y - a.y)
        if (kind === 3) return `M${x} ${y} H${x + w} V${y + h} H${x} Z`
        const rx = w / 2, ry = h / 2, cx = x + rx, cy = y + ry
        return `M${cx - rx} ${cy} A${rx} ${ry} 0 1 0 ${cx + rx} ${cy} A${rx} ${ry} 0 1 0 ${cx - rx} ${cy} Z`
    }

    Shape {
        x: editor.x
        y: editor.y
        visible: root.gesture
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            strokeWidth: root.strokeWidth * editor.viewScale
            strokeColor: root.ink
            fillColor: root.shaping && root.fillOn ? root.ink : "transparent"
            capStyle: ShapePath.RoundCap
            joinStyle: ShapePath.RoundJoin
            PathPolyline { path: root.shaping ? [] : root.strokePoints }
            PathSvg { path: root.shaping ? root.shapePath(root.shapeA, root.shapeB, root.tool) : "" }
        }
    }

    // Etiqueta de medida de la forma en curso (px de imagen).
    Rectangle {
        visible: root.shaping
        x: editor.x + Math.max(root.shapeA.x, root.shapeB.x) + Theme.stackGap
        y: editor.y + Math.max(root.shapeA.y, root.shapeB.y) + Theme.stackGap
        width: measure.implicitWidth + Theme.tagPad
        height: Theme.measureH
        color: Theme.bg
        Label {
            id: measure
            anchors.centerIn: parent
            font.pixelSize: Theme.fontSmall
            text: Math.round(Math.abs(root.shapeB.x - root.shapeA.x) / editor.viewScale) + "×"
                + Math.round(Math.abs(root.shapeB.y - root.shapeA.y) / editor.viewScale)
        }
    }

    // ---------------------------------------------------------------- texto en edición

    /// Coloca el campo de texto en el punto `p` de la vista del lienzo.
    function beginText(p) {
        textBox.x = editor.x + p.x - textBox.pad
        textBox.y = editor.y + p.y - textBox.pad
        textInput.text = ""
        textBox.visible = true
        textInput.forceActiveFocus()
    }
    function endText(commit) {
        if (commit && textInput.text.trim() !== "") {
            editor.addText(textBox.x - editor.x + textBox.pad, textBox.y - editor.y + textBox.pad,
                           root.textSize, root.ink, textInput.text)
        }
        textBox.visible = false
        root.forceActiveFocus()
    }

    // Mientras se escribe ninguna tecla se escapa (Docs/guia/ui-spec.md §6).
    FocusScope {
        id: textBox
        readonly property int pad: 4
        visible: false
        width: textInput.implicitWidth + 2 * pad
        height: textInput.implicitHeight + 2 * pad
        Keys.onPressed: e => { e.accepted = true }

        Rectangle {
            anchors.fill: parent
            color: "transparent"
            border.width: Theme.lineW
            border.color: Theme.primary
        }
        TextInput {
            id: textInput
            x: textBox.pad
            y: textBox.pad
            focus: true
            color: root.ink
            font.family: Theme.font
            font.pixelSize: Math.max(1, root.textSize * editor.viewScale)
            renderType: Text.QtRendering
            // Cursor fijo, sin parpadeo (DESIGN §10).
            cursorDelegate: Rectangle { width: Theme.cursorW; color: Theme.primary }
            Keys.onPressed: e => {
                if (e.key === Qt.Key_Return || e.key === Qt.Key_Enter) { root.endText(true); e.accepted = true }
                else if (e.key === Qt.Key_Escape) { root.endText(false); e.accepted = true }
                else if (e.key === Qt.Key_U && (e.modifiers & Qt.ControlModifier)) { textInput.text = ""; e.accepted = true }
            }
        }
    }

    // ---------------------------------------------------------------- recorte

    CropOverlay {
        id: cropOverlay
        anchors.fill: editor
        canvas: editor
        active: root.tool === 1 && root.ready
        aspect: root.aspect
    }

    // ---------------------------------------------------------------- ratón

    MouseArea {
        id: mouse
        anchors.fill: editor
        enabled: root.ready && !textBox.visible && !(root.tool === 1 && !root.spaceHeld)
        acceptedButtons: Qt.LeftButton | Qt.MiddleButton
        hoverEnabled: true
        readonly property bool panMode: root.spaceHeld || root.tool === 0
        cursorShape: (panMode && root.pannable) ? (pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor)
                   : root.tool === 5 ? Qt.IBeamCursor
                   : root.tool >= 2 ? Qt.CrossCursor : Qt.ArrowCursor
        property real lastX: 0
        property real lastY: 0
        property bool panning: false

        onPressed: e => {
            lastX = e.x; lastY = e.y
            panning = e.button === Qt.MiddleButton || panMode
            if (panning) return
            if (root.tool === 2) {
                root.strokePoints = [Qt.point(e.x, e.y)]
            } else if (root.tool === 3 || root.tool === 4) {
                root.shapeA = Qt.point(e.x, e.y)
                root.shapeB = root.shapeA
                root.shaping = true
            } else if (root.tool === 5) {
                root.beginText(Qt.point(e.x, e.y))
            }
        }
        onPositionChanged: e => {
            if (!pressed) return
            if (panning) {
                if (root.pannable) editor.panPixels(e.x - lastX, e.y - lastY)
                lastX = e.x; lastY = e.y
                return
            }
            if (root.tool === 2 && root.strokePoints.length > 0) {
                const pts = root.strokePoints
                pts.push(Qt.point(e.x, e.y))
                root.strokePoints = pts
            } else if (root.shaping) {
                root.shapeB = root.shapeEnd(Qt.point(e.x, e.y), (e.modifiers & Qt.ShiftModifier) !== 0)
            }
        }
        onReleased: e => {
            if (panning) { panning = false; return }
            if (root.tool === 2 && root.strokePoints.length > 0) {
                const flat = []
                for (const p of root.strokePoints) { flat.push(p.x); flat.push(p.y) }
                editor.addStroke(flat, root.strokeWidth, root.ink)
                root.strokePoints = []
            } else if (root.shaping) {
                root.shaping = false
                const a = root.shapeA, b = root.shapeB
                if (Math.abs(b.x - a.x) >= 2 && Math.abs(b.y - a.y) >= 2) {
                    editor.addShape(root.tool === 3 ? 1 : 2, a.x, a.y, b.x, b.y, root.strokeWidth,
                                    root.ink, root.fillOn ? root.ink : "transparent")
                }
            }
        }
        onDoubleClicked: e => {
            if (root.tool === 0 && e.button === Qt.LeftButton) editor.zoomed ? editor.zoomFit() : editor.zoomActual()
        }
        onWheel: w => {
            if (w.modifiers & Qt.ControlModifier) {
                editor.zoomWheel(w.angleDelta.y, w.pixelDelta.y, w.x, w.y)
            } else if (root.pannable) {
                if (w.pixelDelta.x !== 0 || w.pixelDelta.y !== 0) editor.panPixels(w.pixelDelta.x, w.pixelDelta.y)
                else if (w.modifiers & Qt.ShiftModifier) editor.panWheel(w.angleDelta.y !== 0 ? w.angleDelta.y : w.angleDelta.x, 0)
                else editor.panWheel(w.angleDelta.x, w.angleDelta.y)
            }
        }
        PinchHandler {
            target: null
            onScaleChanged: delta => editor.zoomPinch(delta, centroid.position.x, centroid.position.y)
        }
    }

    // Indicadores de posición (antea-view): pista de 1 px outline y tramo de
    // 3 px fgMuted, solo en el eje que desborda, en la banda del margen.
    Item {
        visible: editor.overflowX
        x: Theme.focusMargin
        y: root.height - Theme.focusMargin + Theme.stackGap
        width: root.width - 2 * Theme.focusMargin
        height: Theme.accentW
        Rectangle { anchors.verticalCenter: parent.verticalCenter; width: parent.width; height: Theme.lineW; color: Theme.outline }
        Rectangle {
            readonly property real len: Math.max(Theme.indicatorMin, editor.zoomView.width * parent.width)
            x: editor.zoomView.width < 1 ? (parent.width - len) * editor.zoomView.x / (1 - editor.zoomView.width) : 0
            width: len
            height: Theme.accentW
            color: Theme.fgMuted
        }
    }
    Item {
        visible: editor.overflowY
        x: root.width - Theme.focusMargin + Theme.stackGap
        y: Theme.focusMargin
        width: Theme.accentW
        height: root.height - 2 * Theme.focusMargin
        Rectangle { anchors.horizontalCenter: parent.horizontalCenter; height: parent.height; width: Theme.lineW; color: Theme.outline }
        Rectangle {
            readonly property real len: Math.max(Theme.indicatorMin, editor.zoomView.height * parent.height)
            y: editor.zoomView.height < 1 ? (parent.height - len) * editor.zoomView.y / (1 - editor.zoomView.height) : 0
            height: len
            width: Theme.accentW
            color: Theme.fgMuted
        }
    }

    // ---------------------------------------------------------------- estados

    Icon {
        anchors.centerIn: parent
        visible: editor.status === 1 && editor.shownW === 0
        name: "layers"
        size: Theme.iconFocus
        color: Theme.outline
    }
    BodyState {
        width: parent.width - 2 * Theme.focusMargin
        anchors.centerIn: parent
        visible: editor.status === 3
        icon: "image-off"
        iconColor: Theme.error
        title: editor.errorLabel
        titleColor: Theme.error
        caps: true
        detail: editor.errorText + (editor.filePath !== "" ? " · " + editor.filePath : "")
    }
    BodyState {
        width: parent.width - 2 * Theme.focusMargin
        anchors.centerIn: parent
        visible: editor.status === 0
        icon: "image"
        title: "Suelta una imagen aquí"
        detail: "o ábrela con antea-imedit <imagen>"
    }
}
