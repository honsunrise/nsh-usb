//! End-to-end pure-Rust integration tests for `libusb-rs` using real `nusb::list_devices()`,
//! real USB 2.0/3.0 binary descriptor parsing, real sysfs descriptors (when present),
//! and `start_hotplug_stream` lifecycle verification with zero `nsh-core` dependency.

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use std::sync::Arc;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use std::sync::atomic::Ordering;

use libusb_rs::{
    UsbDevice, UsbDirection, UsbError, UsbTransferType, list_devices, parse_config_descriptor,
    parse_config_descriptor_with_usb_version, parse_sysfs_descriptors, start_hotplug_stream,
};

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

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let enumerated = poll_once_ready(list_devices())
        .expect("Linux/macOS list_devices must keep working outside Tokio runtime");
    #[cfg(target_os = "windows")]
    let enumerated = {
        let list_err = poll_once_ready(list_devices())
            .expect_err("Windows list_devices outside Tokio runtime must fail cleanly without panicking");
        assert!(!matches!(list_err, UsbError::Closed(_)));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("build temporary Tokio runtime");
        rt.block_on(list_devices())
            .expect("list_devices succeeds inside Tokio runtime")
    };

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let Err(not_found) = poll_once_ready(UsbDevice::open("nonexistent-device-id")) else {
            panic!("opening unknown device ID must fail");
        };
        assert!(matches!(not_found, UsbError::NotFound(_)));
    }

    if let Some(first) = enumerated.first() {
        let Err(open_err) = poll_once_ready(UsbDevice::open(first.id.clone())) else {
            panic!("opening real device outside Tokio runtime must fail cleanly without panicking");
        };
        assert!(!matches!(open_err, UsbError::Closed(_)));
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
#[tokio::test]
async fn real_nusb_list_devices_enumerates_host_cleanly() {
    let devices = list_devices().await.expect("nusb::list_devices succeeds on host");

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
        let Err(err) = UsbDevice::open(stale_id).await else {
            panic!("opening stale device ID with mismatched VID must fail");
        };
        assert!(matches!(err, UsbError::NotFound(_)));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn real_linux_sysfs_descriptors_parse_when_readable() {
    let Ok(entries) = std::fs::read_dir("/sys/bus/usb/devices") else {
        return;
    };
    let mut parsed_count = 0usize;
    for entry in entries.flatten() {
        let desc_path = entry.path().join("descriptors");
        if let Ok(bytes) = std::fs::read(&desc_path)
            && !bytes.is_empty()
        {
            let (dev, cfgs) = parse_sysfs_descriptors(&bytes).unwrap_or_else(|err| {
                panic!("failed to parse real sysfs USB descriptors at {}: {err}", desc_path.display())
            });
            assert_eq!(cfgs.len(), usize::from(dev.num_configurations));
            if dev.usb_version >= 0x0300 {
                assert_eq!(dev.max_packet_size_0, 512);
            } else {
                assert!(dev.max_packet_size_0 > 0 && dev.max_packet_size_0 <= 64);
            }
            parsed_count += 1;
        }
    }
    let _ = parsed_count;
}

#[test]
fn usb_2_0_hid_composite_descriptor_decodes_accurately() {
    #[rustfmt::skip]
    let raw: Vec<u8> = vec![
        // Configuration descriptor (9)
        0x09, 0x02, 41, 0x00, 0x01, 0x01, 0x00, 0xA0, 50,
        // Interface descriptor (9)
        0x09, 0x04, 0x00, 0x00, 0x02, 0x03, 0x01, 0x01, 0x00,
        // HID descriptor (9, class-specific 0x21)
        0x09, 0x21, 0x11, 0x01, 0x00, 0x01, 0x22, 63, 0x00,
        // Endpoint 0x81 Interrupt IN (7)
        0x07, 0x05, 0x81, 0x03, 0x08, 0x00, 10,
        // Endpoint 0x02 Bulk OUT (7)
        0x07, 0x05, 0x02, 0x02, 0x40, 0x00, 0,
    ];

    let cfg = parse_config_descriptor(&raw).expect("parse USB 2.0 HID descriptor");
    assert_eq!(cfg.configuration_value, 1);
    assert!(!cfg.self_powered);
    assert!(cfg.remote_wakeup);
    assert_eq!(cfg.max_power_ma, 100);
    assert_eq!(cfg.interfaces.len(), 1);

    let iface = &cfg.interfaces[0];
    assert_eq!(iface.interface_number, 0);
    assert_eq!(iface.interface_class, 3);
    assert_eq!(iface.interface_subclass, 1);
    assert_eq!(iface.interface_protocol, 1);
    assert_eq!(iface.endpoints.len(), 2);

    assert_eq!(iface.endpoints[0].endpoint_address, 0x81);
    assert_eq!(iface.endpoints[0].direction, UsbDirection::In);
    assert_eq!(iface.endpoints[0].transfer_type, UsbTransferType::Interrupt);
    assert_eq!(iface.endpoints[0].max_packet_size, 8);
    assert_eq!(iface.endpoints[0].interval, 10);

    assert_eq!(iface.endpoints[1].endpoint_address, 0x02);
    assert_eq!(iface.endpoints[1].direction, UsbDirection::Out);
    assert_eq!(iface.endpoints[1].transfer_type, UsbTransferType::Bulk);
    assert_eq!(iface.endpoints[1].max_packet_size, 64);

    let roundtrip: libusb_rs::UsbConfigDescriptor =
        serde_json::from_str(&serde_json::to_string(&cfg).expect("serialize config"))
            .expect("deserialize config");
    assert_eq!(roundtrip, cfg);
}

#[test]
fn usb_3_0_superspeed_stream_with_device_descriptor_and_companion_decodes() {
    #[rustfmt::skip]
    let sysfs_stream: Vec<u8> = vec![
        // Device descriptor (18 bytes, bcdUSB = 0x0310, VID = 0x1D6B, PID = 0x0003, numConfigs = 1)
        0x12, 0x01, 0x10, 0x03, 0x09, 0x00, 0x03, 0x09,
        0x6B, 0x1D, 0x03, 0x00, 0x00, 0x01, 0x01, 0x02, 0x03, 0x01,
        // Config descriptor (9 bytes, wTotalLength = 31, selfPowered=1, bMaxPower=10 -> 80 mA at USB 3.x)
        0x09, 0x02, 31, 0x00, 0x01, 0x01, 0x00, 0xC0, 10,
        // Interface 0 (9 bytes, Vendor-specific 0xFF)
        0x09, 0x04, 0x00, 0x00, 0x01, 0xFF, 0x00, 0x00, 0x00,
        // Endpoint 0x81 Bulk IN maxPacket=1024 (7 bytes)
        0x07, 0x05, 0x81, 0x02, 0x00, 0x04, 0x00,
        // SuperSpeed Endpoint Companion (6 bytes, type=0x30)
        0x06, 0x30, 0x0F, 0x00, 0x00, 0x00,
    ];

    let (dev, cfgs) = parse_sysfs_descriptors(&sysfs_stream).expect("parse USB 3.1 sysfs stream");
    assert_eq!(dev.usb_version, 0x0310);
    assert_eq!(dev.max_packet_size_0, 512);
    assert_eq!(dev.vendor_id, 0x1D6B);
    assert_eq!(dev.product_id, 0x0003);
    assert_eq!(cfgs.len(), 1);
    assert!(cfgs[0].self_powered);
    assert_eq!(cfgs[0].max_power_ma, 80);
    assert_eq!(cfgs[0].interfaces[0].endpoints[0].max_packet_size, 1024);
}

#[test]
fn usb_2_0_device_descriptor_keeps_direct_max_packet_size_0_and_invalid_usb3_exponent_rejected() {
    #[rustfmt::skip]
    let usb2_sysfs: Vec<u8> = vec![
        // Device descriptor (18 bytes, bcdUSB = 0x0200, bMaxPacketSize0 = 64, numConfigs = 1)
        0x12, 0x01, 0x00, 0x02, 0x09, 0x00, 0x01, 64,
        0x6B, 0x1D, 0x02, 0x00, 0x00, 0x01, 0x01, 0x02, 0x03, 0x01,
        // Minimal valid config descriptor (9 bytes, bMaxPower = 50 -> 100 mA at USB 2.0)
        0x09, 0x02, 0x09, 0x00, 0x00, 0x01, 0x00, 0xA0, 50,
    ];
    let (dev, cfgs) = parse_sysfs_descriptors(&usb2_sysfs).expect("parse USB 2.0 sysfs stream");
    assert_eq!(dev.usb_version, 0x0200);
    assert_eq!(dev.max_packet_size_0, 64);
    assert_eq!(cfgs.len(), 1);
    assert_eq!(cfgs[0].max_power_ma, 100);

    let mut bad_usb3 = usb2_sysfs;
    bad_usb3[2] = 0x10;
    bad_usb3[3] = 0x03;
    bad_usb3[7] = 0x08;
    assert!(matches!(parse_sysfs_descriptors(&bad_usb3), Err(UsbError::InvalidInput(_))));
}

#[test]
fn versioned_config_descriptor_scales_superspeed_power_correctly() {
    #[rustfmt::skip]
    let superspeed_cfg: Vec<u8> = vec![
        0x09, 0x02, 31, 0x00, 0x01, 0x01, 0x00, 0xC0, 10,
        0x09, 0x04, 0x00, 0x00, 0x01, 0xFF, 0x00, 0x00, 0x00,
        0x07, 0x05, 0x81, 0x02, 0x00, 0x04, 0x00,
        0x06, 0x30, 0x0F, 0x00, 0x00, 0x00,
    ];

    let cfg_v3 = parse_config_descriptor_with_usb_version(&superspeed_cfg, 0x0310)
        .expect("parse SuperSpeed config with bcdUSB = 0x0310");
    assert_eq!(cfg_v3.max_power_ma, 80);
    assert_eq!(cfg_v3.interfaces[0].endpoints[0].max_packet_size, 1024);

    let cfg_default = parse_config_descriptor(&superspeed_cfg).expect("parse default USB 2.0");
    assert_eq!(cfg_default.max_power_ma, 20);

    let usb2_cfg = [0x09, 0x02, 0x09, 0x00, 0x00, 0x01, 0x00, 0xA0, 50];
    let parsed_v2 = parse_config_descriptor_with_usb_version(&usb2_cfg, 0x0200)
        .expect("parse USB 2.0 config with bcdUSB = 0x0200");
    assert_eq!(parsed_v2.max_power_ma, 100);
    let parsed_default_v2 = parse_config_descriptor(&usb2_cfg).expect("parse USB 2.0 default");
    assert_eq!(parsed_default_v2.max_power_ma, 100);
}

#[test]
fn superspeed_and_usb2_endpoint_max_packet_size_mask_matches_nusb() {
    #[rustfmt::skip]
    let build_superspeed_cfg = |w_max_packet_size: u16| -> Vec<u8> {
        let [mps_lo, mps_hi] = w_max_packet_size.to_le_bytes();
        vec![
            0x09, 0x02, 31, 0x00, 0x01, 0x01, 0x00, 0xC0, 10,
            0x09, 0x04, 0x00, 0x00, 0x01, 0xFF, 0x00, 0x00, 0x00,
            0x07, 0x05, 0x81, 0x02, mps_lo, mps_hi, 0x00,
            0x06, 0x30, 0x0F, 0x00, 0x00, 0x00,
        ]
    };

    for raw_mps in [0x0400u16, 0x8400u16] {
        let cfg_bytes = build_superspeed_cfg(raw_mps);
        let parsed = parse_config_descriptor_with_usb_version(&cfg_bytes, 0x0310)
            .expect("parse SuperSpeed configuration descriptor");
        assert_eq!(parsed.max_power_ma, 80, "bMaxPower scaling for USB 3.x must stay 8 mA/unit");
        assert_eq!(
            parsed.interfaces[0].endpoints[0].max_packet_size, 1024,
            "wMaxPacketSize=0x{raw_mps:04x} must mask reserved high bits to 1024"
        );

        #[rustfmt::skip]
        let mut sysfs = vec![
            0x12, 0x01, 0x10, 0x03, 0x09, 0x00, 0x03, 0x09,
            0x6B, 0x1D, 0x03, 0x00, 0x00, 0x01, 0x01, 0x02, 0x03, 0x01,
        ];
        sysfs.extend_from_slice(&cfg_bytes);
        let (_dev, cfgs) = parse_sysfs_descriptors(&sysfs).expect("parse SuperSpeed sysfs stream");
        assert_eq!(cfgs[0].interfaces[0].endpoints[0].max_packet_size, 1024);

        #[cfg(any(
            target_os = "linux",
            target_os = "android",
            target_os = "windows",
            target_os = "macos"
        ))]
        {
            let nusb_cfg = nusb::descriptors::ConfigurationDescriptor::new(&cfg_bytes)
                .expect("nusb parses configuration descriptor");
            let nusb_ep = nusb_cfg
                .interface_alt_settings()
                .next()
                .and_then(|alt| alt.endpoints().next())
                .expect("nusb parses endpoint descriptor");
            assert_eq!(
                parsed.interfaces[0].endpoints[0].max_packet_size,
                u16::try_from(nusb_ep.max_packet_size()).unwrap()
            );
        }
    }

    #[rustfmt::skip]
    let usb2_high_bw: Vec<u8> = vec![
        0x09, 0x02, 25, 0x00, 0x01, 0x01, 0x00, 0xA0, 50,
        0x09, 0x04, 0x00, 0x00, 0x01, 0xFF, 0x00, 0x00, 0x00,
        0x07, 0x05, 0x81, 0x01, 0x00, 0x14, 0x01,
    ];
    let parsed_usb2 = parse_config_descriptor_with_usb_version(&usb2_high_bw, 0x0200)
        .expect("parse USB 2.0 high-bandwidth descriptor");
    assert_eq!(parsed_usb2.max_power_ma, 100);
    assert_eq!(parsed_usb2.interfaces[0].endpoints[0].max_packet_size, 1024);
}

#[test]
fn parse_sysfs_descriptors_rejects_truncated_and_mismatched_config_counts() {
    #[rustfmt::skip]
    let dev_only: Vec<u8> = vec![
        0x12, 0x01, 0x10, 0x03, 0x09, 0x00, 0x03, 0x09,
        0x6B, 0x1D, 0x03, 0x00, 0x00, 0x01, 0x01, 0x02, 0x03, 0x01,
    ];
    let single_cfg: Vec<u8> = vec![0x09, 0x02, 0x09, 0x00, 0x00, 0x01, 0x00, 0xC0, 10];

    assert!(matches!(parse_sysfs_descriptors(&dev_only), Err(UsbError::InvalidInput(_))));

    let mut zero_cfg_dev = dev_only.clone();
    zero_cfg_dev[17] = 0;
    assert!(matches!(parse_sysfs_descriptors(&zero_cfg_dev), Err(UsbError::InvalidInput(_))));

    let mut expects_two = dev_only.clone();
    expects_two[17] = 2;
    expects_two.extend_from_slice(&single_cfg);
    assert!(matches!(parse_sysfs_descriptors(&expects_two), Err(UsbError::InvalidInput(_))));

    let mut has_extra = dev_only.clone();
    has_extra.extend_from_slice(&single_cfg);
    has_extra.extend_from_slice(&single_cfg);
    assert!(matches!(parse_sysfs_descriptors(&has_extra), Err(UsbError::InvalidInput(_))));

    let mut valid = dev_only;
    valid.extend_from_slice(&single_cfg);
    let (dev, cfgs) = parse_sysfs_descriptors(&valid).expect("matching config count succeeds");
    assert_eq!(dev.num_configurations, 1);
    assert_eq!(dev.max_packet_size_0, 512);
    assert_eq!(cfgs.len(), 1);
}

#[test]
fn malformed_and_truncated_descriptors_are_rejected() {
    assert!(parse_config_descriptor(&[]).is_err());
    assert!(parse_config_descriptor(&[0x09, 0x01, 0x00, 0x00, 0, 0, 0, 0, 0]).is_err());
    assert!(parse_config_descriptor(&[0x09, 0x02, 32, 0x00, 1, 1, 0, 0x80, 50]).is_err());
    assert!(parse_config_descriptor(&[0x09, 0x02, 12, 0x00, 1, 1, 0, 0x80, 50, 0x00, 0x04, 0x00]).is_err());
    assert!(
        parse_config_descriptor(&[
            0x09, 0x02, 16, 0x00, 1, 1, 0, 0x80, 50, 0x07, 0x05, 0x81, 0x02, 0x40, 0x00, 0x00
        ])
        .is_err()
    );
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
#[tokio::test]
async fn watch_devices_stream_starts_and_stops_cleanly() {
    let (mut rx, stop_flag) = start_hotplug_stream().expect("start hotplug watcher");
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
    let (rx, stop_flag) = start_hotplug_stream().expect("start hotplug watcher");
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

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
#[tokio::test]
async fn unsupported_platform_returns_unsupported_for_enumeration_open_and_watch() {
    let list_err = list_devices()
        .await
        .expect_err("list_devices must return Unsupported on unsupported platforms");
    assert!(matches!(list_err, UsbError::Unsupported(_)));

    let Err(open_err) = UsbDevice::open("usb-0").await else {
        panic!("open must return Unsupported on unsupported platforms");
    };
    assert!(matches!(open_err, UsbError::Unsupported(_)));

    let watch_err = start_hotplug_stream()
        .expect_err("start_hotplug_stream must return Unsupported on unsupported platforms");
    assert!(matches!(watch_err, UsbError::Unsupported(_)));
}
