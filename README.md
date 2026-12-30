# libusb-rs

Pure-Rust cross-platform USB enumeration, binary descriptor parsing, hotplug watching, and control/bulk/interrupt transfers powered by `nusb` (`0.2`) and Tokio, shipped with its Native Shell (`nsh` `0.11.1`) module wrapper (`nsh-usb`).

Repository: <https://github.com/honsunrise/libusb-rs>

## Workspace Layout

- Root crate (`libusb-rs`): Pure-Rust USB engine (`#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`) with zero `nsh-core` dependency by default (`default = []`) and optional `nsh` feature (`nsh-core` `JsObject`/`PropEnum` derives and `JsError` conversion).
- `crates/nsh-usb` (`nsh-usb`): Native Shell module (`#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`) exporting `Usb` and `UsbDevice` under `"nsh-usb"`, re-exporting all public `libusb-rs` types, errors, and descriptor parsers, and enforcing `capabilities.application`.
- `crates/nsh-usb/examples/usb-inspector`: Standalone TSX USB Device Inspector application verified headless via `nsh-testing`.

## Features

- **`libusb-rs`**:
  - `default = []`: Pure-Rust USB enumeration, hotplug watching, descriptor parsing, and transfers with zero `nsh-core` dependency.
  - `nsh`: Enables `nsh-core` `JsObject`/`PropEnum` derives and `From<UsbError> for JsError`.
- **`nsh-usb`**:
  - `default = ["nsh"]`
  - `nsh`: Exports `Usb` and `UsbDevice` in the `"nsh-usb"` native module registry.

## Required NSH Capabilities

- Sandboxed apps require `capabilities.application: true` (or unrestricted standalone mode) to enumerate, watch, or open USB devices.

## Usage

### Pure Rust (`libusb-rs`)

```rust
use libusb_rs::{UsbDevice, list_devices, parse_config_descriptor, start_hotplug_stream};

let devices = list_devices().await?;
let (mut rx, stop_flag) = start_hotplug_stream()?;

if let Some(first) = devices.first() {
    let dev = UsbDevice::open(&first.id).await?;
    let configs = dev.configurations()?;
    dev.close();
}
```

### Native Shell TSX (`nsh-usb`)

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

Complete, standalone Native Shell (`0.11.1`) TSX example application lives under [`crates/nsh-usb/examples/`](crates/nsh-usb/examples/README.md):

- [`crates/nsh-usb/examples/usb-inspector`](crates/nsh-usb/examples/usb-inspector): Interactive USB device inspector enumerating host devices with `Usb.listDevices()`, toggling live hotplug watching with `Usb.watchDevices()`, and inspecting device configuration descriptors with `UsbDevice.open()`.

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

# Run the full workspace check suite (taplo, rustfmt, clippy, tests, docs)
devenv shell rust-check
```

## Known Upstream Limitations (`nusb 0.2.11`)

- **macOS IOKit serial number inheritance:** `nusb 0.2.11` (`platform/macos_iokit/enumeration.rs`) queries `kUSBSerialNumberString` / `USB Serial Number` with `kIORegistryIterateParents`. A device with `iSerialNumber = 0` connected behind a USB hub that exposes a serial number may inherit the parent hub's serial string during enumeration, causing `UsbDevice::open()` identity verification to reject it with `ENOENT`.
- **Windows WinUSB alternate setting cache on primary interface re-claim:** `nusb 0.2.11` (`platform/windows_winusb/device.rs`) retains the shared primary WinUSB handle when releasing the primary interface while an associated interface remains claimed, and reinitializes its cached alternate setting to `0` on re-claim without calling `WinUsb_GetCurrentAlternateSetting`. Re-sending `SET_INTERFACE` after re-claiming the primary interface resynchronizes the cached alternate setting.
- **Windows configuration descriptors exceeding 4,095 bytes:** `nusb 0.2.11` (`platform/windows_winusb/hub.rs`, `platform/windows_winusb/device.rs`) caps `IOCTL_USB_GET_DESCRIPTOR_FROM_NODE_CONNECTION` reads at 4,095 bytes and silently skips any configuration descriptor whose `wTotalLength` exceeds that limit when opening a device. `UsbDevice::configurations()` returns only the configurations retained by `nusb`.

## License

Apache-2.0
