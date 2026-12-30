//! Pure-Rust cross-platform USB enumeration, binary descriptor parsing, hotplug watching, and
//! control/bulk/interrupt transfers, powered by `nusb` and Tokio.
//!
//! By default (`default = []`), this crate has zero `nsh-core` dependency. Enable the optional
//! `nsh` feature to derive Native Shell `JsObject` / `PropEnum` bindings and `JsError` conversions.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

pub mod descriptor;
pub mod device;
pub mod error;
pub mod types;

pub use descriptor::{
    ParsedDeviceDescriptor, parse_config_descriptor, parse_config_descriptor_with_usb_version,
    parse_sysfs_descriptors,
};
pub use device::{UsbDevice, UsbDeviceHandle, list_devices, start_hotplug_stream};
pub use error::UsbError;
pub use types::{
    UsbConfigDescriptor, UsbControlRequest, UsbControlType, UsbDeviceInfo, UsbDirection, UsbEndpointInfo,
    UsbHotplugEvent, UsbInterfaceInfo, UsbRecipient, UsbTransferType,
};
