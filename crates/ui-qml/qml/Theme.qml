pragma Singleton
import QtQuick
import com.antea.imedit

// Tokens de antea-imedit (DESIGN.md §4), portados de antea-view. Los colores vienen de antea-colors
// (current.json) vía PaletteSource; ningún componente escribe colores ni
// tamaños a mano.
QtObject {
    id: root

    readonly property PaletteSource source: PaletteSource {}
    function refresh() { source.refresh() }
    function iconUrl(name, color) { return source.iconUrl(name, color) }

    // Roles de color
    readonly property color bg: source.bg
    readonly property color surface: source.surface
    readonly property color surfaceHigh: source.surfaceHigh
    readonly property color outline: source.outline
    readonly property color fg: source.fg
    readonly property color fgMuted: source.fgMuted
    readonly property color primary: source.primary
    readonly property color onPrimary: source.primaryContent
    readonly property color secondary: source.secondary
    readonly property color tertiary: source.tertiary
    readonly property color info: source.info
    readonly property color warning: source.warning
    readonly property color success: source.success
    readonly property color error: source.error
    // Fondo del modo foco: bg al 82 % de negro, opaco y plano (DESIGN §3, carrusel).
    readonly property color backdrop: Qt.tint(bg, Qt.rgba(0, 0, 0, 0.82))

    // Tipografía
    readonly property string font: "JetBrainsMono Nerd Font"
    readonly property int fontSize: 12
    readonly property int fontSmall: 10
    readonly property int fontLabel: 11
    readonly property int fontBody: 13
    readonly property int fontValue: 14
    readonly property int fontTitle: 15
    readonly property int fontEmpty: 16
    readonly property real labelSpacing: 1.5
    readonly property real titleSpacing: 2
    readonly property int fontTag: 9
    readonly property real tagSpacing: 1
    // Rueda: un paso por muesca (120 = 15°), acumulado para touchpads.
    readonly property int wheelStep: 120

    // Geometría
    readonly property int accentW: 3
    readonly property int lineW: 1
    readonly property int headerH: 56
    readonly property int footerH: 38
    readonly property int headerPad: 20
    readonly property int headerGap: 14
    readonly property int pillH: 28
    readonly property int gridMargin: 12
    readonly property int cellMargin: 6
    readonly property var cellMin: [140, 236, 360]
    readonly property var cellText: [28, 44, 44]
    readonly property int focusMargin: 24
    readonly property int sepH: 22
    readonly property int tagH: 16
    readonly property int tagInset: 4
    readonly property int tagPad: 10
    readonly property int textPad: 8
    readonly property int stackGap: 8
    readonly property int hitPad: 6
    readonly property int pillPad: 20
    readonly property int pillGap: 6
    // Zoom del foco (andrea): largo mínimo del tramo de los indicadores.
    // (Los pasos de desplazamiento son comportamiento: viven en el core, zoom.rs.)
    readonly property int indicatorMin: 16

    // Iconos (DESIGN §6; tamaños de ThemeWindow y WallpaperCarousel)
    readonly property int iconHeader: 20
    readonly property int iconAction: 16
    readonly property int iconPill: 14
    readonly property int iconCell: 18
    readonly property int iconFocus: 28
    readonly property int iconState: 34
    readonly property int minWidth: 760
    readonly property int minHeight: 560

    // --- antea-imedit (Docs/guia/ui-spec.md §1) ---
    readonly property int railW: 56
    readonly property int toolH: 36
    readonly property int iconTool: 18
    readonly property int railSepW: 24
    readonly property int railSepPad: 6
    readonly property int swatch: 18
    readonly property int swatchGap: 6
    readonly property int swatchRing: 24
    readonly property int chipW: 44
    readonly property int chipH: 28
    readonly property int chipGap: 4
    readonly property int handle: 9
    readonly property int handleHit: 24
    readonly property int measureH: 16
    readonly property color veil: Qt.rgba(0, 0, 0, 0.42)
    readonly property int panelW: 680
    readonly property int panelPad: 27
    readonly property int panelGap: 16
    readonly property int settingRowH: 52
    readonly property int settingLabelW: 170
    readonly property int settingValueW: 120
    readonly property int ladderGap: 3
    readonly property int ladderH: 10
    readonly property int ladderOnH: 18
    readonly property int cursorW: 2
    readonly property int fontSetting: 17
    readonly property int formatChipH: 46
    readonly property int ladderMinW: 8
    readonly property int sizeSampleW: 24
    readonly property var sizeSampleH: [1, 3, 5]
    readonly property var textSampleSize: [10, 13, 17]
    readonly property real disabledOpacity: 0.35
    // Tinta de las anotaciones (color de contenido, no de interfaz: se resuelve a
    // RGBA al crear cada anotación). Blanco y negro solo existen aquí.
    readonly property color inkWhite: "#ffffff"
    readonly property color inkBlack: "#000000"
    // Seis roles distintos (la paleta puede repetir colores: se saltan los
    // duplicados y se completa con otros roles) + blanco y negro.
    readonly property var ink: {
        const picked = []
        for (const c of [error, warning, success, info, secondary, fgMuted, tertiary, primary, fg]) {
            if (picked.length < 6 && !picked.some(p => Qt.colorEqual(p, c))) picked.push(c)
        }
        return picked.concat([inkWhite, inkBlack])
    }

    // Tiempo
    readonly property int fadeMs: 120
    readonly property int resizeSettleMs: 100
}
