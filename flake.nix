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
        default = abora-installer;
      });
    };
}
