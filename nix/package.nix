{
  lib,
  rustPlatform,
  pkg-config,
  qt6,
  libGL,
  fontconfig,
  withGui ? true,
}:
let
  qtEnv = qt6.env "antea-imedit-qt-6" [
    qt6.qtdeclarative
    qt6.qtwayland
    qt6.qtsvg
  ];
in
rustPlatform.buildRustPackage {
  pname = if withGui then "antea-imedit" else "imedit-cli";
  version = "0.1.0";

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../rustfmt.toml
      ../crates
      ../assets
    ];
  };

  cargoLock.lockFile = ../Cargo.lock;

  cargoBuildFlags =
    if withGui then
      [ "--workspace" ]
    else
      [
        "-p"
        "imedit-cli"
      ];

  cargoTestFlags =
    if withGui then
      [ "--workspace" ]
    else
      [
        "-p"
        "imedit-core"
        "-p"
        "imedit-cli"
      ];

  nativeBuildInputs = [
    pkg-config
  ]
  ++ lib.optionals withGui [
    qtEnv
    qt6.wrapQtAppsHook
  ];

  buildInputs = lib.optionals withGui [
    qt6.qtbase
    qt6.qtdeclarative
    qt6.qtwayland
    qt6.qtsvg
    libGL
    libGL.dev
  ];

  # El setup-hook de qtbase sobrescribe QMAKE con el suyo (solo ve QtCore/QtGui):
  # se fuerza el qmake del entorno fusionado para que cxx-qt-build encuentre
  # los .prl de QtQml y QtQuick.
  preBuild = lib.optionalString withGui ''
    export QMAKE="${qtEnv}/bin/qmake"
    export PATH="${qtEnv}/bin:$PATH"
  '';

  preCheck = lib.optionalString withGui ''
    export QMAKE="${qtEnv}/bin/qmake"
    export PATH="${qtEnv}/bin:$PATH"
  '';

  # Solo se envuelve la UI; la CLI `imedit` queda como ELF nativo.
  dontWrapQtApps = true;

  postInstall = lib.optionalString withGui ''
    install -Dm644 assets/antea-imedit.desktop "$out/share/applications/antea-imedit.desktop"
    install -Dm644 assets/antea-imedit.svg "$out/share/icons/hicolor/scalable/apps/antea-imedit.svg"
  '';

  # MALLOC_MMAP_THRESHOLD_: devuelve al sistema la memoria de la imagen al cerrarla
  # (~90 MiB retenidos → < 16 MiB; Docs/report/2026-12-22-linea-base.md §2).
  # fontconfig: `fc-match` resuelve la fuente del texto al exportar.
  postFixup = lib.optionalString withGui ''
    wrapQtApp "$out/bin/antea-imedit" \
      --set-default MALLOC_MMAP_THRESHOLD_ 131072 \
      --prefix PATH : "${lib.getBin fontconfig}/bin"
  '';

  meta = {
    description = "Editor de imágenes fijas ligero en Rust + QML: recorte, anotaciones y exportación";
    homepage = "https://github.com/piknpon/antea-imedit";
    license = with lib.licenses; [
      mit
      asl20
    ];
    platforms = lib.platforms.linux;
    mainProgram = if withGui then "antea-imedit" else "imedit";
  };
}
