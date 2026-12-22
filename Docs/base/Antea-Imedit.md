# Especificación de Arquitectura — Antea-imedit 
## 1. Visión ("Potencia siendo pequeño")
- **Alcance MVP:** Editor nativo y ligero de imágenes fijas enfocado en carga rápida, recorte (crop), dibujo/anotaciones básicas (draw) y exportación limpia.
- **Diseño No Destructivo:** Nunca dupliques el bitmap completo en cada trazo o recorte. El estado editable se representa como: `Imagen Base (inmutable en Arc)` + `CropRect` + `Vec<DrawCommand>` (vector de trazos). Así el Undo/Redo ocupa kilobytes en lugar de decenas de megabytes.

## 2. Arquitectura Hexagonal (Cargo Workspace)
Dependencias unidireccionales estrictas (`cli`/`ui-qml` -> `core`).

1. `crates/core` (Dominio, Motor y Puertos — Rust puro):
   - **PROHIBIDO:** Cualquier dependencia de Qt, QML (`cxx-qt`) o CLI (`clap`).
   - **Crates permitidos:** `tokio` (I/O de disco y coordinación), `rayon` (procesamiento CPU intensivo), `image` (decode/encode), `fast_image_resize` (escalado/preview), `thiserror`.
   - **Puertos (traits mínimos):**
     - `ImageStore`: Lectura/escritura asíncrona en disco (soporta *lazy loading* de metadatos/vista previa antes del tamaño completo y *lazy reload* si el archivo cambia).
     - `BufferPool`: Pool acotado para reutilizar `Vec<u8>` en transformaciones y exportación.
     - `ImageCache`: Caché LRU limitada por **bytes máximos** (no por cantidad de imágenes).

2. `crates/cli` (Adaptador primario — Batch / Headless):
   - Permite aplicar recortes, redimensionados y exportaciones desde terminal usando exactamente los mismos casos de uso de `core`. Sirve además para correr benchmarks sin abrir la GUI.

3. `crates/ui-qml` (Adaptador primario — QML + `cxx-qt`):
   - **Responsabilidad única:** Renderizar la vista previa actual, capturar eventos del ratón/lápiz (coordenadas de recorte o puntos de trazo) y enviar comandos ligeros al puente de Rust.
   - **Dibujo fluido sin copiar bitmaps:** Mientras el usuario dibuja o ajusta el recorte, QML renderiza el *overlay* de forma declarativa/reactiva. Rust solo rasteriza/compone los trazos sobre el buffer final al exportar o actualizar la caché.
   - **Regla de hilos:** Cero decodificación, resize o escritura en el hilo principal de Qt.

## 3. Reglas de Memoria y Concurrencia
- **Tokio vs Rayon:** Usa `tokio` para I/O y cancelación (`CancellationToken` si el usuario cambia de imagen rápido). Usa `rayon` (despachado sin bloquear el executor de Tokio) para decodificar, redimensionar o rasterizar píxeles.
- **Buffer Pooling acotado:** Reutiliza buffers de procesamiento para evitar asignaciones repetitivas. Impón un tope máximo al pool y libera (drop) buffers excepcionalmente grandes al terminar la tarea para no retener RAM indefinidamente.
- **Cero duplicación:** Una imagen decodificada vive en un único lugar (compartida vía `Arc` o manejada por la caché LRU con límite de bytes).

## 4. Restricciones Negativas
- NO agregues crates de audio/video (`ffmpeg`, `cpal`) ni dependencias pesadas sin aprobación.
- NO implementes caché GPU/VRAM separada en el MVP salvo que se active explícitamente un renderizador por shaders.
- NO hagas `.clone()` de buffers de píxeles para satisfacer al *borrow checker*.
- NO toques `crates/core` para resolver detalles visuales de QML.
