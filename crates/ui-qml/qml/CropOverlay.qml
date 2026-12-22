import QtQuick
import com.antea.imedit

// Recorte pendiente (Docs/guia/ui-spec.md §4): se edita en QML sin tocar el
// documento; `apply()` lo aplica con un único paso deshacible y `discard()` lo
// descarta. Guarda el rectángulo en px de imagen (el zoom no lo desplaza).
// Velo con 4 rectángulos (sin máscaras), marco de 1 px primary por fuera,
// 8 asas de 9×9 (zona de clic de 24), tercios al arrastrar y etiqueta de medida.
Item {
    id: root
    required property EditorCanvas canvas
    property bool active: false
    /// [num, den] o [0, 0] = libre.
    property var aspect: [0, 0]

    // Rectángulo pendiente, en px de imagen.
    property real px: 0
    property real py: 0
    property real pw: 0
    property real ph: 0
    property bool dragging: false

    readonly property real imgW: canvas.imageWidth
    readonly property real imgH: canvas.imageHeight
    readonly property bool isFull: Math.round(px) <= 0 && Math.round(py) <= 0
                                   && Math.round(px + pw) >= imgW && Math.round(py + ph) >= imgH
    /// Hay un cambio sin aplicar respecto al recorte del documento.
    readonly property bool pending: active && (canvas.hasCrop
        ? Math.round(px) !== canvas.cropX || Math.round(py) !== canvas.cropY
          || Math.round(pw) !== canvas.cropW || Math.round(ph) !== canvas.cropH
        : !isFull)

    visible: active

    onActiveChanged: if (active) reset()

    /// Vuelve al recorte del documento (o a la imagen entera).
    function reset() {
        if (canvas.hasCrop) { px = canvas.cropX; py = canvas.cropY; pw = canvas.cropW; ph = canvas.cropH }
        else { px = 0; py = 0; pw = imgW; ph = imgH }
    }
    function discard() {
        if (!pending) return false
        reset()
        return true
    }
    /// Aplica el recorte pendiente. `true` si había algo que aplicar.
    function apply() {
        if (!pending) return false
        if (isFull) {
            canvas.resetCrop()
        } else {
            canvas.setCropView(vx(px), vy(py), vx(px + pw), vy(py + ph))
        }
        return true
    }
    /// `x`: quitar el recorte (vuelve a la imagen entera y lo aplica).
    function remove() {
        px = 0; py = 0; pw = imgW; ph = imgH
        if (canvas.hasCrop) canvas.resetCrop()
    }

    function vx(x) { return x * canvas.viewScale + canvas.viewX }
    function vy(y) { return y * canvas.viewScale + canvas.viewY }
    function ix(x) { return (x - canvas.viewX) / canvas.viewScale }
    function iy(y) { return (y - canvas.viewY) / canvas.viewScale }

    /// Ajusta (x, y, w, h) a la imagen y a la relación de aspecto, con un ancla fija.
    /// `ax`, `ay`: -1 ancla a la izquierda/arriba, +1 a la derecha/abajo, 0 centro.
    function setRect(x, y, w, h, ax, ay) {
        w = Math.max(1, w); h = Math.max(1, h)
        const num = aspect[0], den = aspect[1]
        if (num > 0 && den > 0) {
            const want = w * den / num
            if (want <= h || ax === undefined) h = want
            else w = h * num / den
        }
        // Cabe en la imagen (encoge sin romper la relación).
        const k = Math.min(1, imgW / w, imgH / h)
        const nw = w * k, nh = h * k
        if (ax === 1) x += w - nw
        else if (ax === 0) x += (w - nw) / 2
        if (ay === 1) y += h - nh
        else if (ay === 0) y += (h - nh) / 2
        px = Math.max(0, Math.min(imgW - nw, x))
        py = Math.max(0, Math.min(imgH - nh, y))
        pw = nw
        ph = nh
    }
    onAspectChanged: if (active) setRect(px, py, pw, ph, 0, 0)

    /// `hjkl`: mover un 1 % de la imagen.
    function nudge(dx, dy) { setRect(px + dx * imgW * 0.01, py + dy * imgH * 0.01, pw, ph) }
    /// `HJKL`: cambiar ancho o alto un 1 % (ancla arriba a la izquierda).
    function resizeBy(dw, dh) { setRect(px, py, pw + dw * imgW * 0.01, ph + dh * imgH * 0.01, -1, -1) }

    function gcd(a, b) { return b === 0 ? a : gcd(b, a % b) }
    readonly property string ratioLabel: {
        const w = Math.round(pw), h = Math.round(ph), g = gcd(w, h)
        return (w / g <= 50 && h / g <= 50) ? (w / g) + ":" + (h / g) : (w / Math.max(1, h)).toFixed(2).replace(".", ",")
    }

    // Rectángulo en la vista.
    readonly property real rx: vx(px)
    readonly property real ry: vy(py)
    readonly property real rw: pw * canvas.viewScale
    readonly property real rh: ph * canvas.viewScale
    // Imagen visible (para el velo).
    readonly property real sx: canvas.shownX
    readonly property real sy: canvas.shownY
    readonly property real sw: canvas.shownW
    readonly property real sh: canvas.shownH

    // Velo: 4 rectángulos alrededor del recorte, dentro de la imagen visible.
    Rectangle { color: Theme.veil; x: root.sx; y: root.sy; width: root.sw; height: Math.max(0, root.ry - root.sy) }
    Rectangle { color: Theme.veil; x: root.sx; y: root.ry + root.rh; width: root.sw; height: Math.max(0, root.sy + root.sh - root.ry - root.rh) }
    Rectangle { color: Theme.veil; x: root.sx; y: root.ry; width: Math.max(0, root.rx - root.sx); height: root.rh }
    Rectangle { color: Theme.veil; x: root.rx + root.rw; y: root.ry; width: Math.max(0, root.sx + root.sw - root.rx - root.rw); height: root.rh }

    // Tercios (solo al arrastrar).
    Repeater {
        model: root.dragging ? 2 : 0
        Item {
            required property int index
            Rectangle { color: Theme.fgMuted; x: root.rx + root.rw * (index + 1) / 3; y: root.ry; width: Theme.lineW; height: root.rh }
            Rectangle { color: Theme.fgMuted; x: root.rx; y: root.ry + root.rh * (index + 1) / 3; width: root.rw; height: Theme.lineW }
        }
    }

    // Marco de 1 px primary por fuera del recorte.
    Rectangle {
        x: root.rx - Theme.lineW
        y: root.ry - Theme.lineW
        width: root.rw + 2 * Theme.lineW
        height: root.rh + 2 * Theme.lineW
        color: "transparent"
        border.width: Theme.lineW
        border.color: Theme.primary
    }

    // Etiqueta de medida (encima de la esquina superior izquierda; dentro si no cabe).
    Rectangle {
        x: root.rx
        y: root.ry - Theme.measureH - Theme.stackGap >= 0 ? root.ry - Theme.measureH - Theme.stackGap : root.ry + Theme.stackGap
        width: measure.implicitWidth + Theme.tagPad
        height: Theme.measureH
        color: Theme.bg
        Label {
            id: measure
            anchors.centerIn: parent
            font.pixelSize: Theme.fontSmall
            text: Math.round(root.pw) + "×" + Math.round(root.ph) + " · " + root.ratioLabel
        }
    }

    // Asas: [fx, fy] en 0 / 0,5 / 1 del rectángulo.
    readonly property var handles: [[0, 0], [0.5, 0], [1, 0], [1, 0.5], [1, 1], [0.5, 1], [0, 1], [0, 0.5]]
    Repeater {
        model: root.handles
        Rectangle {
            required property var modelData
            required property int index
            readonly property bool hot: area.hoverHandle === index
            x: root.rx + root.rw * modelData[0] - Theme.handle / 2
            y: root.ry + root.rh * modelData[1] - Theme.handle / 2
            width: Theme.handle
            height: Theme.handle
            color: hot ? Theme.fg : Theme.primary
            border.width: Theme.lineW
            border.color: Theme.bg
        }
    }

    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        enabled: root.active
        property int hoverHandle: -1
        property int mode: 0          // 0 nuevo · 1 mover · 2 asa
        property int handle: -1
        property real startX: 0
        property real startY: 0
        property var startRect: [0, 0, 0, 0]

        function hit(x, y) {
            for (let i = 0; i < root.handles.length; i++) {
                const hx = root.rx + root.rw * root.handles[i][0], hy = root.ry + root.rh * root.handles[i][1]
                if (Math.abs(x - hx) <= Theme.handleHit / 2 && Math.abs(y - hy) <= Theme.handleHit / 2) return i
            }
            return -1
        }
        function inside(x, y) { return x >= root.rx && x <= root.rx + root.rw && y >= root.ry && y <= root.ry + root.rh }

        cursorShape: {
            const h = hoverHandle
            if (h === 0 || h === 4) return Qt.SizeFDiagCursor
            if (h === 2 || h === 6) return Qt.SizeBDiagCursor
            if (h === 1 || h === 5) return Qt.SizeVerCursor
            if (h === 3 || h === 7) return Qt.SizeHorCursor
            return containsMouse && inside(mouseX, mouseY) ? Qt.SizeAllCursor : Qt.CrossCursor
        }
        onPositionChanged: e => {
            if (!pressed) { hoverHandle = hit(e.x, e.y); return }
            const dx = root.ix(e.x) - root.ix(startX), dy = root.iy(e.y) - root.iy(startY)
            const [x, y, w, h] = startRect
            if (mode === 1) {
                root.setRect(x + dx, y + dy, w, h)
            } else if (mode === 0) {
                const ax = root.ix(startX), ay = root.iy(startY)
                const bx = Math.max(0, Math.min(root.imgW, root.ix(e.x))), by = Math.max(0, Math.min(root.imgH, root.iy(e.y)))
                root.setRect(Math.min(ax, bx), Math.min(ay, by), Math.abs(bx - ax), Math.abs(by - ay),
                             bx < ax ? 1 : -1, by < ay ? 1 : -1)
            } else {
                const [fx, fy] = root.handles[handle]
                let nx = x, ny = y, nw = w, nh = h
                if (fx === 0) { nx = x + dx; nw = w - dx } else if (fx === 1) { nw = w + dx }
                if (fy === 0) { ny = y + dy; nh = h - dy } else if (fy === 1) { nh = h + dy }
                root.setRect(nx, ny, nw, nh, fx === 0 ? 1 : fx === 1 ? -1 : 0, fy === 0 ? 1 : fy === 1 ? -1 : 0)
            }
        }
        onPressed: e => {
            startX = e.x; startY = e.y
            startRect = [root.px, root.py, root.pw, root.ph]
            handle = hit(e.x, e.y)
            mode = handle >= 0 ? 2 : inside(e.x, e.y) ? 1 : 0
            root.dragging = true
        }
        onReleased: root.dragging = false
    }
}
