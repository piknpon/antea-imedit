# antea-imedit

Editor nativo y ligero de imágenes fijas: carga rápida, recorte, dibujo/anotaciones básicas y exportación
limpia. Especificación: `Docs/base/Antea-Imedit.md`. Plan y tareas (locales, no versionadas): `Docs/task/README.md` (marcar `[x]` al
cerrar cada una).

## Crates (Cargo workspace hexagonal: `cli`/`ui-qml` → `core`)

| Carpeta | Paquete | Binario | Papel |
|---|---|---|---|
| `crates/core` | `imedit-core` | — | Dominio, motor y puertos. Rust puro. |
| `crates/cli` | `imedit-cli` | `imedit` | Adaptador batch/headless y benchmarks. |
| `crates/ui-qml` | `imedit-qml` | `antea-imedit` | Adaptador QML + cxx-qt: vista previa, eventos y overlay. |

## Comandos (NixOS)

- `scripts/dev cargo test --workspace` · `scripts/dev cargo clippy --workspace --all-targets` ·
  `scripts/dev cargo fmt --all` (Rust también está instalado en el sistema; `scripts/dev` es el entorno aislado).
- UI: `scripts/dev-qt cargo run -p imedit-qml -- <imagen>` (Qt 6 fusionado: qtdeclarative, qtwayland, qtsvg).
- Release: `scripts/dev cargo build --release -p imedit-cli` → `target/release/imedit`.
- Medir: perfil `--profile profiling` (símbolos para perf/heaptrack).
- Paquete Nix: `nix build .#antea-imedit` (UI + CLI) o `.#imedit-cli`; se consume desde `/etc/nixos` como
  `github:piknpon/antea-imedit/vX.Y.Z`.

## Ramas

- `main`: solo versiones publicadas, cada una con su etiqueta `vX.Y.Z` (la que fija `/etc/nixos`).
- `dev`: desarrollo y pulido. Se fusiona en `main` al publicar una versión; no se hacen commits directos en `main`.
- Flujo completo (publicar con `--ff-only`, correcciones urgentes, reglas): `Docs/guia/ramas.md`.

## Reglas (de la especificación)

- **No destructivo:** imagen base inmutable en `Arc` + `CropRect` + `Vec<DrawCommand>`. Undo/redo por
  operaciones (kilobytes), nunca copias del bitmap.
- **Core:** PROHIBIDO depender de Qt, QML (`cxx-qt`) o CLI (`clap`). Crates permitidos: `tokio`, `rayon`,
  `image`, `fast_image_resize`, `thiserror` y `ab_glyph` (aprobado para el texto). Nada más sin aprobación
  (tampoco `serde`: la CLI traduce sus propios DTO).
- **Hilos:** `tokio` para E/S y cancelación (`CancelToken` propio); `rayon` para decodificar, redimensionar
  y rasterizar, despachado sin bloquear el executor. **Cero** decodificación, resize o escritura en el hilo
  principal de Qt.
- **Memoria:** `BufferPool` acotado (libera los buffers excepcionalmente grandes), `ImageCache` LRU por
  bytes, una imagen decodificada vive en un único sitio (`Arc` o caché).
- `unsafe_code = "forbid"` (salvo el puente cxx-qt). Sin `unwrap()` alcanzable por entrada del usuario.
- Tests de E/S con `tempfile`, nunca contra `$HOME`.

### Restricciones negativas (§4)

- NO crates de audio/vídeo (`ffmpeg`, `cpal`) ni dependencias pesadas sin aprobación.
- NO caché GPU/VRAM separada en el MVP salvo que se active un renderizador por shaders.
- NO `.clone()` de buffers de píxeles para satisfacer al *borrow checker*.
- NO tocar `crates/core` para resolver detalles visuales de QML.

## Convenciones

- Código e identificadores en inglés; documentación, comentarios y mensajes en español (con tildes).
- Documentación en `Docs/{core,guia,cli,report}`; informes de tests/mediciones en `Docs/report/`.
- Métricas: cargar `Docs/base/antea-imedit---metricas.md` **solo** en sesiones de profiling; medir antes y
  después con `imedit bench`.
- UI: seguir `~/Documents/DESIGN.md`; revisar con el agente `amazona` (`.claude/agents/amazona.md`, local)
  antes y después de construir o cambiar una interfaz. Referencia de puente QML: `../antea-view`.
