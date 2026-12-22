# Antea imedit

Editor nativo y ligero de imágenes fijas para Wayland, hecho con Rust y QML (Qt 6). Carga rápido, recorta,
anota (lápiz, rectángulo, elipse y texto) y exporta limpio a PNG, JPEG o WebP sin pérdida. Nunca modifica
el original: la edición es un recorte más una lista de anotaciones, y deshacer no copia el bitmap.

- `antea-imedit`: la ventana del editor.
- `imedit`: CLI con los mismos casos de uso (`info`, `edit`, `formats`, `bench`), sin abrir la interfaz.

## Instalar (NixOS, flake)

```nix
# flake.nix
inputs.antea-imedit = {
  url = "github:piknpon/antea-imedit/v0.1.0";
  inputs.nixpkgs.follows = "nixpkgs";
};

# un módulo de home-manager (o environment.systemPackages)
home.packages = [ inputs.antea-imedit.packages.${pkgs.stdenv.hostPlatform.system}.default ];
```

Paquetes: `default` / `antea-imedit` (la UI y la CLI) e `imedit-cli` (solo la CLI, sin Qt). También hay
`overlays.default`. Para probarlo sin instalar: `nix run github:piknpon/antea-imedit`.

## Usar

```sh
antea-imedit foto.jpg          # también se puede arrastrar una imagen a la ventana
```

| Teclas | Qué hacen |
|---|---|
| `v` `c` `p` `r` `e` `t` | Herramientas: ver, recortar, lápiz, rectángulo, elipse y texto |
| `, .` y `[ ]` | Color y grosor (o tamaño del texto) |
| `s` | Relleno (rectángulo y elipse) |
| `a` y `A` | Relación del recorte (libre, 1:1, 4:3, 16:9) y orientación |
| `Enter` | Aplicar el recorte |
| `u`/`ctrl+z` y `U`/`ctrl+y` | Deshacer y rehacer |
| `+ - 1 f`, rueda, pinza | Zoom; `hjkl`, flechas o arrastre con espacio desplazan |
| `ctrl+s` | Exportar (formato, calidad y tamaño; avisa antes de sobrescribir) |
| `ctrl+c` | Copiar el resultado al portapapeles (PNG) |
| `X` y `R` | Borrar los dibujos y recargar el archivo (las dos piden confirmación) |
| `F11` | Pantalla completa |
| `Esc` y `q` | Retroceder una capa o salir; con ediciones sin exportar hay que repetir la tecla |

El pie de la ventana muestra siempre las teclas que sirven en ese momento. La lista completa está en
[`Docs/guia/ui-spec.md`](Docs/guia/ui-spec.md) §6, y la CLI se explica en [`Docs/cli/uso.md`](Docs/cli/uso.md).

## Desarrollar

```sh
nix develop                                       # o scripts/dev y scripts/dev-qt
cargo test --workspace
cargo run -p imedit-qml -- foto.jpg
```

- Arquitectura y reglas: [`CLAUDE.md`](CLAUDE.md) y [`Docs/base/Antea-Imedit.md`](Docs/base/Antea-Imedit.md).
- Guía de la interfaz: [`Docs/guia/ui.md`](Docs/guia/ui.md).
- Mediciones: [`Docs/report/`](Docs/report/).

Ramas: `main` lleva las versiones publicadas (las etiquetas `vX.Y.Z`) y `dev` el desarrollo. Los cambios
llegan a `main` solo al publicar una versión; el flujo está en [`Docs/guia/ramas.md`](Docs/guia/ramas.md).

## Licencia

MIT o Apache-2.0, a tu elección ([`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE)).
