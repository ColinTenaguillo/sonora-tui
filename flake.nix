{
  description = "A terminal music player for TIDAL, Spotify, Apple Music, Deezer, YouTube Music, Subsonic and your own files";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      # Not macOS: the crates behind its media keys run `swift build`, and
      # there is no Swift here.
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
      manifest = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).package;
      # The Rust Cargo.toml asks for, by its number: nixpkgs carries a new one
      # for weeks before it becomes its default.
      rust = "rustPackages_" + builtins.replaceStrings [ "." ] [ "_" ] manifest.rust-version;
    in {
      packages = forAll (pkgs: rec {
        default = sonora-tui;
        sonora-tui = (pkgs.${rust} or pkgs.rustPackages).rustPlatform.buildRustPackage {
          pname = "sonora-tui";
          version = manifest.version;
          src = self;

          cargoLock = {
            lockFile = ./Cargo.lock;
            # The lockfile names the commit of each git crate. A hash copied
            # here is that of one commit, and stale at the next sonora pin.
            allowBuiltinFetchGit = true;
          };

          # cmake for the bundled Opus decoder and aws-lc, pkg-config for ALSA.
          nativeBuildInputs = [ pkgs.pkg-config pkgs.cmake ];
          buildInputs = [ pkgs.alsa-lib ];
          # The aws-lc and SQLite the crates bring, as in every other build of
          # this: nixpkgs would have them link its own.
          dontCargoUseSystemLibs = true;

          # The tests drive a terminal and, on Linux, a D-Bus session.
          doCheck = false;

          meta = {
            description = "A terminal music player for TIDAL, Spotify, Apple Music, Deezer, YouTube Music, Subsonic and your own files";
            homepage = "https://github.com/ColinTenaguillo/sonora-tui";
            license = pkgs.lib.licenses.gpl3Plus;
            mainProgram = "sonora-tui";
            platforms = systems;
          };
        };
      });
    };
}
