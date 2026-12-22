import QtQuick

// Arnés de pruebas para capturas sin pantalla (solo se carga con `--shot` o
// `--keys`; ver Docs/guia/ui.md). No forma parte de la UI.
//   --keys c,a,Return            teclas (mayúscula = shift; `ctrl+s` = con control)
//   --keys @stroke:x,y,x,y,…     acciones de prueba en px de la vista del lienzo:
//          @rect:x0,y0,x1,y1  @ellipse:x0,y0,x1,y1  @text:x,y,palabra
//          @close (cerrar la ventana como el compositor)
//   --shot ruta.png              captura la ventana y sale
// Espera a que la imagen esté abierta (`ready`): la apertura es asíncrona.
Item {
    id: root
    required property Item target      // contenido de la ventana a capturar
    property bool ready: false         // imagen abierta (o error mostrado)
    signal keyRequested(var event)     // la ventana la despacha como una tecla real
    signal actionRequested(string name, var args)
    readonly property var args: Qt.application.arguments
    readonly property int shotArg: args.indexOf("--shot")
    readonly property int keysArg: args.indexOf("--keys")
    property bool keysSent: keysArg < 0

    function send(token) {
        if (token.startsWith("@")) {
            const [name, rest] = token.substring(1).split(":")
            root.actionRequested(name, (rest ?? "").split(";").join(",").split(","))
            return
        }
        const names = { "Return": Qt.Key_Return, "Escape": Qt.Key_Escape, "Space": Qt.Key_Space, "F11": Qt.Key_F11,
                        "plus": Qt.Key_Plus, "minus": Qt.Key_Minus, "comma": Qt.Key_Comma, "period": Qt.Key_Period,
                        "bracketleft": Qt.Key_BracketLeft, "bracketright": Qt.Key_BracketRight }
        let mods = Qt.NoModifier
        let k = token
        if (k.startsWith("ctrl+")) { mods |= Qt.ControlModifier; k = k.substring(5) }
        if (k.length === 1 && k !== k.toLowerCase()) mods |= Qt.ShiftModifier
        root.keyRequested({ key: names[k] ?? Qt["Key_" + k.toUpperCase()], modifiers: mods, accepted: false, isAutoRepeat: false })
    }

    Timer {
        interval: 300
        running: root.ready && !root.keysSent
        onTriggered: {
            for (const t of root.args[root.keysArg + 1].split(" ")) {
                for (const k of t.startsWith("@") ? [t] : t.split(",")) root.send(k)
            }
            root.keysSent = true
        }
    }
    Timer {
        interval: 1500
        running: root.shotArg >= 0 && root.ready && root.keysSent
        onTriggered: root.target.grabToImage(r => { r.saveToFile(root.args[root.shotArg + 1]); Qt.exit(0) })
    }
}
