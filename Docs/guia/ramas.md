# Ramas: `main` y `dev`

| Rama | Papel | Quién la usa |
|---|---|---|
| `main` | **Estable y consumible.** Solo contiene versiones publicadas; cada una lleva su etiqueta `vX.Y.Z`. | Quien instala el programa: `/etc/nixos` y cualquier flake que lo use, siempre fijados a una etiqueta. |
| `dev` | **Desarrollo continuo.** Aquí se programa, se prueba y se pule. Puede estar a medias. | Quien desarrolla. |

`main` nunca va por delante de `dev`. Así, publicar una versión es solo avanzar `main` hasta `dev`, y nunca hay
conflictos entre las dos ramas.

## Trabajar a diario (en `dev`)

```sh
git switch dev
git pull --ff-only
# … cambios, tests …
git commit
git push
```

- No hagas commits en `main` ni fusiones nada en ella salvo al publicar.
- Para trabajos largos puedes usar una rama de función a partir de `dev` (`git switch -c feat/x dev`).
  Fusiónala de vuelta en `dev`, no en `main`.

## Publicar una versión (`dev` → `main`)

1. En `dev`, con los tests en verde (`cargo test --workspace`, `nix build .#antea-imedit`) y tras probar la
   interfaz a mano, sube la versión en `Cargo.toml` (`[workspace.package] version`) y haz commit.
2. Avanza `main` sin commit de fusión:
   ```sh
   git switch main
   git merge --ff-only dev
   git tag -a vX.Y.Z -m "Antea imedit vX.Y.Z"
   git push origin main vX.Y.Z
   git switch dev
   ```
   Si `--ff-only` falla, `main` tiene algo que `dev` no tiene. No fuerces nada: revisa la sección de
   correcciones urgentes.
3. Cambia en `/etc/nixos/flake.nix` la URL del input a `github:piknpon/antea-imedit/vX.Y.Z` y reconstruye.

## Corregir una versión publicada con `dev` a medias

Si hay que arreglar `vX.Y.Z` y `dev` todavía no se puede publicar:

```sh
git switch -c fix/vX.Y.Z+1 vX.Y.Z    # rama a partir de la etiqueta
# … arreglo y versión X.Y.Z+1 en Cargo.toml …
git switch main && git merge --ff-only fix/vX.Y.Z+1
git tag -a vX.Y.Z+1 -m "Antea imedit vX.Y.Z+1" && git push origin main vX.Y.Z+1
git switch dev && git merge main     # devuelve el arreglo a dev enseguida
git branch -d fix/vX.Y.Z+1
```

Fusionar `main` en `dev` justo después vuelve a dejar `main` detrás de `dev`, y el siguiente
`--ff-only` funciona. Si la fusión da conflicto, resuélvelo en `dev`, nunca en `main`.

## Reglas para no romper nada

- Nunca reescribas el historial ya subido (`push --force`, `rebase` de commits publicados) en `main` ni en
  `dev`.
- Una etiqueta publicada no se mueve ni se borra. Si una versión sale mal, se publica la siguiente.
- Los consumidores se fijan a una **etiqueta**, nunca a `main` ni a `dev`: así una actualización solo llega
  cuando se cambia la URL a propósito.
- Antes de subir, comprueba que no entren rutas personales absolutas (usa `~`) ni correos que no sean el
  `noreply` de GitHub.
