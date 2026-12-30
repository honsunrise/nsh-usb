{
  pkgs,
  inputs,
  ...
}:
{
  overlays = [
    inputs.rust-overlay.overlays.default
    inputs.nsh.overlays.default
  ];

  languages.rust = {
    enable = true;
    toolchainFile = ./rust-toolchain.toml;
  };

  env.RUSTFMT = "${pkgs.rust-bin.nightly."2026-11-08".rustfmt}/bin/rustfmt";

  packages = [
    pkgs.taplo
    # Upstream nsh-cli's `check::*` integration tests try to download TypeScript 7 from npm
    # inside the offline Nix sandbox; `doInstallCheck` still verifies `nsh --version`.
    (pkgs.nsh.override { doCheck = false; })
  ];

  scripts.rust-check.exec = ''
    set -euo pipefail
    cd "$DEVENV_ROOT"
    taplo format --check
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo clippy -p libusb-rs --no-default-features --all-targets -- -D warnings
    cargo clippy -p nsh-usb --no-default-features --all-targets -- -D warnings
    cargo test --workspace
    cargo test -p libusb-rs --no-default-features
    cargo test -p nsh-usb --no-default-features
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
  '';
}
