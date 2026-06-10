{
  description = "flat-console — a Rust TUI built with ratatui";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, flake-utils, rust-overlay }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        overlays = [ (import rust-overlay) ];
        pkgs = import nixpkgs { inherit system overlays; };

        # Pin the toolchain via rust-toolchain.toml so `cargo`, `rustc`,
        # rust-analyzer, clippy and rustfmt all match across the team.
        rustToolchain = pkgs.rust-bin.stable.latest.default.override {
          extensions = [ "rust-src" "rust-analyzer" "clippy" "rustfmt" ];
        };

        # Native libraries a typical TUI may link against (clipboard, etc.).
        buildInputs = with pkgs; [ ]
          ++ lib.optionals stdenv.isLinux [ ]
          ++ lib.optionals stdenv.isDarwin [
            darwin.apple_sdk.frameworks.AppKit
          ];

        nativeBuildInputs = with pkgs; [ pkg-config ];

        flatConsole = pkgs.rustPlatform.buildRustPackage {
          pname = "flat-console";
          version = "0.1.0";
          src = ./.;
          cargoLock.lockFile = ./Cargo.lock;
          inherit buildInputs nativeBuildInputs;
        };
      in
      {
        packages.default = flatConsole;

        apps.default = flake-utils.lib.mkApp { drv = flatConsole; };

        devShells.default = pkgs.mkShell {
          inherit buildInputs nativeBuildInputs;

          packages = [ rustToolchain ];

          # Help rust-analyzer find the standard library sources.
          RUST_SRC_PATH = "${rustToolchain}/lib/rustlib/src/rust/library";

          shellHook = ''
            echo "flat-console dev shell — $(rustc --version)"
          '';
        };

        formatter = pkgs.nixpkgs-fmt;
      });
}
