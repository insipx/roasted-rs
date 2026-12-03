_:
let
  shell =
    {
      stdenv,
      darwin,
      lib,
      fenix,
      pkg-config,
      mkShell,
      cargo-generate,
      local,
      diesel-cli,
      sqlite,
      espflash,
      esptool,
      ldproxy,
      picocom,
      just,
      cmake,
      clang,
      libclang,
      rustPlatform,
    }:

    let
      inherit (stdenv.hostPlatform) isDarwin;
      rust-toolchain = fenix.default.toolchain;
    in
    mkShell {
      nativeBuildInputs = [
        pkg-config
        rustPlatform.bindgenHook
        libclang
      ];
      buildInputs = [
        rust-toolchain
        fenix.rust-analyzer
        cargo-generate
        local.cargo-espflash
        espflash
        esptool
        ldproxy
        diesel-cli
        sqlite
        picocom
        just
        cmake
        clang
      ]
      ++ lib.optionals isDarwin [
        darwin.cctools
      ];
      env = lib.optionalAttrs (stdenv.hostPlatform.rust.rustcTarget == "x86_64-unknown-linux-gnu") {
        # Use Nix's wrapped linker so it records runtime library paths.
        CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS = "-C linker-features=-lld";
      };
      shellHook = ''
        export TMP_DIR="$(mktemp -d /tmp/nix-shell-XXXXXX)"
        mkdir $TMP_DIR/sqlite
        export DATABASE_URL="$TMP_DIR/sqlite/roasted.db";
        echo "temporary diesel database directory at $DATABASE_URL"
      '';
    };
in
{
  config.perSystem =
    { pkgs, ... }:
    {
      devShells.default = pkgs.callPackage shell { };
      devShells.slidev = pkgs.mkShell {
        packages = [ pkgs.nodejs_24 ];
      };
    };
}
