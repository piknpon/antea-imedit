{
  description = "Antea imedit — editor de imágenes fijas ligero en Rust + QML";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAllSystems (pkgs: rec {
        antea-imedit = pkgs.callPackage ./nix/package.nix { withGui = true; };
        imedit-cli = pkgs.callPackage ./nix/package.nix { withGui = false; };
        default = antea-imedit;
      });

      apps = forAllSystems (pkgs: {
        default = {
          type = "app";
          program = "${self.packages.${pkgs.stdenv.hostPlatform.system}.antea-imedit}/bin/antea-imedit";
        };
        imedit = {
          type = "app";
          program = "${self.packages.${pkgs.stdenv.hostPlatform.system}.imedit-cli}/bin/imedit";
        };
      });

      overlays.default = final: _prev: {
        antea-imedit = final.callPackage ./nix/package.nix { withGui = true; };
        imedit-cli = final.callPackage ./nix/package.nix { withGui = false; };
      };

      # Igual que scripts/dev-qt, como `nix develop`.
      devShells = forAllSystems (
        pkgs:
        let
          qtEnv = pkgs.qt6.env "antea-imedit-qt-6" [
            pkgs.qt6.qtdeclarative
            pkgs.qt6.qtwayland
            pkgs.qt6.qtsvg
          ];
        in
        {
          default = pkgs.mkShell {
            packages = with pkgs; [
              cargo
              rustc
              clippy
              rustfmt
              gcc
              pkg-config
              libGL
              libGL.dev
              qtEnv
            ];

            QMAKE = "${qtEnv}/bin/qmake";
            QT_PLUGIN_PATH = "${qtEnv}/lib/qt-6/plugins";
            QML_IMPORT_PATH = "${qtEnv}/lib/qt-6/qml";
            QML2_IMPORT_PATH = "${qtEnv}/lib/qt-6/qml";
            CPLUS_INCLUDE_PATH = "${pkgs.libGL.dev}/include";
            LIBRARY_PATH = "${pkgs.libGL}/lib";
            QT_FORCE_STDERR_LOGGING = "1";
          };
        }
      );
    };
}
