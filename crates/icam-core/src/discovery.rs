use std::path::Path;
use std::process::{Command, Stdio};

use icam_protocol::DEFAULT_PORT;

use crate::transport::{USBMUXD_SOCKET_PATH, list_usbmux_devices};

/// Kênh vận chuyển của thiết bị được phát hiện.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceTransport {
    Usb,
    Wifi,
}

impl DeviceTransport {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Usb => "USB",
            Self::Wifi => "Wi-Fi",
        }
    }
}

/// Một thiết bị iPhone chạy app Icam tìm thấy qua USB hoặc mạng LAN.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredDevice {
    pub name: String,
    pub transport: DeviceTransport,
    pub address: String,
    pub port: u16,
    pub serial: Option<String>,
}

/// Giải mã escape dạng `\032` (dấu cách) trong output máy của `avahi-browse -rpt`.
fn unescape_avahi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut idx = 0;

    while idx < bytes.len() {
        if bytes[idx] == b'\\' && idx + 3 < bytes.len() {
            let digits = &input[idx + 1..idx + 4];
            if let Some(code) = digits.parse::<u8>().ok().filter(u8::is_ascii) {
                out.push(code as char);
                idx += 4;
                continue;
            }
        }
        let ch = input[idx..].chars().next().unwrap_or_default();
        out.push(ch);
        idx += ch.len_utf8();
    }

    out
}

/// Phân tích output của lệnh `avahi-browse -rpt _icam._tcp`.
pub fn parse_avahi_browse_output(output: &str) -> Vec<DiscoveredDevice> {
    let mut devices = Vec::new();

    for line in output.lines() {
        if !line.starts_with("=;") {
            continue;
        }
        let fields: Vec<&str> = line.split(';').collect();
        if fields.len() < 9 {
            continue;
        }
        let proto = fields[2];
        let name = unescape_avahi(fields[3]);
        let ip = fields[7].trim();
        let port = match fields[8].trim().parse::<u16>() {
            Ok(port) => port,
            Err(_) => continue,
        };
        if ip.is_empty() || (proto == "IPv6" && ip.starts_with("fe80:")) {
            continue;
        }

        let exists = devices
            .iter()
            .any(|dev: &DiscoveredDevice| dev.address == ip && dev.port == port);
        if exists {
            continue;
        }

        devices.push(DiscoveredDevice {
            name,
            transport: DeviceTransport::Wifi,
            address: ip.to_string(),
            port,
            serial: None,
        });
    }

    devices
}

/// Quét thiết bị iPhone phát `_icam._tcp` qua `avahi-browse` (nếu có sẵn trên Linux).
pub fn discover_wifi_avahi() -> Vec<DiscoveredDevice> {
    let output = Command::new("avahi-browse")
        .args(["-rpt", "_icam._tcp"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();

    match output {
        Ok(out) if out.status.success() => {
            let text = String::from_utf8_lossy(&out.stdout);
            parse_avahi_browse_output(&text)
        }
        _ => Vec::new(),
    }
}

/// Quét thiết bị iPhone cắm cáp USB qua `usbmuxd`.
pub fn discover_usb() -> Vec<DiscoveredDevice> {
    let Ok(list) = list_usbmux_devices(Path::new(USBMUXD_SOCKET_PATH)) else {
        return Vec::new();
    };

    list.into_iter()
        .map(|dev| DiscoveredDevice {
            name: format!("iPhone #{} ({})", dev.device_id, dev.connection_type),
            transport: DeviceTransport::Usb,
            address: dev.serial_number.clone(),
            port: DEFAULT_PORT,
            serial: Some(dev.serial_number),
        })
        .collect()
}

/// Quét đồng thời thiết bị qua USB và Wi-Fi LAN.
pub fn discover_all() -> Vec<DiscoveredDevice> {
    let mut devices = discover_usb();
    devices.extend(discover_wifi_avahi());
    devices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_avahi_resolved_lines_and_deduplicates() {
        let sample = "\
+;wlan0;IPv4;iPhone\\032cua\\032Hieu;_icam._tcp;local
=;wlan0;IPv4;iPhone\\032cua\\032Hieu;_icam._tcp;local;iPhone.local;192.168.1.42;54321;\"v=1\"
=;wlan0;IPv4;iPhone\\032cua\\032Hieu;_icam._tcp;local;iPhone.local;192.168.1.42;54321;\"v=1\"
=;wlan0;IPv6;iPhone\\032cua\\032Hieu;_icam._tcp;local;iPhone.local;fe80::1;54321;\"v=1\"
=;wlan0;IPv4;iPad\\032Pro;_icam._tcp;local;iPad.local;192.168.1.99;54322;\"v=1\"
";
        let found = parse_avahi_browse_output(sample);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "iPhone cua Hieu");
        assert_eq!(found[0].address, "192.168.1.42");
        assert_eq!(found[0].port, 54321);
        assert_eq!(found[0].transport, DeviceTransport::Wifi);
        assert_eq!(found[1].name, "iPad Pro");
        assert_eq!(found[1].address, "192.168.1.99");
        assert_eq!(found[1].port, 54322);
    }
}
