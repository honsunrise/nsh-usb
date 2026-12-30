//! Native Shell (`nshm`) USB types, `UsbDevice` class, and `Usb` module bindings backed by [`libusb_rs`].

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub use libusb_rs::{
    UsbConfigDescriptor, UsbControlRequest, UsbControlType, UsbDeviceInfo, UsbDirection, UsbEndpointInfo,
    UsbHotplugEvent, UsbInterfaceInfo, UsbRecipient, UsbTransferType,
};
use libusb_rs::{
    UsbDevice as CoreUsbDevice, UsbDeviceHandle, UsbError, parse_config_descriptor,
    parse_config_descriptor_with_usb_version,
};
use nsh_core::element::{
    CallCx, Callback, CallbackArgs, ClassDef, Instance, JsError, JsHost, JsOwned, PropError, Spawned, Stop,
    System, TsTypes, class, module, spawn,
};
use tokio::sync::mpsc;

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

/// Open USB device handle supporting descriptor inspection, interface claiming, and transfers.
#[class]
pub struct UsbDevice {
    inner: Option<CoreUsbDevice>,
    device_id: String,
}

impl UsbDevice {
    fn with_live_handle(this: &Instance<Self>) -> Result<UsbDeviceHandle, UsbError> {
        if this.is_disposed() {
            return Err(UsbError::Closed("USB device has been disposed".to_owned()));
        }
        this.with(|dev| {
            dev.inner
                .as_ref()
                .map(CoreUsbDevice::handle)
                .ok_or_else(|| UsbError::Closed("USB device is closed".to_owned()))
        })
    }
}

#[class]
impl UsbDevice {
    /// Opens a USB device by the `id` string returned from `Usb.listDevices()`.
    pub async fn open(device_id: String, sys: System) -> Result<Self, JsError> {
        authorize_usb_access(&sys, &device_id)?;
        let inner = CoreUsbDevice::open(device_id.clone()).await?;
        Ok(Self {
            inner: Some(inner),
            device_id,
        })
    }

    /// Decodes all configuration, interface, and endpoint descriptors cached by the OS.
    pub fn configurations(&self) -> Result<Vec<UsbConfigDescriptor>, JsError> {
        let Some(dev) = &self.inner else {
            return Err(UsbError::Closed("USB device is closed".to_owned()).into());
        };
        dev.configurations().map_err(Into::into)
    }

    /// Claims a USB interface (`0..=255`) for exclusive endpoint I/O.
    pub async fn claim_interface(this: Instance<Self>, iface: u16) -> Result<(), JsError> {
        let handle = Self::with_live_handle(&this)?;
        handle.claim_interface(iface).await.map_err(Into::into)
    }

    /// Releases a previously claimed USB interface (`0..=255`).
    pub fn release_interface(&mut self, iface: u16) -> Result<(), JsError> {
        let Some(dev) = &self.inner else {
            return Err(UsbError::Closed("USB device is closed".to_owned()).into());
        };
        dev.release_interface(iface).map_err(Into::into)
    }

    /// Performs an inbound USB control transfer on EP0.
    pub async fn control_in(
        this: Instance<Self>,
        setup: UsbControlRequest,
        length: u16,
    ) -> Result<Vec<u8>, JsError> {
        let handle = Self::with_live_handle(&this)?;
        handle.control_in(setup, length).await.map_err(Into::into)
    }

    /// Performs an outbound USB control transfer on EP0, returning bytes transferred.
    pub async fn control_out(
        this: Instance<Self>,
        setup: UsbControlRequest,
        data: Vec<u8>,
    ) -> Result<u32, JsError> {
        let handle = Self::with_live_handle(&this)?;
        handle.control_out(setup, data).await.map_err(Into::into)
    }

    /// Performs an inbound USB bulk transfer on a claimed interface endpoint.
    pub async fn bulk_in(this: Instance<Self>, endpoint: u16, length: u32) -> Result<Vec<u8>, JsError> {
        let handle = Self::with_live_handle(&this)?;
        handle.bulk_in(endpoint, length).await.map_err(Into::into)
    }

    /// Performs an outbound USB bulk transfer on a claimed interface endpoint.
    pub async fn bulk_out(this: Instance<Self>, endpoint: u16, data: Vec<u8>) -> Result<u32, JsError> {
        let handle = Self::with_live_handle(&this)?;
        handle.bulk_out(endpoint, data).await.map_err(Into::into)
    }

    /// Performs an inbound USB interrupt transfer on a claimed interface endpoint.
    pub async fn interrupt_in(this: Instance<Self>, endpoint: u16, length: u32) -> Result<Vec<u8>, JsError> {
        let handle = Self::with_live_handle(&this)?;
        handle.interrupt_in(endpoint, length).await.map_err(Into::into)
    }

    /// Closes the USB device handle for new operations, cancels in-flight bulk/interrupt
    /// transfers, and releases claimed interfaces once active transfers complete.
    pub fn close(&mut self) {
        if let Some(dev) = &self.inner {
            dev.close();
        }
    }

    /// Whether the USB device handle is still open.
    #[getter]
    pub fn is_open(&self) -> bool {
        self.inner.as_ref().is_some_and(CoreUsbDevice::is_open)
    }

    /// Identifier string of the opened USB device.
    #[getter]
    pub fn id(&self) -> String {
        self.device_id.clone()
    }
}

/// Spawns a hotplug watcher returning a `Send` receiver of [`UsbHotplugEvent`] and a shutdown flag
/// after verifying `System` capabilities.
pub fn start_hotplug_stream(
    sys: &System,
) -> Result<(mpsc::UnboundedReceiver<UsbHotplugEvent>, Arc<AtomicBool>), UsbError> {
    authorize_usb_access(sys, "usb:watch")?;
    libusb_rs::start_hotplug_stream()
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
        libusb_rs::list_devices().await.map_err(Into::into)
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
        serde_json::from_value(serde_json::json!({
            "kind": "connected",
            "device": {
                "id": id,
                "bus_number": 1,
                "device_address": 2,
                "vendor_id": 0x1d6b,
                "product_id": 0x0003,
                "device_class": 9,
                "device_subclass": 0,
                "device_protocol": 3,
                "manufacturer": null,
                "product": null,
                "serial_number": null,
                "speed": "super",
            },
        }))
        .expect("construct test UsbHotplugEvent")
    }

    fn closed_usb_device() -> UsbDevice {
        UsbDevice {
            inner: None,
            device_id: "closed-device".to_owned(),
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
    fn usb_errors_map_to_stable_js_error_codes() {
        let invalid: JsError = UsbError::InvalidInput("bad input".to_owned()).into();
        assert_eq!(invalid.code(), Some("EINVAL"));

        let range: JsError = UsbError::Range("out of range".to_owned()).into();
        assert_eq!(range.code(), Some("EINVAL"));

        let not_found: JsError = UsbError::NotFound("missing".to_owned()).into();
        assert_eq!(not_found.code(), Some("ENOENT"));

        let busy: JsError = UsbError::Busy("interface busy".to_owned()).into();
        assert_eq!(busy.code(), Some("EBUSY"));

        let unsupported: JsError = UsbError::Unsupported("not supported".to_owned()).into();
        assert_eq!(unsupported.code(), Some(codes::UNAVAILABLE));

        let closed: JsError = UsbError::Closed("closed".to_owned()).into();
        assert_eq!(closed.code(), Some("ERR_USB_CLOSED"));

        let timed_out: JsError = UsbError::TimedOut("timed out".to_owned()).into();
        assert_eq!(timed_out.code(), Some(codes::TIMED_OUT));

        #[cfg(target_os = "linux")]
        {
            let eacces: JsError = UsbError::Io(std::io::Error::from_raw_os_error(13)).into();
            assert_eq!(eacces.code(), Some("EACCES"));
            let ebusy: JsError = UsbError::Io(std::io::Error::from_raw_os_error(16)).into();
            assert_eq!(ebusy.code(), Some("EBUSY"));
        }
        #[cfg(target_os = "windows")]
        {
            let eacces: JsError = UsbError::Io(std::io::Error::from_raw_os_error(5)).into();
            assert_eq!(eacces.code(), Some("EACCES"));
        }
    }
}
