use std::error::Error;
use std::fmt;
use std::io::{self, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use icam_protocol::DEFAULT_PORT;

/// Đường dẫn Unix domain socket mặc định của `usbmuxd` trên Linux.
pub const USBMUXD_SOCKET_PATH: &str = "/var/run/usbmuxd";

/// Timeout kết nối mặc định.
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

const USBMUXD_HEADER_SIZE: usize = 16;
const USBMUXD_VERSION_PLIST: u32 = 1;
const USBMUXD_MSG_PLIST: u32 = 8;

/// Chuyển cổng TCP host-order sang giá trị integer network-byte-order mà `usbmuxd` yêu cầu.
/// Ví dụ: `54321` (`0xD431`) -> `12756` (`0x31D4`).
pub const fn port_to_usbmuxd(port: u16) -> u16 {
    ((port & 0xFF) << 8) | ((port >> 8) & 0xFF)
}

/// Thiết bị iOS phát hiện qua `usbmuxd`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbmuxDevice {
    pub device_id: u32,
    pub serial_number: String,
    pub connection_type: String,
}

/// Lỗi kết nối tầng vận chuyển.
#[derive(Debug)]
pub enum TransportError {
    Io(io::Error),
    InvalidAddress(String),
    Usbmux(String),
    DeviceNotFound(String),
    ConnectRejected { code: u32 },
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "lỗi I/O: {err}"),
            Self::InvalidAddress(addr) => write!(f, "địa chỉ không hợp lệ: {addr}"),
            Self::Usbmux(msg) => write!(f, "lỗi usbmuxd: {msg}"),
            Self::DeviceNotFound(msg) => write!(f, "không tìm thấy iPhone: {msg}"),
            Self::ConnectRejected { code } => {
                write!(f, "usbmuxd từ chối kết nối (mã lỗi {code})")
            }
        }
    }
}

impl Error for TransportError {}

impl From<io::Error> for TransportError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

/// Kênh luồng byte hai chiều dùng chung cho Wi-Fi TCP và USB `usbmuxd`.
#[derive(Debug)]
pub struct StreamEndpoint {
    inner: EndpointInner,
    label: String,
}

#[derive(Debug)]
enum EndpointInner {
    Tcp(TcpStream),
    #[cfg(unix)]
    Unix(UnixStream),
}

impl StreamEndpoint {
    pub fn from_tcp(stream: TcpStream, label: String) -> Self {
        Self {
            inner: EndpointInner::Tcp(stream),
            label,
        }
    }

    #[cfg(unix)]
    pub fn from_unix(stream: UnixStream, label: String) -> Self {
        Self {
            inner: EndpointInner::Unix(stream),
            label,
        }
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn try_clone(&self) -> io::Result<Self> {
        let inner = match &self.inner {
            EndpointInner::Tcp(stream) => EndpointInner::Tcp(stream.try_clone()?),
            #[cfg(unix)]
            EndpointInner::Unix(stream) => EndpointInner::Unix(stream.try_clone()?),
        };
        Ok(Self {
            inner,
            label: self.label.clone(),
        })
    }

    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match &self.inner {
            EndpointInner::Tcp(stream) => stream.set_read_timeout(timeout),
            #[cfg(unix)]
            EndpointInner::Unix(stream) => stream.set_read_timeout(timeout),
        }
    }

    pub fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match &self.inner {
            EndpointInner::Tcp(stream) => stream.set_write_timeout(timeout),
            #[cfg(unix)]
            EndpointInner::Unix(stream) => stream.set_write_timeout(timeout),
        }
    }
}

impl Read for StreamEndpoint {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match &mut self.inner {
            EndpointInner::Tcp(stream) => stream.read(buf),
            #[cfg(unix)]
            EndpointInner::Unix(stream) => stream.read(buf),
        }
    }
}

impl Write for StreamEndpoint {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match &mut self.inner {
            EndpointInner::Tcp(stream) => stream.write(buf),
            #[cfg(unix)]
            EndpointInner::Unix(stream) => stream.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match &mut self.inner {
            EndpointInner::Tcp(stream) => stream.flush(),
            #[cfg(unix)]
            EndpointInner::Unix(stream) => stream.flush(),
        }
    }
}

/// Phân tích chuỗi địa chỉ `IP`, `IP:PORT`, hoặc `[IPv6]:PORT` thành `SocketAddr`.
pub fn parse_socket_addr(input: &str) -> Result<SocketAddr, TransportError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(TransportError::InvalidAddress(
            "chuỗi địa chỉ rỗng".to_string(),
        ));
    }
    if let Ok(addr) = trimmed.parse::<SocketAddr>() {
        return Ok(addr);
    }
    if let Ok(ip) = trimmed.parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, DEFAULT_PORT));
    }
    Err(TransportError::InvalidAddress(trimmed.to_string()))
}

/// Kết nối Wi-Fi TCP với `TCP_NODELAY`.
pub fn connect_tcp(addr: &str, timeout: Duration) -> Result<StreamEndpoint, TransportError> {
    let socket_addr = parse_socket_addr(addr)?;
    let stream = TcpStream::connect_timeout(&socket_addr, timeout)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    Ok(StreamEndpoint::from_tcp(
        stream,
        format!("wifi://{socket_addr}"),
    ))
}

/// Kết nối dự phòng qua `iproxy` tại `127.0.0.1:<port>`.
pub fn connect_iproxy_fallback(
    port: u16,
    timeout: Duration,
) -> Result<StreamEndpoint, TransportError> {
    let addr = format!("127.0.0.1:{port}");
    let socket_addr = parse_socket_addr(&addr)?;
    let stream = TcpStream::connect_timeout(&socket_addr, timeout)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    Ok(StreamEndpoint::from_tcp(
        stream,
        format!("iproxy://{socket_addr}"),
    ))
}

/// Tạo XML plist yêu cầu `ListDevices` gửi cho `usbmuxd`.
pub fn build_list_devices_plist() -> String {
    concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" ",
        "\"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n",
        "<plist version=\"1.0\">\n",
        "<dict>\n",
        "  <key>MessageType</key>\n",
        "  <string>ListDevices</string>\n",
        "  <key>ClientVersionString</key>\n",
        "  <string>icam-server</string>\n",
        "  <key>ProgName</key>\n",
        "  <string>icam-server</string>\n",
        "</dict>\n",
        "</plist>\n",
    )
    .to_string()
}

/// Tạo XML plist yêu cầu `Connect` tới thiết bị và cổng TCP trên iPhone.
pub fn build_connect_plist(device_id: u32, port: u16) -> String {
    let mux_port = port_to_usbmuxd(port);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n\
<dict>\n\
  <key>MessageType</key>\n\
  <string>Connect</string>\n\
  <key>ClientVersionString</key>\n\
  <string>icam-server</string>\n\
  <key>ProgName</key>\n\
  <string>icam-server</string>\n\
  <key>DeviceID</key>\n\
  <integer>{device_id}</integer>\n\
  <key>PortNumber</key>\n\
  <integer>{mux_port}</integer>\n\
</dict>\n\
</plist>\n"
    )
}

fn encode_usbmuxd_packet(payload: &str, tag: u32) -> Result<Vec<u8>, TransportError> {
    let total_len = u32::try_from(USBMUXD_HEADER_SIZE + payload.len())
        .map_err(|_| TransportError::Usbmux("gói plist quá lớn".to_string()))?;
    let mut packet = Vec::with_capacity(total_len as usize);
    packet.extend_from_slice(&total_len.to_le_bytes());
    packet.extend_from_slice(&USBMUXD_VERSION_PLIST.to_le_bytes());
    packet.extend_from_slice(&USBMUXD_MSG_PLIST.to_le_bytes());
    packet.extend_from_slice(&tag.to_le_bytes());
    packet.extend_from_slice(payload.as_bytes());
    Ok(packet)
}

fn decode_usbmuxd_header(bytes: &[u8; USBMUXD_HEADER_SIZE]) -> (u32, u32, u32, u32) {
    let length = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    let message = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    let tag = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    (length, version, message, tag)
}

#[cfg(unix)]
fn send_and_recv_plist(
    stream: &mut UnixStream,
    xml: &str,
    tag: u32,
) -> Result<String, TransportError> {
    let packet = encode_usbmuxd_packet(xml, tag)?;
    stream.write_all(&packet)?;
    stream.flush()?;

    let mut header_buf = [0u8; USBMUXD_HEADER_SIZE];
    stream.read_exact(&mut header_buf)?;
    let (total_len, _version, msg_type, _tag) = decode_usbmuxd_header(&header_buf);
    if msg_type != USBMUXD_MSG_PLIST {
        return Err(TransportError::Usbmux(format!(
            "loại phản hồi không phải plist: {msg_type}"
        )));
    }
    let body_len = (total_len as usize)
        .checked_sub(USBMUXD_HEADER_SIZE)
        .ok_or_else(|| TransportError::Usbmux("độ dài phản hồi không hợp lệ".to_string()))?;
    if body_len > 4 * 1024 * 1024 {
        return Err(TransportError::Usbmux("phản hồi plist quá lớn".to_string()));
    }
    let mut body = vec![0u8; body_len];
    stream.read_exact(&mut body)?;
    String::from_utf8(body)
        .map_err(|err| TransportError::Usbmux(format!("plist không phải UTF-8: {err}")))
}

/// Liệt kê các iPhone đang kết nối qua `usbmuxd`.
#[cfg(unix)]
pub fn list_usbmux_devices(socket_path: &Path) -> Result<Vec<UsbmuxDevice>, TransportError> {
    let mut stream = UnixStream::connect(socket_path)?;
    stream.set_read_timeout(Some(DEFAULT_CONNECT_TIMEOUT))?;
    stream.set_write_timeout(Some(DEFAULT_CONNECT_TIMEOUT))?;
    let reply = send_and_recv_plist(&mut stream, &build_list_devices_plist(), 1)?;
    parse_list_devices_xml(&reply)
}

#[cfg(not(unix))]
pub fn list_usbmux_devices(_socket_path: &Path) -> Result<Vec<UsbmuxDevice>, TransportError> {
    Err(TransportError::Usbmux(
        "usbmuxd chỉ hỗ trợ trên Unix/Linux".to_string(),
    ))
}

/// Mở luồng TCP xuyên qua cáp USB tới app Icam trên iPhone bằng `usbmuxd`.
#[cfg(unix)]
pub fn connect_usbmux(
    socket_path: &Path,
    serial: Option<&str>,
    port: u16,
) -> Result<StreamEndpoint, TransportError> {
    let devices = list_usbmux_devices(socket_path)?;
    let selected = pick_usbmux_device(&devices, serial)?;

    let mut stream = UnixStream::connect(socket_path)?;
    stream.set_read_timeout(Some(DEFAULT_CONNECT_TIMEOUT))?;
    stream.set_write_timeout(Some(DEFAULT_CONNECT_TIMEOUT))?;

    let plist = build_connect_plist(selected.device_id, port);
    let reply = send_and_recv_plist(&mut stream, &plist, 2)?;
    let code = parse_result_code_xml(&reply)?;
    if code != 0 {
        return Err(TransportError::ConnectRejected { code });
    }

    let label = format!("usb://{}:{port}", selected.serial_number);
    Ok(StreamEndpoint::from_unix(stream, label))
}

#[cfg(not(unix))]
pub fn connect_usbmux(
    _socket_path: &Path,
    _serial: Option<&str>,
    _port: u16,
) -> Result<StreamEndpoint, TransportError> {
    Err(TransportError::Usbmux(
        "usbmuxd chỉ hỗ trợ trên Unix/Linux".to_string(),
    ))
}

#[cfg(unix)]
fn pick_usbmux_device<'a>(
    devices: &'a [UsbmuxDevice],
    serial: Option<&str>,
) -> Result<&'a UsbmuxDevice, TransportError> {
    if let Some(target) = serial {
        return devices
            .iter()
            .find(|dev| dev.serial_number == target)
            .ok_or_else(|| TransportError::DeviceNotFound(format!("serial {target}")));
    }
    devices
        .iter()
        .find(|dev| dev.connection_type.eq_ignore_ascii_case("USB"))
        .or_else(|| devices.first())
        .ok_or_else(|| TransportError::DeviceNotFound("không có thiết bị USB nào".to_string()))
}

fn unescape_xml(input: &str) -> String {
    input
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn extract_tag_value<'a>(input: &'a str, tag: &str) -> Option<(&'a str, &'a str)> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = input.find(&open)? + open.len();
    let rest = &input[start..];
    let end = rest.find(&close)?;
    Some((rest[..end].trim(), &rest[end + close.len()..]))
}

/// Phân tích mã lỗi `Number` từ plist phản hồi `Result` của `usbmuxd`.
pub fn parse_result_code_xml(xml: &str) -> Result<u32, TransportError> {
    let mut cursor = xml;
    while let Some((key, after_key)) = extract_tag_value(cursor, "key") {
        if key == "Number" {
            let (raw, _) = extract_tag_value(after_key, "integer")
                .ok_or_else(|| TransportError::Usbmux("thiếu giá trị Number".to_string()))?;
            return raw
                .parse::<u32>()
                .map_err(|_| TransportError::Usbmux(format!("mã lỗi không hợp lệ: {raw}")));
        }
        cursor = after_key;
    }
    Err(TransportError::Usbmux(
        "không tìm thấy khóa Number trong phản hồi".to_string(),
    ))
}

/// Phân tích danh sách thiết bị từ phản hồi XML plist `ListDevices` của `usbmuxd`.
pub fn parse_list_devices_xml(xml: &str) -> Result<Vec<UsbmuxDevice>, TransportError> {
    let mut devices = Vec::new();
    let mut cursor = if let Some(list_pos) = xml.find("<key>DeviceList</key>") {
        let after_key = &xml[list_pos + "<key>DeviceList</key>".len()..];
        if let Some((array_body, _)) = extract_tag_value(after_key, "array") {
            array_body
        } else {
            return Ok(devices);
        }
    } else {
        xml
    };

    while let Some(dict_start) = cursor.find("<dict>") {
        let slice = &cursor[dict_start + "<dict>".len()..];
        let Some((dict_body, after_dict)) = split_balanced_dict(slice) else {
            break;
        };
        if let Some(device) = parse_device_dict(dict_body) {
            devices.push(device);
        }
        cursor = after_dict;
    }

    Ok(devices)
}

fn split_balanced_dict(input: &str) -> Option<(&str, &str)> {
    let mut depth: usize = 1;
    let mut pos: usize = 0;

    while pos < input.len() {
        let rest = &input[pos..];
        let next_open = rest.find("<dict>");
        let next_close = rest.find("</dict>");
        match (next_open, next_close) {
            (Some(open), Some(close)) if open < close => {
                depth += 1;
                pos += open + "<dict>".len();
            }
            (_, Some(close)) => {
                depth -= 1;
                if depth == 0 {
                    return Some((
                        &input[..pos + close],
                        &input[pos + close + "</dict>".len()..],
                    ));
                }
                pos += close + "</dict>".len();
            }
            _ => return None,
        }
    }

    None
}

fn parse_device_dict(dict_body: &str) -> Option<UsbmuxDevice> {
    // Bỏ qua dict gốc chứa DeviceList để không tạo bản ghi trùng lặp.
    if dict_body.contains("<key>DeviceList</key>") {
        return None;
    }

    let mut device_id: Option<u32> = None;
    let mut serial_number: Option<String> = None;
    let mut connection_type = String::from("USB");
    let mut cursor = dict_body;

    while let Some((key, after_key)) = extract_tag_value(cursor, "key") {
        match key {
            "DeviceID" => {
                if let Some((raw, rest)) = extract_tag_value(after_key, "integer") {
                    if device_id.is_none() {
                        device_id = raw.parse::<u32>().ok();
                    }
                    cursor = rest;
                    continue;
                }
            }
            "SerialNumber" => {
                if let Some((raw, rest)) = extract_tag_value(after_key, "string") {
                    serial_number = Some(unescape_xml(raw));
                    cursor = rest;
                    continue;
                }
            }
            "ConnectionType" => {
                if let Some((raw, rest)) = extract_tag_value(after_key, "string") {
                    connection_type = unescape_xml(raw);
                    cursor = rest;
                    continue;
                }
            }
            _ => {}
        }
        cursor = after_key;
    }

    Some(UsbmuxDevice {
        device_id: device_id?,
        serial_number: serial_number?,
        connection_type,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_port_to_usbmuxd_network_byte_order() {
        assert_eq!(port_to_usbmuxd(54321), 12756);
        assert_eq!(port_to_usbmuxd(54321), 0x31D4);
        assert_eq!(port_to_usbmuxd(0x1234), 0x3412);
        assert_eq!(port_to_usbmuxd(port_to_usbmuxd(54321)), 54321);
    }

    #[test]
    fn encodes_and_decodes_usbmuxd_header() {
        let packet = encode_usbmuxd_packet("<plist/>", 7).expect("encode header");
        assert_eq!(packet.len(), USBMUXD_HEADER_SIZE + 8);
        let header: [u8; USBMUXD_HEADER_SIZE] = packet[..USBMUXD_HEADER_SIZE]
            .try_into()
            .expect("16 byte header");
        let (len, ver, msg, tag) = decode_usbmuxd_header(&header);
        assert_eq!(len as usize, packet.len());
        assert_eq!(ver, USBMUXD_VERSION_PLIST);
        assert_eq!(msg, USBMUXD_MSG_PLIST);
        assert_eq!(tag, 7);
    }

    #[test]
    fn builds_connect_plist_with_swapped_port() {
        let xml = build_connect_plist(3, 54321);
        assert!(xml.contains("<string>Connect</string>"));
        assert!(xml.contains("<integer>3</integer>"));
        assert!(xml.contains("<integer>12756</integer>"));
    }

    #[test]
    fn parses_list_devices_plist() {
        let xml = r#"
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>DeviceList</key>
  <array>
    <dict>
      <key>DeviceID</key>
      <integer>4</integer>
      <key>MessageType</key>
      <string>Attached</string>
      <key>Properties</key>
      <dict>
        <key>ConnectionType</key>
        <string>USB</string>
        <key>DeviceID</key>
        <integer>4</integer>
        <key>SerialNumber</key>
        <string>00008110-0011223344556677</string>
      </dict>
    </dict>
  </array>
</dict>
</plist>
"#;
        let devices = parse_list_devices_xml(xml).expect("parse devices");
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].device_id, 4);
        assert_eq!(devices[0].serial_number, "00008110-0011223344556677");
        assert_eq!(devices[0].connection_type, "USB");
    }

    #[test]
    fn parses_result_code_plist() {
        let ok = "<dict><key>MessageType</key><string>Result</string><key>Number</key><integer>0</integer></dict>";
        assert_eq!(parse_result_code_xml(ok).expect("parse ok"), 0);

        let refused = "<dict><key>MessageType</key><string>Result</string><key>Number</key><integer>3</integer></dict>";
        assert_eq!(parse_result_code_xml(refused).expect("parse err"), 3);
    }

    #[test]
    fn parses_wifi_addresses() {
        assert_eq!(
            parse_socket_addr("192.168.1.50").expect("ip only"),
            "192.168.1.50:54321".parse().expect("expected")
        );
        assert_eq!(
            parse_socket_addr("192.168.1.50:55000").expect("ip port"),
            "192.168.1.50:55000".parse().expect("expected")
        );
        assert_eq!(
            parse_socket_addr("[::1]:54321").expect("ipv6"),
            "[::1]:54321".parse().expect("expected")
        );
        assert!(parse_socket_addr("").is_err());
    }
}
