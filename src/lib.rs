//! Pure-Rust cross-platform USB enumeration, descriptor parsing, hotplug watching, and transfers for Native Shell (`nshm`).

#![forbid(unsafe_code)]

pub mod descriptor;
pub mod error;
pub mod nsh_api;

pub use descriptor::{
    ParsedDeviceDescriptor, parse_config_descriptor, parse_config_descriptor_with_usb_version,
    parse_sysfs_descriptors,
};
pub use error::UsbError;
pub use nsh_api::{
    Usb, UsbConfigDescriptor, UsbControlRequest, UsbControlType, UsbDevice, UsbDeviceInfo, UsbDirection,
    UsbEndpointInfo, UsbHotplugEvent, UsbInterfaceInfo, UsbRecipient, UsbTransferType, authorize_usb_access,
    start_hotplug_stream,
};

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
