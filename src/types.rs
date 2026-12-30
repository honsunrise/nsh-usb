//! Shared USB device metadata, descriptor, control setup, and hotplug event types for `libusb-rs`.

use serde::{Deserialize, Serialize};

/// USB endpoint transfer direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "nsh", derive(nsh_core::element::PropEnum))]
#[non_exhaustive]
pub enum UsbDirection {
    /// Host-to-device (`OUT`, bit 7 = 0).
    Out,
    /// Device-to-host (`IN`, bit 7 = 1).
    In,
}

/// USB endpoint transfer type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "nsh", derive(nsh_core::element::PropEnum))]
#[non_exhaustive]
pub enum UsbTransferType {
    /// Control endpoint (EP0).
    Control,
    /// Isochronous streaming endpoint.
    Isochronous,
    /// Bulk data endpoint.
    Bulk,
    /// Interrupt polling endpoint.
    Interrupt,
}

/// USB control transfer request type (`bmRequestType` bits 5..=6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "nsh", derive(nsh_core::element::PropEnum))]
#[non_exhaustive]
pub enum UsbControlType {
    /// Standard USB device request.
    Standard,
    /// Class-specific request (HID, CDC, Audio, etc.).
    Class,
    /// Vendor-specific request.
    Vendor,
}

/// USB control transfer recipient (`bmRequestType` bits 0..=4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "nsh", derive(nsh_core::element::PropEnum))]
#[non_exhaustive]
pub enum UsbRecipient {
    /// Device recipient.
    Device,
    /// Interface recipient.
    Interface,
    /// Endpoint recipient.
    Endpoint,
    /// Other recipient.
    Other,
}

/// Enumerated USB device metadata (numeric byte fields represented as `u16`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "nsh", derive(nsh_core::element::JsObject))]
#[non_exhaustive]
pub struct UsbDeviceInfo {
    /// Stable device identifier string matching `UsbDevice::open(id)`.
    pub id: String,
    /// USB bus number (`0..=255`).
    pub bus_number: u16,
    /// USB device address on the bus (`0..=255`).
    pub device_address: u16,
    /// 16-bit USB Vendor ID (`idVendor`).
    pub vendor_id: u16,
    /// 16-bit USB Product ID (`idProduct`).
    pub product_id: u16,
    /// Device class (`bDeviceClass`, `0..=255`).
    pub device_class: u16,
    /// Device subclass (`bDeviceSubClass`, `0..=255`).
    pub device_subclass: u16,
    /// Device protocol (`bDeviceProtocol`, `0..=255`).
    pub device_protocol: u16,
    /// Cached manufacturer string descriptor, if available without device I/O.
    pub manufacturer: Option<String>,
    /// Cached product string descriptor, if available without device I/O.
    pub product: Option<String>,
    /// Cached serial number string descriptor, if available without device I/O.
    pub serial_number: Option<String>,
    /// Negotiated USB link speed (`"low" | "full" | "high" | "super" | "superPlus"`).
    pub speed: Option<String>,
}

/// Decoded USB endpoint descriptor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "nsh", derive(nsh_core::element::JsObject))]
#[non_exhaustive]
pub struct UsbEndpointInfo {
    /// Raw endpoint address byte (`0..=255`, bit 7 encodes direction).
    pub endpoint_address: u16,
    /// Endpoint direction (`"in"` or `"out"`).
    pub direction: UsbDirection,
    /// Endpoint transfer type.
    pub transfer_type: UsbTransferType,
    /// Maximum packet size in bytes.
    pub max_packet_size: u16,
    /// Polling interval (`bInterval`, `0..=255`).
    pub interval: u16,
}

/// Decoded USB interface alternate setting descriptor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "nsh", derive(nsh_core::element::JsObject))]
#[non_exhaustive]
pub struct UsbInterfaceInfo {
    /// Interface number (`bInterfaceNumber`, `0..=255`).
    pub interface_number: u16,
    /// Alternate setting (`bAlternateSetting`, `0..=255`).
    pub alternate_setting: u16,
    /// Interface class (`bInterfaceClass`, `0..=255`).
    pub interface_class: u16,
    /// Interface subclass (`bInterfaceSubClass`, `0..=255`).
    pub interface_subclass: u16,
    /// Interface protocol (`bInterfaceProtocol`, `0..=255`).
    pub interface_protocol: u16,
    /// Endpoints exposed by this alternate setting.
    pub endpoints: Vec<UsbEndpointInfo>,
}

/// Decoded USB configuration descriptor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "nsh", derive(nsh_core::element::JsObject))]
#[non_exhaustive]
pub struct UsbConfigDescriptor {
    /// Configuration selector value (`bConfigurationValue`, `0..=255`).
    pub configuration_value: u16,
    /// Maximum bus power draw in milliamperes (`mA`).
    pub max_power_ma: u16,
    /// Whether the device reports being self-powered.
    pub self_powered: bool,
    /// Whether remote wakeup is supported.
    pub remote_wakeup: bool,
    /// Interfaces and alternate settings belonging to this configuration.
    pub interfaces: Vec<UsbInterfaceInfo>,
}

/// USB control transfer setup packet parameters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "nsh", derive(nsh_core::element::JsObject))]
#[non_exhaustive]
pub struct UsbControlRequest {
    /// Request type (`"standard" | "class" | "vendor"`).
    pub control_type: UsbControlType,
    /// Request recipient (`"device" | "interface" | "endpoint" | "other"`).
    pub recipient: UsbRecipient,
    /// `bRequest` byte (`0..=255`).
    pub request: u16,
    /// `wValue` 16-bit field.
    pub value: u16,
    /// `wIndex` 16-bit field.
    pub index: u16,
}

impl UsbControlRequest {
    /// Constructs a USB control setup request.
    pub fn new(
        control_type: UsbControlType,
        recipient: UsbRecipient,
        request: u16,
        value: u16,
        index: u16,
    ) -> Self {
        Self {
            control_type,
            recipient,
            request,
            value,
            index,
        }
    }
}

/// Hotplug notification emitted by [`crate::start_hotplug_stream`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "nsh", derive(nsh_core::element::JsObject))]
#[non_exhaustive]
pub struct UsbHotplugEvent {
    /// Event kind (`"connected"` or `"disconnected"`).
    pub kind: String,
    /// Device metadata associated with the hotplug event.
    pub device: UsbDeviceInfo,
}
