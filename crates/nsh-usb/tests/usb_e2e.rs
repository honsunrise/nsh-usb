//! End-to-end Native Shell (`nsh-usb`) integration tests verifying `Usb` / `UsbDevice`
//! bindings, capability enforcement, headless engine hotplug lifecycle, and TypeScript declarations.

use std::sync::Arc;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use std::sync::{OnceLock, Weak};

use nsh_core::access::{Access, Capabilities, TrustedPaths};
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use nsh_core::element::{Component, IntoElement, NoEvent, Scope, view};
use nsh_core::element::{Quotas, System, codes, declarations};
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use nsh_core::geometry::{px, size};
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use nsh_core::{ApproxTextEngine, Core, Op};
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use nsh_engine::EngineConfig;
#[cfg(not(feature = "nsh"))]
use nsh_usb::parse_config_descriptor;
use nsh_usb::{Usb, UsbDevice, UsbDirection, UsbTransferType, registry, start_hotplug_stream};

fn build_unrestricted_system() -> System {
    System::new(Arc::new(Access::all()), None, TrustedPaths::default(), Quotas::default())
}

fn build_denied_system() -> System {
    let caps = Capabilities::default();
    let access = Access {
        declared: caps,
        granted: None,
    };
    System::new(Arc::new(access), None, TrustedPaths::default(), Quotas::default())
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
#[test]
fn open_and_list_devices_outside_tokio_runtime_return_errors_without_panicking() {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};

    fn poll_once_ready<T>(fut: impl Future<Output = T>) -> T {
        let mut pinned = std::pin::pin!(fut);
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);
        match pinned.as_mut().poll(&mut cx) {
            Poll::Ready(val) => val,
            Poll::Pending => panic!("expected immediate result when polling outside Tokio runtime"),
        }
    }

    let denied_list = poll_once_ready(Usb::list_devices(build_denied_system()))
        .expect_err("denied list_devices must return ERR_ACCESS_DENIED");
    assert_eq!(denied_list.code(), Some(codes::ACCESS_DENIED));

    let Err(denied_open) =
        poll_once_ready(UsbDevice::open("nonexistent-device-id".to_owned(), build_denied_system()))
    else {
        panic!("denied open must return ERR_ACCESS_DENIED");
    };
    assert_eq!(denied_open.code(), Some(codes::ACCESS_DENIED));

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let enumerated = poll_once_ready(Usb::list_devices(build_unrestricted_system()))
        .expect("Linux/macOS list_devices must keep working outside Tokio runtime");
    #[cfg(target_os = "windows")]
    let enumerated = {
        let list_err = poll_once_ready(Usb::list_devices(build_unrestricted_system()))
            .expect_err("Windows list_devices outside Tokio runtime must fail cleanly without panicking");
        assert_ne!(list_err.code(), Some("ERR_USB_CLOSED"));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("build temporary Tokio runtime");
        rt.block_on(Usb::list_devices(build_unrestricted_system()))
            .expect("list_devices succeeds inside Tokio runtime")
    };

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let Err(not_found) =
            poll_once_ready(UsbDevice::open("nonexistent-device-id".to_owned(), build_unrestricted_system()))
        else {
            panic!("opening unknown device ID must fail");
        };
        assert_eq!(not_found.code(), Some("ENOENT"));
    }

    if let Some(first) = enumerated.first() {
        let Err(open_err) = poll_once_ready(UsbDevice::open(first.id.clone(), build_unrestricted_system()))
        else {
            panic!("opening real device outside Tokio runtime must fail cleanly without panicking");
        };
        assert_ne!(open_err.code(), Some("ERR_USB_CLOSED"));
        assert_ne!(open_err.code(), Some(codes::ACCESS_DENIED));
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
#[tokio::test]
async fn real_nusb_list_devices_enumerates_host_cleanly() {
    let sys = build_unrestricted_system();
    let devices = Usb::list_devices(sys)
        .await
        .expect("nusb::list_devices succeeds on host");

    for dev in &devices {
        assert!(!dev.id.is_empty());
        assert!(
            dev.id.contains(":vid=") && dev.id.contains(":pid=") && dev.id.contains(":port="),
            "device id must embed stable identity fields: {}",
            dev.id
        );
        #[cfg(target_os = "linux")]
        assert!(
            !dev.id.contains(":port=root:"),
            "Linux enumerated devices must exclude root hubs: {}",
            dev.id
        );
        assert!(dev.bus_number <= 255);
        assert!(dev.device_address <= 255);
        assert!(dev.device_class <= 255);
        assert!(dev.device_subclass <= 255);
        assert!(dev.device_protocol <= 255);
    }

    if let Some(first) = devices.first() {
        let stale_id = first.id.replace(
            &format!(":vid={:04x}:", first.vendor_id),
            &format!(":vid={:04x}:", first.vendor_id ^ 0x0001),
        );
        assert_ne!(stale_id, first.id);
        let Err(err) = UsbDevice::open(stale_id, build_unrestricted_system()).await else {
            panic!("opening stale device ID with mismatched VID must fail");
        };
        assert_eq!(err.code(), Some("ENOENT"));
    }
}

#[test]
fn usb_2_0_hid_composite_descriptor_decodes_via_nsh_module() {
    #[rustfmt::skip]
    let raw: Vec<u8> = vec![
        0x09, 0x02, 41, 0x00, 0x01, 0x01, 0x00, 0xA0, 50,
        0x09, 0x04, 0x00, 0x00, 0x02, 0x03, 0x01, 0x01, 0x00,
        0x09, 0x21, 0x11, 0x01, 0x00, 0x01, 0x22, 63, 0x00,
        0x07, 0x05, 0x81, 0x03, 0x08, 0x00, 10,
        0x07, 0x05, 0x02, 0x02, 0x40, 0x00, 0,
    ];

    let cfg = Usb::parse_config_descriptor(raw).expect("parse USB 2.0 HID descriptor");
    assert_eq!(cfg.configuration_value, 1);
    assert!(!cfg.self_powered);
    assert!(cfg.remote_wakeup);
    assert_eq!(cfg.max_power_ma, 100);
    assert_eq!(cfg.interfaces.len(), 1);
    assert_eq!(cfg.interfaces[0].endpoints[0].direction, UsbDirection::In);
    assert_eq!(cfg.interfaces[0].endpoints[0].transfer_type, UsbTransferType::Interrupt);
    assert_eq!(cfg.interfaces[0].endpoints[1].direction, UsbDirection::Out);
    assert_eq!(cfg.interfaces[0].endpoints[1].transfer_type, UsbTransferType::Bulk);
}

#[test]
fn nsh_versioned_config_descriptor_scales_superspeed_power_correctly() {
    #[rustfmt::skip]
    let superspeed_cfg: Vec<u8> = vec![
        0x09, 0x02, 31, 0x00, 0x01, 0x01, 0x00, 0xC0, 10,
        0x09, 0x04, 0x00, 0x00, 0x01, 0xFF, 0x00, 0x00, 0x00,
        0x07, 0x05, 0x81, 0x02, 0x00, 0x04, 0x00,
        0x06, 0x30, 0x0F, 0x00, 0x00, 0x00,
    ];

    let cfg_v3 = Usb::parse_config_descriptor_with_usb_version(superspeed_cfg.clone(), 0x0310)
        .expect("parse SuperSpeed config with bcdUSB = 0x0310");
    assert_eq!(cfg_v3.max_power_ma, 80);
    assert_eq!(cfg_v3.interfaces[0].endpoints[0].max_packet_size, 1024);

    let cfg_default = Usb::parse_config_descriptor(superspeed_cfg).expect("parse default USB 2.0");
    assert_eq!(cfg_default.max_power_ma, 20);
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
#[tokio::test]
async fn watch_devices_stream_starts_and_stops_cleanly() {
    let sys = build_unrestricted_system();
    let (mut rx, stop_flag) = start_hotplug_stream(&sys).expect("start hotplug watcher");
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    stop_flag.store(true, Ordering::Release);
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(!remaining.is_zero(), "hotplug stream did not terminate after stop_flag");
        match tokio::time::timeout(remaining, rx.recv())
            .await
            .expect("timed out waiting for hotplug stream termination")
        {
            Some(ev) => {
                assert!(ev.kind == "connected" || ev.kind == "disconnected");
            },
            None => break,
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
#[tokio::test]
async fn watch_devices_receiver_drop_terminates_hotplug_thread() {
    let sys = build_unrestricted_system();
    let (rx, stop_flag) = start_hotplug_stream(&sys).expect("start hotplug watcher");
    let weak_stop = Arc::downgrade(&stop_flag);

    drop(rx);
    drop(stop_flag);

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    while weak_stop.upgrade().is_some() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "hotplug background thread did not exit after receiver was dropped"
        );
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
#[derive(Default)]
struct WatcherTestApp;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
static WATCHER_STOP_WEAK: OnceLock<std::sync::Mutex<Option<Weak<AtomicBool>>>> = OnceLock::new();

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
impl Component for WatcherTestApp {
    type Props = ();
    type Event = NoEvent;

    fn view(_: (), _: Scope<Self::Event>) -> impl IntoElement {
        let sys = build_unrestricted_system();
        let (mut rx, stop_flag) = start_hotplug_stream(&sys).expect("start hotplug stream in engine");
        let slot = WATCHER_STOP_WEAK.get_or_init(|| std::sync::Mutex::new(None));
        *slot.lock().expect("watcher slot lock") = Some(Arc::downgrade(&stop_flag));

        let loop_stop = stop_flag.clone();
        let task = nsh_core::element::spawn(async move {
            while !loop_stop.load(Ordering::Acquire) {
                let Some(_ev) = rx.recv().await else {
                    break;
                };
            }
        });

        let task_cell = std::cell::RefCell::new(Some(task));
        nsh_core::element::cleanup(move || {
            stop_flag.store(true, Ordering::Release);
            if let Some(spawned) = task_cell.borrow_mut().take() {
                spawned.cancel();
            }
        });

        view()
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
#[test]
fn engine_flush_reaches_idle_with_active_hotplug_watcher() {
    let config = EngineConfig {
        ui_sets: vec![registry()],
        ..EngineConfig::new(nsh_testing::windowed_root::<WatcherTestApp>())
    };
    let (engine, _batches) = nsh_testing::start(config).expect("start headless NSH engine");

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let weak_stop = loop {
        if let Some(slot) = WATCHER_STOP_WEAK.get()
            && let Some(weak) = slot.lock().expect("watcher slot lock").clone()
        {
            break weak;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "WatcherTestApp did not start hotplug stream"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    };

    assert!(
        weak_stop.upgrade().is_some(),
        "hotplug background thread must still be alive before flush"
    );

    let (tx, rx) = std::sync::mpsc::channel();
    engine.control().flush(move |idle| {
        let _ = tx.send(idle);
    });
    let idle = rx
        .recv_timeout(std::time::Duration::from_secs(2))
        .expect("EngineControl::flush timed out");
    assert!(idle, "EngineControl::flush must report idle while hotplug watcher is active");
    assert!(
        weak_stop.upgrade().is_some(),
        "hotplug background thread must remain active after flush"
    );

    drop(engine);

    let stop_deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while weak_stop.upgrade().is_some() {
        assert!(
            std::time::Instant::now() < stop_deadline,
            "hotplug thread did not exit when engine shut down"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
#[tokio::test]
async fn core_start_handoff_to_spawn_leaves_no_pending_async_calls() {
    let mut core = Core::new(ApproxTextEngine, size(px(800.0), px(600.0)));
    core.set_task_runtime(tokio::runtime::Handle::current());

    let sys = build_unrestricted_system();
    let (mut rx, stop_flag) = start_hotplug_stream(&sys).expect("start hotplug stream");
    let weak_stop = Arc::downgrade(&stop_flag);
    let loop_stop = stop_flag.clone();

    let setup_task: nsh_core::element::TaskStart = Box::new(move || {
        Box::pin(async move {
            let _spawned = nsh_core::element::spawn(async move {
                while !loop_stop.load(Ordering::Acquire) {
                    let Some(_ev) = rx.recv().await else {
                        break;
                    };
                }
            });
            Ok(Box::new(()) as Box<dyn nsh_core::element::ToJs>)
        })
    });

    core.apply(Op::Rust(nsh_core::element::RustOp {
        call: 0,
        run: nsh_core::element::RustCall::Task(setup_task),
    }))
    .expect("apply setup task");
    core.run_component_tasks();

    assert!(
        !core.async_calls_pending(),
        "core must not report pending async calls after setup hands off to element::spawn"
    );
    assert!(
        weak_stop.upgrade().is_some(),
        "hotplug watcher thread must remain alive after setup completes"
    );

    stop_flag.store(true, Ordering::Release);
    drop(stop_flag);

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    while weak_stop.upgrade().is_some() {
        core.run_component_tasks();
        assert!(
            tokio::time::Instant::now() < deadline,
            "hotplug thread and spawned listener task did not stop after stop_flag"
        );
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn system_capabilities_enforce_usb_access() {
    let denied_sys = build_denied_system();
    let err = Usb::list_devices(denied_sys.clone())
        .await
        .expect_err("denied system must reject list_devices");
    assert_eq!(err.code(), Some(codes::ACCESS_DENIED));

    let watch_err = start_hotplug_stream(&denied_sys).expect_err("denied system must reject watch_devices");
    let js_err: nsh_core::element::JsError = watch_err.into();
    assert_eq!(js_err.code(), Some(codes::ACCESS_DENIED));
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
#[tokio::test]
async fn os_permission_error_maps_to_eacces_distinct_from_capability_denial() {
    let unrestricted = build_unrestricted_system();
    let devices = Usb::list_devices(unrestricted.clone())
        .await
        .expect("list_devices succeeds");
    let Some(first) = devices.first() else {
        return;
    };

    let denied = build_denied_system();
    let Err(cap_err) = UsbDevice::open(first.id.clone(), denied).await else {
        panic!("denied system must reject UsbDevice::open");
    };
    assert_eq!(cap_err.code(), Some(codes::ACCESS_DENIED));

    #[cfg(target_os = "linux")]
    let node_probe = {
        let node_path = format!("/dev/bus/usb/{:03}/{:03}", first.bus_number, first.device_address);
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&node_path)
            .err()
    };

    match UsbDevice::open(first.id.clone(), unrestricted).await {
        Ok(mut dev) => {
            assert!(dev.is_open());
            dev.close();
            assert!(!dev.is_open());
        },
        Err(err) => {
            assert_ne!(
                err.code(),
                Some(codes::ACCESS_DENIED),
                "OS error must not be reported as NSH capability ERR_ACCESS_DENIED: {err:?}"
            );
            #[cfg(target_os = "linux")]
            match node_probe.as_ref().map(std::io::Error::kind) {
                Some(std::io::ErrorKind::PermissionDenied) => {
                    assert_eq!(
                        err.code(),
                        Some("EACCES"),
                        "existing unreadable /dev/bus/usb node must map to EACCES, got: {err:?}"
                    );
                },
                Some(std::io::ErrorKind::NotFound) => {
                    assert!(
                        matches!(err.code(), Some("ERR_USB_CLOSED" | "ENOENT")),
                        "missing /dev/bus/usb node or unplugged device must map to ERR_USB_CLOSED or ENOENT, got: {err:?}"
                    );
                },
                _ => {
                    assert!(
                        matches!(err.code(), Some("EACCES" | "ERR_USB_CLOSED" | "ENOENT")),
                        "unexpected error code opening host USB device: {err:?}"
                    );
                },
            }
        },
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
#[tokio::test]
async fn unsupported_platform_returns_unavailable_for_enumeration_open_and_watch() {
    let sys = build_unrestricted_system();
    let list_err = Usb::list_devices(sys.clone())
        .await
        .expect_err("list_devices must return UNAVAILABLE on unsupported platforms");
    assert_eq!(list_err.code(), Some(codes::UNAVAILABLE));

    let Err(open_err) = UsbDevice::open("usb-0".to_owned(), sys.clone()).await else {
        panic!("open must return UNAVAILABLE on unsupported platforms");
    };
    assert_eq!(open_err.code(), Some(codes::UNAVAILABLE));

    let watch_err = start_hotplug_stream(&sys)
        .expect_err("start_hotplug_stream must return UNAVAILABLE on unsupported platforms");
    let js_watch_err: nsh_core::element::JsError = watch_err.into();
    assert_eq!(js_watch_err.code(), Some(codes::UNAVAILABLE));
}

#[test]
fn typescript_declarations_match_nsh_feature_flag() {
    let reg = registry();
    let decls = declarations(&reg, &[]);

    #[cfg(feature = "nsh")]
    {
        assert!(decls.contains("Usb"), "missing Usb in declarations:\n{decls}");
        assert!(decls.contains("UsbDevice"), "missing UsbDevice in declarations:\n{decls}");
        assert!(
            decls.contains("UsbDeviceInfo"),
            "missing UsbDeviceInfo in declarations:\n{decls}"
        );
        assert!(
            decls.contains("UsbConfigDescriptor"),
            "missing UsbConfigDescriptor in declarations:\n{decls}"
        );
        assert!(decls.contains("watchDevices"), "missing watchDevices in declarations:\n{decls}");
        assert!(
            decls.contains("UsbHotplugEvent"),
            "watchDevices listener must preserve UsbHotplugEvent TypeScript type:\n{decls}"
        );
        assert!(
            !decls.contains("StoppableHotplugEvent"),
            "internal StoppableHotplugEvent wrapper must not leak into TS declarations:\n{decls}"
        );
        assert!(
            decls.contains("parseConfigDescriptor"),
            "missing parseConfigDescriptor in declarations:\n{decls}"
        );
        assert!(
            decls.contains("parseConfigDescriptorWithUsbVersion"),
            "missing parseConfigDescriptorWithUsbVersion in declarations:\n{decls}"
        );
    }

    #[cfg(not(feature = "nsh"))]
    {
        assert!(
            !decls.contains("Usb"),
            "disabled nsh feature must not export Usb in declarations:\n{decls}"
        );
        assert!(
            !decls.contains("UsbDevice"),
            "disabled nsh feature must not export UsbDevice in declarations:\n{decls}"
        );
        let cfg = parse_config_descriptor(&[0x09, 0x02, 0x09, 0x00, 0x00, 0x01, 0x00, 0xA0, 50])
            .expect("Rust descriptor parser works without nsh feature");
        assert_eq!(cfg.max_power_ma, 100);
    }
}
