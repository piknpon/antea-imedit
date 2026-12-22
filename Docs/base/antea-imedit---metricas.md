# Protocolo de Rendimiento y Métricas (Cargar solo en sesiones de profiling)

Al optimizar un módulo, mide antes y después usando `crates/cli` o pruebas de carga reales. No apliques cambios a ciegas.

## Métricas obligatorias (MVP Imagen Fija)
- **Memoria:** Pico de RAM, retención de RAM tras cerrar imagen (verificar liberación de buffers grandes) y cantidad de asignaciones en hot-paths.
- **Tiempos:** Tiempo de arranque (cold start), latencia de apertura de archivo, tiempo de decodificación y tiempo de exportación.
- **CPU:** Uso durante zoom/pan/draw y escalado en `rayon`.

## Métricas diferidas (Activar solo si se añade backend GPU/texturas custom)
- Consumo de VRAM, uso de GPU y separación estricta entre caché RAM y caché GPU.