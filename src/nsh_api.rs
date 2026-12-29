//! Native Shell (`nshm`) USB types, `UsbDevice` class, and `Usb` module bindings.

use std::cell::RefCell;
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
use std::collections::{BTreeMap, BTreeSet};
#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "windows",
    all(test, target_os = "android")
))]
use std::collections::{HashMap, HashSet};
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
use std::future::Future;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
use std::sync::Mutex;
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
use std::time::Duration;

use nsh_core::element::{
    CallCx, Callback, CallbackArgs, ClassDef, Instance, JsError, JsHost, JsObject, JsOwned, PropEnum,
    PropError, Spawned, Stop, System, TsTypes, class, module, spawn,
};
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
use nusb::MaybeFuture;
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
use nusb::descriptors::TransferType;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use nusb::hotplug::HotplugEvent;
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
use nusb::transfer::{
    Buffer, Bulk, ControlIn, ControlOut, ControlType, Direction, In, Interrupt, Out, Recipient,
};
use tokio::sync::mpsc;
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
use tokio::sync::{oneshot, watch};

use crate::descriptor::{parse_config_descriptor, parse_config_descriptor_with_usb_version};
use crate::error::UsbError;

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
const DEFAULT_TRANSFER_TIMEOUT: Duration = Duration::from_secs(5);
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
const MAX_IN_TRANSFER_LENGTH: usize = 64 * 1024 * 1024;
#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "windows",
    all(test, target_os = "android")
))]
const USB_LANGID_EN_US: u16 = 0x0409;

/// USB endpoint transfer direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PropEnum)]
#[non_exhaustive]
pub enum UsbDirection {
    /// Host-to-device (`OUT`, bit 7 = 0).
    Out,
    /// Device-to-host (`IN`, bit 7 = 1).
    In,
}

/// USB endpoint transfer type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PropEnum)]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, PropEnum)]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, PropEnum)]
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
#[derive(Clone, Debug, PartialEq, Eq, JsObject)]
#[non_exhaustive]
pub struct UsbDeviceInfo {
    /// Stable device identifier string matching `UsbDevice.open(id)`.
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
#[derive(Clone, Debug, PartialEq, Eq, JsObject)]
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
#[derive(Clone, Debug, PartialEq, Eq, JsObject)]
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
#[derive(Clone, Debug, PartialEq, Eq, JsObject)]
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
#[derive(Clone, Debug, PartialEq, Eq, JsObject)]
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

/// Hotplug notification emitted by `Usb.watchDevices`.
#[derive(Clone, Debug, PartialEq, Eq, JsObject)]
#[non_exhaustive]
pub struct UsbHotplugEvent {
    /// Event kind (`"connected"` or `"disconnected"`).
    pub kind: String,
    /// Device metadata associated with the hotplug event.
    pub device: UsbDeviceInfo,
}

/// Authorizes USB subsystem access against `System` capabilities.
pub fn authorize_usb_access(sys: &System, resource: &str) -> Result<(), UsbError> {
    if sys.access.is_unrestricted() || sys.access.allows_application() {
        return Ok(());
    }
    Err(UsbError::AccessDenied {
        permission: "application",
        resource: resource.to_owned(),
        message: format!(
            "nsh-usb access to '{resource}' is not granted (requires unrestricted access or capabilities.application)"
        ),
    })
}

#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "windows",
    all(test, target_os = "android")
))]
fn encode_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "windows",
    all(test, target_os = "android")
))]
#[derive(Clone, Debug, PartialEq, Eq)]
struct StableDeviceIdentity {
    platform_key: String,
    bus_id: String,
    port_chain: Vec<u8>,
    vendor_id: u16,
    product_id: u16,
    device_version: u16,
    serial_number: Option<String>,
}

#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "windows",
    all(test, target_os = "android")
))]
impl StableDeviceIdentity {
    fn format_id(&self) -> String {
        let port = if self.port_chain.is_empty() {
            "root".to_owned()
        } else {
            self.port_chain
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(".")
        };
        let bus_hex = encode_hex(self.bus_id.as_bytes());
        let serial_hex = self
            .serial_number
            .as_deref()
            .map_or_else(|| "-".to_owned(), |s| encode_hex(s.as_bytes()));
        format!(
            "{}:bus={bus_hex}:port={port}:vid={:04x}:pid={:04x}:rev={:04x}:sn={serial_hex}",
            self.platform_key, self.vendor_id, self.product_id, self.device_version
        )
    }

    fn matches_opened_descriptor(
        &self,
        vendor_id: u16,
        product_id: u16,
        device_version: u16,
        has_serial_index: bool,
    ) -> bool {
        self.vendor_id == vendor_id
            && self.product_id == product_id
            && self.device_version == device_version
            && (self.serial_number.is_none() || has_serial_index)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn identity_from_device_info(dev: &nusb::DeviceInfo) -> StableDeviceIdentity {
    #[cfg(target_os = "linux")]
    let platform_key = format!("linux-{}-{}", dev.busnum(), dev.device_address());
    #[cfg(target_os = "macos")]
    let platform_key = format!("macos-{:016x}", dev.registry_entry_id());
    #[cfg(target_os = "windows")]
    let platform_key = format!("win-{}", encode_hex(dev.instance_id().to_string_lossy().as_bytes()));

    StableDeviceIdentity {
        platform_key,
        bus_id: dev.bus_id().to_owned(),
        port_chain: dev.port_chain().to_vec(),
        vendor_id: dev.vendor_id(),
        product_id: dev.product_id(),
        device_version: dev.device_version(),
        serial_number: dev.serial_number().map(ToOwned::to_owned),
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn format_device_id(dev: &nusb::DeviceInfo) -> String {
    identity_from_device_info(dev).format_id()
}

#[cfg(any(
    target_os = "linux",
    all(
        test,
        any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        )
    )
))]
fn decode_linux_raw_string_descriptor(data: &[u8]) -> Option<String> {
    const DESC_TYPE_STRING: u8 = 0x03;
    if data.len() < 2 || usize::from(data[0]) != data.len() || data[1] != DESC_TYPE_STRING {
        return None;
    }
    // Mirrors Linux drivers/usb/core/message.c (`utf16s_to_utf8s` stops at the first NUL and
    // skips unpaired UTF-16 surrogates while preserving valid surrogate pairs and literal U+FFFD)
    // followed by `nusb`'s sysfs attribute `.trim()`.
    let (chunks, _) = data[2..].as_chunks::<2>();
    let utf16_units = chunks
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .take_while(|&unit| unit != 0);
    let decoded: String = char::decode_utf16(utf16_units).filter_map(Result::ok).collect();
    Some(decoded.trim().to_owned())
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
const fn normalize_usbfs_device_u16_for_endian(raw: u16, swap_for_linux_big_endian: bool) -> u16 {
    if swap_for_linux_big_endian {
        raw.swap_bytes()
    } else {
        raw
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
const fn normalize_device_descriptor_u16(raw: u16) -> u16 {
    // Linux drivers/usb/core/devio.c converts `bcdUSB`, `idVendor`, `idProduct`, and `bcdDevice`
    // in the usbfs device descriptor to host byte order, while `nusb 0.2.11` unconditionally parses
    // them with `u16::from_le_bytes`. Swap back on big-endian Linux/Android targets only.
    normalize_usbfs_device_u16_for_endian(
        raw,
        cfg!(all(any(target_os = "linux", target_os = "android"), target_endian = "big")),
    )
}

#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "windows",
    all(test, target_os = "android")
))]
fn check_descriptor_probe_error(err: nusb::GetDescriptorError) -> Result<(), UsbError> {
    match err {
        nusb::GetDescriptorError::Transfer(nusb::transfer::TransferError::Disconnected) => {
            Err(UsbError::Closed("USB device disconnected during open verification".to_owned()))
        },
        _ => Ok(()),
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "windows",
    all(test, target_os = "android")
))]
fn select_serial_lang_id(is_windows: bool, first_supported_lang: Option<u16>) -> u16 {
    if is_windows {
        USB_LANGID_EN_US
    } else {
        first_supported_lang.unwrap_or(USB_LANGID_EN_US)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
async fn verify_opened_device_matches(
    info: &nusb::DeviceInfo,
    device: &nusb::Device,
    device_id: &str,
) -> Result<(), UsbError> {
    let expected = identity_from_device_info(info);
    let desc = device.device_descriptor();
    let sn_index = desc.serial_number_string_index();
    if !expected.matches_opened_descriptor(
        normalize_device_descriptor_u16(desc.vendor_id()),
        normalize_device_descriptor_u16(desc.product_id()),
        normalize_device_descriptor_u16(desc.device_version()),
        sn_index.is_some(),
    ) {
        return Err(UsbError::NotFound(format!(
            "USB device '{device_id}' changed before open completed"
        )));
    }

    #[cfg(target_os = "linux")]
    {
        let refreshed = nusb::DeviceInfo::from_sysfs_path(info.sysfs_path()).map_err(|_| {
            UsbError::NotFound(format!(
                "USB device '{device_id}' disconnected before open verification completed"
            ))
        })?;
        if identity_from_device_info(&refreshed) != expected {
            return Err(UsbError::NotFound(format!(
                "USB device '{device_id}' changed before open verification completed"
            )));
        }
    }

    if let (Some(expected_sn), Some(sn_idx)) = (expected.serial_number.as_deref(), sn_index) {
        // Windows `nusb` enumeration always reads cached serial strings with LANGID 0x0409;
        // match that fixed language on Windows while keeping device language selection elsewhere.
        #[cfg(target_os = "windows")]
        let lang_id = select_serial_lang_id(true, None);
        #[cfg(not(target_os = "windows"))]
        let lang_id = match device
            .get_string_descriptor_supported_languages(Duration::from_millis(500))
            .await
        {
            Ok(mut langs) => select_serial_lang_id(false, langs.next()),
            Err(err) => {
                check_descriptor_probe_error(err)?;
                select_serial_lang_id(false, None)
            },
        };
        #[cfg(target_os = "linux")]
        {
            const DESC_TYPE_STRING: u8 = 0x03;
            match device
                .get_descriptor(DESC_TYPE_STRING, sn_idx.get(), lang_id, Duration::from_millis(500))
                .await
            {
                Ok(raw_desc) => {
                    if let Some(actual_sn) = decode_linux_raw_string_descriptor(&raw_desc)
                        && actual_sn != expected_sn
                    {
                        return Err(UsbError::NotFound(format!(
                            "USB device '{device_id}' serial number changed before open completed"
                        )));
                    }
                },
                Err(err) => {
                    check_descriptor_probe_error(err)?;
                },
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            match device
                .get_string_descriptor(sn_idx, lang_id, Duration::from_millis(500))
                .await
            {
                Ok(actual_sn) => {
                    if actual_sn != expected_sn {
                        return Err(UsbError::NotFound(format!(
                            "USB device '{device_id}' serial number changed before open completed"
                        )));
                    }
                },
                Err(err) => {
                    check_descriptor_probe_error(err)?;
                },
            }
        }
    }

    Ok(())
}

#[cfg(any(
    target_os = "macos",
    all(
        test,
        any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        )
    )
))]
fn macos_bus_number_from_location_id(location_id: u32) -> u16 {
    u16::from((location_id >> 24) as u8)
}

#[cfg(any(
    target_os = "windows",
    all(
        test,
        any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        )
    )
))]
#[derive(Default)]
struct WindowsBusNumberMap {
    ids: BTreeMap<String, u16>,
    next_bus: u16,
}

#[cfg(any(
    target_os = "windows",
    all(
        test,
        any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        )
    )
))]
impl WindowsBusNumberMap {
    fn bus_number_for(&mut self, bus_id: &str) -> u16 {
        if bus_id.is_empty() {
            return 0;
        }
        if let Some(&num) = self.ids.get(bus_id) {
            return num;
        }
        let assigned = self.next_bus.saturating_add(1);
        self.next_bus = assigned;
        self.ids.insert(bus_id.to_owned(), assigned);
        assigned
    }
}

#[cfg(target_os = "windows")]
fn windows_bus_number(bus_id: &str) -> u16 {
    static BUS_MAP: std::sync::OnceLock<Mutex<WindowsBusNumberMap>> = std::sync::OnceLock::new();
    let map = BUS_MAP.get_or_init(|| Mutex::new(WindowsBusNumberMap::default()));
    let mut guard = match map.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    guard.bus_number_for(bus_id)
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn convert_device_info(dev: &nusb::DeviceInfo) -> UsbDeviceInfo {
    #[cfg(target_os = "linux")]
    let bus_number = u16::from(dev.busnum());
    #[cfg(target_os = "macos")]
    let bus_number = macos_bus_number_from_location_id(dev.location_id());
    #[cfg(target_os = "windows")]
    let bus_number = windows_bus_number(dev.bus_id());

    let device_address = u16::from(dev.device_address());
    let speed = dev.speed().map(|s| match s {
        nusb::Speed::Low => "low".to_owned(),
        nusb::Speed::Full => "full".to_owned(),
        nusb::Speed::High => "high".to_owned(),
        nusb::Speed::Super => "super".to_owned(),
        nusb::Speed::SuperPlus => "superPlus".to_owned(),
        _ => "unknown".to_owned(),
    });

    UsbDeviceInfo {
        id: format_device_id(dev),
        bus_number,
        device_address,
        vendor_id: dev.vendor_id(),
        product_id: dev.product_id(),
        device_class: u16::from(dev.class()),
        device_subclass: u16::from(dev.subclass()),
        device_protocol: u16::from(dev.protocol()),
        manufacturer: dev.manufacturer_string().map(ToOwned::to_owned),
        product: dev.product_string().map(ToOwned::to_owned),
        serial_number: dev.serial_number().map(ToOwned::to_owned),
        speed,
    }
}

fn validate_u8_range(name: &str, value: u16) -> Result<u8, UsbError> {
    u8::try_from(value)
        .map_err(|_| UsbError::Range(format!("{name} value {value} is out of USB byte range 0..=255")))
}

fn validate_control_out_length(len: usize) -> Result<u16, UsbError> {
    u16::try_from(len).map_err(|_| {
        UsbError::Range(format!(
            "controlOut data length {len} exceeds USB control transfer maximum of {} bytes",
            u16::MAX
        ))
    })
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn validate_in_transfer_length_range(op_name: &str, length: u32) -> Result<usize, UsbError> {
    if length == 0 {
        return Err(UsbError::Range(format!("{op_name} length must be greater than 0")));
    }
    let req_len = usize::try_from(length).map_err(|_| {
        UsbError::Range(format!(
            "{op_name} length {length} exceeds maximum allowed transfer size of {MAX_IN_TRANSFER_LENGTH} bytes"
        ))
    })?;
    if req_len > MAX_IN_TRANSFER_LENGTH || req_len > i32::MAX as usize || req_len > isize::MAX as usize {
        return Err(UsbError::Range(format!(
            "{op_name} length {length} exceeds maximum allowed transfer size of {MAX_IN_TRANSFER_LENGTH} bytes"
        )));
    }
    Ok(req_len)
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn validate_in_transfer_alignment(
    op_name: &str,
    req_len: usize,
    max_packet_size: usize,
) -> Result<(), UsbError> {
    if max_packet_size == 0 {
        return Err(UsbError::InvalidInput(format!(
            "{op_name} endpoint reports invalid maxPacketSize 0"
        )));
    }
    if !req_len.is_multiple_of(max_packet_size) {
        return Err(UsbError::Range(format!(
            "{op_name} length {req_len} must be a nonzero multiple of endpoint maxPacketSize {max_packet_size}"
        )));
    }
    Ok(())
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn validate_out_transfer_length(op_name: &str, len: usize) -> Result<u32, UsbError> {
    if len > i32::MAX as usize || len > isize::MAX as usize {
        return Err(UsbError::Range(format!(
            "{op_name} length {len} exceeds maximum USB transfer size"
        )));
    }
    u32::try_from(len)
        .map_err(|_| UsbError::Range(format!("{op_name} length {len} exceeds maximum USB transfer size")))
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn build_out_buffer(data: Vec<u8>) -> Result<(Buffer, u32), UsbError> {
    let transfer_len = validate_out_transfer_length("bulkOut", data.len())?;
    if u32::try_from(data.capacity()).is_ok() {
        return Ok((Buffer::from(data), transfer_len));
    }
    let mut bounded: Vec<u8> = Vec::new();
    bounded.try_reserve_exact(data.len()).map_err(|_| {
        UsbError::Io(std::io::Error::new(
            std::io::ErrorKind::OutOfMemory,
            format!("bulkOut failed to allocate {}-byte transfer buffer", data.len()),
        ))
    })?;
    bounded.extend_from_slice(&data);
    if u32::try_from(bounded.capacity()).is_err() {
        return Err(UsbError::Range(
            "bulkOut buffer capacity exceeds USB transfer buffer limit".to_owned(),
        ));
    }
    Ok((Buffer::from(bounded), transfer_len))
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn allocate_in_buffer(op_name: &str, req_len: usize) -> Result<Buffer, UsbError> {
    let mut vec: Vec<u8> = Vec::new();
    vec.try_reserve_exact(req_len).map_err(|_| {
        UsbError::Io(std::io::Error::new(
            std::io::ErrorKind::OutOfMemory,
            format!("{op_name} failed to allocate {req_len}-byte transfer buffer"),
        ))
    })?;
    if u32::try_from(vec.capacity()).is_err() {
        return Err(UsbError::Range(format!(
            "{op_name} buffer capacity exceeds USB transfer buffer limit"
        )));
    }
    let mut buf = Buffer::from(vec);
    buf.set_requested_len(req_len);
    Ok(buf)
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn validate_endpoint_match(
    endpoint_addr: u8,
    actual_dir: Direction,
    actual_type: TransferType,
    expected_dir: Direction,
    expected_type: TransferType,
) -> Result<(), UsbError> {
    if actual_dir != expected_dir {
        return Err(UsbError::InvalidInput(format!(
            "USB endpoint 0x{endpoint_addr:02x} has direction {actual_dir:?}, expected {expected_dir:?}"
        )));
    }
    if actual_type != expected_type {
        return Err(UsbError::InvalidInput(format!(
            "USB endpoint 0x{endpoint_addr:02x} has transfer type {actual_type:?}, expected {expected_type:?}"
        )));
    }
    Ok(())
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn parse_standard_set_configuration(
    setup: &UsbControlRequest,
    request: u8,
    data_len: usize,
) -> Result<Option<u8>, UsbError> {
    const USB_REQ_SET_CONFIGURATION: u8 = 0x09;
    if setup.control_type != UsbControlType::Standard
        || setup.recipient != UsbRecipient::Device
        || request != USB_REQ_SET_CONFIGURATION
    {
        return Ok(None);
    }
    if data_len != 0 {
        return Err(UsbError::InvalidInput(
            "standard SET_CONFIGURATION controlOut must have an empty data payload".to_owned(),
        ));
    }
    if setup.index != 0 {
        return Err(UsbError::InvalidInput(
            "standard SET_CONFIGURATION controlOut must have index 0".to_owned(),
        ));
    }
    let config_value = validate_u8_range("value", setup.value)?;
    Ok(Some(config_value))
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn parse_standard_set_interface(
    setup: &UsbControlRequest,
    request: u8,
    data_len: usize,
) -> Result<Option<(u8, u8)>, UsbError> {
    const USB_REQ_SET_INTERFACE: u8 = 0x0b;
    if setup.control_type != UsbControlType::Standard
        || setup.recipient != UsbRecipient::Interface
        || request != USB_REQ_SET_INTERFACE
    {
        return Ok(None);
    }
    if data_len != 0 {
        return Err(UsbError::InvalidInput(
            "standard SET_INTERFACE controlOut must have an empty data payload".to_owned(),
        ));
    }
    let alt_setting = validate_u8_range("value", setup.value)?;
    let iface_num = validate_u8_range("index", setup.index)?;
    Ok(Some((iface_num, alt_setting)))
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn parse_standard_clear_endpoint_halt(
    setup: &UsbControlRequest,
    request: u8,
    data_len: usize,
) -> Result<Option<u8>, UsbError> {
    const USB_REQ_CLEAR_FEATURE: u8 = 0x01;
    const USB_FEATURE_ENDPOINT_HALT: u16 = 0x00;
    if setup.control_type != UsbControlType::Standard
        || setup.recipient != UsbRecipient::Endpoint
        || request != USB_REQ_CLEAR_FEATURE
        || setup.value != USB_FEATURE_ENDPOINT_HALT
    {
        return Ok(None);
    }
    let ep_addr = validate_u8_range("index", setup.index)?;
    if (ep_addr & 0x7f) == 0 {
        return Ok(None);
    }
    if data_len != 0 {
        return Err(UsbError::InvalidInput(
            "standard CLEAR_FEATURE(ENDPOINT_HALT) controlOut must have an empty data payload".to_owned(),
        ));
    }
    Ok(Some(ep_addr))
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn to_control_type(ct: UsbControlType) -> ControlType {
    match ct {
        UsbControlType::Standard => ControlType::Standard,
        UsbControlType::Class => ControlType::Class,
        UsbControlType::Vendor => ControlType::Vendor,
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn to_recipient(r: UsbRecipient) -> Recipient {
    match r {
        UsbRecipient::Device => Recipient::Device,
        UsbRecipient::Interface => Recipient::Interface,
        UsbRecipient::Endpoint => Recipient::Endpoint,
        UsbRecipient::Other => Recipient::Other,
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CachedEndpoint {
    address: u8,
    direction: Direction,
    transfer_type: TransferType,
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn snapshot_interface_endpoints(interface: &nusb::Interface) -> Vec<CachedEndpoint> {
    interface
        .descriptor()
        .map(|desc| {
            desc.endpoints()
                .map(|ep| CachedEndpoint {
                    address: ep.address(),
                    direction: ep.direction(),
                    transfer_type: ep.transfer_type(),
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
struct ClaimedInterface {
    interface: nusb::Interface,
    in_flight: Arc<AtomicUsize>,
    endpoints: Vec<CachedEndpoint>,
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
struct TransferLease {
    interface: Option<nusb::Interface>,
    in_flight: Arc<AtomicUsize>,
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
impl TransferLease {
    fn acquire(entry: &ClaimedInterface) -> Self {
        entry.in_flight.fetch_add(1, Ordering::AcqRel);
        Self {
            interface: Some(entry.interface.clone()),
            in_flight: entry.in_flight.clone(),
        }
    }

    fn interface(&self) -> &nusb::Interface {
        self.interface
            .as_ref()
            .expect("TransferLease interface is present until Drop")
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
impl Drop for TransferLease {
    fn drop(&mut self) {
        // Release our cloned Interface handle before decrementing in_flight so a subsequent
        // releaseInterface never observes 0 in-flight transfers while a clone is still alive.
        drop(self.interface.take());
        self.in_flight.fetch_sub(1, Ordering::AcqRel);
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
struct ClaimGuard {
    state: Arc<Mutex<Option<OpenUsbState>>>,
    iface: u8,
    active: bool,
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
impl ClaimGuard {
    fn new(state: Arc<Mutex<Option<OpenUsbState>>>, iface: u8) -> Self {
        Self {
            state,
            iface,
            active: true,
        }
    }

    fn disarm(&mut self) {
        self.active = false;
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
impl Drop for ClaimGuard {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let mut guard = match self.state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(open) = guard.as_mut() {
            open.claiming_interfaces.remove(&self.iface);
        }
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
struct ConfigGuard {
    state: Arc<Mutex<Option<OpenUsbState>>>,
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
impl ConfigGuard {
    fn new(state: Arc<Mutex<Option<OpenUsbState>>>) -> Self {
        Self { state }
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
impl Drop for ConfigGuard {
    fn drop(&mut self) {
        let mut guard = match self.state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(open) = guard.as_mut() {
            open.configuring = false;
        }
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
enum ClearHaltEndpointGuard {
    BulkIn(nusb::Endpoint<Bulk, In>),
    BulkOut(nusb::Endpoint<Bulk, Out>),
    InterruptIn(nusb::Endpoint<Interrupt, In>),
    InterruptOut(nusb::Endpoint<Interrupt, Out>),
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
impl ClearHaltEndpointGuard {
    fn clear_halt_wait(&mut self) -> Result<(), UsbError> {
        match self {
            Self::BulkIn(ep) => ep.clear_halt().wait().map_err(UsbError::from),
            Self::BulkOut(ep) => ep.clear_halt().wait().map_err(UsbError::from),
            Self::InterruptIn(ep) => ep.clear_halt().wait().map_err(UsbError::from),
            Self::InterruptOut(ep) => ep.clear_halt().wait().map_err(UsbError::from),
        }
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn open_clear_halt_endpoint(
    lease: &TransferLease,
    endpoint_addr: u8,
    dir: Direction,
    transfer_type: TransferType,
) -> Result<ClearHaltEndpointGuard, UsbError> {
    match (transfer_type, dir) {
        (TransferType::Bulk, Direction::In) => lease
            .interface()
            .endpoint::<Bulk, In>(endpoint_addr)
            .map(ClearHaltEndpointGuard::BulkIn)
            .map_err(UsbError::from),
        (TransferType::Bulk, Direction::Out) => lease
            .interface()
            .endpoint::<Bulk, Out>(endpoint_addr)
            .map(ClearHaltEndpointGuard::BulkOut)
            .map_err(UsbError::from),
        (TransferType::Interrupt, Direction::In) => lease
            .interface()
            .endpoint::<Interrupt, In>(endpoint_addr)
            .map(ClearHaltEndpointGuard::InterruptIn)
            .map_err(UsbError::from),
        (TransferType::Interrupt, Direction::Out) => lease
            .interface()
            .endpoint::<Interrupt, Out>(endpoint_addr)
            .map(ClearHaltEndpointGuard::InterruptOut)
            .map_err(UsbError::from),
        (TransferType::Isochronous, _) => Err(UsbError::InvalidInput(format!(
            "CLEAR_FEATURE(ENDPOINT_HALT) is not valid for isochronous endpoint 0x{endpoint_addr:02x}"
        ))),
        (TransferType::Control, _) => Err(UsbError::Unsupported(format!(
            "CLEAR_FEATURE(ENDPOINT_HALT) on non-zero control endpoint 0x{endpoint_addr:02x} is not supported"
        ))),
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
struct OpenUsbState {
    device: nusb::Device,
    claimed_interfaces: BTreeMap<u8, ClaimedInterface>,
    claiming_interfaces: BTreeSet<u8>,
    configuring: bool,
}

/// Open USB device handle supporting descriptor inspection, interface claiming, and transfers.
#[class]
pub struct UsbDevice {
    #[cfg(any(
        target_os = "linux",
        target_os = "android",
        target_os = "windows",
        target_os = "macos"
    ))]
    state: Arc<Mutex<Option<OpenUsbState>>>,
    open: Arc<AtomicBool>,
    #[cfg(any(
        target_os = "linux",
        target_os = "android",
        target_os = "windows",
        target_os = "macos"
    ))]
    closed_tx: watch::Sender<bool>,
    device_id: String,
}

impl UsbDevice {
    fn with_live_device<R>(this: &Instance<Self>, f: impl FnOnce(&Self) -> R) -> Result<R, UsbError> {
        if this.is_disposed() {
            return Err(UsbError::Closed("USB device has been disposed".to_owned()));
        }
        Ok(this.with(f))
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
impl UsbDevice {
    fn require_open_state(state: &Option<OpenUsbState>) -> Result<&OpenUsbState, UsbError> {
        state
            .as_ref()
            .ok_or_else(|| UsbError::Closed("USB device is closed".to_owned()))
    }

    fn lock_state(
        state: &Mutex<Option<OpenUsbState>>,
    ) -> Result<std::sync::MutexGuard<'_, Option<OpenUsbState>>, UsbError> {
        state
            .lock()
            .map_err(|_| UsbError::Closed("USB device state lock poisoned".to_owned()))
    }
}

impl Drop for UsbDevice {
    fn drop(&mut self) {
        self.close();
    }
}

#[class]
impl UsbDevice {
    /// Opens a USB device by the `id` string returned from `Usb.listDevices()`.
    pub async fn open(device_id: String, sys: System) -> Result<Self, JsError> {
        authorize_usb_access(&sys, &device_id)?;

        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            #[cfg(target_os = "windows")]
            let _ = require_tokio_runtime("open")?;
            let devices = nusb::list_devices().await.map_err(UsbError::from)?;
            let info = devices
                .into_iter()
                .find(|dev| format_device_id(dev) == device_id)
                .ok_or_else(|| UsbError::NotFound(format!("USB device '{device_id}' not found")))?;

            let _ = require_tokio_runtime("open")?;
            let device = info.open().await.map_err(UsbError::from)?;
            verify_opened_device_matches(&info, &device, &device_id).await?;
            let (closed_tx, _closed_rx) = watch::channel(false);
            Ok(Self {
                state: Arc::new(Mutex::new(Some(OpenUsbState {
                    device,
                    claimed_interfaces: BTreeMap::new(),
                    claiming_interfaces: BTreeSet::new(),
                    configuring: false,
                }))),
                open: Arc::new(AtomicBool::new(true)),
                closed_tx,
                device_id,
            })
        }

        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            Err(UsbError::Unsupported(
                "opening USB devices by enumerated ID is not supported on this platform".to_owned(),
            )
            .into())
        }
    }

    /// Decodes all configuration, interface, and endpoint descriptors cached by the OS.
    pub fn configurations(&self) -> Result<Vec<UsbConfigDescriptor>, JsError> {
        #[cfg(not(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        )))]
        {
            Err(UsbError::Unsupported(
                "USB device descriptor inspection is not supported on this platform".to_owned(),
            )
            .into())
        }

        #[cfg(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        ))]
        {
            let guard = Self::lock_state(&self.state)?;
            let state = Self::require_open_state(&guard)?;

            let configs = state
                .device
                .configurations()
                .map(|cfg| {
                    let interfaces = cfg
                        .interface_alt_settings()
                        .map(|alt| {
                            let endpoints = alt
                                .endpoints()
                                .map(|ep| UsbEndpointInfo {
                                    endpoint_address: u16::from(ep.address()),
                                    direction: match ep.direction() {
                                        Direction::Out => UsbDirection::Out,
                                        Direction::In => UsbDirection::In,
                                    },
                                    transfer_type: match ep.transfer_type() {
                                        TransferType::Control => UsbTransferType::Control,
                                        TransferType::Isochronous => UsbTransferType::Isochronous,
                                        TransferType::Bulk => UsbTransferType::Bulk,
                                        TransferType::Interrupt => UsbTransferType::Interrupt,
                                    },
                                    max_packet_size: u16::try_from(ep.max_packet_size()).unwrap_or(u16::MAX),
                                    interval: u16::from(ep.interval()),
                                })
                                .collect();
                            UsbInterfaceInfo {
                                interface_number: u16::from(alt.interface_number()),
                                alternate_setting: u16::from(alt.alternate_setting()),
                                interface_class: u16::from(alt.class()),
                                interface_subclass: u16::from(alt.subclass()),
                                interface_protocol: u16::from(alt.protocol()),
                                endpoints,
                            }
                        })
                        .collect();

                    let attrs = cfg.attributes();
                    let usb_ver =
                        normalize_device_descriptor_u16(state.device.device_descriptor().usb_version());
                    let power_unit = if usb_ver >= 0x0300 { 8u16 } else { 2u16 };
                    UsbConfigDescriptor {
                        configuration_value: u16::from(cfg.configuration_value()),
                        max_power_ma: u16::from(cfg.max_power()).saturating_mul(power_unit),
                        self_powered: (attrs & 0x40) != 0,
                        remote_wakeup: (attrs & 0x20) != 0,
                        interfaces,
                    }
                })
                .collect();

            Ok(configs)
        }
    }

    /// Claims a USB interface (`0..=255`) for exclusive endpoint I/O.
    pub async fn claim_interface(this: Instance<Self>, iface: u16) -> Result<(), JsError> {
        let iface_u8 = validate_u8_range("iface", iface)?;

        #[cfg(not(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        )))]
        {
            Self::with_live_device(&this, |_| ())?;
            let _ = iface_u8;
            Err(UsbError::Unsupported(
                "native USB interface claiming is not supported on this platform".to_owned(),
            )
            .into())
        }

        #[cfg(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        ))]
        {
            let (state, open_flag, mut closed_rx) = Self::with_live_device(&this, |dev| {
                (dev.state.clone(), dev.open.clone(), dev.closed_tx.subscribe())
            })?;
            let runtime = require_tokio_runtime("claimInterface")?;

            let claim_guard;
            let device = {
                let mut guard = Self::lock_state(&state)?;
                let open = guard
                    .as_mut()
                    .ok_or_else(|| UsbError::Closed("USB device is closed".to_owned()))?;
                if open.configuring {
                    return Err(UsbError::Busy(
                        "USB interface cannot be claimed while device configuration is changing".to_owned(),
                    )
                    .into());
                }
                if open.claiming_interfaces.contains(&iface_u8) {
                    return Err(UsbError::Busy(format!(
                        "USB interface {iface_u8} is already being claimed or changing state"
                    ))
                    .into());
                }
                if open.claimed_interfaces.contains_key(&iface_u8) {
                    return Ok(());
                }
                open.claiming_interfaces.insert(iface_u8);
                claim_guard = ClaimGuard::new(state.clone(), iface_u8);
                open.device.clone()
            };

            let (claimed, mut claim_guard) = run_cancellable_claim_op(
                &runtime,
                move || device.claim_interface(iface_u8).wait().map_err(UsbError::from),
                claim_guard,
                &mut closed_rx,
                "USB device closed during claim_interface",
            )
            .await?;

            let mut guard = Self::lock_state(&state)?;
            if !open_flag.load(Ordering::Acquire) || guard.is_none() {
                drop(guard);
                // Drop the OS interface BEFORE ClaimGuard removes claiming_interfaces.
                drop(claimed);
                drop(claim_guard);
                return Err(UsbError::Closed("USB device closed during claim_interface".to_owned()).into());
            }
            if let Some(open) = guard.as_mut() {
                let endpoints = snapshot_interface_endpoints(&claimed);
                open.claiming_interfaces.remove(&iface_u8);
                claim_guard.disarm();
                open.claimed_interfaces.insert(
                    iface_u8,
                    ClaimedInterface {
                        interface: claimed,
                        in_flight: Arc::new(AtomicUsize::new(0)),
                        endpoints,
                    },
                );
            }
            Ok(())
        }
    }

    /// Releases a previously claimed USB interface (`0..=255`).
    pub fn release_interface(&mut self, iface: u16) -> Result<(), JsError> {
        let iface_u8 = validate_u8_range("iface", iface)?;

        #[cfg(not(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        )))]
        {
            let _ = iface_u8;
            Err(UsbError::Unsupported(
                "native USB interface release is not supported on this platform".to_owned(),
            )
            .into())
        }

        #[cfg(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        ))]
        {
            let removed = {
                let mut guard = Self::lock_state(&self.state)?;
                let open = guard
                    .as_mut()
                    .ok_or_else(|| UsbError::Closed("USB device is closed".to_owned()))?;
                if open.configuring {
                    return Err(UsbError::Busy(
                        "USB interface cannot be released while device configuration is changing".to_owned(),
                    )
                    .into());
                }
                if open.claiming_interfaces.contains(&iface_u8) {
                    return Err(UsbError::Busy(format!(
                        "USB interface {iface_u8} is currently being claimed or used by a control transfer"
                    ))
                    .into());
                }
                let Some(entry) = open.claimed_interfaces.get(&iface_u8) else {
                    return Err(UsbError::NotFound(format!(
                        "USB interface {iface_u8} is not currently claimed"
                    ))
                    .into());
                };
                if entry.in_flight.load(Ordering::Acquire) > 0 {
                    return Err(UsbError::Busy(format!(
                        "USB interface {iface_u8} cannot be released while transfers are in flight"
                    ))
                    .into());
                }
                open.claimed_interfaces.remove(&iface_u8)
            };
            drop(removed);
            Ok(())
        }
    }

    /// Performs an inbound USB control transfer on EP0.
    ///
    /// Rejects new submissions once the device is closed. Because `nusb` cannot cancel an
    /// already-submitted EP0 control transfer, submission is synchronized with `close()` under
    /// the device state lock and once submitted the transfer and any held interface lease stay
    /// alive until completion or timeout.
    pub async fn control_in(
        this: Instance<Self>,
        setup: UsbControlRequest,
        length: u16,
    ) -> Result<Vec<u8>, JsError> {
        let request = validate_u8_range("request", setup.request)?;

        #[cfg(not(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        )))]
        {
            Self::with_live_device(&this, |_| ())?;
            let _ = (&setup, request, length);
            Err(
                UsbError::Unsupported("USB control transfers are not supported on this platform".to_owned())
                    .into(),
            )
        }

        #[cfg(target_os = "windows")]
        {
            let (state, closed_rx) =
                Self::with_live_device(&this, |dev| (dev.state.clone(), dev.closed_tx.subscribe()))?;
            let runtime = require_tokio_runtime("controlIn")?;
            let control = ControlIn {
                control_type: to_control_type(setup.control_type),
                recipient: to_recipient(setup.recipient),
                request,
                value: setup.value,
                index: setup.index,
                length,
            };
            let (lease, submitted) = {
                let guard = Self::lock_state(&state)?;
                if *closed_rx.borrow() || guard.is_none() {
                    return Err(UsbError::Closed("USB device is closed".to_owned()).into());
                }
                let lease =
                    acquire_claimed_interface_for_control_locked(&guard, setup.recipient, setup.index)?;
                let submitted = std::future::IntoFuture::into_future(
                    lease.interface().control_in(control, DEFAULT_TRANSFER_TIMEOUT),
                );
                (lease, submitted)
            };
            let data = run_managed_control_op(&runtime, async move {
                let res = submitted.await.map_err(UsbError::from);
                drop(lease);
                res
            })
            .await?;
            Ok(data)
        }

        #[cfg(target_os = "linux")]
        {
            let (state, mut closed_rx) =
                Self::with_live_device(&this, |dev| (dev.state.clone(), dev.closed_tx.subscribe()))?;
            let runtime = require_tokio_runtime("controlIn")?;
            if *closed_rx.borrow() {
                return Err(UsbError::Closed("USB device is closed".to_owned()).into());
            }
            let control = ControlIn {
                control_type: to_control_type(setup.control_type),
                recipient: to_recipient(setup.recipient),
                request,
                value: setup.value,
                index: setup.index,
                length,
            };
            let handle = acquire_linux_control_handle(
                &runtime,
                &state,
                &mut closed_rx,
                Direction::In,
                &setup,
                request,
            )
            .await?;
            // Synchronize eager submission with `close()` under the state lock so `close()`
            // prevents any unstarted EP0 control transfer from submitting to hardware.
            let submitted = {
                let guard = Self::lock_state(&state)?;
                if *closed_rx.borrow() || guard.is_none() {
                    drop(guard);
                    drop(handle);
                    return Err(UsbError::Closed("USB device is closed".to_owned()).into());
                }
                let open = Self::require_open_state(&guard)?;
                if open.configuring {
                    drop(guard);
                    drop(handle);
                    return Err(
                        UsbError::Busy("USB device configuration is currently changing".to_owned()).into()
                    );
                }
                handle.submit_control_in(control, DEFAULT_TRANSFER_TIMEOUT)
            };
            let data = run_managed_control_op(&runtime, async move {
                let res = submitted.await.map_err(UsbError::from);
                drop(handle);
                res
            })
            .await?;
            Ok(data)
        }

        #[cfg(any(target_os = "macos", target_os = "android"))]
        {
            let (state, closed_rx) =
                Self::with_live_device(&this, |dev| (dev.state.clone(), dev.closed_tx.subscribe()))?;
            let runtime = require_tokio_runtime("controlIn")?;
            let control = ControlIn {
                control_type: to_control_type(setup.control_type),
                recipient: to_recipient(setup.recipient),
                request,
                value: setup.value,
                index: setup.index,
                length,
            };
            let (lease, submitted) = {
                let guard = Self::lock_state(&state)?;
                if *closed_rx.borrow() {
                    return Err(UsbError::Closed("USB device is closed".to_owned()).into());
                }
                let open = Self::require_open_state(&guard)?;
                if open.configuring {
                    return Err(
                        UsbError::Busy("USB device configuration is currently changing".to_owned()).into()
                    );
                }
                let lease = acquire_optional_claimed_interface_for_control_locked(
                    open,
                    setup.recipient,
                    setup.index,
                )?;
                let submitted = std::future::IntoFuture::into_future(
                    open.device.control_in(control, DEFAULT_TRANSFER_TIMEOUT),
                );
                (lease, submitted)
            };
            let data = run_managed_control_op(&runtime, async move {
                let res = submitted.await.map_err(UsbError::from);
                drop(lease);
                res
            })
            .await?;
            Ok(data)
        }
    }

    /// Performs an outbound USB control transfer on EP0, returning bytes transferred.
    ///
    /// Standard `SET_CONFIGURATION`, `SET_INTERFACE`, and `CLEAR_FEATURE(ENDPOINT_HALT)` requests
    /// are routed through `nusb::Device::set_configuration`, `nusb::Interface::set_alt_setting`,
    /// and `nusb::Endpoint::clear_halt` so host-side kernel state and data toggles stay
    /// synchronized. Rejects new submissions once the device is closed; submission is
    /// synchronized with `close()` under the device state lock.
    pub async fn control_out(
        this: Instance<Self>,
        setup: UsbControlRequest,
        data: Vec<u8>,
    ) -> Result<u32, JsError> {
        let request = validate_u8_range("request", setup.request)?;
        let transfer_len = validate_control_out_length(data.len())?;

        #[cfg(not(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        )))]
        {
            Self::with_live_device(&this, |_| ())?;
            let _ = (&setup, request, &data, transfer_len);
            Err(
                UsbError::Unsupported("USB control transfers are not supported on this platform".to_owned())
                    .into(),
            )
        }

        #[cfg(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        ))]
        {
            let (state, closed_rx) =
                Self::with_live_device(&this, |dev| (dev.state.clone(), dev.closed_tx.subscribe()))?;
            let runtime = require_tokio_runtime("controlOut")?;

            if let Some(config_value) = parse_standard_set_configuration(&setup, request, data.len())? {
                let config_guard;
                let device = {
                    let mut guard = Self::lock_state(&state)?;
                    if *closed_rx.borrow() {
                        return Err(UsbError::Closed("USB device is closed".to_owned()).into());
                    }
                    let open = guard
                        .as_mut()
                        .ok_or_else(|| UsbError::Closed("USB device is closed".to_owned()))?;
                    if open.configuring {
                        return Err(UsbError::Busy(
                            "USB device configuration is already changing".to_owned(),
                        )
                        .into());
                    }
                    if !open.claimed_interfaces.is_empty() || !open.claiming_interfaces.is_empty() {
                        return Err(UsbError::Busy(
                            "cannot change USB configuration while interfaces are claimed or being claimed; release all interfaces first"
                                .to_owned(),
                        )
                        .into());
                    }
                    open.configuring = true;
                    config_guard = ConfigGuard::new(state.clone());
                    open.device.clone()
                };
                run_blocking_control_op(
                    &runtime,
                    &closed_rx,
                    (device, config_guard),
                    "USB device closed before SET_CONFIGURATION",
                    move |(device, _config_guard)| {
                        device
                            .set_configuration(config_value)
                            .wait()
                            .map_err(UsbError::from)
                    },
                )
                .await?;
                return Ok(0);
            }

            if let Some((iface_num, alt_setting)) = parse_standard_set_interface(&setup, request, data.len())?
            {
                let claim_guard;
                let interface = {
                    let mut guard = Self::lock_state(&state)?;
                    if *closed_rx.borrow() {
                        return Err(UsbError::Closed("USB device is closed".to_owned()).into());
                    }
                    let open = guard
                        .as_mut()
                        .ok_or_else(|| UsbError::Closed("USB device is closed".to_owned()))?;
                    if open.configuring {
                        return Err(UsbError::Busy(
                            "USB device configuration is currently changing".to_owned(),
                        )
                        .into());
                    }
                    if open.claiming_interfaces.contains(&iface_num) {
                        return Err(UsbError::Busy(format!(
                            "USB interface {iface_num} is currently busy with an interface state change"
                        ))
                        .into());
                    }
                    let Some(entry) = open.claimed_interfaces.get(&iface_num) else {
                        return Err(UsbError::NotFound(format!(
                            "USB interface {iface_num} must be claimed before SET_INTERFACE; call claimInterface first"
                        ))
                        .into());
                    };
                    if entry.in_flight.load(Ordering::Acquire) > 0 {
                        return Err(UsbError::Busy(format!(
                            "USB interface {iface_num} cannot change alternate setting while transfers are in flight"
                        ))
                        .into());
                    }
                    open.claiming_interfaces.insert(iface_num);
                    claim_guard = ClaimGuard::new(state.clone(), iface_num);
                    entry.interface.clone()
                };
                let state_for_update = state.clone();
                run_blocking_control_op(
                    &runtime,
                    &closed_rx,
                    (interface, claim_guard),
                    "USB device closed before SET_INTERFACE",
                    move |(interface, _claim_guard)| {
                        interface
                            .set_alt_setting(alt_setting)
                            .wait()
                            .map_err(UsbError::from)?;
                        // Refresh cached endpoints AFTER `set_alt_setting` completes and BEFORE
                        // `ClaimGuard` removes `iface_num` from `claiming_interfaces`.
                        let updated_endpoints = snapshot_interface_endpoints(interface);
                        let mut guard = match state_for_update.lock() {
                            Ok(g) => g,
                            Err(poisoned) => poisoned.into_inner(),
                        };
                        if let Some(open) = guard.as_mut()
                            && let Some(entry) = open.claimed_interfaces.get_mut(&iface_num)
                        {
                            entry.endpoints = updated_endpoints;
                        }
                        Ok(())
                    },
                )
                .await?;
                return Ok(0);
            }

            if let Some(ep_addr) = parse_standard_clear_endpoint_halt(&setup, request, data.len())? {
                let (lease, ep_guard) = {
                    let guard = Self::lock_state(&state)?;
                    if *closed_rx.borrow() {
                        return Err(UsbError::Closed("USB device is closed".to_owned()).into());
                    }
                    let open = Self::require_open_state(&guard)?;
                    if open.configuring {
                        return Err(UsbError::Busy(
                            "USB device configuration is currently changing".to_owned(),
                        )
                        .into());
                    }
                    let (iface_num, ep) = find_claimed_endpoint(
                        &open.claimed_interfaces,
                        &open.claiming_interfaces,
                        ep_addr,
                        |entry| &entry.endpoints,
                    )?;
                    let entry = open.claimed_interfaces.get(&iface_num).ok_or_else(|| {
                        UsbError::NotFound(format!("USB interface {iface_num} is not currently claimed"))
                    })?;
                    let lease = TransferLease::acquire(entry);
                    let ep_guard = open_clear_halt_endpoint(&lease, ep_addr, ep.direction, ep.transfer_type)?;
                    (lease, ep_guard)
                };
                // Tuple order `(ep_guard, lease)` ensures the endpoint drops BEFORE `TransferLease`
                // decrements `in_flight`.
                run_blocking_control_op(
                    &runtime,
                    &closed_rx,
                    (ep_guard, lease),
                    "USB device closed before CLEAR_FEATURE(ENDPOINT_HALT)",
                    move |(ep_guard, _lease)| ep_guard.clear_halt_wait(),
                )
                .await?;
                return Ok(0);
            }

            let control = ControlOut {
                control_type: to_control_type(setup.control_type),
                recipient: to_recipient(setup.recipient),
                request,
                value: setup.value,
                index: setup.index,
                data: &data,
            };

            #[cfg(target_os = "windows")]
            {
                let (lease, submitted) = {
                    let guard = Self::lock_state(&state)?;
                    if *closed_rx.borrow() || guard.is_none() {
                        return Err(UsbError::Closed("USB device is closed".to_owned()).into());
                    }
                    let lease =
                        acquire_claimed_interface_for_control_locked(&guard, setup.recipient, setup.index)?;
                    let submitted = std::future::IntoFuture::into_future(
                        lease.interface().control_out(control, DEFAULT_TRANSFER_TIMEOUT),
                    );
                    (lease, submitted)
                };
                run_managed_control_op(&runtime, async move {
                    let res = submitted.await.map_err(UsbError::from);
                    drop(lease);
                    res
                })
                .await?;
                Ok(u32::from(transfer_len))
            }

            #[cfg(target_os = "linux")]
            {
                let mut closed_rx = closed_rx;
                if *closed_rx.borrow() {
                    return Err(UsbError::Closed("USB device is closed".to_owned()).into());
                }
                let handle = acquire_linux_control_handle(
                    &runtime,
                    &state,
                    &mut closed_rx,
                    Direction::Out,
                    &setup,
                    request,
                )
                .await?;
                let submitted = {
                    let guard = Self::lock_state(&state)?;
                    if *closed_rx.borrow() || guard.is_none() {
                        drop(guard);
                        drop(handle);
                        return Err(UsbError::Closed("USB device is closed".to_owned()).into());
                    }
                    let open = Self::require_open_state(&guard)?;
                    if open.configuring {
                        drop(guard);
                        drop(handle);
                        return Err(UsbError::Busy(
                            "USB device configuration is currently changing".to_owned(),
                        )
                        .into());
                    }
                    handle.submit_control_out(control, DEFAULT_TRANSFER_TIMEOUT)
                };
                run_managed_control_op(&runtime, async move {
                    let res = submitted.await.map_err(UsbError::from);
                    drop(handle);
                    res
                })
                .await?;
                Ok(u32::from(transfer_len))
            }

            #[cfg(any(target_os = "macos", target_os = "android"))]
            {
                let (lease, submitted) = {
                    let guard = Self::lock_state(&state)?;
                    if *closed_rx.borrow() {
                        return Err(UsbError::Closed("USB device is closed".to_owned()).into());
                    }
                    let open = Self::require_open_state(&guard)?;
                    if open.configuring {
                        return Err(UsbError::Busy(
                            "USB device configuration is currently changing".to_owned(),
                        )
                        .into());
                    }
                    let lease = acquire_optional_claimed_interface_for_control_locked(
                        open,
                        setup.recipient,
                        setup.index,
                    )?;
                    let submitted = std::future::IntoFuture::into_future(
                        open.device.control_out(control, DEFAULT_TRANSFER_TIMEOUT),
                    );
                    (lease, submitted)
                };
                run_managed_control_op(&runtime, async move {
                    let res = submitted.await.map_err(UsbError::from);
                    drop(lease);
                    res
                })
                .await?;
                Ok(u32::from(transfer_len))
            }
        }
    }

    /// Performs an inbound USB bulk transfer on a claimed interface endpoint.
    pub async fn bulk_in(this: Instance<Self>, endpoint: u16, length: u32) -> Result<Vec<u8>, JsError> {
        let ep_addr = validate_u8_range("endpoint", endpoint)?;

        #[cfg(not(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        )))]
        {
            Self::with_live_device(&this, |_| ())?;
            let _ = (ep_addr, length);
            Err(UsbError::Unsupported(
                "native USB endpoint transfers are not supported on this platform".to_owned(),
            )
            .into())
        }

        #[cfg(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        ))]
        {
            let req_len = validate_in_transfer_length_range("bulkIn", length)?;
            let (state, closed_rx) =
                Self::with_live_device(&this, |dev| (dev.state.clone(), dev.closed_tx.subscribe()))?;
            let (runtime, timer) = create_transfer_timer("bulkIn", DEFAULT_TRANSFER_TIMEOUT)?;
            let lease =
                acquire_claimed_interface_for_endpoint(&state, ep_addr, Direction::In, TransferType::Bulk)?;
            let ep = lease
                .interface()
                .endpoint::<Bulk, In>(ep_addr)
                .map_err(UsbError::from)?;

            validate_in_transfer_alignment("bulkIn", req_len, ep.max_packet_size())?;
            let buf = allocate_in_buffer("bulkIn", req_len)?;
            let completed = run_managed_endpoint_transfer(
                &runtime,
                timer,
                lease,
                ep,
                buf,
                closed_rx,
                "USB bulkIn transfer timed out",
            )
            .await?;
            Ok(completed.buffer.into_vec())
        }
    }

    /// Performs an outbound USB bulk transfer on a claimed interface endpoint.
    pub async fn bulk_out(this: Instance<Self>, endpoint: u16, data: Vec<u8>) -> Result<u32, JsError> {
        let ep_addr = validate_u8_range("endpoint", endpoint)?;

        #[cfg(not(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        )))]
        {
            Self::with_live_device(&this, |_| ())?;
            let _ = (ep_addr, data);
            Err(UsbError::Unsupported(
                "native USB endpoint transfers are not supported on this platform".to_owned(),
            )
            .into())
        }

        #[cfg(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        ))]
        {
            let (buf, _requested_len) = build_out_buffer(data)?;
            let (state, closed_rx) =
                Self::with_live_device(&this, |dev| (dev.state.clone(), dev.closed_tx.subscribe()))?;
            let (runtime, timer) = create_transfer_timer("bulkOut", DEFAULT_TRANSFER_TIMEOUT)?;
            let lease =
                acquire_claimed_interface_for_endpoint(&state, ep_addr, Direction::Out, TransferType::Bulk)?;
            let ep = lease
                .interface()
                .endpoint::<Bulk, Out>(ep_addr)
                .map_err(UsbError::from)?;

            let completed = run_managed_endpoint_transfer(
                &runtime,
                timer,
                lease,
                ep,
                buf,
                closed_rx,
                "USB bulkOut transfer timed out",
            )
            .await?;
            Ok(bulk_out_actual_len(&completed)?)
        }
    }

    /// Performs an inbound USB interrupt transfer on a claimed interface endpoint.
    pub async fn interrupt_in(this: Instance<Self>, endpoint: u16, length: u32) -> Result<Vec<u8>, JsError> {
        let ep_addr = validate_u8_range("endpoint", endpoint)?;

        #[cfg(not(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        )))]
        {
            Self::with_live_device(&this, |_| ())?;
            let _ = (ep_addr, length);
            Err(UsbError::Unsupported(
                "native USB endpoint transfers are not supported on this platform".to_owned(),
            )
            .into())
        }

        #[cfg(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        ))]
        {
            let req_len = validate_in_transfer_length_range("interruptIn", length)?;
            let (state, closed_rx) =
                Self::with_live_device(&this, |dev| (dev.state.clone(), dev.closed_tx.subscribe()))?;
            let (runtime, timer) = create_transfer_timer("interruptIn", DEFAULT_TRANSFER_TIMEOUT)?;
            let lease = acquire_claimed_interface_for_endpoint(
                &state,
                ep_addr,
                Direction::In,
                TransferType::Interrupt,
            )?;
            let ep = lease
                .interface()
                .endpoint::<Interrupt, In>(ep_addr)
                .map_err(UsbError::from)?;

            validate_in_transfer_alignment("interruptIn", req_len, ep.max_packet_size())?;
            let buf = allocate_in_buffer("interruptIn", req_len)?;
            let completed = run_managed_endpoint_transfer(
                &runtime,
                timer,
                lease,
                ep,
                buf,
                closed_rx,
                "USB interruptIn transfer timed out",
            )
            .await?;
            Ok(completed.buffer.into_vec())
        }
    }

    /// Closes the USB device handle for new operations, cancels in-flight bulk/interrupt
    /// transfers, and releases claimed interfaces once active transfers complete.
    /// Already-submitted EP0 control transfers cannot be cancelled by `nusb` and finish or
    /// time out naturally while holding their lease.
    pub fn close(&mut self) {
        self.open.store(false, Ordering::Release);
        #[cfg(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        ))]
        {
            let _ = self.closed_tx.send(true);
            match self.state.lock() {
                Ok(mut guard) => {
                    *guard = None;
                },
                Err(poisoned) => {
                    *poisoned.into_inner() = None;
                },
            }
        }
    }

    /// Whether the USB device handle is still open.
    #[getter]
    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Acquire)
    }

    /// Identifier string of the opened USB device.
    #[getter]
    pub fn id(&self) -> String {
        self.device_id.clone()
    }
}

#[cfg(any(
    target_os = "windows",
    all(
        test,
        any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        )
    )
))]
fn select_control_interface_number<T, F>(
    claimed: &BTreeMap<u8, T>,
    recipient: UsbRecipient,
    index: u16,
    has_endpoint: F,
) -> Result<u8, UsbError>
where
    F: Fn(&T, u8) -> bool,
{
    match recipient {
        UsbRecipient::Interface => {
            let iface_num = (index & 0xff) as u8;
            if claimed.contains_key(&iface_num) {
                Ok(iface_num)
            } else {
                Err(UsbError::NotFound(format!(
                    "USB interface {iface_num} must be claimed before an interface-recipient control transfer on Windows"
                )))
            }
        },
        UsbRecipient::Endpoint => {
            let ep_addr = (index & 0xff) as u8;
            if (ep_addr & 0x7f) == 0 {
                claimed.keys().next().copied().ok_or_else(|| {
                    UsbError::NotFound(
                        "at least one USB interface must be claimed before control transfers on Windows; call claimInterface first"
                            .to_owned(),
                    )
                })
            } else {
                if let Some((&iface_num, _)) =
                    claimed.iter().find(|(_, entry)| has_endpoint(entry, ep_addr))
                {
                    return Ok(iface_num);
                }
                Err(UsbError::NotFound(format!(
                    "no claimed USB interface matches endpoint 0x{ep_addr:02x}; call claimInterface first"
                )))
            }
        },
        UsbRecipient::Device | UsbRecipient::Other => {
            claimed.keys().next().copied().ok_or_else(|| {
                UsbError::NotFound(
                    "at least one USB interface must be claimed before control transfers on Windows; call claimInterface first"
                        .to_owned(),
                )
            })
        },
    }
}

#[cfg(target_os = "windows")]
fn acquire_claimed_interface_for_control_locked(
    guard: &Option<OpenUsbState>,
    recipient: UsbRecipient,
    index: u16,
) -> Result<TransferLease, UsbError> {
    let open = UsbDevice::require_open_state(guard)?;
    if open.configuring {
        return Err(UsbError::Busy("USB device configuration is currently changing".to_owned()));
    }
    let iface_num =
        select_control_interface_number(&open.claimed_interfaces, recipient, index, |entry, ep_addr| {
            entry.endpoints.iter().any(|ep| ep.address == ep_addr)
        })?;
    if open.claiming_interfaces.contains(&iface_num) {
        return Err(UsbError::Busy(format!(
            "USB interface {iface_num} is currently busy with an interface state change"
        )));
    }
    let entry = open
        .claimed_interfaces
        .get(&iface_num)
        .ok_or_else(|| UsbError::NotFound(format!("USB interface {iface_num} is not currently claimed")))?;
    Ok(TransferLease::acquire(entry))
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn require_tokio_runtime(op_name: &str) -> Result<tokio::runtime::Handle, UsbError> {
    tokio::runtime::Handle::try_current().map_err(|_| {
        UsbError::Io(std::io::Error::other(format!(
            "{op_name} requires an active Tokio runtime context"
        )))
    })
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn create_transfer_timer(
    op_name: &str,
    timeout: Duration,
) -> Result<(tokio::runtime::Handle, tokio::time::Sleep), UsbError> {
    let runtime = require_tokio_runtime(op_name)?;
    let timer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tokio::time::sleep(timeout)))
        .map_err(|_| {
            UsbError::Io(std::io::Error::other(format!(
                "{op_name} requires a Tokio runtime with the time driver enabled"
            )))
        })?;
    Ok((runtime, timer))
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn task_terminated_error(op_name: &str, join_res: Result<(), tokio::task::JoinError>) -> UsbError {
    match join_res {
        Err(err) if err.is_panic() => {
            UsbError::Io(std::io::Error::other(format!("{op_name} background task panicked: {err}")))
        },
        Err(err) => {
            UsbError::Io(std::io::Error::other(format!("{op_name} background task was cancelled: {err}")))
        },
        Ok(()) => UsbError::Io(std::io::Error::other(format!(
            "{op_name} background task exited before delivering a result"
        ))),
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
async fn wait_for_close(closed_rx: &mut watch::Receiver<bool>) {
    let _ = closed_rx.wait_for(|&closed| closed).await;
}

#[cfg(any(
    target_os = "macos",
    target_os = "android",
    all(
        test,
        any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        )
    )
))]
fn resolve_optional_claimed_control_interface<T, F>(
    claimed: &BTreeMap<u8, T>,
    claiming: &BTreeSet<u8>,
    recipient: UsbRecipient,
    index: u16,
    has_endpoint: F,
) -> Result<Option<u8>, UsbError>
where
    F: Fn(&T, u8) -> bool,
{
    let target_iface = match recipient {
        UsbRecipient::Interface => {
            let iface_num = (index & 0xff) as u8;
            if claiming.contains(&iface_num) {
                return Err(UsbError::Busy(format!(
                    "USB interface {iface_num} is currently busy with an interface state change"
                )));
            }
            claimed.contains_key(&iface_num).then_some(iface_num)
        },
        UsbRecipient::Endpoint => {
            let ep_addr = (index & 0xff) as u8;
            if (ep_addr & 0x7f) == 0 {
                None
            } else {
                claimed
                    .iter()
                    .find(|(_, entry)| has_endpoint(entry, ep_addr))
                    .map(|(&iface_num, _)| iface_num)
            }
        },
        UsbRecipient::Device | UsbRecipient::Other => None,
    };

    if let Some(iface_num) = target_iface
        && claiming.contains(&iface_num)
    {
        return Err(UsbError::Busy(format!(
            "USB interface {iface_num} is currently busy with an interface state change"
        )));
    }

    Ok(target_iface)
}

#[cfg(any(target_os = "macos", target_os = "android"))]
fn acquire_optional_claimed_interface_for_control_locked(
    open: &OpenUsbState,
    recipient: UsbRecipient,
    index: u16,
) -> Result<Option<TransferLease>, UsbError> {
    let target_iface = resolve_optional_claimed_control_interface(
        &open.claimed_interfaces,
        &open.claiming_interfaces,
        recipient,
        index,
        |entry, ep_addr| entry.endpoints.iter().any(|ep| ep.address == ep_addr),
    )?;
    Ok(target_iface
        .and_then(|iface_num| open.claimed_interfaces.get(&iface_num))
        .map(TransferLease::acquire))
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
async fn run_cancellable_claim_op<T, F>(
    runtime: &tokio::runtime::Handle,
    claim_fn: F,
    claim_guard: ClaimGuard,
    closed_rx: &mut watch::Receiver<bool>,
    closed_msg: &'static str,
) -> Result<(T, ClaimGuard), UsbError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, UsbError> + Send + 'static,
{
    let (tx, mut rx) = oneshot::channel();
    let task_closed_rx = closed_rx.clone();
    let join_handle = runtime.spawn_blocking(move || {
        // Check cancellation and close inside a short critical section and release the watch
        // read guard BEFORE entering the blocking OS claim so synchronous `close()` never stalls
        // on the JS thread waiting on a slow kernel call.
        {
            let closed = task_closed_rx.borrow();
            if tx.is_closed() {
                drop(closed);
                drop(claim_guard);
                return;
            }
            if *closed {
                drop(closed);
                drop(claim_guard);
                let _ = tx.send(Err(UsbError::Closed(closed_msg.to_owned())));
                return;
            }
        }
        let result = claim_fn();
        match result {
            Ok(claimed) => {
                if *task_closed_rx.borrow() || tx.is_closed() {
                    drop(claimed);
                    drop(claim_guard);
                    let _ = tx.send(Err(UsbError::Closed(closed_msg.to_owned())));
                    return;
                }
                if let Err(Ok((late_resource, late_guard))) = tx.send(Ok((claimed, claim_guard))) {
                    // Caller cancelled or device closed before receiving the claimed interface:
                    // drop the late OS interface BEFORE releasing ClaimGuard so no concurrent
                    // claim can race with its kernel release.
                    drop(late_resource);
                    drop(late_guard);
                }
            },
            Err(err) => {
                drop(claim_guard);
                let _ = tx.send(Err(err));
            },
        }
    });

    tokio::select! {
        biased;
        () = wait_for_close(closed_rx) => Err(UsbError::Closed(closed_msg.to_owned())),
        res = &mut rx => match res {
            Ok(inner) => inner,
            Err(_) => Err(task_terminated_error("USB interface claim", join_handle.await)),
        }
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
async fn run_blocking_control_op<T, G, F>(
    runtime: &tokio::runtime::Handle,
    closed_rx: &watch::Receiver<bool>,
    guard: G,
    closed_msg: &'static str,
    op: F,
) -> Result<T, UsbError>
where
    T: Send + 'static,
    G: Send + 'static,
    F: FnOnce(&mut G) -> Result<T, UsbError> + Send + 'static,
{
    let (tx, rx) = oneshot::channel();
    let task_closed_rx = closed_rx.clone();
    let join_handle = runtime.spawn_blocking(move || {
        let mut guard = guard;
        // Check cancellation and close inside a short critical section and drop the watch read
        // guard BEFORE entering the blocking `.wait()` syscall so synchronous `UsbDevice::close()`
        // (`closed_tx.send(true)`) never stalls on the JS thread waiting on a slow USB device.
        {
            let closed = task_closed_rx.borrow();
            if tx.is_closed() {
                drop(closed);
                drop(guard);
                return;
            }
            if *closed {
                drop(closed);
                drop(guard);
                let _ = tx.send(Err(UsbError::Closed(closed_msg.to_owned())));
                return;
            }
        }
        let outcome = op(&mut guard);
        drop(guard);
        let _ = tx.send(outcome);
    });
    match rx.await {
        Ok(res) => res,
        Err(_) => Err(task_terminated_error("USB control transfer", join_handle.await)),
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
async fn run_managed_control_op<T, Fut>(runtime: &tokio::runtime::Handle, op: Fut) -> Result<T, UsbError>
where
    T: Send + 'static,
    Fut: Future<Output = Result<T, UsbError>> + Send + 'static,
{
    let (tx, rx) = oneshot::channel();
    let join_handle = runtime.spawn(async move {
        let outcome = op.await;
        let _ = tx.send(outcome);
    });
    match rx.await {
        Ok(res) => res,
        Err(_) => Err(task_terminated_error("USB control transfer", join_handle.await)),
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn is_timer_expired(timer: &tokio::time::Sleep) -> bool {
    tokio::time::Instant::now() >= timer.deadline()
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn bulk_out_actual_len(completion: &nusb::transfer::Completion) -> Result<u32, UsbError> {
    u32::try_from(completion.actual_len).map_err(|_| {
        UsbError::Range(format!("bulkOut transferred length {} exceeds u32::MAX", completion.actual_len))
    })
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn completion_to_result(
    completion: nusb::transfer::Completion,
) -> Result<nusb::transfer::Completion, UsbError> {
    match completion.status {
        Ok(()) => Ok(completion),
        Err(err) => Err(UsbError::from(err)),
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn resolve_cancelled_completion(
    completion: nusb::transfer::Completion,
    cancel_reason: UsbError,
) -> Result<nusb::transfer::Completion, UsbError> {
    match completion.status {
        Ok(()) => Ok(completion),
        Err(nusb::transfer::TransferError::Cancelled) => Err(cancel_reason),
        Err(other) => Err(UsbError::from(other)),
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
async fn run_managed_endpoint_transfer<EpType, Dir>(
    runtime: &tokio::runtime::Handle,
    timer: tokio::time::Sleep,
    lease: TransferLease,
    mut ep: nusb::Endpoint<EpType, Dir>,
    buf: Buffer,
    mut closed_rx: watch::Receiver<bool>,
    timeout_msg: &'static str,
) -> Result<nusb::transfer::Completion, UsbError>
where
    EpType: nusb::transfer::BulkOrInterrupt + Send + 'static,
    Dir: nusb::transfer::EndpointDirection + Send + 'static,
{
    let (mut result_tx, result_rx) = oneshot::channel();
    let join_handle = runtime.spawn(async move {
        let lease = lease;
        {
            // Hold the watch read lock across the pre-submit checks and `ep.submit(buf)` so
            // `UsbDevice::close()` (which acquires the watch write lock in `closed_tx.send(true)`)
            // cannot complete between the check and kernel submission on multi-threaded runtimes.
            let closed = closed_rx.borrow();
            if result_tx.is_closed() {
                drop(closed);
                drop(ep);
                drop(lease);
                return;
            }
            if *closed {
                drop(closed);
                drop(ep);
                drop(lease);
                let _ = result_tx.send(Err(UsbError::Closed("USB device is closed".to_owned())));
                return;
            }
            if is_timer_expired(&timer) {
                drop(closed);
                drop(ep);
                drop(lease);
                let _ = result_tx.send(Err(UsbError::TimedOut(timeout_msg.to_owned())));
                return;
            }
            ep.submit(buf);
        }
        tokio::pin!(timer);
        let outcome = tokio::select! {
            biased;
            () = result_tx.closed() => {
                // Caller dropped the outer Future: cancel and drain the pending URB BEFORE
                // dropping `ep` and `lease` so `releaseInterface` cannot succeed early.
                if ep.pending() > 0 {
                    ep.cancel_all();
                    let _ = ep.next_complete().await;
                }
                drop(ep);
                drop(lease);
                return;
            }
            completion = ep.next_complete() => {
                completion_to_result(completion)
            }
            () = wait_for_close(&mut closed_rx) => {
                let reason = UsbError::Closed("USB device closed while transfer was in flight".to_owned());
                if ep.pending() > 0 {
                    ep.cancel_all();
                    let completion = ep.next_complete().await;
                    resolve_cancelled_completion(completion, reason)
                } else {
                    Err(reason)
                }
            }
            () = &mut timer => {
                let reason = UsbError::TimedOut(timeout_msg.to_owned());
                if ep.pending() > 0 {
                    ep.cancel_all();
                    let completion = ep.next_complete().await;
                    resolve_cancelled_completion(completion, reason)
                } else {
                    Err(reason)
                }
            }
        };
        drop(ep);
        drop(lease);
        let _ = result_tx.send(outcome);
    });

    match result_rx.await {
        Ok(res) => res,
        Err(_) => Err(task_terminated_error("USB endpoint transfer", join_handle.await)),
    }
}

#[cfg(target_os = "linux")]
const USB_CLASS_PRINTER: u8 = 0x07;

#[cfg(any(
    target_os = "linux",
    all(
        test,
        any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        )
    )
))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinuxControlTarget {
    Interface(u8),
    Endpoint(u8),
}

#[cfg(any(
    target_os = "linux",
    all(
        test,
        any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        )
    )
))]
fn linux_control_requires_interface_claim<F>(
    direction: Direction,
    control_type: UsbControlType,
    recipient: UsbRecipient,
    request: u8,
    index: u16,
    has_printer_alt_setting: F,
) -> Option<LinuxControlTarget>
where
    F: FnOnce(u8, u8) -> bool,
{
    // Mirrors Linux drivers/usb/core/devio.c check_ctrlrecip():
    // 1. Vendor requests are always exempt.
    if control_type == UsbControlType::Vendor {
        return None;
    }
    // 2. Printer GET_DEVICE_ID (bmRequestType = 0xa1, bRequest = 0) targeting an active
    //    printer-class interface (high byte of wIndex) and alternate setting (low byte).
    if direction == Direction::In
        && control_type == UsbControlType::Class
        && recipient == UsbRecipient::Interface
        && request == 0x00
    {
        let iface_num = (index >> 8) as u8;
        let alt_setting = (index & 0xff) as u8;
        if has_printer_alt_setting(iface_num, alt_setting) {
            return None;
        }
    }
    // 3. Interface and non-zero endpoint recipients (including GET_STATUS) call checkintf().
    match recipient {
        UsbRecipient::Interface => Some(LinuxControlTarget::Interface((index & 0xff) as u8)),
        UsbRecipient::Endpoint => {
            let ep_addr = (index & 0xff) as u8;
            if (ep_addr & 0x7f) == 0 {
                None
            } else {
                Some(LinuxControlTarget::Endpoint(ep_addr))
            }
        },
        UsbRecipient::Device | UsbRecipient::Other => None,
    }
}

#[cfg(target_os = "linux")]
fn resolve_linux_control_interface(
    device: &nusb::Device,
    target: LinuxControlTarget,
) -> Result<u8, UsbError> {
    match target {
        LinuxControlTarget::Interface(iface_num) => Ok(iface_num),
        LinuxControlTarget::Endpoint(ep_addr) => {
            let cfg = device
                .active_configuration()
                .map_err(|err| UsbError::InvalidInput(err.to_string()))?;
            for alt in cfg.interface_alt_settings() {
                if alt.endpoints().any(|ep| ep.address() == ep_addr) {
                    return Ok(alt.interface_number());
                }
            }
            // Linux devio.c check_ctrlrecip() also checks `ep_addr ^ 0x80` as a fallback.
            let flipped = ep_addr ^ 0x80;
            for alt in cfg.interface_alt_settings() {
                if alt.endpoints().any(|ep| ep.address() == flipped) {
                    return Ok(alt.interface_number());
                }
            }
            Err(UsbError::NotFound(format!(
                "no active USB interface contains endpoint 0x{ep_addr:02x}"
            )))
        },
    }
}

#[cfg(target_os = "linux")]
enum LinuxControlHandle {
    Device(nusb::Device),
    Claimed(TransferLease),
    Temporary {
        interface: Option<nusb::Interface>,
        _claim_guard: ClaimGuard,
    },
}

#[cfg(target_os = "linux")]
impl LinuxControlHandle {
    fn submit_control_in(
        &self,
        control: ControlIn,
        timeout: Duration,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, nusb::transfer::TransferError>> + Send + 'static>> {
        use std::future::IntoFuture as _;

        match self {
            Self::Device(dev) => Box::pin(dev.control_in(control, timeout).into_future()),
            Self::Claimed(lease) => Box::pin(lease.interface().control_in(control, timeout).into_future()),
            Self::Temporary { interface, .. } => Box::pin(
                interface
                    .as_ref()
                    .expect("temporary Linux interface present until Drop")
                    .control_in(control, timeout)
                    .into_future(),
            ),
        }
    }

    fn submit_control_out(
        &self,
        control: ControlOut<'_>,
        timeout: Duration,
    ) -> Pin<Box<dyn Future<Output = Result<(), nusb::transfer::TransferError>> + Send + 'static>> {
        use std::future::IntoFuture as _;

        match self {
            Self::Device(dev) => Box::pin(dev.control_out(control, timeout).into_future()),
            Self::Claimed(lease) => Box::pin(lease.interface().control_out(control, timeout).into_future()),
            Self::Temporary { interface, .. } => Box::pin(
                interface
                    .as_ref()
                    .expect("temporary Linux interface present until Drop")
                    .control_out(control, timeout)
                    .into_future(),
            ),
        }
    }
}

#[cfg(target_os = "linux")]
impl Drop for LinuxControlHandle {
    fn drop(&mut self) {
        if let Self::Temporary { interface, .. } = self {
            // Drop the temporary LinuxInterface (issuing USBDEVFS_RELEASEINTERFACE) before
            // ClaimGuard removes the interface from claiming_interfaces.
            drop(interface.take());
        }
    }
}

#[cfg(target_os = "linux")]
async fn acquire_linux_control_handle(
    runtime: &tokio::runtime::Handle,
    state: &Arc<Mutex<Option<OpenUsbState>>>,
    closed_rx: &mut watch::Receiver<bool>,
    direction: Direction,
    setup: &UsbControlRequest,
    request: u8,
) -> Result<LinuxControlHandle, UsbError> {
    let claim_guard;
    let (device, iface_num) = {
        let mut guard = UsbDevice::lock_state(state)?;
        let open = guard
            .as_mut()
            .ok_or_else(|| UsbError::Closed("USB device is closed".to_owned()))?;
        if open.configuring {
            return Err(UsbError::Busy("USB device configuration is currently changing".to_owned()));
        }
        let target = linux_control_requires_interface_claim(
            direction,
            setup.control_type,
            setup.recipient,
            request,
            setup.index,
            |iface_num, alt_setting| {
                open.device.active_configuration().is_ok_and(|cfg| {
                    cfg.interface_alt_settings().any(|alt| {
                        alt.interface_number() == iface_num
                            && alt.alternate_setting() == alt_setting
                            && alt.class() == USB_CLASS_PRINTER
                    })
                })
            },
        );
        let Some(target) = target else {
            return Ok(LinuxControlHandle::Device(open.device.clone()));
        };
        let iface_num = resolve_linux_control_interface(&open.device, target)?;
        if open.claiming_interfaces.contains(&iface_num) {
            return Err(UsbError::Busy(format!(
                "USB interface {iface_num} is currently being claimed or used by another control transfer"
            )));
        }
        if let Some(entry) = open.claimed_interfaces.get(&iface_num) {
            return Ok(LinuxControlHandle::Claimed(TransferLease::acquire(entry)));
        }
        open.claiming_interfaces.insert(iface_num);
        claim_guard = ClaimGuard::new(state.clone(), iface_num);
        (open.device.clone(), iface_num)
    };

    let (temp_iface, claim_guard) = run_cancellable_claim_op(
        runtime,
        move || device.claim_interface(iface_num).wait().map_err(UsbError::from),
        claim_guard,
        closed_rx,
        "USB device closed during control transfer setup",
    )
    .await?;

    Ok(LinuxControlHandle::Temporary {
        interface: Some(temp_iface),
        _claim_guard: claim_guard,
    })
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn find_claimed_endpoint<T, F>(
    claimed: &BTreeMap<u8, T>,
    claiming: &BTreeSet<u8>,
    endpoint_addr: u8,
    cached_endpoints: F,
) -> Result<(u8, CachedEndpoint), UsbError>
where
    F: Fn(&T) -> &[CachedEndpoint],
{
    for (&iface_num, entry) in claimed {
        if let Some(&ep) = cached_endpoints(entry)
            .iter()
            .find(|ep| ep.address == endpoint_addr)
        {
            if claiming.contains(&iface_num) {
                return Err(UsbError::Busy(format!(
                    "USB interface {iface_num} is currently changing alternate setting"
                )));
            }
            return Ok((iface_num, ep));
        }
    }

    Err(UsbError::NotFound(format!(
        "no claimed USB interface matches endpoint 0x{endpoint_addr:02x}; call claimInterface first"
    )))
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn acquire_claimed_interface_for_endpoint(
    state: &Arc<Mutex<Option<OpenUsbState>>>,
    endpoint_addr: u8,
    expected_dir: Direction,
    expected_type: TransferType,
) -> Result<TransferLease, UsbError> {
    let guard = UsbDevice::lock_state(state)?;
    let open = UsbDevice::require_open_state(&guard)?;
    if open.configuring {
        return Err(UsbError::Busy("USB device configuration is currently changing".to_owned()));
    }

    let (iface_num, ep) =
        find_claimed_endpoint(&open.claimed_interfaces, &open.claiming_interfaces, endpoint_addr, |entry| {
            &entry.endpoints
        })?;
    validate_endpoint_match(endpoint_addr, ep.direction, ep.transfer_type, expected_dir, expected_type)?;
    let entry = open
        .claimed_interfaces
        .get(&iface_num)
        .ok_or_else(|| UsbError::NotFound(format!("USB interface {iface_num} is not currently claimed")))?;
    Ok(TransferLease::acquire(entry))
}

#[cfg(any(
    target_os = "linux",
    all(
        test,
        any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        )
    )
))]
fn is_linux_enumerable_sysfs_name(name: &std::ffi::OsStr) -> bool {
    // Matches `nusb 0.2.11` `platform/linux_usbfs/enumeration.rs::list_devices`:
    // keeps USB devices (`1-6`, `1-6.4.2`) and excludes root hubs (`usb1`) and interfaces (`1-6:1.0`).
    let bytes = name.as_encoded_bytes();
    !bytes.is_empty() && bytes.iter().all(|c| matches!(c, b'0'..=b'9' | b'-' | b'.'))
}

#[cfg(target_os = "linux")]
fn is_linux_enumerable_device(dev: &nusb::DeviceInfo) -> bool {
    dev.sysfs_path()
        .file_name()
        .is_some_and(is_linux_enumerable_sysfs_name)
}

#[cfg(target_os = "linux")]
fn collect_linux_root_hub_ids() -> HashSet<nusb::DeviceId> {
    let mut ignored = HashSet::new();
    let Ok(entries) = std::fs::read_dir("/sys/bus/usb/devices") else {
        return ignored;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name() else {
            continue;
        };
        if !name.as_encoded_bytes().starts_with(b"usb") {
            continue;
        }
        let canonical = path.canonicalize().unwrap_or(path);
        if let Ok(info) = nusb::DeviceInfo::from_sysfs_path(canonical) {
            ignored.insert(info.id());
        }
    }
    ignored
}

#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "windows",
    all(test, target_os = "android")
))]
struct HotplugState<Id: Eq + std::hash::Hash + Copy> {
    seen: HashMap<Id, UsbDeviceInfo>,
    ignored: HashSet<Id>,
}

#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "windows",
    all(test, target_os = "android")
))]
impl<Id: Eq + std::hash::Hash + Copy> HotplugState<Id> {
    fn new(seen: HashMap<Id, UsbDeviceInfo>, ignored: HashSet<Id>) -> Self {
        Self { seen, ignored }
    }

    fn on_connected(
        &mut self,
        id: Id,
        is_enumerable: bool,
        make_info: impl FnOnce() -> UsbDeviceInfo,
    ) -> Option<UsbHotplugEvent> {
        if !is_enumerable {
            self.seen.remove(&id);
            self.ignored.insert(id);
            return None;
        }
        self.ignored.remove(&id);
        let info = make_info();
        self.seen.insert(id, info.clone());
        Some(UsbHotplugEvent {
            kind: "connected".to_owned(),
            device: info,
        })
    }

    fn on_disconnected(&mut self, id: Id) -> Option<UsbHotplugEvent> {
        if self.ignored.remove(&id) {
            return None;
        }
        let info = self.seen.remove(&id)?;
        Some(UsbHotplugEvent {
            kind: "disconnected".to_owned(),
            device: info,
        })
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "windows",
    all(test, target_os = "android")
))]
fn merge_initial_seen_devices<Id: Eq + std::hash::Hash>(
    pre_watch: &mut HashMap<Id, UsbDeviceInfo>,
    post_watch: HashMap<Id, UsbDeviceInfo>,
) {
    // Retain pre-watch identities for IDs that existed before `watch_devices()` so a disconnect
    // queued right after watch registration still resolves to the original device identity before
    // any later `Connected` event reuses that ID; insert any newly appeared post-watch IDs.
    for (id, info) in post_watch {
        pre_watch.entry(id).or_insert(info);
    }
}

/// Spawns a hotplug watcher returning a `Send` receiver of [`UsbHotplugEvent`] and a shutdown flag.
///
/// Used both by [`Usb::watch_devices`] and integration tests.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub fn start_hotplug_stream(
    sys: &System,
) -> Result<(mpsc::UnboundedReceiver<UsbHotplugEvent>, Arc<AtomicBool>), UsbError> {
    authorize_usb_access(sys, "usb:watch")?;
    // Snapshot existing ordinary devices AND Linux root hubs BEFORE registering the watch so any
    // device or root hub removed in the window between `watch_devices()` and the post-watch scan
    // retains its pre-watch identity (for ordinary devices) or remains suppressed (for root hubs).
    let mut seen: HashMap<nusb::DeviceId, UsbDeviceInfo> = nusb::list_devices()
        .wait()
        .map(|iter| iter.map(|d| (d.id(), convert_device_info(&d))).collect())
        .unwrap_or_default();
    #[cfg(target_os = "linux")]
    let mut ignored = collect_linux_root_hub_ids();
    let mut watch = nusb::watch_devices()?;
    let stop_flag = Arc::new(AtomicBool::new(false));
    let thread_stop = stop_flag.clone();
    let (tx, rx) = mpsc::unbounded_channel();

    let post_seen: HashMap<nusb::DeviceId, UsbDeviceInfo> = nusb::list_devices()
        .wait()
        .map(|iter| iter.map(|d| (d.id(), convert_device_info(&d))).collect())
        .unwrap_or_default();
    merge_initial_seen_devices(&mut seen, post_seen);
    #[cfg(target_os = "linux")]
    ignored.extend(collect_linux_root_hub_ids());
    #[cfg(not(target_os = "linux"))]
    let ignored = HashSet::new();
    let mut state = HotplugState::new(seen, ignored);

    std::thread::Builder::new()
        .name("nsh-usb-hotplug".to_owned())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
                return;
            };
            rt.block_on(async move {
                while !thread_stop.load(Ordering::Acquire) && !tx.is_closed() {
                    let next = tokio::select! {
                        biased;
                        _ = tx.closed() => break,
                        ev = futures_next(&mut watch) => ev,
                        _ = tokio::time::sleep(Duration::from_millis(50)) => {
                            continue;
                        }
                    };
                    let Some(event) = next else {
                        break;
                    };
                    let converted = match event {
                        HotplugEvent::Connected(dev) => {
                            #[cfg(target_os = "linux")]
                            let enumerable = is_linux_enumerable_device(&dev);
                            #[cfg(not(target_os = "linux"))]
                            let enumerable = true;
                            state.on_connected(dev.id(), enumerable, || convert_device_info(&dev))
                        },
                        HotplugEvent::Disconnected(id) => state.on_disconnected(id),
                    };
                    let Some(converted) = converted else {
                        continue;
                    };
                    if tx.send(converted).is_err() {
                        break;
                    }
                }
            });
        })
        .map_err(UsbError::Io)?;

    Ok((rx, stop_flag))
}

/// Spawns a hotplug watcher returning a `Send` receiver of [`UsbHotplugEvent`] and a shutdown flag.
///
/// On platforms where `nusb` does not provide hotplug watching (such as Android), returns
/// [`UsbError::Unsupported`].
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
pub fn start_hotplug_stream(
    sys: &System,
) -> Result<(mpsc::UnboundedReceiver<UsbHotplugEvent>, Arc<AtomicBool>), UsbError> {
    authorize_usb_access(sys, "usb:watch")?;
    Err(UsbError::Unsupported(
        "USB hotplug watching is not supported on this platform".to_owned(),
    ))
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
async fn futures_next(watch: &mut nusb::hotplug::HotplugWatch) -> Option<HotplugEvent> {
    use futures_core::Stream as _;
    std::future::poll_fn(|cx| Pin::new(&mut *watch).poll_next(cx)).await
}

/// Callback argument wrapper that checks the watcher stop flag when NSH converts
/// arguments for a queued JS call, suppressing delivery if `stop()` ran earlier in the batch.
#[doc(hidden)]
pub struct StoppableHotplugEvent {
    event: UsbHotplugEvent,
    stop_flag: Arc<AtomicBool>,
}

impl StoppableHotplugEvent {
    fn new(event: UsbHotplugEvent, stop_flag: Arc<AtomicBool>) -> Self {
        Self { event, stop_flag }
    }
}

impl CallbackArgs for StoppableHotplugEvent {
    const ARITY: usize = <UsbHotplugEvent as CallbackArgs>::ARITY;

    fn ts_params(types: &mut TsTypes, names: &[&str]) -> String {
        <UsbHotplugEvent as CallbackArgs>::ts_params(types, names)
    }

    fn into_js_args<'a>(self, host: &'a dyn JsHost) -> Result<Vec<JsOwned<'a>>, PropError> {
        if self.stop_flag.load(Ordering::Acquire) {
            return Err(PropError("hotplug watcher stopped".to_owned()));
        }
        self.event.into_js_args(host)
    }

    fn classes(out: &mut Vec<&'static ClassDef>) {
        <UsbHotplugEvent as CallbackArgs>::classes(out);
    }
}

async fn run_hotplug_loop<F>(
    mut rx: mpsc::UnboundedReceiver<UsbHotplugEvent>,
    stop_flag: Arc<AtomicBool>,
    mut deliver: F,
) where
    F: FnMut(UsbHotplugEvent),
{
    while !stop_flag.load(Ordering::Acquire) {
        let Some(event) = rx.recv().await else {
            break;
        };
        if stop_flag.load(Ordering::Acquire) {
            break;
        }
        deliver(event);
    }
}

/// Pure-Rust USB discovery, hotplug, and descriptor module exported to NSH JS/TSX.
#[module]
#[derive(Default)]
#[non_exhaustive]
pub struct Usb;

#[module]
impl Usb {
    /// Lists USB devices currently attached to the host OS.
    pub async fn list_devices(sys: System) -> Result<Vec<UsbDeviceInfo>, JsError> {
        authorize_usb_access(&sys, "usb:list")?;

        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            #[cfg(target_os = "windows")]
            let _ = require_tokio_runtime("listDevices")?;
            let devices = nusb::list_devices().await.map_err(UsbError::from)?;
            Ok(devices.map(|d| convert_device_info(&d)).collect())
        }

        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            Err(
                UsbError::Unsupported("USB device enumeration is not supported on this platform".to_owned())
                    .into(),
            )
        }
    }

    /// Watches USB device hotplug connect/disconnect events until the returned stop function is called.
    pub fn watch_devices(
        listener: Callback<StoppableHotplugEvent>,
        cx: CallCx<'_>,
        sys: System,
    ) -> Result<Stop, JsError> {
        let (rx, stop_flag) = start_hotplug_stream(&sys)?;
        let loop_stop = stop_flag.clone();
        let deliver_stop = stop_flag.clone();
        let task_slot: Rc<RefCell<Option<Spawned<()>>>> = Rc::new(RefCell::new(None));
        let setup_slot = task_slot.clone();

        // Only run setup inside `CallCx::start` and spawn the long-lived listener loop via
        // `nsh_core::element::spawn` so `EngineControl::flush` can observe idle while watching.
        cx.start(async move {
            if loop_stop.load(Ordering::Acquire) {
                return;
            }
            let spawned = spawn(run_hotplug_loop(rx, loop_stop, move |event| {
                listener.post(StoppableHotplugEvent::new(event, deliver_stop.clone()));
            }));
            *setup_slot.borrow_mut() = Some(spawned);
        });

        Ok(Stop::new(move || {
            stop_flag.store(true, Ordering::Release);
            if let Some(spawned) = task_slot.borrow_mut().take() {
                spawned.cancel();
            }
        }))
    }

    /// Decodes raw binary USB configuration descriptor bytes into a [`UsbConfigDescriptor`]
    /// using default USB 2.0 scaling (`2 mA` units for `bMaxPower`).
    pub fn parse_config_descriptor(bytes: Vec<u8>) -> Result<UsbConfigDescriptor, JsError> {
        parse_config_descriptor(&bytes).map_err(Into::into)
    }

    /// Decodes raw binary USB configuration descriptor bytes using `usb_version` (`bcdUSB`, e.g.
    /// `0x0200` for USB 2.0 `2 mA` units or `0x0310` for USB 3.x `8 mA` units).
    pub fn parse_config_descriptor_with_usb_version(
        bytes: Vec<u8>,
        usb_version: u16,
    ) -> Result<UsbConfigDescriptor, JsError> {
        parse_config_descriptor_with_usb_version(&bytes, usb_version).map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use nsh_core::element::codes;

    use super::*;

    fn sample_event(id: &str) -> UsbHotplugEvent {
        UsbHotplugEvent {
            kind: "connected".to_owned(),
            device: UsbDeviceInfo {
                id: id.to_owned(),
                bus_number: 1,
                device_address: 2,
                vendor_id: 0x1d6b,
                product_id: 0x0003,
                device_class: 9,
                device_subclass: 0,
                device_protocol: 3,
                manufacturer: None,
                product: None,
                serial_number: None,
                speed: Some("super".to_owned()),
            },
        }
    }

    pub(super) fn closed_usb_device() -> UsbDevice {
        #[cfg(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        ))]
        {
            let (closed_tx, _closed_rx) = watch::channel(true);
            UsbDevice {
                state: Arc::new(Mutex::new(None)),
                open: Arc::new(AtomicBool::new(false)),
                closed_tx,
                device_id: "closed-device".to_owned(),
            }
        }
        #[cfg(not(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        )))]
        {
            UsbDevice {
                open: Arc::new(AtomicBool::new(false)),
                device_id: "closed-device".to_owned(),
            }
        }
    }

    #[tokio::test]
    async fn disposed_instance_rejects_all_async_methods_without_panicking() {
        let inst = Instance::new(closed_usb_device());
        let setup = UsbControlRequest::new(UsbControlType::Vendor, UsbRecipient::Device, 0x01, 0, 0);

        // Queue all 6 async method futures before polling, then dispose the Instance before
        // any of them poll `this.with(...)`. Every future must return ERR_USB_CLOSED, never panic.
        let f_claim = UsbDevice::claim_interface(inst.clone(), 0);
        let f_ctrl_in = UsbDevice::control_in(inst.clone(), setup.clone(), 8);
        let f_ctrl_out = UsbDevice::control_out(inst.clone(), setup, vec![1, 2, 3]);
        let f_bulk_in = UsbDevice::bulk_in(inst.clone(), 0x81, 64);
        let f_bulk_out = UsbDevice::bulk_out(inst.clone(), 0x02, vec![1, 2, 3]);
        let f_intr_in = UsbDevice::interrupt_in(inst.clone(), 0x83, 8);

        inst.dispose();
        assert!(inst.is_disposed());

        assert_eq!(
            f_claim.await.expect_err("disposed claim_interface").code(),
            Some("ERR_USB_CLOSED")
        );
        assert_eq!(f_ctrl_in.await.expect_err("disposed control_in").code(), Some("ERR_USB_CLOSED"));
        assert_eq!(
            f_ctrl_out.await.expect_err("disposed control_out").code(),
            Some("ERR_USB_CLOSED")
        );
        assert_eq!(f_bulk_in.await.expect_err("disposed bulk_in").code(), Some("ERR_USB_CLOSED"));
        assert_eq!(f_bulk_out.await.expect_err("disposed bulk_out").code(), Some("ERR_USB_CLOSED"));
        assert_eq!(
            f_intr_in.await.expect_err("disposed interrupt_in").code(),
            Some("ERR_USB_CLOSED")
        );
    }

    #[tokio::test]
    async fn hotplug_loop_delivers_in_order_suppresses_after_stop_and_never_blocks_on_async_listener() {
        let (tx, rx) = mpsc::unbounded_channel();
        tx.send(sample_event("dev-1")).expect("queue event 1");
        tx.send(sample_event("dev-2")).expect("queue event 2");
        drop(tx);

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_in_cb = stop_flag.clone();
        let mut delivered = Vec::new();
        run_hotplug_loop(rx, stop_flag, |event| {
            delivered.push(event.device.id);
            stop_in_cb.store(true, Ordering::Release);
        })
        .await;
        assert_eq!(delivered, vec!["dev-1".to_owned()]);

        // Non-blocking post semantics: a connect listener that starts an async task waiting on
        // the disconnect event MUST NOT block delivery of the disconnect event.
        let (tx, rx) = mpsc::unbounded_channel();
        let mut conn_ev = sample_event("dev-1");
        conn_ev.kind = "connected".to_owned();
        let mut disc_ev = sample_event("dev-1");
        disc_ev.kind = "disconnected".to_owned();
        tx.send(conn_ev).expect("queue connected");
        tx.send(disc_ev).expect("queue disconnected");
        drop(tx);

        let (disc_tx, disc_rx) = tokio::sync::oneshot::channel::<String>();
        let mut disc_tx_slot = Some(disc_tx);
        let mut disc_rx_slot = Some(disc_rx);
        let mut listener_task = None;
        let mut delivered_kinds = Vec::new();

        run_hotplug_loop(rx, Arc::new(AtomicBool::new(false)), |event| {
            delivered_kinds.push(event.kind.clone());
            if event.kind == "connected" {
                let pending_rx = disc_rx_slot.take().expect("disconnect waiter");
                listener_task = Some(tokio::spawn(async move { pending_rx.await.expect("resolved") }));
            } else if event.kind == "disconnected"
                && let Some(sender) = disc_tx_slot.take()
            {
                let _ = sender.send(event.device.id);
            }
        })
        .await;

        assert_eq!(delivered_kinds, vec!["connected".to_owned(), "disconnected".to_owned()]);
        let resolved_id = listener_task
            .expect("connect listener spawned async work")
            .await
            .expect("connect listener async work completed once disconnect arrived");
        assert_eq!(resolved_id, "dev-1");
    }

    #[test]
    fn busy_and_unsupported_errors_map_to_stable_js_error_codes() {
        let busy: JsError = UsbError::Busy("interface busy".to_owned()).into();
        assert_eq!(busy.code(), Some("EBUSY"));

        let unsupported: JsError = UsbError::Unsupported("not supported".to_owned()).into();
        assert_eq!(unsupported.code(), Some(codes::UNAVAILABLE));
    }
}

#[cfg(all(
    test,
    any(
        target_os = "linux",
        target_os = "android",
        target_os = "windows",
        target_os = "macos"
    )
))]
mod native_tests {
    use super::tests::closed_usb_device;
    use super::*;

    #[tokio::test]
    async fn control_out_rejects_payload_exceeding_u16_max_without_panicking() {
        let setup = UsbControlRequest::new(UsbControlType::Vendor, UsbRecipient::Device, 0x01, 0, 0);

        let too_large = UsbDevice::control_out(
            Instance::new(closed_usb_device()),
            setup.clone(),
            vec![0u8; usize::from(u16::MAX) + 1],
        )
        .await
        .expect_err("65536-byte controlOut must fail length validation");
        assert_eq!(too_large.code(), Some("EINVAL"));

        let max_valid = UsbDevice::control_out(
            Instance::new(closed_usb_device()),
            setup.clone(),
            vec![0u8; usize::from(u16::MAX)],
        )
        .await
        .expect_err("closed device fails only after passing length validation");
        assert_eq!(max_valid.code(), Some("ERR_USB_CLOSED"));

        let zero_len = UsbDevice::control_out(Instance::new(closed_usb_device()), setup, Vec::new())
            .await
            .expect_err("zero-length controlOut passes length validation and fails on closed state");
        assert_eq!(zero_len.code(), Some("ERR_USB_CLOSED"));
    }

    #[tokio::test]
    async fn bulk_and_interrupt_in_reject_zero_and_oversized_lengths_before_allocation() {
        for bad_len in [0u32, 0x8000_0000, 0xffff_ffc0] {
            let bulk_err = UsbDevice::bulk_in(Instance::new(closed_usb_device()), 0x81, bad_len)
                .await
                .expect_err("invalid bulkIn length must be rejected");
            assert_eq!(bulk_err.code(), Some("EINVAL"));

            let intr_err = UsbDevice::interrupt_in(Instance::new(closed_usb_device()), 0x81, bad_len)
                .await
                .expect_err("invalid interruptIn length must be rejected");
            assert_eq!(intr_err.code(), Some("EINVAL"));
        }

        // Valid length passes range check and hits closed device state.
        let valid_len_err = UsbDevice::bulk_in(Instance::new(closed_usb_device()), 0x81, 64)
            .await
            .expect_err("closed device fails after passing length range validation");
        assert_eq!(valid_len_err.code(), Some("ERR_USB_CLOSED"));
    }

    #[test]
    fn in_transfer_alignment_rejects_zero_max_packet_size_and_misaligned_lengths() {
        let zero_mps = validate_in_transfer_alignment("bulkIn", 64, 0)
            .expect_err("wMaxPacketSize == 0 must be rejected before nusb::Endpoint::submit");
        assert!(matches!(zero_mps, UsbError::InvalidInput(_)));
        assert_eq!(JsError::from(zero_mps).code(), Some("EINVAL"));

        let misaligned =
            validate_in_transfer_alignment("bulkIn", 65, 64).expect_err("misaligned length must be rejected");
        assert!(matches!(misaligned, UsbError::Range(_)));
        assert_eq!(JsError::from(misaligned).code(), Some("EINVAL"));

        for mps in [8usize, 64, 512, 1024] {
            validate_in_transfer_alignment("bulkIn", mps, mps).expect("exact multiple must pass");
            validate_in_transfer_alignment("interruptIn", mps * 2, mps).expect("2x multiple must pass");
        }
    }

    #[test]
    fn endpoint_match_returns_invalid_input_on_direction_or_transfer_type_mismatch() {
        let dir_mismatch = validate_endpoint_match(
            0x02,
            Direction::Out,
            TransferType::Bulk,
            Direction::In,
            TransferType::Bulk,
        )
        .expect_err("direction mismatch must fail");
        assert!(matches!(dir_mismatch, UsbError::InvalidInput(_)));
        assert_eq!(JsError::from(dir_mismatch).code(), Some("EINVAL"));

        let type_mismatch = validate_endpoint_match(
            0x81,
            Direction::In,
            TransferType::Interrupt,
            Direction::In,
            TransferType::Bulk,
        )
        .expect_err("transfer type mismatch must fail");
        assert!(matches!(type_mismatch, UsbError::InvalidInput(_)));
        assert_eq!(JsError::from(type_mismatch).code(), Some("EINVAL"));

        validate_endpoint_match(0x81, Direction::In, TransferType::Bulk, Direction::In, TransferType::Bulk)
            .expect("matching direction and transfer type succeeds");
    }

    #[test]
    fn linux_control_target_classification_matches_usbfs_check_ctrlrecip() {
        let no_printer = |_, _| false;
        let printer_iface_1_alt_0 = |iface, alt| iface == 1 && alt == 0;

        // 1. Vendor requests are always exempt (e.g. MS OS 1.0 Extended Properties with wIndex = 5).
        assert_eq!(
            linux_control_requires_interface_claim(
                Direction::In,
                UsbControlType::Vendor,
                UsbRecipient::Interface,
                0x20,
                5,
                no_printer,
            ),
            None
        );
        assert_eq!(
            linux_control_requires_interface_claim(
                Direction::Out,
                UsbControlType::Vendor,
                UsbRecipient::Endpoint,
                0x20,
                0x81,
                no_printer,
            ),
            None
        );

        // 2. Printer GET_DEVICE_ID (bmRequestType = 0xa1, bRequest = 0) targeting active printer
        //    interface (high byte of wIndex) and alternate setting (low byte) is exempt.
        assert_eq!(
            linux_control_requires_interface_claim(
                Direction::In,
                UsbControlType::Class,
                UsbRecipient::Interface,
                0x00,
                0x0100,
                printer_iface_1_alt_0,
            ),
            None
        );
        // Same request on non-printer interface or OUT direction is NOT exempt.
        assert_eq!(
            linux_control_requires_interface_claim(
                Direction::In,
                UsbControlType::Class,
                UsbRecipient::Interface,
                0x00,
                0x0200,
                printer_iface_1_alt_0,
            ),
            Some(LinuxControlTarget::Interface(0))
        );
        assert_eq!(
            linux_control_requires_interface_claim(
                Direction::Out,
                UsbControlType::Class,
                UsbRecipient::Interface,
                0x00,
                0x0100,
                printer_iface_1_alt_0,
            ),
            Some(LinuxControlTarget::Interface(0))
        );

        // 3. Standard GET_STATUS (0x00) on Interface or non-zero Endpoint is NOT exempt in devio.c.
        assert_eq!(
            linux_control_requires_interface_claim(
                Direction::In,
                UsbControlType::Standard,
                UsbRecipient::Interface,
                0x00,
                0,
                no_printer,
            ),
            Some(LinuxControlTarget::Interface(0))
        );
        assert_eq!(
            linux_control_requires_interface_claim(
                Direction::In,
                UsbControlType::Standard,
                UsbRecipient::Endpoint,
                0x00,
                0x81,
                no_printer,
            ),
            Some(LinuxControlTarget::Endpoint(0x81))
        );

        // 4. Standard GET_INTERFACE (0x0a) and Class Interface requests require interface claim.
        assert_eq!(
            linux_control_requires_interface_claim(
                Direction::In,
                UsbControlType::Standard,
                UsbRecipient::Interface,
                0x0a,
                0x0102,
                no_printer,
            ),
            Some(LinuxControlTarget::Interface(2))
        );
        assert_eq!(
            linux_control_requires_interface_claim(
                Direction::Out,
                UsbControlType::Class,
                UsbRecipient::Interface,
                0x01,
                0,
                no_printer,
            ),
            Some(LinuxControlTarget::Interface(0))
        );

        // 5. Device recipient and EP0 (0x00 / 0x80) remain exempt.
        assert_eq!(
            linux_control_requires_interface_claim(
                Direction::In,
                UsbControlType::Standard,
                UsbRecipient::Endpoint,
                0x00,
                0x00,
                no_printer,
            ),
            None
        );
        assert_eq!(
            linux_control_requires_interface_claim(
                Direction::In,
                UsbControlType::Standard,
                UsbRecipient::Endpoint,
                0x00,
                0x80,
                no_printer,
            ),
            None
        );
        assert_eq!(
            linux_control_requires_interface_claim(
                Direction::In,
                UsbControlType::Standard,
                UsbRecipient::Device,
                0x06,
                0,
                no_printer,
            ),
            None
        );
    }

    #[tokio::test]
    async fn cancellable_claim_op_drops_late_resource_before_releasing_claim_guard() {
        struct DropRecorder {
            log: Arc<Mutex<Vec<&'static str>>>,
            label: &'static str,
        }

        impl Drop for DropRecorder {
            fn drop(&mut self) {
                self.log.lock().expect("log lock").push(self.label);
            }
        }

        let log: Arc<Mutex<Vec<&'static str>>> = Arc::new(Mutex::new(Vec::new()));
        let (started_tx, started_rx) = std::sync::mpsc::channel::<()>();
        let (gate_tx, gate_rx) = std::sync::mpsc::channel::<()>();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        let state: Arc<Mutex<Option<OpenUsbState>>> = Arc::new(Mutex::new(None));
        let claim_guard = ClaimGuard::new(state, 0);
        let (_closed_tx, mut closed_rx) = watch::channel(false);

        let log_for_op = log.clone();
        let runtime = tokio::runtime::Handle::current();
        let fut = run_cancellable_claim_op(
            &runtime,
            move || {
                let _ = started_tx.send(());
                let _ = gate_rx.recv();
                Ok((
                    DropRecorder {
                        log: log_for_op,
                        label: "late_resource_dropped",
                    },
                    done_tx,
                ))
            },
            claim_guard,
            &mut closed_rx,
            "closed",
        );

        // Poll once so the blocking claim task starts, then drop the caller Future to cancel.
        let mut fut = Box::pin(fut);
        let cancelled = tokio::time::timeout(Duration::from_millis(20), &mut fut).await;
        assert!(cancelled.is_err(), "op must still be pending before gate opens");
        started_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("blocking claim task started");
        drop(fut);

        // While the blocking claim op is still blocked, the late resource has not been dropped yet.
        assert!(log.lock().expect("log lock").is_empty());

        // Release the blocking op; since caller cancelled, the blocking thread itself drops the
        // late resource (and done_tx) BEFORE ClaimGuard finishes without needing async polling.
        let _ = gate_tx.send(());
        let _ = done_rx.recv_timeout(Duration::from_secs(2));
        assert_eq!(*log.lock().expect("log lock"), vec!["late_resource_dropped"]);
    }

    #[test]
    fn cancellable_claim_op_skips_queued_blocking_claim_after_close_or_cancel() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(1)
            .build()
            .expect("build runtime with single blocking thread");

        let state: Arc<Mutex<Option<OpenUsbState>>> = Arc::new(Mutex::new(None));

        // Case 1: Saturate the single blocking thread, queue a claim, close the device while the
        // claim is queued, stop polling the async runtime, then free the blocking thread.
        let (blocker_started_tx, blocker_started_rx) = std::sync::mpsc::channel::<()>();
        let (blocker_release_tx, blocker_release_rx) = std::sync::mpsc::channel::<()>();
        let blocker = rt.spawn_blocking(move || {
            let _ = blocker_started_tx.send(());
            let _ = blocker_release_rx.recv();
        });
        blocker_started_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("blocker occupies single blocking thread");

        let invoked_after_close = Arc::new(AtomicBool::new(false));
        let invoked_flag = invoked_after_close.clone();
        let (closed_tx, mut closed_rx) = watch::channel(false);
        let claim_guard = ClaimGuard::new(state.clone(), 0);
        let handle = rt.handle().clone();

        let close_result = rt.block_on(async {
            let mut fut = Box::pin(run_cancellable_claim_op(
                &handle,
                move || {
                    invoked_flag.store(true, Ordering::Release);
                    Ok(())
                },
                claim_guard,
                &mut closed_rx,
                "closed while queued",
            ));
            // Poll once so `spawn_blocking` queues the claim behind `blocker`.
            let waker = std::task::Waker::noop();
            let mut cx = std::task::Context::from_waker(waker);
            assert!(fut.as_mut().poll(&mut cx).is_pending());
            // Close the device BEFORE the blocking thread becomes free.
            let _ = closed_tx.send(true);
            fut.await
        });
        assert!(matches!(close_result, Err(UsbError::Closed(_))));

        // Release the blocking thread WITHOUT polling the async runtime further.
        let _ = blocker_release_tx.send(());
        rt.block_on(async {
            let _ = blocker.await;
            // Queue a sentinel blocking task to prove the earlier queued claim already ran & exited.
            rt.spawn_blocking(|| ())
                .await
                .expect("sentinel blocking task finishes");
        });
        assert!(
            !invoked_after_close.load(Ordering::Acquire),
            "queued blocking claim must NOT execute OS claim after close()"
        );

        // Case 2: Saturate the single blocking thread, queue a claim, drop caller Future, then release.
        let (blocker2_started_tx, blocker2_started_rx) = std::sync::mpsc::channel::<()>();
        let (blocker2_release_tx, blocker2_release_rx) = std::sync::mpsc::channel::<()>();
        let blocker2 = rt.spawn_blocking(move || {
            let _ = blocker2_started_tx.send(());
            let _ = blocker2_release_rx.recv();
        });
        blocker2_started_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("second blocker occupies single blocking thread");

        let invoked_after_cancel = Arc::new(AtomicBool::new(false));
        let invoked_cancel_flag = invoked_after_cancel.clone();
        let (_closed_tx2, mut closed_rx2) = watch::channel(false);
        let claim_guard2 = ClaimGuard::new(state, 1);

        {
            let mut fut = Box::pin(run_cancellable_claim_op(
                &handle,
                move || {
                    invoked_cancel_flag.store(true, Ordering::Release);
                    Ok(())
                },
                claim_guard2,
                &mut closed_rx2,
                "closed",
            ));
            let waker = std::task::Waker::noop();
            let mut cx = std::task::Context::from_waker(waker);
            assert!(fut.as_mut().poll(&mut cx).is_pending());
            // Drop `fut` (closing oneshot receiver) while queued behind `blocker2`.
        }

        let _ = blocker2_release_tx.send(());
        rt.block_on(async {
            let _ = blocker2.await;
            rt.spawn_blocking(|| ())
                .await
                .expect("sentinel blocking task finishes");
        });
        assert!(
            !invoked_after_cancel.load(Ordering::Acquire),
            "queued blocking claim must NOT execute OS claim after caller drops Future"
        );
    }

    #[test]
    fn cancelled_completion_preserves_succeeded_transfer_actual_len_and_maps_cancellation() {
        // Short bulkOut write: 16-byte buffer submitted, device accepted 8 bytes -> reports 8, not 16.
        let short_out = nusb::transfer::Completion {
            buffer: Buffer::from(vec![0x55u8; 16]),
            actual_len: 8,
            status: Ok(()),
        };
        let short_completed = completion_to_result(short_out).expect("short write with Ok status succeeds");
        assert_eq!(bulk_out_actual_len(&short_completed).unwrap(), 8);

        // Full bulkOut write: 16-byte buffer submitted, device accepted 16 bytes -> reports 16.
        let full_out = nusb::transfer::Completion {
            buffer: Buffer::from(vec![0x55u8; 16]),
            actual_len: 16,
            status: Ok(()),
        };
        let full_completed = completion_to_result(full_out).expect("full write with Ok status succeeds");
        assert_eq!(bulk_out_actual_len(&full_completed).unwrap(), 16);

        // Short write that already completed when close() raced preserves actual_len (8).
        let short_on_close = nusb::transfer::Completion {
            buffer: Buffer::from(vec![0xaa; 16]),
            actual_len: 8,
            status: Ok(()),
        };
        let preserved_on_close = resolve_cancelled_completion(
            short_on_close,
            UsbError::Closed("USB device closed while transfer was in flight".to_owned()),
        )
        .expect("already-completed transfer must not be overwritten with ERR_USB_CLOSED");
        assert_eq!(bulk_out_actual_len(&preserved_on_close).unwrap(), 8);

        let ok_completion_timeout = nusb::transfer::Completion {
            buffer: Buffer::from(vec![0x11, 0x22, 0x33]),
            actual_len: 3,
            status: Ok(()),
        };
        let preserved_on_timeout = resolve_cancelled_completion(
            ok_completion_timeout,
            UsbError::TimedOut("USB bulkIn transfer timed out".to_owned()),
        )
        .expect("already-completed transfer must not be overwritten with ETIMEDOUT");
        assert_eq!(&preserved_on_timeout.buffer[..], &[0x11, 0x22, 0x33]);

        let cancelled_close = nusb::transfer::Completion {
            buffer: Buffer::from(vec![0u8; 4]),
            actual_len: 0,
            status: Err(nusb::transfer::TransferError::Cancelled),
        };
        let err_close = resolve_cancelled_completion(
            cancelled_close,
            UsbError::Closed("USB device closed while transfer was in flight".to_owned()),
        )
        .expect_err("cancelled transfer on close maps to Closed");
        assert!(matches!(err_close, UsbError::Closed(_)));
        assert_eq!(JsError::from(err_close).code(), Some("ERR_USB_CLOSED"));

        let cancelled_timeout = nusb::transfer::Completion {
            buffer: Buffer::from(vec![0u8; 4]),
            actual_len: 0,
            status: Err(nusb::transfer::TransferError::Cancelled),
        };
        let err_timeout = resolve_cancelled_completion(
            cancelled_timeout,
            UsbError::TimedOut("USB bulkOut transfer timed out".to_owned()),
        )
        .expect_err("cancelled transfer on timeout maps to TimedOut");
        assert!(matches!(err_timeout, UsbError::TimedOut(_)));
        assert_eq!(JsError::from(err_timeout).code(), Some(nsh_core::element::codes::TIMED_OUT));

        let stalled = nusb::transfer::Completion {
            buffer: Buffer::from(vec![0u8; 4]),
            actual_len: 0,
            status: Err(nusb::transfer::TransferError::Stall),
        };
        let err_stall = resolve_cancelled_completion(
            stalled,
            UsbError::Closed("USB device closed while transfer was in flight".to_owned()),
        )
        .expect_err("hardware stall error is preserved");
        assert!(matches!(err_stall, UsbError::Transfer(nusb::transfer::TransferError::Stall)));
    }

    #[test]
    fn macos_optional_claimed_control_interface_tracks_claimed_targets_and_allows_unclaimed() {
        let mut claimed = BTreeMap::new();
        claimed.insert(1u8, vec![0x81u8, 0x02u8]);
        let mut claiming = BTreeSet::new();
        claiming.insert(2u8);
        let has_ep = |eps: &Vec<u8>, addr: u8| eps.contains(&addr);

        // Claimed target interface returns Some(iface) so macOS acquires a TransferLease.
        assert_eq!(
            resolve_optional_claimed_control_interface(
                &claimed,
                &claiming,
                UsbRecipient::Interface,
                1,
                has_ep
            )
            .unwrap(),
            Some(1)
        );
        // Interface currently changing state returns Busy.
        assert!(matches!(
            resolve_optional_claimed_control_interface(
                &claimed,
                &claiming,
                UsbRecipient::Interface,
                2,
                has_ep
            ),
            Err(UsbError::Busy(_))
        ));
        // Unclaimed interface remains allowed (None) for macOS device-level control transfers.
        assert_eq!(
            resolve_optional_claimed_control_interface(
                &claimed,
                &claiming,
                UsbRecipient::Interface,
                3,
                has_ep
            )
            .unwrap(),
            None
        );
        // Endpoint on claimed interface resolves to owning interface; EP0 and unclaimed endpoints return None.
        assert_eq!(
            resolve_optional_claimed_control_interface(
                &claimed,
                &claiming,
                UsbRecipient::Endpoint,
                0x0081,
                has_ep
            )
            .unwrap(),
            Some(1)
        );
        assert_eq!(
            resolve_optional_claimed_control_interface(
                &claimed,
                &claiming,
                UsbRecipient::Endpoint,
                0x0085,
                has_ep
            )
            .unwrap(),
            None
        );
        assert_eq!(
            resolve_optional_claimed_control_interface(
                &claimed,
                &claiming,
                UsbRecipient::Endpoint,
                0x0000,
                has_ep
            )
            .unwrap(),
            None
        );
        // Claimed interface undergoing SET_INTERFACE returns Busy for endpoint recipient too.
        claiming.insert(1u8);
        assert!(matches!(
            resolve_optional_claimed_control_interface(
                &claimed,
                &claiming,
                UsbRecipient::Endpoint,
                0x0081,
                has_ep
            ),
            Err(UsbError::Busy(_))
        ));
        // Device and Other recipients always pass through as None.
        assert_eq!(
            resolve_optional_claimed_control_interface(&claimed, &claiming, UsbRecipient::Device, 0, has_ep)
                .unwrap(),
            None
        );
        assert_eq!(
            resolve_optional_claimed_control_interface(&claimed, &claiming, UsbRecipient::Other, 0, has_ep)
                .unwrap(),
            None
        );
    }

    #[test]
    fn watch_borrow_guard_serializes_close_with_pre_submit_section() {
        let (closed_tx, closed_rx) = watch::channel(false);
        let close_finished = Arc::new(AtomicBool::new(false));
        let close_finished_bg = close_finished.clone();

        let guard = closed_rx.borrow();
        assert!(!*guard);

        let handle = std::thread::spawn(move || {
            let _ = closed_tx.send(true);
            close_finished_bg.store(true, Ordering::Release);
        });

        std::thread::sleep(Duration::from_millis(20));
        assert!(
            !close_finished.load(Ordering::Acquire),
            "closed_tx.send(true) must block while watch read guard is held across submission"
        );

        drop(guard);
        handle.join().expect("close thread joins cleanly");
        assert!(close_finished.load(Ordering::Acquire));
        assert!(*closed_rx.borrow());
    }

    #[test]
    fn build_out_buffer_handles_normal_and_oversized_capacity_vecs() {
        let (buf, len) = build_out_buffer(vec![1, 2, 3, 4]).expect("normal vec converts cleanly");
        assert_eq!(len, 4);
        assert_eq!(&buf[..], &[1, 2, 3, 4]);

        // On 64-bit targets with virtual overcommit, verify Vec with capacity > u32::MAX and len == 1
        // does not panic in nusb::transfer::Buffer::from.
        #[cfg(target_pointer_width = "64")]
        {
            let mut oversized: Vec<u8> = Vec::new();
            if oversized
                .try_reserve_exact(usize::try_from(u32::MAX).unwrap() + 1)
                .is_ok()
            {
                oversized.push(0x42);
                assert!(oversized.capacity() > usize::try_from(u32::MAX).unwrap());
                let (bounded, bounded_len) =
                    build_out_buffer(oversized).expect("oversized-capacity small payload must not panic");
                assert_eq!(bounded_len, 1);
                assert_eq!(&bounded[..], &[0x42]);
                assert!(bounded.capacity() <= usize::try_from(u32::MAX).unwrap());
            }
        }
    }

    #[test]
    fn stable_device_identity_distinguishes_reused_bus_address_and_verifies_descriptor() {
        let dev_a = StableDeviceIdentity {
            platform_key: "linux-1-2".to_owned(),
            bus_id: "1".to_owned(),
            port_chain: vec![1, 2],
            vendor_id: 0x1234,
            product_id: 0x5678,
            device_version: 0x0100,
            serial_number: Some("SN-A:1".to_owned()),
        };
        let dev_b_diff_vid = StableDeviceIdentity {
            vendor_id: 0x9999,
            ..dev_a.clone()
        };
        let dev_c_diff_port = StableDeviceIdentity {
            port_chain: vec![1, 3],
            ..dev_a.clone()
        };
        let dev_d_diff_serial = StableDeviceIdentity {
            serial_number: Some("SN-B:2".to_owned()),
            ..dev_a.clone()
        };

        assert_ne!(dev_a.format_id(), dev_b_diff_vid.format_id());
        assert_ne!(dev_a.format_id(), dev_c_diff_port.format_id());
        assert_ne!(dev_a.format_id(), dev_d_diff_serial.format_id());

        assert!(dev_a.matches_opened_descriptor(0x1234, 0x5678, 0x0100, true));
        assert!(!dev_a.matches_opened_descriptor(0x9999, 0x5678, 0x0100, true));
        assert!(!dev_a.matches_opened_descriptor(0x1234, 0x0001, 0x0100, true));
        assert!(!dev_a.matches_opened_descriptor(0x1234, 0x5678, 0x0200, true));
        assert!(!dev_a.matches_opened_descriptor(0x1234, 0x5678, 0x0100, false));
    }

    #[test]
    fn raw_os_io_error_codes_map_to_stable_js_error_codes() {
        #[cfg(target_os = "linux")]
        {
            let eacces: JsError = UsbError::Io(std::io::Error::from_raw_os_error(13)).into();
            assert_eq!(eacces.code(), Some("EACCES"));
            let ebusy: JsError = UsbError::Io(std::io::Error::from_raw_os_error(16)).into();
            assert_eq!(ebusy.code(), Some("EBUSY"));
        }
        #[cfg(target_os = "windows")]
        {
            // Win32 ERROR_ACCESS_DENIED (5) -> EACCES in nsh-core.
            let eacces: JsError = UsbError::Io(std::io::Error::from_raw_os_error(5)).into();
            assert_eq!(eacces.code(), Some("EACCES"));
        }
    }

    #[test]
    fn windows_bus_number_map_assigns_consistent_nonzero_numbers_for_controller_paths() {
        let mut map = WindowsBusNumberMap::default();
        let bus_a = "PCIROOT(0)#PCI(0201)#PCI(0000)#USBROOT(1)";
        let bus_b = "PCIROOT(0)#PCI(0202)#PCI(0000)#USBROOT(0)";

        let num_a = map.bus_number_for(bus_a);
        let num_b = map.bus_number_for(bus_b);
        assert!(num_a > 0);
        assert!(num_b > 0);
        assert_ne!(num_a, num_b);
        assert_eq!(map.bus_number_for(bus_a), num_a);
        assert_eq!(map.bus_number_for(bus_b), num_b);
        assert_eq!(map.bus_number_for(""), 0);
    }

    #[test]
    fn windows_control_interface_selection_respects_recipient_exact_endpoint_and_index() {
        let empty: BTreeMap<u8, Vec<u8>> = BTreeMap::new();
        let has_ep = |eps: &Vec<u8>, addr: u8| eps.contains(&addr);
        assert!(matches!(
            select_control_interface_number(&empty, UsbRecipient::Device, 0, has_ep),
            Err(UsbError::NotFound(_))
        ));
        assert!(matches!(
            select_control_interface_number(&empty, UsbRecipient::Interface, 0, has_ep),
            Err(UsbError::NotFound(_))
        ));
        assert!(matches!(
            select_control_interface_number(&empty, UsbRecipient::Endpoint, 0x83, has_ep),
            Err(UsbError::NotFound(_))
        ));

        let mut claimed = BTreeMap::new();
        claimed.insert(1, vec![0x81, 0x02]);
        claimed.insert(3, vec![0x83, 0x04]);

        assert_eq!(
            select_control_interface_number(&claimed, UsbRecipient::Device, 0, has_ep).unwrap(),
            1
        );
        assert_eq!(
            select_control_interface_number(&claimed, UsbRecipient::Interface, 0x0203, has_ep).unwrap(),
            3
        );
        assert!(matches!(
            select_control_interface_number(&claimed, UsbRecipient::Interface, 0x0002, has_ep),
            Err(UsbError::NotFound(_))
        ));
        // Endpoint recipient MUST select the interface owning exact endpoint 0x83 (interface 3, not 1).
        assert_eq!(
            select_control_interface_number(&claimed, UsbRecipient::Endpoint, 0x0083, has_ep).unwrap(),
            3
        );
        // Opposite-direction endpoint addresses (0x01 when only 0x81 exists, 0x84 when only 0x04 exists)
        // MUST NOT fall back to the opposite-direction owner on Windows.
        assert!(matches!(
            select_control_interface_number(&claimed, UsbRecipient::Endpoint, 0x0001, has_ep),
            Err(UsbError::NotFound(_))
        ));
        assert!(matches!(
            select_control_interface_number(&claimed, UsbRecipient::Endpoint, 0x0084, has_ep),
            Err(UsbError::NotFound(_))
        ));
        // EP0 (0x00 / 0x80) falls back to first claimed interface.
        assert_eq!(
            select_control_interface_number(&claimed, UsbRecipient::Endpoint, 0x0000, has_ep).unwrap(),
            1
        );
        assert_eq!(
            select_control_interface_number(&claimed, UsbRecipient::Endpoint, 0x0080, has_ep).unwrap(),
            1
        );
        // Endpoint not belonging to any claimed interface returns NotFound.
        assert!(matches!(
            select_control_interface_number(&claimed, UsbRecipient::Endpoint, 0x0085, has_ep),
            Err(UsbError::NotFound(_))
        ));
    }

    #[test]
    fn standard_set_configuration_classifier_validates_payload_index_and_range() {
        let valid_cfg1 = UsbControlRequest::new(UsbControlType::Standard, UsbRecipient::Device, 9, 1, 0);
        assert_eq!(parse_standard_set_configuration(&valid_cfg1, 9, 0).unwrap(), Some(1));

        let unconfigure = UsbControlRequest::new(UsbControlType::Standard, UsbRecipient::Device, 9, 0, 0);
        assert_eq!(parse_standard_set_configuration(&unconfigure, 9, 0).unwrap(), Some(0));

        // Non-empty payload rejected with InvalidInput (EINVAL).
        let non_empty = parse_standard_set_configuration(&valid_cfg1, 9, 1)
            .expect_err("SET_CONFIGURATION with non-empty payload must fail");
        assert!(matches!(non_empty, UsbError::InvalidInput(_)));
        assert_eq!(JsError::from(non_empty).code(), Some("EINVAL"));

        // Non-zero index rejected with InvalidInput (EINVAL).
        let bad_index = UsbControlRequest::new(UsbControlType::Standard, UsbRecipient::Device, 9, 1, 1);
        let err_idx = parse_standard_set_configuration(&bad_index, 9, 0)
            .expect_err("SET_CONFIGURATION with non-zero index must fail");
        assert!(matches!(err_idx, UsbError::InvalidInput(_)));
        assert_eq!(JsError::from(err_idx).code(), Some("EINVAL"));

        // Out-of-range configuration value (> 255) rejected with Range (EINVAL).
        let bad_val = UsbControlRequest::new(UsbControlType::Standard, UsbRecipient::Device, 9, 256, 0);
        let err_val = parse_standard_set_configuration(&bad_val, 9, 0)
            .expect_err("SET_CONFIGURATION with value > 255 must fail");
        assert!(matches!(err_val, UsbError::Range(_)));
        assert_eq!(JsError::from(err_val).code(), Some("EINVAL"));

        // Non-SET_CONFIGURATION requests pass through as None.
        let vendor = UsbControlRequest::new(UsbControlType::Vendor, UsbRecipient::Device, 9, 1, 0);
        assert_eq!(parse_standard_set_configuration(&vendor, 9, 4).unwrap(), None);
        let iface = UsbControlRequest::new(UsbControlType::Standard, UsbRecipient::Interface, 9, 1, 0);
        assert_eq!(parse_standard_set_configuration(&iface, 9, 0).unwrap(), None);
    }

    #[test]
    fn standard_set_interface_classifier_validates_payload_and_operands() {
        let valid = UsbControlRequest::new(UsbControlType::Standard, UsbRecipient::Interface, 11, 1, 2);
        assert_eq!(parse_standard_set_interface(&valid, 11, 0).unwrap(), Some((2, 1)));

        // Non-empty payload for SET_INTERFACE is rejected with InvalidInput (EINVAL).
        let non_empty = parse_standard_set_interface(&valid, 11, 1)
            .expect_err("SET_INTERFACE with non-empty payload must fail");
        assert!(matches!(non_empty, UsbError::InvalidInput(_)));
        assert_eq!(JsError::from(non_empty).code(), Some("EINVAL"));

        // Non-SET_INTERFACE requests pass through as None.
        let get_iface = UsbControlRequest::new(UsbControlType::Standard, UsbRecipient::Interface, 10, 0, 1);
        assert_eq!(parse_standard_set_interface(&get_iface, 10, 0).unwrap(), None);
        let vendor = UsbControlRequest::new(UsbControlType::Vendor, UsbRecipient::Interface, 11, 1, 2);
        assert_eq!(parse_standard_set_interface(&vendor, 11, 4).unwrap(), None);
    }

    #[test]
    fn standard_clear_endpoint_halt_classifier_validates_endpoint_feature_and_payload() {
        let clear_in = UsbControlRequest::new(UsbControlType::Standard, UsbRecipient::Endpoint, 1, 0, 0x81);
        assert_eq!(parse_standard_clear_endpoint_halt(&clear_in, 1, 0).unwrap(), Some(0x81));

        let clear_out = UsbControlRequest::new(UsbControlType::Standard, UsbRecipient::Endpoint, 1, 0, 0x02);
        assert_eq!(parse_standard_clear_endpoint_halt(&clear_out, 1, 0).unwrap(), Some(0x02));

        // EP0 (0x00 and 0x80) is not routed through bulk/interrupt Endpoint::clear_halt.
        let ep0_out = UsbControlRequest::new(UsbControlType::Standard, UsbRecipient::Endpoint, 1, 0, 0x00);
        assert_eq!(parse_standard_clear_endpoint_halt(&ep0_out, 1, 0).unwrap(), None);
        let ep0_in = UsbControlRequest::new(UsbControlType::Standard, UsbRecipient::Endpoint, 1, 0, 0x80);
        assert_eq!(parse_standard_clear_endpoint_halt(&ep0_in, 1, 0).unwrap(), None);

        // Non-empty payload rejected with InvalidInput (EINVAL).
        let non_empty = parse_standard_clear_endpoint_halt(&clear_in, 1, 1)
            .expect_err("CLEAR_FEATURE(ENDPOINT_HALT) with non-empty payload must fail");
        assert!(matches!(non_empty, UsbError::InvalidInput(_)));
        assert_eq!(JsError::from(non_empty).code(), Some("EINVAL"));

        // Endpoint index > 255 rejected with Range (EINVAL).
        let bad_idx = UsbControlRequest::new(UsbControlType::Standard, UsbRecipient::Endpoint, 1, 0, 0x0181);
        let err_idx = parse_standard_clear_endpoint_halt(&bad_idx, 1, 0)
            .expect_err("CLEAR_FEATURE(ENDPOINT_HALT) with index > 255 must fail");
        assert!(matches!(err_idx, UsbError::Range(_)));
        assert_eq!(JsError::from(err_idx).code(), Some("EINVAL"));

        // Other features, types, or recipients pass through as None.
        let other_feature =
            UsbControlRequest::new(UsbControlType::Standard, UsbRecipient::Endpoint, 1, 1, 0x81);
        assert_eq!(parse_standard_clear_endpoint_halt(&other_feature, 1, 0).unwrap(), None);
        let set_feature =
            UsbControlRequest::new(UsbControlType::Standard, UsbRecipient::Endpoint, 3, 0, 0x81);
        assert_eq!(parse_standard_clear_endpoint_halt(&set_feature, 3, 0).unwrap(), None);
        let vendor = UsbControlRequest::new(UsbControlType::Vendor, UsbRecipient::Endpoint, 1, 0, 0x81);
        assert_eq!(parse_standard_clear_endpoint_halt(&vendor, 1, 4).unwrap(), None);
    }

    #[test]
    fn serial_verification_handles_linux_raw_utf16_surrogates_nul_and_disconnect_errors() {
        let make_string_desc = |units: &[u16]| -> Vec<u8> {
            let mut buf = Vec::with_capacity(2 + units.len() * 2);
            buf.push(u8::try_from(2 + units.len() * 2).unwrap());
            buf.push(0x03);
            for unit in units {
                buf.extend_from_slice(&unit.to_le_bytes());
            }
            buf
        };

        // Unpaired low surrogate `[0x0041, 0xDC00, 0x0042]` -> Linux kernel skips unpaired
        // surrogates (`fs/nls/nls_base.c:204-216`), yielding `"AB"`.
        assert_eq!(
            decode_linux_raw_string_descriptor(&make_string_desc(&[0x0041, 0xDC00, 0x0042])).as_deref(),
            Some("AB")
        );
        // Unpaired high surrogate `[0x0041, 0xD800, 0x0042]` -> `"AB"`.
        assert_eq!(
            decode_linux_raw_string_descriptor(&make_string_desc(&[0x0041, 0xD800, 0x0042])).as_deref(),
            Some("AB")
        );
        // Valid UTF-16 surrogate pair (`U+1F600` = `0xD83D, 0xDE00`) is preserved.
        assert_eq!(
            decode_linux_raw_string_descriptor(&make_string_desc(&[0x0041, 0xD83D, 0xDE00, 0x0042]))
                .as_deref(),
            Some("A\u{1F600}B")
        );
        // Literal U+FFFD (`0xFFFD`) is preserved (must NOT be stripped and must NOT match `"AB"`).
        assert_eq!(
            decode_linux_raw_string_descriptor(&make_string_desc(&[0x0041, 0xFFFD, 0x0042])).as_deref(),
            Some("A\u{FFFD}B")
        );
        assert_ne!(
            decode_linux_raw_string_descriptor(&make_string_desc(&[0x0041, 0xFFFD, 0x0042])).as_deref(),
            Some("AB")
        );
        // NUL termination stops decoding before trailing data, then trims whitespace.
        assert_eq!(
            decode_linux_raw_string_descriptor(&make_string_desc(&[
                0x0020, 0x0041, 0x0042, 0x0020, 0x0000, 0x0043
            ]))
            .as_deref(),
            Some("AB")
        );
        // Leading NUL yields empty string.
        assert_eq!(
            decode_linux_raw_string_descriptor(&make_string_desc(&[0x0000, 0x0041])).as_deref(),
            Some("")
        );
        // Changed serial does not match.
        assert_ne!(
            decode_linux_raw_string_descriptor(&make_string_desc(&[0x0041, 0x0042, 0x0044])).as_deref(),
            Some("ABC")
        );
        // Malformed string descriptors return None (preserving fallback compatibility).
        assert_eq!(decode_linux_raw_string_descriptor(&[0x04, 0x02, 0x41, 0x00]), None);
        assert_eq!(decode_linux_raw_string_descriptor(&[0x06, 0x03, 0x41, 0x00]), None);

        // Disconnected during string descriptor verification MUST fail with Closed (ERR_USB_CLOSED).
        let disconnected = check_descriptor_probe_error(nusb::GetDescriptorError::Transfer(
            nusb::transfer::TransferError::Disconnected,
        ))
        .expect_err("TransferError::Disconnected must fail open verification");
        assert!(matches!(disconnected, UsbError::Closed(_)));
        assert_eq!(JsError::from(disconnected).code(), Some("ERR_USB_CLOSED"));

        // Non-disconnect errors (e.g. Stall / InvalidDescriptor) keep fallback compatibility.
        check_descriptor_probe_error(nusb::GetDescriptorError::Transfer(
            nusb::transfer::TransferError::Stall,
        ))
        .expect("Stall during optional string verification keeps fallback");
        check_descriptor_probe_error(nusb::GetDescriptorError::InvalidDescriptor)
            .expect("InvalidDescriptor keeps fallback");
    }

    #[test]
    fn big_endian_linux_usbfs_device_descriptor_u16_normalization() {
        // On big-endian Linux, `devio.c` puts host-endian bytes (`[0x12, 0x34]`) into the device
        // descriptor, which `nusb` reads via `from_le_bytes` as `0x3412`. Swapping restores `0x1234`.
        assert_eq!(normalize_usbfs_device_u16_for_endian(0x3412, true), 0x1234);
        assert_eq!(normalize_usbfs_device_u16_for_endian(0x7856, true), 0x5678);
        assert_eq!(normalize_usbfs_device_u16_for_endian(0x0001, true), 0x0100);
        // SuperSpeed bcdUSB = 0x0310 arrives swapped as 0x1003; normalized >= 0x0300 -> 8 mA units.
        let bcd_usb = normalize_usbfs_device_u16_for_endian(0x1003, true);
        assert_eq!(bcd_usb, 0x0310);
        assert!(bcd_usb >= 0x0300);

        // On little-endian Linux and non-Linux hosts, values pass through unchanged.
        assert_eq!(normalize_usbfs_device_u16_for_endian(0x1234, false), 0x1234);
        assert_eq!(normalize_usbfs_device_u16_for_endian(0x5678, false), 0x5678);
        assert_eq!(normalize_usbfs_device_u16_for_endian(0x0100, false), 0x0100);
        assert_eq!(normalize_usbfs_device_u16_for_endian(0x0310, false), 0x0310);
    }

    #[test]
    fn config_and_claim_guards_unwind_cleanly_when_declared_before_state_lock() {
        let state: Arc<Mutex<Option<OpenUsbState>>> = Arc::new(Mutex::new(None));

        let config_panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _config_guard;
            {
                let _lock = state.lock().expect("lock state");
                _config_guard = ConfigGuard::new(state.clone());
                panic!("simulated submit failure under state lock");
            }
        }));
        assert!(config_panic.is_err());
        // If `ConfigGuard::drop` had run before `_lock` dropped, the thread would have deadlocked.
        // Because `_lock` unwound first, the mutex is unlocked (poisoned, not WouldBlock) and
        // `close()` / `clear_poison()` can acquire it immediately.
        assert!(matches!(state.try_lock(), Err(std::sync::TryLockError::Poisoned(_))));
        state.clear_poison();
        assert!(state.lock().is_ok());

        let claim_panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _claim_guard;
            {
                let _lock = state.lock().expect("lock state");
                _claim_guard = ClaimGuard::new(state.clone(), 0);
                panic!("simulated set_alt_setting failure under state lock");
            }
        }));
        assert!(claim_panic.is_err());
        assert!(matches!(state.try_lock(), Err(std::sync::TryLockError::Poisoned(_))));
        state.clear_poison();
        assert!(state.lock().is_ok());
    }

    #[test]
    fn async_usb_ops_fail_cleanly_outside_tokio_runtime_without_panicking() {
        fn poll_once_ready<T>(fut: impl Future<Output = T>) -> T {
            let mut pinned = Box::pin(fut);
            let waker = std::task::Waker::noop();
            let mut cx = std::task::Context::from_waker(waker);
            match pinned.as_mut().poll(&mut cx) {
                std::task::Poll::Ready(val) => val,
                std::task::Poll::Pending => panic!("expected immediate error outside Tokio runtime"),
            }
        }

        let set_cfg = UsbControlRequest::new(UsbControlType::Standard, UsbRecipient::Device, 9, 1, 0);
        let set_iface = UsbControlRequest::new(UsbControlType::Standard, UsbRecipient::Interface, 11, 1, 0);
        let vendor = UsbControlRequest::new(UsbControlType::Vendor, UsbRecipient::Device, 0x20, 0, 0);

        let err_claim = poll_once_ready(UsbDevice::claim_interface(Instance::new(closed_usb_device()), 0))
            .expect_err("claimInterface outside Tokio runtime must fail cleanly");
        assert_ne!(err_claim.code(), Some("ERR_USB_CLOSED"));

        let err_set_cfg =
            poll_once_ready(UsbDevice::control_out(Instance::new(closed_usb_device()), set_cfg, Vec::new()))
                .expect_err("SET_CONFIGURATION outside Tokio runtime must fail cleanly");
        assert_ne!(err_set_cfg.code(), Some("ERR_USB_CLOSED"));

        let err_set_iface = poll_once_ready(UsbDevice::control_out(
            Instance::new(closed_usb_device()),
            set_iface,
            Vec::new(),
        ))
        .expect_err("SET_INTERFACE outside Tokio runtime must fail cleanly");
        assert_ne!(err_set_iface.code(), Some("ERR_USB_CLOSED"));

        let err_ctrl_in =
            poll_once_ready(UsbDevice::control_in(Instance::new(closed_usb_device()), vendor.clone(), 8))
                .expect_err("controlIn outside Tokio runtime must fail cleanly");
        assert_ne!(err_ctrl_in.code(), Some("ERR_USB_CLOSED"));

        let err_ctrl_out =
            poll_once_ready(UsbDevice::control_out(Instance::new(closed_usb_device()), vendor, vec![1, 2]))
                .expect_err("controlOut outside Tokio runtime must fail cleanly");
        assert_ne!(err_ctrl_out.code(), Some("ERR_USB_CLOSED"));

        let err_bulk_in = poll_once_ready(UsbDevice::bulk_in(Instance::new(closed_usb_device()), 0x81, 64))
            .expect_err("bulkIn outside Tokio runtime must fail cleanly");
        assert_ne!(err_bulk_in.code(), Some("ERR_USB_CLOSED"));

        let err_bulk_out =
            poll_once_ready(UsbDevice::bulk_out(Instance::new(closed_usb_device()), 0x02, vec![1]))
                .expect_err("bulkOut outside Tokio runtime must fail cleanly");
        assert_ne!(err_bulk_out.code(), Some("ERR_USB_CLOSED"));

        let err_intr_in =
            poll_once_ready(UsbDevice::interrupt_in(Instance::new(closed_usb_device()), 0x83, 8))
                .expect_err("interruptIn outside Tokio runtime must fail cleanly");
        assert_ne!(err_intr_in.code(), Some("ERR_USB_CLOSED"));
    }

    #[test]
    fn endpoint_transfers_reject_tokio_runtime_without_time_driver_before_submit() {
        let rt_no_time = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("build current_thread runtime without time driver");

        rt_no_time.block_on(async {
            let timer_err = create_transfer_timer("bulkOut", DEFAULT_TRANSFER_TIMEOUT)
                .expect_err("time driver disabled must fail timer pre-check");
            assert!(matches!(timer_err, UsbError::Io(_)));
            assert_ne!(JsError::from(timer_err).code(), Some("ERR_USB_CLOSED"));

            let bulk_in_err = UsbDevice::bulk_in(Instance::new(closed_usb_device()), 0x81, 64)
                .await
                .expect_err("bulkIn without time driver must return runtime error, not ERR_USB_CLOSED");
            assert_ne!(bulk_in_err.code(), Some("ERR_USB_CLOSED"));

            let bulk_out_err = UsbDevice::bulk_out(Instance::new(closed_usb_device()), 0x02, vec![1, 2, 3])
                .await
                .expect_err("bulkOut without time driver must return runtime error, not ERR_USB_CLOSED");
            assert_ne!(bulk_out_err.code(), Some("ERR_USB_CLOSED"));

            let intr_in_err = UsbDevice::interrupt_in(Instance::new(closed_usb_device()), 0x83, 8)
                .await
                .expect_err("interruptIn without time driver must return runtime error, not ERR_USB_CLOSED");
            assert_ne!(intr_in_err.code(), Some("ERR_USB_CLOSED"));
        });

        let rt_with_time = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("build current_thread runtime with time driver");

        rt_with_time.block_on(async {
            let (_handle, timer) = create_transfer_timer("bulkOut", Duration::from_millis(25))
                .expect("time driver enabled passes timer pre-check");
            assert!(
                !is_timer_expired(&timer),
                "fresh transfer timer must not be expired before deadline"
            );
            // Stall scheduling past the timer deadline to verify pre-submit expiration detection.
            std::thread::sleep(Duration::from_millis(35));
            assert!(
                is_timer_expired(&timer),
                "stalled transfer timer past deadline must be detected before ep.submit"
            );
        });
    }

    #[tokio::test]
    async fn background_task_panic_maps_to_io_error_not_usb_closed() {
        let runtime = tokio::runtime::Handle::current();

        let ctrl_err = run_managed_control_op::<(), _>(&runtime, async move {
            panic!("simulated control background panic");
        })
        .await
        .expect_err("panicking control task must return error");
        assert!(matches!(ctrl_err, UsbError::Io(_)));
        assert_ne!(JsError::from(ctrl_err).code(), Some("ERR_USB_CLOSED"));

        let state: Arc<Mutex<Option<OpenUsbState>>> = Arc::new(Mutex::new(None));
        let claim_guard = ClaimGuard::new(state, 0);
        let (_closed_tx, mut closed_rx) = watch::channel(false);
        let Err(claim_err) = run_cancellable_claim_op::<(), _>(
            &runtime,
            move || {
                panic!("simulated claim background panic");
            },
            claim_guard,
            &mut closed_rx,
            "closed",
        )
        .await
        else {
            panic!("panicking claim task must return error");
        };
        assert!(matches!(claim_err, UsbError::Io(_)));
        assert_ne!(JsError::from(claim_err).code(), Some("ERR_USB_CLOSED"));
    }

    #[test]
    fn linux_hotplug_state_excludes_root_hubs_and_suppresses_their_disconnects() {
        use std::ffi::OsStr;

        // Verify exact sysfs filename classification matching `nusb::list_devices()`.
        assert!(!is_linux_enumerable_sysfs_name(OsStr::new("")));
        assert!(!is_linux_enumerable_sysfs_name(OsStr::new("usb1")));
        assert!(!is_linux_enumerable_sysfs_name(OsStr::new("usb12")));
        assert!(!is_linux_enumerable_sysfs_name(OsStr::new("1-6:1.0")));
        assert!(is_linux_enumerable_sysfs_name(OsStr::new("1-6")));
        assert!(is_linux_enumerable_sysfs_name(OsStr::new("1-6.4.2")));
        assert!(is_linux_enumerable_sysfs_name(OsStr::new("2-1.1.3")));

        let sample_info = |id: &str| UsbDeviceInfo {
            id: id.to_owned(),
            bus_number: 2,
            device_address: 3,
            vendor_id: 0x1234,
            product_id: 0x5678,
            device_class: 0,
            device_subclass: 0,
            device_protocol: 0,
            manufacturer: None,
            product: None,
            serial_number: None,
            speed: Some("high".to_owned()),
        };

        // Simulate pre-watch root hub snapshot `{100, 101}` merged with post-watch snapshot
        // `{100, 102}`: root hub 101 was removed in the window between `watch_devices()` and the
        // post-watch scan, while root hub 102 appeared in that window.
        let mut ignored: HashSet<u32> = [100, 101].into_iter().collect();
        let post_watch_root_hubs: HashSet<u32> = [100, 102].into_iter().collect();
        ignored.extend(post_watch_root_hubs);
        let mut tracker = HotplugState::new(HashMap::new(), ignored);

        // Pre-existing root hub removed during watch init (101), still-present root hub (100),
        // post-watch root hub (102), and never-seen unknown device (999) MUST all be ignored.
        assert!(tracker.on_disconnected(101).is_none());
        assert!(tracker.on_disconnected(100).is_none());
        assert!(tracker.on_disconnected(102).is_none());
        assert!(tracker.on_disconnected(999).is_none());

        // Newly connected root hub (`usb2`, id=200) MUST be excluded and never added to `seen`.
        assert!(
            tracker
                .on_connected(200, false, || panic!("root hub must not be converted"))
                .is_none()
        );
        // Subsequent disconnect of that root hub MUST also be suppressed.
        assert!(tracker.on_disconnected(200).is_none());

        // Ordinary USB device (`2-1`, id=300) emits connected and matching disconnected events.
        let conn = tracker
            .on_connected(300, true, || sample_info("linux-2-3:vid=1234:pid=5678"))
            .expect("normal device must emit connected event");
        assert_eq!(conn.kind, "connected");
        assert_eq!(conn.device.id, "linux-2-3:vid=1234:pid=5678");

        let disc = tracker
            .on_disconnected(300)
            .expect("normal device must emit disconnected event");
        assert_eq!(disc.kind, "disconnected");
        assert_eq!(disc.device.id, "linux-2-3:vid=1234:pid=5678");

        // Duplicate disconnect for an already-removed device is ignored (never synthesizes fallback).
        assert!(tracker.on_disconnected(300).is_none());

        // Reusing a previously-ignored root hub ID for an enumerable device clears `ignored`.
        let reused_conn = tracker
            .on_connected(101, true, || sample_info("linux-1-2:vid=abcd:pid=0001"))
            .expect("reused ID for enumerable device must emit connected event");
        assert_eq!(reused_conn.kind, "connected");
        let reused_disc = tracker
            .on_disconnected(101)
            .expect("reused ID for enumerable device must emit disconnected event");
        assert_eq!(reused_disc.device.id, "linux-1-2:vid=abcd:pid=0001");
    }

    #[test]
    fn windows_serial_lang_id_uses_fixed_en_us_while_other_platforms_use_device_language() {
        // Windows always uses LANGID 0x0409 to match `nusb` WinUSB enumeration even when
        // the device lists Japanese (0x0411) first.
        assert_eq!(select_serial_lang_id(true, Some(0x0411)), 0x0409);
        assert_eq!(select_serial_lang_id(true, Some(0x0409)), 0x0409);
        assert_eq!(select_serial_lang_id(true, None), 0x0409);

        // Non-Windows platforms prefer the device's first supported language, falling back to 0x0409.
        assert_eq!(select_serial_lang_id(false, Some(0x0411)), 0x0411);
        assert_eq!(select_serial_lang_id(false, Some(0x0409)), 0x0409);
        assert_eq!(select_serial_lang_id(false, None), 0x0409);
    }

    #[test]
    fn hotplug_initial_seen_merge_preserves_window_disconnected_devices_and_handles_id_reuse() {
        let make_dev = |id: &str, vid: u16, pid: u16| UsbDeviceInfo {
            id: id.to_owned(),
            bus_number: 1,
            device_address: 5,
            vendor_id: vid,
            product_id: pid,
            device_class: 0,
            device_subclass: 0,
            device_protocol: 0,
            manufacturer: None,
            product: None,
            serial_number: None,
            speed: Some("high".to_owned()),
        };

        // Pre-watch snapshot has Device A (id=10) and Device C (id=30).
        let mut pre_watch = HashMap::new();
        pre_watch.insert(10u32, make_dev("dev-a-vid1111", 0x1111, 0x2222));
        pre_watch.insert(30u32, make_dev("dev-c-vid5555", 0x5555, 0x0001));

        // Post-watch snapshot:
        // - Device A (id=10) disconnected in the window between `watch_devices()` and post-watch scan.
        // - Device B (id=20) appeared just before `watch_devices()`.
        // - Device C (id=30) disconnected and Device D reused id=30 before post-watch scan.
        let mut post_watch = HashMap::new();
        post_watch.insert(20u32, make_dev("dev-b-vid3333", 0x3333, 0x4444));
        post_watch.insert(30u32, make_dev("dev-d-vid6666", 0x6666, 0x0002));

        merge_initial_seen_devices(&mut pre_watch, post_watch);
        let mut tracker = HotplugState::new(pre_watch, HashSet::new());

        // Queued disconnect for Device A MUST preserve original ID, VID, PID.
        let disc_a = tracker
            .on_disconnected(10)
            .expect("device A disconnect must be emitted");
        assert_eq!(disc_a.device.id, "dev-a-vid1111");
        assert_eq!(disc_a.device.vendor_id, 0x1111);
        assert_eq!(disc_a.device.product_id, 0x2222);

        // Device B discovered in post-watch scan retains full identity on later disconnect.
        let disc_b = tracker
            .on_disconnected(20)
            .expect("device B disconnect must be emitted");
        assert_eq!(disc_b.device.id, "dev-b-vid3333");
        assert_eq!(disc_b.device.vendor_id, 0x3333);

        // Reused ID 30: queued disconnect for C resolves to C, then queued connect updates to D,
        // and subsequent disconnect resolves to D.
        let disc_c = tracker
            .on_disconnected(30)
            .expect("device C disconnect must resolve to pre-watch identity");
        assert_eq!(disc_c.device.id, "dev-c-vid5555");
        assert_eq!(disc_c.device.vendor_id, 0x5555);

        let conn_d = tracker
            .on_connected(30, true, || make_dev("dev-d-vid6666", 0x6666, 0x0002))
            .expect("device D connect must update seen");
        assert_eq!(conn_d.device.id, "dev-d-vid6666");

        let disc_d = tracker
            .on_disconnected(30)
            .expect("device D disconnect must resolve to updated identity");
        assert_eq!(disc_d.device.id, "dev-d-vid6666");
        assert_eq!(disc_d.device.vendor_id, 0x6666);

        // Unknown device disconnect (e.g. connect probe dropped after sysfs vanished) MUST be ignored.
        assert!(tracker.on_disconnected(404).is_none());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn single_threaded_cancel_before_spawn_marks_oneshot_closed_before_submit() {
        let submitted = Arc::new(AtomicBool::new(false));
        let submitted_in_task = submitted.clone();
        let (result_tx, result_rx) = oneshot::channel::<Result<(), UsbError>>();

        let handle = tokio::spawn(async move {
            if result_tx.is_closed() {
                return;
            }
            submitted_in_task.store(true, Ordering::Release);
            let _ = result_tx.send(Ok(()));
        });

        // Drop the caller receiver before yielding on the single-threaded runtime.
        drop(result_rx);
        handle.await.expect("spawned task exits cleanly");
        assert!(
            !submitted.load(Ordering::Acquire),
            "cancelled transfer must not submit once result_tx.is_closed() is true"
        );
    }

    #[test]
    fn blocking_control_op_skips_queued_execution_after_close_or_cancel_and_releases_guard() {
        struct GuardDropFlag(Arc<AtomicBool>);
        impl Drop for GuardDropFlag {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Release);
            }
        }

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(1)
            .build()
            .expect("build runtime with single blocking thread");
        let handle = rt.handle().clone();

        // Case 1: Saturate single blocking thread, queue control op, close device, then release blocker.
        let (blocker_started_tx, blocker_started_rx) = std::sync::mpsc::channel::<()>();
        let (blocker_release_tx, blocker_release_rx) = std::sync::mpsc::channel::<()>();
        let blocker = rt.spawn_blocking(move || {
            let _ = blocker_started_tx.send(());
            let _ = blocker_release_rx.recv();
        });
        blocker_started_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("blocker occupies single blocking thread");

        let executed_after_close = Arc::new(AtomicBool::new(false));
        let executed_flag = executed_after_close.clone();
        let guard_dropped = Arc::new(AtomicBool::new(false));
        let (closed_tx, closed_rx) = watch::channel(false);

        let err = rt.block_on(async {
            let mut fut = Box::pin(run_blocking_control_op(
                &handle,
                &closed_rx,
                GuardDropFlag(guard_dropped.clone()),
                "USB device closed before SET_CONFIGURATION",
                move |_guard| {
                    executed_flag.store(true, Ordering::Release);
                    Ok(())
                },
            ));
            let waker = std::task::Waker::noop();
            let mut cx = std::task::Context::from_waker(waker);
            assert!(fut.as_mut().poll(&mut cx).is_pending());

            // Close the device before releasing the blocking thread.
            let _ = closed_tx.send(true);
            let _ = blocker_release_tx.send(());
            let res = fut.await;
            let _ = blocker.await;
            res
        });
        let err = err.expect_err("queued blocking control op after close must fail");
        assert!(matches!(err, UsbError::Closed(_)));
        assert_eq!(JsError::from(err).code(), Some("ERR_USB_CLOSED"));
        assert!(
            !executed_after_close.load(Ordering::Acquire),
            "queued blocking control op must NOT execute after close()"
        );
        assert!(
            guard_dropped.load(Ordering::Acquire),
            "operation guard must be dropped before returning"
        );

        // Case 2: Saturate single blocking thread, queue control op, drop caller Future, then release.
        let (blocker2_started_tx, blocker2_started_rx) = std::sync::mpsc::channel::<()>();
        let (blocker2_release_tx, blocker2_release_rx) = std::sync::mpsc::channel::<()>();
        let blocker2 = rt.spawn_blocking(move || {
            let _ = blocker2_started_tx.send(());
            let _ = blocker2_release_rx.recv();
        });
        blocker2_started_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("second blocker occupies single blocking thread");

        let executed_after_cancel = Arc::new(AtomicBool::new(false));
        let executed_cancel_flag = executed_after_cancel.clone();
        let guard2_dropped = Arc::new(AtomicBool::new(false));
        let (_closed_tx2, closed_rx2) = watch::channel(false);

        {
            let mut fut = Box::pin(run_blocking_control_op(
                &handle,
                &closed_rx2,
                GuardDropFlag(guard2_dropped.clone()),
                "USB device closed before SET_INTERFACE",
                move |_guard| {
                    executed_cancel_flag.store(true, Ordering::Release);
                    Ok(())
                },
            ));
            let waker = std::task::Waker::noop();
            let mut cx = std::task::Context::from_waker(waker);
            assert!(fut.as_mut().poll(&mut cx).is_pending());
        }
        let _ = blocker2_release_tx.send(());
        rt.block_on(async {
            let _ = blocker2.await;
            rt.spawn_blocking(|| ())
                .await
                .expect("sentinel blocking task finishes");
        });
        assert!(
            !executed_after_cancel.load(Ordering::Acquire),
            "queued blocking control op must NOT execute after caller cancels"
        );
        assert!(
            guard2_dropped.load(Ordering::Acquire),
            "operation guard must drop on cancellation"
        );

        // Case 3: Open device executes op while holding guard and drops guard before returning Ok.
        let guard3_dropped = Arc::new(AtomicBool::new(false));
        let guard3_dropped_check = guard3_dropped.clone();
        let (_closed_tx3, closed_rx3) = watch::channel(false);
        let ok = rt.block_on(run_blocking_control_op(
            &handle,
            &closed_rx3,
            GuardDropFlag(guard3_dropped.clone()),
            "closed",
            move |_guard| {
                assert!(
                    !guard3_dropped_check.load(Ordering::Acquire),
                    "guard must stay alive throughout blocking control op"
                );
                Ok(42u32)
            },
        ));
        assert_eq!(ok.expect("open device executes blocking control op"), 42);
        assert!(
            guard3_dropped.load(Ordering::Acquire),
            "guard must drop before blocking control op returns"
        );
    }

    #[test]
    fn close_does_not_block_while_blocking_control_or_claim_op_waits_on_slow_device() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("build runtime");
        let handle = rt.handle().clone();

        // 1. Slow `run_blocking_control_op` (e.g. SET_INTERFACE waiting on hardware):
        // synchronous `closed_tx.send(true)` MUST complete immediately without waiting for `.wait()`.
        let (started_tx, started_rx) = std::sync::mpsc::channel::<()>();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let (closed_tx, closed_rx) = watch::channel(false);

        let guard_dropped = Arc::new(AtomicBool::new(false));
        struct DropFlag(Arc<AtomicBool>);
        impl Drop for DropFlag {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Release);
            }
        }

        rt.block_on(async {
            let mut fut = Box::pin(run_blocking_control_op(
                &handle,
                &closed_rx,
                DropFlag(guard_dropped.clone()),
                "closed",
                move |_guard| {
                    let _ = started_tx.send(());
                    let _ = release_rx.recv();
                    Ok(())
                },
            ));
            let waker = std::task::Waker::noop();
            let mut cx = std::task::Context::from_waker(waker);
            assert!(fut.as_mut().poll(&mut cx).is_pending());

            started_rx
                .recv_timeout(Duration::from_secs(1))
                .expect("blocking control op entered slow syscall section");

            let t0 = std::time::Instant::now();
            closed_tx
                .send(true)
                .expect("close notification succeeds while blocking control op is in flight");
            assert!(
                t0.elapsed() < Duration::from_millis(100),
                "close() must not block on an in-flight slow control syscall"
            );
            assert!(
                !guard_dropped.load(Ordering::Acquire),
                "in-flight control op must keep holding its guard until syscall finishes"
            );

            let _ = release_tx.send(());
            fut.await.expect("already-started control op completes cleanly");
            assert!(guard_dropped.load(Ordering::Acquire));
        });

        // 2. Slow `run_cancellable_claim_op`: synchronous `closed_tx.send(true)` MUST complete immediately.
        let (claim_started_tx, claim_started_rx) = std::sync::mpsc::channel::<()>();
        let (claim_release_tx, claim_release_rx) = std::sync::mpsc::channel::<()>();
        let (claim_closed_tx, mut claim_closed_rx) = watch::channel(false);
        let state: Arc<Mutex<Option<OpenUsbState>>> = Arc::new(Mutex::new(None));
        let claim_guard = ClaimGuard::new(state, 0);

        rt.block_on(async {
            let mut fut = Box::pin(run_cancellable_claim_op(
                &handle,
                move || {
                    let _ = claim_started_tx.send(());
                    let _ = claim_release_rx.recv();
                    Ok(())
                },
                claim_guard,
                &mut claim_closed_rx,
                "closed during claim",
            ));
            let waker = std::task::Waker::noop();
            let mut cx = std::task::Context::from_waker(waker);
            assert!(fut.as_mut().poll(&mut cx).is_pending());

            claim_started_rx
                .recv_timeout(Duration::from_secs(1))
                .expect("blocking claim op entered slow syscall section");

            let t0 = std::time::Instant::now();
            claim_closed_tx
                .send(true)
                .expect("close notification succeeds while blocking claim op is in flight");
            assert!(
                t0.elapsed() < Duration::from_millis(100),
                "close() must not block on an in-flight slow claim syscall"
            );

            let Err(err) = fut.await else {
                panic!("claim_op returns Closed once device closes");
            };
            assert!(matches!(err, UsbError::Closed(_)));
            let _ = claim_release_tx.send(());
        });
    }

    #[test]
    fn claimed_endpoint_lookup_returns_ebusy_during_alt_setting_switch_without_blocking_other_interfaces() {
        let ep_81 = CachedEndpoint {
            address: 0x81,
            direction: Direction::In,
            transfer_type: TransferType::Bulk,
        };
        let ep_82 = CachedEndpoint {
            address: 0x82,
            direction: Direction::In,
            transfer_type: TransferType::Bulk,
        };
        let ep_83 = CachedEndpoint {
            address: 0x83,
            direction: Direction::In,
            transfer_type: TransferType::Bulk,
        };

        let mut claimed: BTreeMap<u8, Vec<CachedEndpoint>> = BTreeMap::new();
        claimed.insert(0, vec![ep_81]);
        claimed.insert(1, vec![ep_83]);

        // Interface 0 is switching alternate setting (`0x81` -> `0x82`).
        let mut claiming = BTreeSet::new();
        claiming.insert(0u8);

        let busy_err = find_claimed_endpoint(&claimed, &claiming, 0x81, Vec::as_slice)
            .expect_err("endpoint belonging to switching interface must fail with EBUSY");
        assert!(matches!(busy_err, UsbError::Busy(_)));
        assert_eq!(JsError::from(busy_err).code(), Some("EBUSY"));

        // Endpoint on another claimed interface (interface 1) succeeds without touching interface 0.
        let (iface, ep) = find_claimed_endpoint(&claimed, &claiming, 0x83, Vec::as_slice)
            .expect("endpoint on non-switching interface must still resolve");
        assert_eq!(iface, 1);
        assert_eq!(ep, ep_83);

        // Once SET_INTERFACE finishes, cached endpoints refresh to `[ep_82]` and `0` leaves `claiming`.
        claimed.insert(0, vec![ep_82]);
        claiming.remove(&0u8);

        let old_ep_err = find_claimed_endpoint(&claimed, &claiming, 0x81, Vec::as_slice)
            .expect_err("old alt-setting endpoint 0x81 must return ENOENT after switch");
        assert!(matches!(old_ep_err, UsbError::NotFound(_)));
        assert_eq!(JsError::from(old_ep_err).code(), Some("ENOENT"));

        let (new_iface, new_ep) = find_claimed_endpoint(&claimed, &claiming, 0x82, Vec::as_slice)
            .expect("new alt-setting endpoint 0x82 must resolve after switch");
        assert_eq!(new_iface, 0);
        assert_eq!(new_ep, ep_82);
    }

    #[test]
    fn macos_bus_number_extracts_high_byte_of_location_id() {
        assert_eq!(macos_bus_number_from_location_id(0x10_123456), 16);
        assert_eq!(macos_bus_number_from_location_id(0x1a_000000), 26);
        assert_eq!(macos_bus_number_from_location_id(0xff_ffffff), 255);
        assert_eq!(macos_bus_number_from_location_id(0x00_100000), 0);
    }
}
