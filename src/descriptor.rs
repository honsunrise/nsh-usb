//! Pure-Rust USB 2.0 / 3.0 binary descriptor parser (Device, Configuration, Interface, Endpoint).

use serde::{Deserialize, Serialize};

use crate::error::UsbError;
use crate::types::{UsbConfigDescriptor, UsbDirection, UsbEndpointInfo, UsbInterfaceInfo, UsbTransferType};

const DESC_TYPE_DEVICE: u8 = 0x01;
const DESC_TYPE_CONFIGURATION: u8 = 0x02;
const DESC_TYPE_INTERFACE: u8 = 0x04;
const DESC_TYPE_ENDPOINT: u8 = 0x05;

/// Parsed USB Device Descriptor header (`bDescriptorType = 0x01`, 18 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedDeviceDescriptor {
    /// USB specification release (`bcdUSB`, e.g. `0x0200` or `0x0300`).
    pub usb_version: u16,
    /// Device class (`bDeviceClass`).
    pub device_class: u16,
    /// Device subclass (`bDeviceSubClass`).
    pub device_subclass: u16,
    /// Device protocol (`bDeviceProtocol`).
    pub device_protocol: u16,
    /// Endpoint 0 max packet size in bytes (decoded from `2^bMaxPacketSize0` for USB 3.x).
    pub max_packet_size_0: u16,
    /// Vendor ID (`idVendor`).
    pub vendor_id: u16,
    /// Product ID (`idProduct`).
    pub product_id: u16,
    /// Device release number (`bcdDevice`).
    pub device_version: u16,
    /// Number of configurations (`bNumConfigurations`).
    pub num_configurations: u16,
}

/// Parses a single USB Configuration Descriptor stream (`bDescriptorType = 0x02`) including
/// nested Interface (`0x04`), Endpoint (`0x05`), and class/vendor descriptors (e.g. HID `0x21`,
/// SuperSpeed Endpoint Companion `0x30`, IAD `0x0B`).
pub fn parse_config_descriptor(bytes: &[u8]) -> Result<UsbConfigDescriptor, UsbError> {
    parse_config_descriptor_with_usb_version(bytes, 0x0200)
}

/// Parses a USB Configuration Descriptor using `bcd_usb` to scale `bMaxPower` (`2 mA` for USB 2.0, `8 mA` for USB 3.x).
pub fn parse_config_descriptor_with_usb_version(
    bytes: &[u8],
    bcd_usb: u16,
) -> Result<UsbConfigDescriptor, UsbError> {
    if bytes.len() < 9 {
        return Err(UsbError::InvalidInput(format!(
            "USB configuration descriptor too short: {} bytes (minimum 9)",
            bytes.len()
        )));
    }

    let b_length = bytes[0] as usize;
    let b_desc_type = bytes[1];
    if b_length < 9 || b_desc_type != DESC_TYPE_CONFIGURATION {
        return Err(UsbError::InvalidInput(format!(
            "expected configuration descriptor (type 0x02, len >= 9), got type 0x{b_desc_type:02x}, len {b_length}"
        )));
    }

    let total_length = u16::from_le_bytes([bytes[2], bytes[3]]) as usize;
    if total_length < b_length {
        return Err(UsbError::InvalidInput(format!(
            "USB configuration wTotalLength ({total_length}) is smaller than bLength ({b_length})"
        )));
    }
    if bytes.len() < total_length {
        return Err(UsbError::InvalidInput(format!(
            "truncated USB configuration descriptor: buffer {} bytes < wTotalLength {total_length}",
            bytes.len()
        )));
    }

    let configuration_value = u16::from(bytes[5]);
    let bm_attributes = bytes[7];
    let self_powered = (bm_attributes & 0x40) != 0;
    let remote_wakeup = (bm_attributes & 0x20) != 0;
    let power_unit_ma = if bcd_usb >= 0x0300 { 8u16 } else { 2u16 };
    let max_power_ma = u16::from(bytes[8]).saturating_mul(power_unit_ma);

    let mut interfaces: Vec<UsbInterfaceInfo> = Vec::new();
    let mut offset = b_length;

    while offset < total_length {
        if total_length - offset < 2 {
            return Err(UsbError::InvalidInput(format!(
                "truncated sub-descriptor header at offset {offset}"
            )));
        }
        let sub_len = bytes[offset] as usize;
        let sub_type = bytes[offset + 1];
        if sub_len < 2 {
            return Err(UsbError::InvalidInput(format!(
                "invalid USB descriptor length {sub_len} at offset {offset}"
            )));
        }
        if offset + sub_len > total_length {
            return Err(UsbError::InvalidInput(format!(
                "USB sub-descriptor at offset {offset} (len {sub_len}) exceeds wTotalLength {total_length}"
            )));
        }

        let slice = &bytes[offset..offset + sub_len];
        match sub_type {
            DESC_TYPE_INTERFACE => {
                if sub_len < 9 {
                    return Err(UsbError::InvalidInput(format!(
                        "USB interface descriptor too short: {sub_len} bytes"
                    )));
                }
                interfaces.push(UsbInterfaceInfo {
                    interface_number: u16::from(slice[2]),
                    alternate_setting: u16::from(slice[3]),
                    interface_class: u16::from(slice[5]),
                    interface_subclass: u16::from(slice[6]),
                    interface_protocol: u16::from(slice[7]),
                    endpoints: Vec::new(),
                });
            },
            DESC_TYPE_ENDPOINT => {
                if sub_len < 7 {
                    return Err(UsbError::InvalidInput(format!(
                        "USB endpoint descriptor too short: {sub_len} bytes"
                    )));
                }
                let Some(current_iface) = interfaces.last_mut() else {
                    return Err(UsbError::InvalidInput(
                        "USB endpoint descriptor encountered before any interface descriptor".to_owned(),
                    ));
                };
                let ep_addr = slice[2];
                let bm_attr = slice[3];
                let max_packet_raw = u16::from_le_bytes([slice[4], slice[5]]);
                let interval = u16::from(slice[6]);

                let direction = if (ep_addr & 0x80) != 0 {
                    UsbDirection::In
                } else {
                    UsbDirection::Out
                };
                let transfer_type = match bm_attr & 0x03 {
                    0 => UsbTransferType::Control,
                    1 => UsbTransferType::Isochronous,
                    2 => UsbTransferType::Bulk,
                    3 => UsbTransferType::Interrupt,
                    _ => unreachable!(),
                };
                let max_packet_size = max_packet_raw & 0x07ff;

                current_iface.endpoints.push(UsbEndpointInfo {
                    endpoint_address: u16::from(ep_addr),
                    direction,
                    transfer_type,
                    max_packet_size,
                    interval,
                });
            },
            _ => {
                // Valid class-specific / vendor / SuperSpeed companion / IAD descriptors.
            },
        }

        offset += sub_len;
    }

    Ok(UsbConfigDescriptor {
        configuration_value,
        max_power_ma,
        self_powered,
        remote_wakeup,
        interfaces,
    })
}

/// Parses a concatenated `/sys/bus/usb/devices/*/descriptors` stream:
/// an 18-byte Device Descriptor followed by one or more Configuration Descriptors.
pub fn parse_sysfs_descriptors(
    bytes: &[u8],
) -> Result<(ParsedDeviceDescriptor, Vec<UsbConfigDescriptor>), UsbError> {
    if bytes.len() < 18 {
        return Err(UsbError::InvalidInput(format!(
            "sysfs USB descriptors buffer too short: {} bytes",
            bytes.len()
        )));
    }
    if bytes[0] < 18 || bytes[1] != DESC_TYPE_DEVICE {
        return Err(UsbError::InvalidInput(format!(
            "expected USB device descriptor (type 0x01, len >= 18), got type 0x{:02x}, len {}",
            bytes[1], bytes[0]
        )));
    }
    let dev_len = bytes[0] as usize;
    if bytes.len() < dev_len {
        return Err(UsbError::InvalidInput("truncated USB device descriptor".to_owned()));
    }

    let usb_version = u16::from_le_bytes([bytes[2], bytes[3]]);
    let max_packet_size_0 = if usb_version >= 0x0300 {
        let exponent = bytes[7];
        if exponent != 9 {
            return Err(UsbError::InvalidInput(format!(
                "invalid USB 3.x bMaxPacketSize0 exponent {exponent} (expected 9 for 512 bytes)"
            )));
        }
        1u16 << exponent
    } else {
        u16::from(bytes[7])
    };
    let device = ParsedDeviceDescriptor {
        usb_version,
        device_class: u16::from(bytes[4]),
        device_subclass: u16::from(bytes[5]),
        device_protocol: u16::from(bytes[6]),
        max_packet_size_0,
        vendor_id: u16::from_le_bytes([bytes[8], bytes[9]]),
        product_id: u16::from_le_bytes([bytes[10], bytes[11]]),
        device_version: u16::from_le_bytes([bytes[12], bytes[13]]),
        num_configurations: u16::from(bytes[17]),
    };

    if device.num_configurations == 0 {
        return Err(UsbError::InvalidInput(
            "USB device descriptor declares 0 configurations".to_owned(),
        ));
    }

    let mut configs = Vec::new();
    let mut offset = dev_len;
    while offset < bytes.len() {
        if bytes.len() - offset < 9 {
            return Err(UsbError::InvalidInput(format!(
                "truncated configuration header at offset {offset}"
            )));
        }
        let total_len = u16::from_le_bytes([bytes[offset + 2], bytes[offset + 3]]) as usize;
        if total_len < 9 || offset + total_len > bytes.len() {
            return Err(UsbError::InvalidInput(format!(
                "invalid configuration wTotalLength {total_len} at offset {offset}"
            )));
        }
        let cfg = parse_config_descriptor_with_usb_version(&bytes[offset..offset + total_len], usb_version)?;
        configs.push(cfg);
        offset += total_len;
    }

    if configs.len() != usize::from(device.num_configurations) {
        return Err(UsbError::InvalidInput(format!(
            "USB configuration descriptor count mismatch: parsed {}, device descriptor declares {}",
            configs.len(),
            device.num_configurations
        )));
    }

    Ok((device, configs))
}
