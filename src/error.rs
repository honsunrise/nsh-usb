//! Error types and stable error codes for `libusb-rs`.

use std::fmt;

/// Error returned by `libusb-rs` device enumeration, descriptor parsing, and transfers.
#[derive(Debug)]
#[non_exhaustive]
pub enum UsbError {
    /// Capability check rejected USB access.
    AccessDenied {
        /// Capability domain (`"application"` or `"fs"`).
        permission: &'static str,
        /// Device ID or resource name.
        resource: String,
        /// Human-readable reason.
        message: String,
    },
    /// Invalid USB descriptor, endpoint address, or request parameter.
    InvalidInput(String),
    /// Numeric argument outside allowed range (e.g. USB byte > 255 or control payload > 65,535 bytes).
    Range(String),
    /// Target USB device or interface was not found or disconnected.
    NotFound(String),
    /// Target USB interface or device is currently busy (e.g. transfers are still in flight).
    Busy(String),
    /// Requested USB operation is not supported on the current platform.
    Unsupported(String),
    /// USB device handle has been closed.
    Closed(String),
    /// Transfer timed out.
    TimedOut(String),
    /// Underlying `nusb` error or OS I/O error.
    Io(std::io::Error),
    /// USB transfer error returned by `nusb`.
    #[cfg(any(
        target_os = "linux",
        target_os = "android",
        target_os = "windows",
        target_os = "macos"
    ))]
    Transfer(nusb::transfer::TransferError),
}

impl fmt::Display for UsbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AccessDenied { message, .. }
            | Self::InvalidInput(message)
            | Self::Range(message)
            | Self::NotFound(message)
            | Self::Busy(message)
            | Self::Unsupported(message)
            | Self::Closed(message)
            | Self::TimedOut(message) => f.write_str(message),
            Self::Io(err) => fmt::Display::fmt(err, f),
            #[cfg(any(
                target_os = "linux",
                target_os = "android",
                target_os = "windows",
                target_os = "macos"
            ))]
            Self::Transfer(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl std::error::Error for UsbError {}

impl From<std::io::Error> for UsbError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
const LINUX_ENODEV: u32 = 19;

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
fn map_other_nusb_error(os_error: Option<u32>, message: String) -> UsbError {
    // Linux drivers/usb/core/devio.c returns -ENODEV (19) when a USB device disconnects
    // mid-open or during descriptor reads, which `nusb` maps to `ErrorKind::Other`.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    if os_error == Some(LINUX_ENODEV) {
        return UsbError::Closed(message);
    }
    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "android"))]
    if let Some(raw_code) = os_error.and_then(|code| i32::try_from(code).ok()) {
        return UsbError::Io(std::io::Error::from_raw_os_error(raw_code));
    }
    let _ = os_error;
    UsbError::Io(std::io::Error::other(message))
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
impl From<nusb::Error> for UsbError {
    fn from(err: nusb::Error) -> Self {
        match err.kind() {
            nusb::ErrorKind::NotFound => Self::NotFound(err.to_string()),
            nusb::ErrorKind::Busy => Self::Busy(err.to_string()),
            nusb::ErrorKind::Unsupported => Self::Unsupported(err.to_string()),
            nusb::ErrorKind::Disconnected => Self::Closed(err.to_string()),
            nusb::ErrorKind::PermissionDenied => {
                Self::Io(std::io::Error::new(std::io::ErrorKind::PermissionDenied, err.to_string()))
            },
            _ => map_other_nusb_error(err.os_error(), err.to_string()),
        }
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_os = "macos"
))]
impl From<nusb::transfer::TransferError> for UsbError {
    fn from(err: nusb::transfer::TransferError) -> Self {
        match err {
            nusb::transfer::TransferError::Cancelled => {
                Self::TimedOut("USB transfer cancelled or timed out".to_owned())
            },
            nusb::transfer::TransferError::Disconnected => Self::Closed("USB device disconnected".to_owned()),
            other => Self::Transfer(other),
        }
    }
}

#[cfg(feature = "nsh")]
impl From<UsbError> for nsh_core::element::JsError {
    fn from(err: UsbError) -> Self {
        use nsh_core::element::{JsError, codes};

        match err {
            UsbError::AccessDenied {
                permission,
                resource,
                message,
            } => JsError::access_denied(message, permission, resource),
            UsbError::InvalidInput(message) => JsError::Type(message).with_code("EINVAL"),
            UsbError::Range(message) => JsError::Range(message).with_code("EINVAL"),
            UsbError::NotFound(message) => JsError::Error(message).with_code("ENOENT"),
            UsbError::Busy(message) => JsError::Error(message).with_code("EBUSY"),
            UsbError::Unsupported(message) => JsError::Error(message).with_code(codes::UNAVAILABLE),
            UsbError::Closed(message) => JsError::Error(message).with_code("ERR_USB_CLOSED"),
            UsbError::TimedOut(message) => JsError::Error(message).with_code(codes::TIMED_OUT),
            UsbError::Io(io_err) => JsError::from(io_err),
            #[cfg(any(
                target_os = "linux",
                target_os = "android",
                target_os = "windows",
                target_os = "macos"
            ))]
            UsbError::Transfer(tr_err) => JsError::Error(tr_err.to_string()).with_code("ERR_USB_TRANSFER"),
        }
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "android")))]
mod tests {
    use super::*;

    #[test]
    fn linux_other_nusb_enodev_maps_to_closed_while_other_errnos_preserve_codes() {
        let enodev = map_other_nusb_error(Some(LINUX_ENODEV), "No such device".to_owned());
        assert!(matches!(enodev, UsbError::Closed(_)));
        #[cfg(feature = "nsh")]
        assert_eq!(nsh_core::element::JsError::from(enodev).code(), Some("ERR_USB_CLOSED"));

        let eacces = map_other_nusb_error(Some(13), "Permission denied".to_owned());
        match &eacces {
            UsbError::Io(io_err) => assert_eq!(io_err.raw_os_error(), Some(13)),
            other => panic!("expected Io(EACCES), got {other:?}"),
        }
        #[cfg(feature = "nsh")]
        assert_eq!(nsh_core::element::JsError::from(eacces).code(), Some("EACCES"));

        let enoent = map_other_nusb_error(Some(2), "No such file or directory".to_owned());
        match &enoent {
            UsbError::Io(io_err) => assert_eq!(io_err.raw_os_error(), Some(2)),
            other => panic!("expected Io(ENOENT), got {other:?}"),
        }
        #[cfg(feature = "nsh")]
        assert_eq!(nsh_core::element::JsError::from(enoent).code(), Some("ENOENT"));

        let ebusy = map_other_nusb_error(Some(16), "Device or resource busy".to_owned());
        match &ebusy {
            UsbError::Io(io_err) => assert_eq!(io_err.raw_os_error(), Some(16)),
            other => panic!("expected Io(EBUSY), got {other:?}"),
        }
        #[cfg(feature = "nsh")]
        assert_eq!(nsh_core::element::JsError::from(ebusy).code(), Some("EBUSY"));
    }
}
