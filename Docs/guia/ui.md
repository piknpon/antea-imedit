# Guía: interfaz QML (`crates/ui-qml`)

Diseño especificado por **amazona** en [`ui-spec.md`](ui-spec.md) (fuente de verdad visual), a partir de
`~/Documents/DESIGN.md` y de los referentes de antea-shell. La base (Theme, Icon, Label, BodyState, píldora
de zoom, píxeles sin copia y nodo del grafo de escena) está portada de antea-view.

## Ejecutar

```sh
scripts/dev-qt cargo run -p imedit-qml -- foto.jpg          # → ventana del editor
scripts/dev-qt cargo build --release -p imedit-qml          # → target/release/antea-imedit
```

`scripts/dev-qt` monta un Qt 6 fusionado (qtdeclarative con QtQuick.Shapes, qtwayland, qtsvg) y exporta
`QMAKE`, las rutas de plugins y de QML, y `QT_FORCE_STDERR_LOGGING=1`, para que los errores de QML salgan
por stderr. La primera compilación de cxx-qt tarda unos 2 minutos.

### Capturas sin pantalla (revisión de diseño)

```sh
QT_QPA_PLATFORM=offscreen scripts/dev-qt target/debug/antea-imedit foto.jpg --keys "<tokens>" --shot /tmp/x.png
```

El arnés (`qml/ShotHarness.qml`) espera a que la imagen esté abierta, envía los tokens y captura 1,5 s
después. Los tokens van separados por espacios:

- **Teclas:** sueltas o separadas por comas (`c`, `a`, `Return`, `Escape`, `comma`, `period`,
  `bracketleft`). Una mayúscula lleva shift; `ctrl+s` lleva control.
- **Acciones de prueba** (px de la vista del lienzo): `@stroke:x,y,x,y,…`, `@rect:x0,y0,x1,y1`,
  `@ellipse:…`, `@text:x,y,palabra`, `@close` (cierra la ventana como el compositor).

Ejemplos: `"c a"` (recorte 1:1 pendiente), `"@ellipse:300,150,560,400 c a Return v"` (recorte aplicado),
`"@rect:300,200,600,400 ctrl+s Return"` (exportar). Sin pantalla, Qt usa el grafo de escena por
**software**: las capturas sirven para el diseño, no para medir la GPU.

## Arquitectura

| Tipo QML | Origen | Qué hace |
|---|---|---|
| `EditorCanvas` | Rust (`src/canvas.rs`) + `cpp/scene.cpp` | `QQuickItem` dueño del documento (`EditDoc`), el zoom y la imagen. Abre con la API por callback del core y pinta con un `QSGImageNode` sobre los píxeles del core **sin copia** (`src/pixels.rs`, `cpp/pixels.cpp`). Publica la transformación imagen → vista, los textos ya formateados (ayuda del pie, estado, metadatos) y las confirmaciones, que caducan solas. |
| `PaletteSource` | Rust (`src/palette.rs`) | Colores de `~/.cache/antea/colors/current.json` (antea-colors) e iconos teñidos como URL `data:`. Se relee al activarse la ventana. |
| `Theme` | QML singleton | Tokens de DESIGN.md §4 y de la especificación §1, más la tinta (`Theme.ink`). |
| `Main` | QML | Ventana, estado de presentación (herramienta, tinta, preajustes), teclado y cadena de `Esc`. |
| `Workspace` | QML | Lienzo, overlay de anotaciones, gestos en curso, texto en edición e indicadores. |
| `CropOverlay` | QML | Recorte **pendiente** en px de imagen. Se aplica con `Enter` o al cambiar de herramienta (un solo paso deshacible). |
| `Header`, `Footer`, `Rail`, `RailButton`, `Chip`, `ExportPanel`, `BodyState`, `Icon`, `Label` | QML | Solo presentación. |

### Overlay de anotaciones

- **Confirmadas:** las pinta QML con `QtQuick.Shapes` (`CurveRenderer`, sin MSAA) y `Text` (`QtRendering`)
  dentro de un único `Item` transformado (`Scale` + `viewX`/`viewY`). El zoom y el desplazamiento no relayan
  nada.
- **Sincronización:** el modelo es un `ListModel` que el puente mantiene con señales finas
  (`commandInserted`, `commandRemoved`, `commandsReset`); la fuente de verdad es `EditDoc`. Los colores
  viajan como `#AARRGGBB`.
- **Gestos en curso** (trazo, forma, texto): se dibujan en px de la vista. Al soltar se envían al puente,
  que convierte a px de imagen, simplifica el trazo y los añade al documento.
- **Exportar:** Rust rasteriza solo al exportar, con el mismo grosor, color y fuente (`Theme.font`,
  resuelta con `fc-match` dentro de la carga asíncrona del core). Lo exportado coincide con lo que se ve.

### Región visible y recorte

Con la herramienta de recorte, el zoom trabaja sobre la imagen entera. Con las demás, sobre el recorte
aplicado: el puente desplaza la fuente del nodo y la transformación del overlay, y QML recorta el overlay a
la imagen visible. La vista previa se usa en AJUSTAR sin recorte; si no, la imagen completa (es el mismo
`Arc`, sin copia).

### Hilos

- Ninguna decodificación, redimensionado, rasterizado ni escritura en el hilo de Qt.
- Los resultados vuelven con `qt_thread().queue(...)`. Soltar un `Request` cancela.
- Los avisos (4,5 s) y las confirmaciones (3 s) caducan en el temporizador único del puente
  (`src/engine.rs`), sin un hilo por aviso.
- Al cerrar: `Engine::shutdown_blocking`.

### Portapapeles (`ctrl+c`)

Copia lo que se ve: el recorte aplicado (un recorte pendiente se aplica antes) y las anotaciones. El core
compone y codifica un PNG rápido (`ExportFormat::PngFast`, ~12 veces más rápido que el PNG normal y algo
más grande) con `Engine::request_encode`, fuera del hilo de Qt. El puente pone los **bytes ya codificados**
como `image/png` (`cpp/platform.cpp`). Con un `QImage`, Qt volvería a codificar el PNG en el hilo
principal cada vez que otra aplicación pegara. En Wayland, el contenido deja de estar disponible al cerrar
antea-imedit, salvo que haya un gestor de portapapeles.

### Salir con ediciones sin exportar

Hay tres vías (`format::QUIT_BY_*`): `q`, `Esc` al final de la cadena y cerrar la ventana (el ✕ de la
cabecera o el compositor, por `onClosing`). Con ediciones sin exportar, cada vía pide repetir **su** gesto
antes de 3 s. Otra vía vuelve a preguntar, y `Esc` cancela salvo que la salida se pidiera con `Esc`. Una
salida aprobada marca `quitting` para que `onClosing` no pregunte otra vez. El arnés sale con `Qt.exit(0)`,
sin pasar por esta guarda.

## Pendiente o diferido (ver `Docs/report/2026-12-22-amazona-ui.md`)

- Iconos sustituibles por el usuario (`$XDG_DATA_HOME/antea/icons`): hoy van embebidos.
- Gestos reales con ratón (lápiz, formas, arrastre del recorte) y recarga al recuperar el foco: sin probar
  en una sesión con pantalla (el arnés solo simula acciones).
- La confirmación del panel de exportar caduca con un `Timer` QML de un disparo (§10 lo permite); las demás,
  en Rust. El destino se comprueba de forma asíncrona (`probeDest` → `destExists`/`destChecking`).
