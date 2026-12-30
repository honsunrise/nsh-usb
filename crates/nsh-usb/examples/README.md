# nsh-usb Examples

Standalone [Native Shell (NSH)](https://nsh.dev) (`0.11.1`) TSX application demonstrating cross-platform USB device enumeration, descriptor inspection, and hotplug watching with `nsh-usb`.

| Example | APIs Demonstrated | Capabilities |
| --- | --- | --- |
| [`usb-inspector`](./usb-inspector) | `Usb.listDevices`, `Usb.watchDevices`, `UsbDevice.open`, `UsbDevice.configurations`, `UsbDevice.close` | `windows`, `application` |

## Integrating `nsh-usb` into Your NSH App

Add `nsh-usb` to your app's `nsh.json` via the NSH CLI:

```sh
nsh add --path /path/to/libusb-rs/crates/nsh-usb
```

Declare `application: true` in `capabilities` to permit sandboxed USB enumeration, hotplug watching, and device access:

```json
{
  "capabilities": {
    "windows": true,
    "application": true
  },
  "dependencies": {
    "nsh-usb": {
      "path": "../.."
    }
  }
}
```

## Running the Example

Launch the interactive inspector with the NSH CLI from the repository root:

```sh
devenv shell -- nsh run crates/nsh-usb/examples/usb-inspector
```

## Automated Headless Verification

The example application (`App.tsx` and `App.test.tsx`) is verified end-to-end by the integration test suite:

```sh
devenv shell -- cargo test -p nsh-usb --test examples_e2e
```
