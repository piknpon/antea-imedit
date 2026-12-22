# 2026-12-22 — Línea base de métricas (T37)

Medido antes de optimizar, según `Docs/base/antea-imedit---metricas.md`. Este informe no cambia código de
producción. Commit medido: `78e59cd` más los tests de T36.

## Máquina y entorno

| | |
|---|---|
| CPU | AMD Ryzen 5 8600G (6 núcleos, 12 hilos; hasta 5,26 GHz; gobernador `powersave`) |
| RAM | 27 GiB |
| SO | NixOS, Linux 7.3.8, glibc malloc |
| Rust | 1.99.1, perfil `profiling` (= release + `debug = "line-tables-only"`, sin `strip`) |
| Datos | Carpeta temporal en `/tmp`: 20 JPEG de 4000×3000 (90 MiB) y 10 PNG de 4000×3000 (301 MiB), generados con `gen_fixtures`, con ruido (comprimen como fotos) |

```sh
scripts/dev cargo build --profile profiling -p imedit-cli
scripts/dev cargo run --release -p imedit-core --example gen_fixtures -- $FX/jpg 20 4000 3000 jpg
scripts/dev cargo run --release -p imedit-core --example gen_fixtures -- $FX/png 10 4000 3000 png
target/profiling/imedit bench $FX/jpg --json --iters 3                       # tabla 1
target/profiling/imedit bench $FX/jpg --json --ops full,export --limit 5 --iters 2 --workers N   # tabla 3
MALLOC_ARENA_MAX=1 target/profiling/imedit bench $FX/jpg --json --iters 2 --limit 10           # tabla 2
heaptrack --record-only target/profiling/imedit bench $FX/jpg --ops OP --limit 5 --iters 2     # tabla 4
scripts/dev-qt cargo build --profile profiling -p imedit-qml                                     # tabla 5
```

En `bench`, cada apertura se hace con la caché vacía, porque la sesión se cierra en cada iteración. La
exportación compone un recorte con 3 anotaciones (trazo, rectángulo y elipse) y codifica en una carpeta
temporal.

## 1. Tiempos (JPEG 4000×3000, 8 hilos, 60 muestras por operación)

| Operación | p50 | p95 | máx. |
|---|---:|---:|---:|
| `info` (solo la cabecera) | 0,52 ms | 1,1 ms | 3,2 ms |
| `full` (decodificación completa) | 37,5 ms | 49,6 ms | 51,8 ms |
| `preview` (para una pantalla de 1920×1080, sale de la completa) | 44,5 ms | 58,1 ms | 64,9 ms |
| exportar a PNG | **1 290 ms** | 1 307 ms | 1 411 ms |
| exportar a JPEG (calidad 90) | 161 ms | 175 ms | 221 ms |
| exportar a WebP sin pérdida | 89 ms | 98 ms | 131 ms |

Con PNG de 4000×3000 (8 hilos, 20 muestras): `full` 60,7 ms y `preview` 68,3 ms. Exportar: PNG 1 348 ms,
JPEG 169 ms y WebP 67 ms.

### Arranque en frío

| Proceso | p50 | p95 | Notas |
|---|---:|---:|---|
| `imedit --version` | 2,9 ms | 3,3 ms | 30 ejecuciones |
| `imedit info foto.jpg` | 6,0 ms | 6,5 ms | 30 ejecuciones (también con `--json`) |
| `imedit edit foto.jpg --crop … -o x.jpg` | 122 ms | 124 ms | 10 ejecuciones: abrir, recortar a 2000×1500 y codificar el JPEG |
| `antea-imedit foto.jpg`, hasta la imagen lista | **132 ms** | 154 ms | 10 ejecuciones, sin pantalla (`QT_QPA_PLATFORM=offscreen`) |
| `antea-imedit` con un archivo que no existe | 70 ms | 75 ms | 5 ejecuciones: lo que cuesta arrancar Qt y QML solos |

La UI se midió con `--keys q`: el arnés pulsa `q` 300 ms después de tener la imagen lista, y esos 300 ms se
restan del total. La cifra incluye cerrar el proceso. Sin pantalla, Qt pinta por software, así que esto mide
el arranque, no la GPU.

## 2. Memoria

| Caso | Pico de RSS | RSS tras cerrar todo |
|---|---:|---:|
| `bench`, 20 JPEG, 8 hilos | 153 MiB | **99 MiB** |
| `bench`, 10 JPEG, 8 hilos | 125 MiB | 87 MiB |
| `bench`, 5 JPEG, 1 hilo | 145 MiB | 145 MiB (no se devuelve nada) |
| `bench`, 10 PNG, 8 hilos | 176 MiB | 176 MiB |
| `MALLOC_ARENA_MAX=1` (10 JPEG) | 114 MiB | **16 MiB** |
| `MALLOC_ARENA_MAX=2` (10 JPEG) | 114 MiB | 16 MiB |
| `MALLOC_MMAP_THRESHOLD_=1048576` (10 JPEG) | 102 MiB | 8,7 MiB |
| `MALLOC_TRIM_THRESHOLD_=1048576` (10 JPEG) | 101 MiB | 7,6 MiB |
| UI con un JPEG de 4000×3000, sin pantalla | 130 MiB | — |
| UI sin imagen | 69 MiB | — |

Al terminar, el motor está limpio: `pool.retained_bytes = 0`, caché vacía, `decode_budget_in_use = 0`
(también en los tests de T36). **Lo que queda retenido es del asignador de glibc**, no del programa: con
cualquiera de los umbrales de la tabla, la retención baja de ~90 MiB a menos de 16 MiB.

Pero devolver la memoria al sistema tiene un coste: la siguiente apertura vuelve a provocar fallos de página.

| Con | `full` p50 | `preview` p50 | Exportar a JPEG p50 |
|---|---:|---:|---:|
| glibc por defecto | 36,8 ms | 43,7 ms | 162 ms |
| `MALLOC_ARENA_MAX=1` | 48,1 ms (+31 %) | 59,5 ms (+36 %) | 161 ms |
| `MALLOC_MMAP_THRESHOLD_=1 MiB` | 51,0 ms (+39 %) | 63,8 ms (+46 %) | 156 ms |

## 3. Escalado de rayon (5 JPEG × 2 iteraciones por fila)

| Hilos | `full` p50 | Exportar PNG p50 | Exportar JPEG p50 | Exportar WebP p50 | Tiempo total |
|---:|---:|---:|---:|---:|---:|
| 1 | 37,4 ms | 1 286 ms | 175 ms | 92,0 ms | 15,95 s |
| 2 | 39,3 ms | 1 338 ms | 172 ms | 90,0 ms | 16,26 s |
| 4 | 37,7 ms | 1 297 ms | 163 ms | 81,2 ms | 15,96 s |
| 8 | 36,8 ms | 1 281 ms | 161 ms | 74,1 ms | 15,64 s |
| 11 | 36,5 ms | 1 292 ms | 160 ms | 79,7 ms | 15,76 s |

**Más hilos no aceleran nada.** Para una sola imagen, todas las rutas calientes son secuenciales: la
decodificación JPEG y PNG del crate `image`, el compresor deflate del PNG, el codificador JPEG y el
redimensionado (`fast_image_resize` sin su función `rayon`). El rasterizado por franjas trabaja en paralelo,
pero 3 anotaciones no pesan. El planificador solo serviría para varias imágenes a la vez, y el editor abre una.

## 4. Asignaciones (heaptrack 1.5, 5 JPEG × 2 iteraciones por operación)

| Operación | Llamadas al asignador | Temporales | Pico de heap |
|---|---:|---:|---:|
| `info` (incluye el arranque del proceso) | 880 | 94 | 4,8 MiB |
| `full` | 1 825 → **~95 por decodificación** | 186 | 45,6 MiB |
| `preview` | 27 237 → **~2 600 por vista previa** | 196 | 54,1 MiB |
| exportar (3 formatos) | 5 608 → **~160 por exportación** | 1 444 | 112 MiB |

En `preview`, 25 200 de las 27 237 llamadas vienen de un mismo sitio:
`fast_image_resize-6.2.0/src/convolution/optimisations.rs:80`, el `collect` de los coeficientes de la
convolución. Es un `Vec` pequeño por fila o columna de salida, en cada redimensionado, y los reserva el
crate, no nuestro código. Los buffers de píxeles sí salen del `BufferPool`.

Lo que heaptrack marca como fugas (1–42 KiB) son reservas que viven todo el proceso: el pool de rayon, el
runtime de tokio y `OnceLock`.

## 5. CPU durante zoom, desplazamiento y dibujo — **sin medir**

Hay que medirlo en una sesión Wayland real, con la ventana a la vista. Este entorno solo tiene
la plataforma sin pantalla, que pinta por software y no representa a la GPU. Por diseño, el zoom y el
desplazamiento solo cambian una transformación y las coordenadas de la fuente del nodo (sin redimensionar ni
rehacer el overlay), así que no deberían gastar CPU apreciable. Falta confirmarlo con:

```sh
scripts/dev-qt target/profiling/antea-imedit foto.jpg &
pidstat -u -p $! 1        # o: top -p $!   (mientras se hace zoom con la rueda, se arrastra y se dibuja)
```

GPU y VRAM: diferidas, según el protocolo.

## Puntos a vigilar (no se ha cambiado nada; son decisiones para optimizar después)

1. **Exportar a PNG tarda 1,3 s** con 12 MP de ruido: `CompressionType::Default` con `FilterType::Adaptive`
   en `crates/core/src/codec/encode.rs:75`. Con fotos reales comprimirá algo mejor, pero el orden de magnitud
   no cambia. Opciones: `CompressionType::Fast`, o un filtro fijo (`Sub`/`Paeth`). Hay que medir el tamaño
   resultante antes de decidir. **Medido después** con `ExportFormat::PngFast` (`CompressionType::Fast`, que ya usa
   el portapapeles): foto con ruido de 12 MP, 17,7 MiB en 1,8 s frente a 28,3 MiB en 77 ms; captura de pantalla de
   1180×720, 0,6 MiB en 76 ms frente a 0,7 MiB en 2 ms. En el bench, `export_png_fast` p50 = 102 ms.
2. **Retención de glibc tras cerrar (~90 MiB).** Se reduce a menos de 16 MiB con `MALLOC_ARENA_MAX=2` o con
   un umbral de `mmap` fijo, pero cada apertura cuesta entre 11 y 14 ms más. En la UI, con una sola imagen
   abierta, quizá compense: decídelo tú. Se puede fijar desde el lanzador, o con `mallopt` en el
   adaptador QML (es `unsafe`, y solo se permite en el puente cxx-qt). Nunca en el core.
3. **Hilos de trabajo:** el valor por defecto (núcleos − 1, como mucho 8) no aporta velocidad, porque cada
   decodificación en vuelo reserva su propio bitmap. Con 2 se mantendría la misma latencia y habría menos
   picos si se abren imágenes seguidas. Hay que medirlo con aperturas encadenadas antes de cambiarlo.
4. **~2 600 asignaciones por vista previa** dentro de `fast_image_resize`. No se notan en el tiempo, porque
   cada una cuesta microsegundos. Si se quiere quitar, se puede reutilizar un `Resizer` por hilo, siempre
   que el crate cachee los coeficientes; si no, solo queda hablar con el crate o activar su función `rayon`.
   Esto último paraleliza, pero no quita las asignaciones.
5. **`preview` cuesta más que `full`** (44 frente a 37 ms) porque sale de la imagen completa:
   decodifica y luego redimensiona. En JPEG se podría decodificar ya a escala 1/2, 1/4 u 1/8 (DCT
   escalada), pero `image` no lo ofrece y haría falta otro crate. Queda anotado, sin plan.
6. **Arranque de la UI:** 70 ms se van en Qt y QML, y unos 60 ms en abrir la imagen. Está bien.
