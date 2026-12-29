{
  description = "The Abora OS installer";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      # x86_64 PCs, and aarch64 for ARM boards and Apple Silicon (through Asahi).
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAllSystems (pkgs: rec {
        abora-installer = pkgs.rustPlatform.buildRustPackage {
          pname = "abora-installer";
          version = "5.0.0-alpha";
          src = pkgs.lib.cleanSource ./.;
          cargoLock.lockFile = ./Cargo.lock;
          meta = {
            description = "The Abora OS installer";
            homepage = "https://github.com/AboraOS/abora-installer";
            platforms = systems;
            mainProgram = "abora-installer";
          };
        };
        # The graphical installer (GTK4 + libadwaita). Its own package, so the
        # engine stays small and builds without GTK.
        abora-installer-gui = pkgs.rustPlatform.buildRustPackage {
          pname = "abora-installer-gui";
          version = "5.0.0-alpha";
          src = pkgs.lib.cleanSource ./.;
          cargoLock.lockFile = ./Cargo.lock;
          buildFeatures = [ "gui" ];
          cargoBuildFlags = [ "--bin" "abora-installer-gui" ];
          # The engine tests run in the abora-installer package.
          doCheck = false;
          nativeBuildInputs = [ pkgs.pkg-config pkgs.wrapGAppsHook4 ];
          buildInputs = [ pkgs.gtk4 pkgs.libadwaita ];
          # It runs openssl to hash the password; lsblk, lspci and nmcli come with the ISO.
          preFixup = ''
            gappsWrapperArgs+=(--prefix PATH : ${pkgs.lib.makeBinPath [ pkgs.openssl ]})
          '';
          postInstall = ''
            install -Dm644 ${./data/org.abora.Installer.desktop} $out/share/applications/org.abora.Installer.desktop
          '';
          meta = {
            description = "The Abora OS graphical installer";
            homepage = "https://github.com/AboraOS/abora-installer";
            platforms = systems;
            mainProgram = "abora-installer-gui";
          };
        };
        default = abora-installer;
      });
    };
}
