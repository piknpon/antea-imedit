# Especificación de la interfaz (amazona, 2026-12-22)

Fuente de diseño de la UI de antea-imedit (`crates/ui-qml`, módulo `com.antea.imedit`). La redactó el
agente **amazona** antes de construir, a partir de `~/Documents/DESIGN.md`, los referentes de antea-shell
(`ThemeWindow.qml`, `TimeoutPanel.qml`, `WallpaperCarousel.qml`, `OptionChip.qml`) y la UI de antea-view.
Si esto contradice DESIGN.md, manda DESIGN.md.

Base: se porta antea-view (Theme, Icon, Label, Header, Footer, BodyState, píldora de zoom).
Al portar: Label con `renderType: Text.NativeRendering` (C6), salvo en el texto anotado (`QtRendering`).

## 1. Anatomía

```
┌─ marco 3 px primary (outline sin foco) ──────────────────────────────────────────────┐
│ [image 20] IMEDIT │ foto.jpg          EDITADO  1920×1080 · JPEG │ [AJUSTAR]  ✕       │ cabecera 56
├──────┬───────────────────────────────────────────────────────────────────────────────┤
│▌hand │                                                                               │
│ crop │            lienzo: Theme.backdrop, margen 24; imagen con 1 px outline         │
│ ──── │                                                                               │
│ pen sq circ type                                                                     │
│ ──── │                                                                               │
│ opciones (tinta 2×4, grosor, relleno o relaciones de aspecto)                        │
│ … undo redo ──── download (abajo)                                                    │
├──────┴───────────────────────────────────────────────────────────────────────────────┤
│                     ayuda de teclas / aviso (centrado)                                │ pie 38
└──────────────────────────────────────────────────────────────────────────────────────┘
```

| Región | Medidas | Fondo y bordes |
|---|---|---|
| Ventana | 1180×720 por defecto; mínimo 760×560 | `bg`; marco de 3 px `primary` con foco y `outline` sin él, o con un panel modal abierto (solo un borde `primary` a la vez); sin marco en F11 |
| Cabecera | 56 de alto; márgenes de 20; `spacing` de 14 | `bg` + 1 px `outline` debajo |
| Barra lateral izquierda | 56 de ancho; botones de 56×36 con icono de 18; relleno vertical de 8 | `bg` + 1 px `outline` a la derecha. Herramientas y opciones en un `Flickable` (StopAtBounds, `clip`); deshacer, rehacer y exportar anclados abajo |
| Lienzo | el resto; margen de 24 | `Theme.backdrop`; imagen con marco de 1 px `outline` |
| Pie | 38 de alto; márgenes de 20 | `bg` + 1 px `outline` encima |

Tokens nuevos: `railW 56 · toolH 36 · iconTool 18 · railSepW 24 · railSepPad 8 · swatch 18 · swatchGap 6 ·
swatchRing 24 · chipW 44 · chipH 28 · chipGap 4 · handle 9 · handleHit 24 · veil Qt.rgba(0,0,0,0.42) ·
inkWhite #ffffff · inkBlack #000000 · panelW 680 · panelPad 27 · panelGap 16 · settingRowH 52 ·
settingLabelW 170 · settingValueW 120 · ladderGap 3 · ladderH 10 · ladderOnH 18 · cursorW 2 · minHeight 560`.
Los tiempos de la confirmación (3 s) y de los avisos (4,5 s) viven en Rust.

## 2. Cabecera y pie

**Cabecera:**
1. `image` 20 como punto de estado: `tertiary` cargando, `primary` lista, `error` en error.
2. `IMEDIT`: 15 px, negrita, `letterSpacing 2`, `primary` (`fgMuted` en error).
3. Separador de 1×22 `outline`.
4. Nombre del archivo: 14 px, `fg`, `ElideMiddle`.
5. Estado (`fontSmall`, `letterSpacing 1.5`): `EDITADO` en `tertiary` · `EXPORTADO` en `success` · nada si no
   hay ediciones · `CAMBIÓ EN DISCO` en `tertiary` si se ignoró el aviso.
6. Metadatos (`fontSmall+1`, `fgMuted`): `1920×1080 · JPEG`; con recorte, `1200×800 · recorte · JPEG`;
   mientras carga, `…`.
7. Separador + píldora de zoom de antea-view.
8. `x` 16 `fgMuted`: la única acción (= cerrar la ventana; confirma como el compositor).

Título de la ventana: `foto.jpg — Antea Imedit` o `foto.jpg (editado) — Antea Imedit`.

**Pie:** una línea centrada, `fontSmall+1`. Prioridad: confirmación (`tertiary`) > aviso temporal
(`success`/`error`, 4,5 s) > archivo cambiado (`tertiary`, persistente) > ayuda (`fgMuted`). La ayuda la
compone **Rust** y solo lista las teclas que hacen algo en ese momento.

| Estado | Texto |
|---|---|
| Cargando / error | `esc q salir` |
| VER | `v c p r e t herramienta · hjkl desplazar · + - 1 f zoom · u deshacer · U rehacer · X borrar dibujos · R recargar · ctrl+s exportar · ctrl+c copiar · F11 pantalla completa · q salir` |
| RECORTE | `hjkl mover · HJKL tamaño · a relación · A orientación · x quitar recorte · enter aplicar · v p r e t herramienta · ctrl+c copiar · esc cancelar` |
| LÁPIZ | `, . color · [ ] grosor · + - 1 f zoom · u deshacer · U rehacer · v c r e t herramienta · ctrl+s exportar · ctrl+c copiar · esc ver` |
| RECT. / ELIPSE | `, . color · [ ] grosor · s relleno · shift cuadrado` (`círculo`) `· u deshacer · U rehacer · v c p e t herramienta · ctrl+s exportar · ctrl+c copiar · esc ver` |
| TEXTO | `i escribir en el centro · , . color · [ ] tamaño · u deshacer · v c p r e herramienta · ctrl+s exportar · ctrl+c copiar · esc ver` |
| Texto en edición | `enter confirmar · ctrl+u borrar · esc cancelar` |
| Confirmar borrado | `¿Borrar los 5 dibujos? X otra vez para confirmar · esc cancelar` |
| Confirmar salida (q) | `Hay ediciones sin exportar · q otra vez para salir · ctrl+s exportar · esc cancelar` |
| Confirmar salida (esc) | `Hay ediciones sin exportar · esc otra vez para salir · ctrl+s exportar` |
| Confirmar salida (cerrar) | `Hay ediciones sin exportar · cierra otra vez para salir · ctrl+s exportar · esc cancelar` |
| Confirmar recarga | `¿Recargar y perder la edición? R otra vez para confirmar · esc cancelar` |
| Archivo cambiado | `El archivo cambió en disco · R recargar (pierde la edición) · esc ignorar` |
| Exportado | `Exportado: foto-edit.png · 1200×800 · 845 KB` (`success`) |
| Copiado | `Copiado al portapapeles · 1200×800 · 1,1 MiB` (`success`) |
| Recargado | `Recargado desde el disco` (`success`) |

## 3. Barra de herramientas

`hand` VER (`v`) · `crop` RECORTE (`c`) · separador · `pen` LÁPIZ (`p`) · `square` RECTÁNGULO (`r`) ·
`circle` ELIPSE (`e`) · `type` TEXTO (`t`) · separador · opciones · espacio flexible · `undo` (`u`) ·
`redo` (`U`) · separador · `download` EXPORTAR (`ctrl+s`: `fg` con ediciones, `fgMuted` sin ellas).

- **Botones:** activo = `surfaceHigh` + barra izquierda de 3 px `primary` + icono `primary`; hover =
  `surface` + icono `fg`; reposo = transparente + `fgMuted`; sin efecto o cargando = opacidad 0,35. Sin
  transiciones ni *tooltips*.
- **Tinta** (lápiz, formas y texto): rejilla 2×4 de muestras de 18×18 (gap 6, borde de 1 px `outline`);
  elegida = anillo de 24 con 2 px `primary`; hover = anillo de 1 px `fgMuted`; teclas `,` `.`. Orden:
  `error | warning · success | info · secondary | fgMuted · inkWhite | inkBlack`. Por defecto `error`.
  El color se **resuelve a RGBA al crear** el comando (cambiar la paleta no repinta).
- **Grosor:** 3 chips de 44×28 (activo `surfaceHigh` + 2 px `primary`; reposo 1 px `outline`) con una muestra
  de línea de 1, 3 y 5 px. Teclas `[` `]`. **Tamaño de texto:** igual, con «a» a 10, 13 y 17 px.
- **Relleno** (formas): chip con el icono `fill` 16; tecla `s`.
- **Recorte:** chips compactos `LIBRE · 1:1 · 4:3 · 16:9` (`fontSmall`, `letterSpacing 1`); `A` intercambia la
  orientación (3:4, 9:16).

Grosor y tamaño de texto en px de imagen, a partir del lado corto L (los calcula el puente):

| Preajuste | Grosor | Tamaño de texto |
|---|---|---|
| fino / pequeño | 0,3 % de L (mín. 2) | 2,5 % de L (mín. 12) |
| medio | 0,6 % de L (mín. 3) | 4 % de L (mín. 12) |
| grueso / grande | 1,2 % de L (mín. 5) | 6 % de L (mín. 12) |

## 4. Overlays (declarativos, en coordenadas de imagen)

- **Recorte:** velo con 4 `Rectangle` `Theme.veil` (sin máscaras); marco de 1 px `primary` por fuera;
  8 asas de 9×9 `primary` con 1 px `bg` (hover `fg`; zona de clic de 24); tercios de 1 px `fgMuted` solo al
  arrastrar; etiqueta `1200×800 · 3:2` en `fontSmall` `fg` sobre `bg` (16 de alto, relleno de 10). Cursores:
  Cross, SizeAll y los de redimensionar. El recorte queda **pendiente** en QML: `Enter` lo aplica con un único
  paso deshacible, `Esc` lo descarta y cambiar de herramienta lo aplica. Fuera de la herramienta, el lienzo
  **muestra solo la zona recortada**.
- **Trazo y formas:** `Shape` (`preferredRendererType: Shape.CurveRenderer`, nunca `layer.samples`) +
  `ShapePath` con la tinta, RoundCap y RoundJoin; igual al confirmado. Etiqueta de medida al arrastrar formas.
  Cursor Cross.
- **Texto:** `TextInput` en el clic (o en el centro con `i`); `font.pixelSize` = tamaño × escala (nunca
  `scale:`); caja de 1 px `primary` con 4 px de relleno; `cursorDelegate` fijo de 2 px `primary` sin parpadeo.
  Confirmados con `Label` y `renderType: Text.QtRendering`. Cursor IBeam.
- **Ver:** mano abierta o cerrada solo si hay desbordamiento; indicadores de posición de antea-view.

## 5. Panel de exportar (modelo TimeoutPanel)

Capa con velo; marco centrado de `min(680, ancho − 120)`, `bg`, 3 px `primary`, márgenes de 27 y `spacing`
de 16. Clic fuera = cerrar.

- **Cabecera:** `download` 20 + `EXPORTAR` + píldora de estado y acción (28 de alto, borde de 2):
  `EXPORTAR` (`primary`) / `EXPORTANDO` (`tertiary`, sin respuesta) / `CONFIRMAR` (`tertiary`).
- **Resumen** (13 px `fg`): `Se guardará en ~/Pictures/foto-edit.png: 1200×800, PNG sin pérdida, con el recorte y 5 anotaciones.`
- **FORMATO:** chips con subtítulo `PNG / sin pérdida · JPEG / con pérdida · WEBP / sin pérdida`.
- **AJUSTES:** filas de 52 de alto (icono 18, etiqueta de 14 px y 170 de ancho, valor de 17 px en negrita y
  120 de ancho, alineado a la derecha); fila con el cursor: `surfaceHigh` + 1 px `primary` (ver C1).
  - Calidad: escalera 30·40·50·60·70·75·80·85·90·93·95·100 (por defecto 90). Desactivada si el formato no es JPEG.
  - Tamaño: `ORIGINAL` + lado largo 3840·2560·1920·1600·1280·1024·800, filtrados en Rust a los menores que
    el original (equivale a `--fit`).
  - Destino: ruta de 13 px `ElideMiddle`; la extensión sigue al formato hasta que se edita; etiqueta `EXISTE`
    (`tertiary`) u `ORIGINAL` (`error`); `e` edita la ruta.
- **Exportando:** todo a 0,35; fase en `fgMuted` (`Componiendo…`); `esc cancelar`. **Éxito:** se cierra,
  aviso `success` en el pie y `EXPORTADO` en la cabecera. **Error:** sigue abierto, con una línea `error`.
  **Sobrescribir** (el original o un archivo que ya existe): `Enter` pide confirmar (`tertiary`, 3 s):
  `Sobrescribir foto.jpg (el original) · enter otra vez para confirmar · esc cancelar`.
- Pie del panel: `j k fila · h l valor · f formato · e editar ruta · O sobrescribir original · enter exportar · esc volver`.

## 6. Teclado

- **Globales:** `v c p r e t` herramienta · `+ = -` zoom · `1` 100 % · `f` AJUSTAR · `hjkl`/flechas
  desplazar (con desbordamiento) · ctrl+rueda/pinza zoom · rueda desplaza · botón central o espacio +
  arrastre desplaza · `u` `ctrl+z` deshacer · `U` `ctrl+shift+z` `ctrl+y` rehacer · `, .` color · `[ ]`
  grosor o tamaño · `X` borrar dibujos (confirma) · `R` recargar (confirma si hay ediciones) · `ctrl+s`
  exportar · `ctrl+c` copiar el resultado al portapapeles (PNG; aplica antes un recorte pendiente) ·
  `F11` · `q` salir (confirma si hay ediciones).
- **Recorte:** `hjkl` mover un 1 % · `H L` ancho · `K J` alto · `a` relación · `A` orientación ·
  `x` quitar recorte · `Enter` aplicar.
- **Formas:** `shift` cuadrado o círculo · `s` relleno.
- **Texto:** clic o `i` colocan el campo; mientras se escribe **ninguna tecla se escapa**; `Enter` confirma;
  `ctrl+u` borra; `Esc` cancela.
- **Cadena de `Esc`:** confirmación → panel de exportar (confirmación → ruta editada → cancelar la exportación
  → cerrar) → texto en edición → gesto en curso → recorte pendiente → aviso del archivo cambiado →
  herramienta a VER → zoom a AJUSTAR → salir de pantalla completa → salir (confirma si hay ediciones).

## 7. Iconos

Se reutilizan `image`, `image-off`, `layers`, `x`, `scan`, `zoom-in` y `folder` (antea-view), y `crop` y
`gauge` (antea-shell). Nuevos, con la plantilla `mk` de DESIGN.md §6 (aprobados a 14 px salvo `hand`, que
no se usa por debajo de 16): `hand`, `pen`, `square`, `circle`, `type`, `undo`, `redo`, `download`, `fill`
y `maximize`. Los trazados están en `crates/ui-qml/qml/icons/`.

## 8. Conflictos y reglas pendientes del autor

- **C1:** fila con el cursor del panel: §3 dice `primary` y TimeoutPanel usa `fgMuted`. Se usa `primary`.
- **C2 (aplicado):** `r` rectángulo, `R` recargar, `x` quitar recorte.
- **C10 (aplicado):** el recorte queda pendiente y se aplica con `Enter` o al cambiar de herramienta.
- **C5:** el `TextInput` de ThemeWindow parpadea (§10); el editor usa un cursor fijo.
- **C9:** `~/Documents/DESIGN.md` y `antea-shell/docs/DESIGN.md` difieren. La copia del repositorio trae las
  reglas «mientras se escribe ninguna tecla se escapa» y «`Esc` en una confirmación la cancela».
- **Reglas propuestas para DESIGN.md** (R1-R7): ventana propia; color de contenido frente a color de
  interfaz; overlays sobre imagen; campos de texto sin parpadeo; barra lateral de herramientas; estado del
  documento (`EDITADO`/`EXPORTADO`); el IPC no aplica a aplicaciones de ventana.
