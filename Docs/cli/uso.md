# Uso de `imedit`

CLI de antea-imedit. Usa **los mismos casos de uso** del core que la UI: abrir, recortar, anotar,
redimensionar y exportar. Sirve también para medir sin abrir la GUI.

```sh
scripts/dev cargo build --release -p imedit-cli   # → target/release/imedit
```

## Opciones globales

| Opción | Qué hace |
|---|---|
| `--json` | Salida JSON, una línea por resultado (los errores van a stderr, también en JSON). |
| `--workers N` | Hilos de trabajo (por defecto, núcleos − 1, como mucho 8). |
| `--font ruta.ttf` | Fuente TTF/OTF para las anotaciones de texto. Sin ella, exportar un texto da error. |

## `imedit info <archivos…>`

Formato, dimensiones (ya orientadas por EXIF) y tamaño del archivo. Solo lee la cabecera, sin decodificar.
Si un archivo falla, sigue con el resto y termina con el código del primer error.

```sh
imedit info foto.jpg otra.png
imedit --json info foto.jpg
```

## `imedit edit <entrada> -o <salida> [opciones]`

El formato de salida sale de la extensión: `.png`, `.jpg`/`.jpeg` o `.webp` (WebP siempre **sin pérdida**).

| Opción | Qué hace |
|---|---|
| `--crop X,Y,W,H` | Recorte en píxeles de la imagen (ya orientada). Si se sale de la imagen, es un error. |
| `--resize WxH` | Tamaño final exacto, tras el recorte. |
| `--fit WxH` | Reduce para caber en la caja conservando la proporción. Nunca amplía. |
| `--draw cmds.json` | Anotaciones (formato abajo). |
| `--quality Q` | Calidad JPEG 1-100 (90 por defecto). Solo vale con salida JPEG. |
| `--overwrite` | Permite que la salida sea el propio archivo de entrada. Sin esta opción, eso es un error. |

La salida se escribe de forma atómica: primero un temporal en la misma carpeta y después un `rename`.
Ningún error deja un archivo a medias.

```sh
imedit edit foto.jpg --crop 100,50,1920,1080 --fit 1280x1280 -o recorte.webp
imedit --font /ruta/DejaVuSans.ttf edit foto.jpg --draw notas.json --quality 85 -o anotada.jpg
```

### Formato de `--draw`

Una lista JSON de comandos. Las coordenadas van en píxeles de la imagen **antes** del recorte; lo que
queda fuera del recorte no aparece. Los colores son `#RRGGBB` o `#RRGGBBAA`.

```json
[
  {"type": "stroke",  "points": [[10, 10], [200, 40], [260, 90]], "width": 4, "color": "#ff0000"},
  {"type": "rect",    "rect": [20, 20, 100, 50], "stroke": {"width": 2, "color": "#000000"}, "fill": "#ffff0080"},
  {"type": "ellipse", "rect": [150, 80, 60, 60], "fill": "#00ff00"},
  {"type": "text",    "origin": [30, 200], "size": 32, "color": "#ffffff", "text": "Hola\nsegunda línea"}
]
```

- `stroke`: trazo a mano alzada; con un solo punto pinta un disco.
- `rect` / `ellipse`: `rect` es `[x, y, ancho, alto]`; necesitan `stroke` o `fill`, o los dos. La elipse va
  inscrita en el rectángulo.
- `text`: `origin` es la esquina superior izquierda de la primera línea y `size` el tamaño em en píxeles
  (como `font.pixelSize` en QML). Necesita `--font`.

Los errores dicen qué comando falla («comando 3: grosor del trazo no positivo»).

## `imedit bench <carpeta|imagen> [--ops info,full,preview,export] [--iters N] [--limit N]`

Mide la latencia de la cabecera (`info`), la decodificación completa (`full`), la vista previa para una
pantalla de 1920×1080 (`preview`) y la exportación a PNG, JPEG y WebP de un documento de prueba (recorte
del 80 % y tres anotaciones). Cada apertura empieza con la caché vacía. Da la mediana, el p95, el máximo
y la media, más el RSS pico y el RSS tras cerrar todo. Las exportaciones van a una carpeta temporal que se
borra al terminar.

```sh
scripts/dev cargo run --release -p imedit-core --example gen_fixtures -- /tmp/fx 20 4000 3000
target/release/imedit bench /tmp/fx --iters 3
```

## `imedit formats`

Formatos de lectura y escritura de este binario.

## Códigos de salida

| Código | Significado |
|---|---|
| 0 | Bien |
| 1 | Error interno o de codificación |
| 2 | Uso o argumentos: opción inválida, recorte fuera de la imagen, JSON mal formado, textos sin `--font`, sobrescribir sin `--overwrite` |
| 3 | E/S: no existe, no es un archivo, permisos |
| 4 | Contenido: archivo roto, formato no soportado, imagen demasiado grande, fuente inválida |
| 5 | El motor no se cerró a tiempo |
