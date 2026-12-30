//! Pure-Rust cross-platform USB enumeration, descriptor parsing, hotplug watching, and transfers
//! for Native Shell (`nshm`), backed by [`libusb_rs`].

#![deny(missing_docs)]
#![forbid(unsafe_code)]

/// Pure-Rust USB 2.0 / 3.0 binary descriptor parser.
pub use libusb_rs::descriptor;
/// Pure-Rust USB enumeration, hotplug stream, and transfer engine.
pub use libusb_rs::device;
/// Typed errors and NSH error code mappings.
pub use libusb_rs::error;
/// Native Shell (`nshm`) USB classes, module bindings, and capability checks.
pub mod nsh_api;
/// Shared USB device metadata, descriptor, control request, and hotplug event types.
pub use libusb_rs::types;
pub use libusb_rs::{
    ParsedDeviceDescriptor, UsbConfigDescriptor, UsbControlRequest, UsbControlType,
    UsbDevice as CoreUsbDevice, UsbDeviceHandle, UsbDeviceInfo, UsbDirection, UsbEndpointInfo, UsbError,
    UsbHotplugEvent, UsbInterfaceInfo, UsbRecipient, UsbTransferType, list_devices, parse_config_descriptor,
    parse_config_descriptor_with_usb_version, parse_sysfs_descriptors,
    start_hotplug_stream as start_core_hotplug_stream,
};
pub use nsh_api::{Usb, UsbDevice, authorize_usb_access, start_hotplug_stream};

/// Native Shell (`nshm`) entry point exporting `Usb` and `UsbDevice` under `"nsh-usb"`.
#[nsh_core::element::native_module("nsh-usb")]
fn native(registry: &mut nsh_core::element::Registry) {
    #[cfg(feature = "nsh")]
    {
        registry.module::<nsh_api::Usb>();
        registry.class::<nsh_api::UsbDevice>();
    }
    #[cfg(not(feature = "nsh"))]
    {
        let _ = registry;
    }
}
