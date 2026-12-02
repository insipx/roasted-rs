_: {
  config.perSystem = { pkgs, ... }: {
    packages.daemon = pkgs.callPackage ./../crates/daemon { };
    packages.zippy-cli = pkgs.callPackage ./../crates/zippy-cli { };
  };
}
