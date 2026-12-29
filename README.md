# nsh-usb

Pure-Rust cross-platform USB enumeration, binary descriptor parsing, hotplug watching, and control/bulk/interrupt transfers for Native Shell (`nsh` `0.11.1`), powered by `nusb` (`0.2`).

## Features

- `default = ["nsh"]`
- `nsh`: exports `Usb` and `UsbDevice` under `"nsh-usb"`.

## Required Capabilities

- Sandboxed apps require `capabilities.application: true` (or unrestricted standalone mode) to enumerate, watch, or open USB devices.

## Usage (TSX)

```ts
import { Usb, UsbDevice } from "nsh-usb";

const devices = await Usb.listDevices();
const stop = Usb.watchDevices((event) => {
  console.log(event.kind, event.device.vendorId, event.device.productId);
});

if (devices.length > 0) {
  const dev = await UsbDevice.open(devices[0].id);
  const configs = dev.configurations();
  console.log(configs);
  dev.close();
}

stop();
```

## Examples

Complete, standalone Native Shell (`0.11.1`) TSX example application lives under [`examples/`](examples/README.md):

- [`examples/usb-inspector`](examples/usb-inspector): Interactive USB device inspector enumerating host devices with `Usb.listDevices()`, toggling live hotplug watching with `Usb.watchDevices()`, and inspecting device configuration descriptors with `UsbDevice.open()`.

## Development

This repository uses [devenv](https://devenv.sh/) (native 2.x workflow) with:

- Pinned Rust toolchain in `rust-toolchain.toml` (`1.99.1`, MSRV `1.97`) via `oxalica/rust-overlay`
- Nightly `rustfmt` (`RUSTFMT`) and `taplo` for Rust and TOML formatting
- Native Shell CLI (`nsh 0.11.1`) via [`honsunrise/nsh-nix`](https://github.com/honsunrise/nsh-nix)

Enter the shell or run project commands directly (works identically in CI without direnv):

```sh
# Enter interactive development shell
devenv shell

# Verify tools provided by the environment
devenv shell -- nsh --version

# Format TOML and Rust sources
devenv shell -- taplo format
devenv shell -- cargo fmt --all

# Run the full check suite (taplo, rustfmt, clippy, and tests)
devenv shell rust-check
```

## Verification

```bash
nix-shell -p gcc --run "cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test --all-targets"
```

## Known Upstream Limitations (`nusb 0.2.11`)

- **macOS IOKit serial number inheritance:** `nusb 0.2.11` (`platform/macos_iokit/enumeration.rs`) queries `kUSBSerialNumberString` / `USB Serial Number` with `kIORegistryIterateParents`. A device with `iSerialNumber = 0` connected behind a USB hub that exposes a serial number may inherit the parent hub's serial string during enumeration, causing `UsbDevice.open()` identity verification to reject it with `ENOENT`.
- **Windows WinUSB alternate setting cache on primary interface re-claim:** `nusb 0.2.11` (`platform/windows_winusb/device.rs`) retains the shared primary WinUSB handle when releasing the primary interface while an associated interface remains claimed, and reinitializes its cached alternate setting to `0` on re-claim without calling `WinUsb_GetCurrentAlternateSetting`. Re-sending `SET_INTERFACE` after re-claiming the primary interface resynchronizes the cached alternate setting.
- **Windows configuration descriptors exceeding 4,095 bytes:** `nusb 0.2.11` (`platform/windows_winusb/hub.rs`, `platform/windows_winusb/device.rs`) caps `IOCTL_USB_GET_DESCRIPTOR_FROM_NODE_CONNECTION` reads at 4,095 bytes and silently skips any configuration descriptor whose `wTotalLength` exceeds that limit when opening a device. `UsbDevice.configurations()` returns only the configurations retained by `nusb`.
