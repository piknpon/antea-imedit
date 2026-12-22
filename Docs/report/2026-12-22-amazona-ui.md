# Revisión de la UI por amazona (2026-12-22)

Revisión **posterior a la construcción** de `crates/ui-qml`, contrastada con `~/Documents/DESIGN.md`, los
referentes de antea-shell y la especificación previa (`Docs/guia/ui-spec.md`). Las capturas se hicieron con
el arnés sin pantalla (`--keys` / `--shot`).

**Veredicto inicial: con desviaciones.** Anatomía, colores, marco, iconos y bajo consumo, correctos. Fallaban
2 puntos GRAVES (teclado y confirmación) y un control quedaba fuera de la barra lateral a 1180×720.

## Desviaciones y estado

| # | Gravedad | Desviación | Estado |
|---|---|---|---|
| 1 | GRAVE | La 2.ª `Esc` cancelaba «esc otra vez para salir» en vez de salir | **Corregido**: `quitPending()` primero en la cadena de `Esc` |
| 2 | GRAVE | Un destino que ya existía se sobrescribía sin confirmar | **Corregido**: `probeDest` asíncrono en el core (`Engine::request_path_exists`), etiqueta `EXISTE` y confirmación; `Enter` espera a la comprobación (`destChecking`); el último destino exportado en la sesión no vuelve a preguntar |
| 3 | MEDIA | Las opciones desbordaban la barra (el chip de relleno no se veía a 720) | **Corregido**: deshacer y rehacer en una fila, separador, `railSepPad` 6 e indicador de desplazamiento |
| 4 | MEDIA | La ayuda no era uniforme ni cabía en un pie estrecho | **Corregido**: ayuda unificada, con prioridades por segmento; se adapta al ancho (`footerChars`) sin perder nunca `esc` ni `q` |
| 5 | MEDIA | La escalera tenía un ancho fijo | **Corregido**: llena la fila (mínimo 8 px por tramo) |
| 6 | MEDIA | El pie principal mostraba teclas inútiles con el panel abierto | **Corregido**: `covered` |
| 7 | MEDIA | Una confirmación no se cancelaba con otras teclas | **Corregido**: `confirmKind`; solo confirma la misma tecla |
| 8 | MEDIA | `…` en la cabecera en estado de error | **Corregido**: `refresh_meta` en `fail` y cabecera oculta en error |
| 9 | MEDIA | Los textos de BodyState no se recortaban | **Corregido**: ancho y `ElideMiddle` |
| 10-19 | LEVE | Opacidad doble, píldora, resumen, sentido de la escalera de tamaño, `q` en el panel, literales, `iconState`, tinta duplicada, `A orientación` | **Corregidos**. Excepción: los SVG siguen embebidos (ver pendientes) |
| — | Icono | `fill` se empastaba a 16 px | **Corregido**: dos diagonales |

## Decisiones revisadas

- **Temporizador QML de un disparo** para la confirmación del panel: no rompe DESIGN (§10 prohíbe sondear, no
  los temporizadores de interfaz). Queda anotado en `Docs/guia/ui.md`.
- **Texto anotado:** ahora es `Label` con `renderType: Text.QtRendering` y `elide: Text.ElideNone`.

## Pendiente (decisión del autor)

- **C1:** borde de la fila seleccionada en TimeoutPanel (`primary` según §3, `fgMuted` en el referente).
- **C9:** sincronizar `~/Documents/DESIGN.md` con `antea-shell/docs/DESIGN.md`.
- **Reglas propuestas para DESIGN.md:**
  - la 2.ª `Esc` confirma una salida pedida con `Esc`;
  - sobrescribir un archivo existente lleva `EXISTE` y confirmación (comprobación asíncrona);
  - un pie que no cabe descarta segmentos por prioridad;
  - una barra lateral que desplaza muestra un indicador;
  - además de R1-R7 de `ui-spec.md` §8.
- **Paleta de antea-colors (fuera de la app):** genera roles repetidos (`tertiary == success`,
  `secondary == error`, `warning == primary`). La tinta ya los descarta, pero la confirmación y el éxito
  comparten color.
- **Iconos sustituibles (§6):** consultar `$XDG_DATA_HOME/antea/icons/<nombre>.svg` antes que los embebidos.
