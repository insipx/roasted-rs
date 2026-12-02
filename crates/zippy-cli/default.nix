{
  mkToolchainFor,
  stdenv,
  lib,
  cacert,
  pkg-config,
  local,
  cmake,
}:
let
  rust = mkToolchainFor stdenv.hostPlatform.rust.rustcTarget;
  commonArgs =
    lib.optionalAttrs stdenv.hostPlatform.isMusl {
      RUSTFLAGS = "-C target-feature=+crt-static";
      doCheck = false;
        cmake
    }
    // {
      src = local.filesets.workspace;
      buildInputs = [
        cacert
      ];
      nativeBuildInputs = [
        pkg-config
        cmake
      ];
      strictDeps = true;
      CARGO_BUILD_TARGET = stdenv.hostPlatform.rust.rustcTarget;
      cargoExtraArgs = "--workspace --exclude roasted-zippy";
    };
  cargoArtifacts = rust.buildDepsOnly commonArgs;
        cmake
in
rust.buildPackage (
  commonArgs
  // {
    pname = "zippy-cli";
    src = local.filesets.forCrate /crates/zippy-cli;
    version = "0.1.0";
    inherit cargoArtifacts;
    cargoExtraArgs = "-p zippy-cli";
  }
)
