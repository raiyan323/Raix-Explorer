{
  description = "Raix Explorer";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      libs = with pkgs; [
        libxkbcommon wayland vulkan-loader fontconfig freetype
        xorg.libxcb xorg.libX11 openssl zstd
      ];
      tools = with pkgs; [ pkg-config cmake ];
      icons = with pkgs; [ adwaita-icon-theme hicolor-icon-theme ];
      cargo = builtins.fromTOML (builtins.readFile ./Cargo.toml);
    in {
      packages.${system}.default = pkgs.rustPlatform.buildRustPackage {
        pname = "raix-explorer";
        version = cargo.package.version;
        src = self;
        cargoLock.lockFile = ./Cargo.lock;
        nativeBuildInputs = tools ++ [ pkgs.makeWrapper ];
        buildInputs = libs;
        doCheck = false;
        postInstall = ''
          install -Dm644 packaging/raix-explorer.desktop \
            $out/share/applications/raix-explorer.desktop

          if [ -f assets/raix-explorer.svg ]; then
            install -Dm644 assets/raix-explorer.svg \
              $out/share/icons/hicolor/scalable/apps/raix-explorer.svg
          else
            install -Dm644 assets/raix-explorer.png \
              $out/share/pixmaps/raix-explorer.png
          fi
        '';
        postFixup = ''
          wrapProgram $out/bin/raix-explorer \
            --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath libs} \
            --prefix PATH : ${pkgs.lib.makeBinPath [ pkgs.xdg-utils ]} \
            --suffix XDG_DATA_DIRS : ${pkgs.lib.makeSearchPath "share" icons}
        '';
      };

      devShells.${system}.default = pkgs.mkShell {
        nativeBuildInputs = tools ++ icons ++ (with pkgs; [ cargo rustc gcc xdg-utils ]);
        buildInputs = libs;
        LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath libs;
      };
    };
}