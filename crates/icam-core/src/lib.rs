//! Lõi kết nối, quét thiết bị, thống kê luồng và điều phối phiên cho `Icam-server`.

mod discovery;
mod jitter;
mod pipeline;
mod queue;
mod session;
mod stats;
mod transport;

pub use discovery::{
    DeviceTransport, DiscoveredDevice, discover_all, discover_usb, discover_wifi_avahi,
    parse_avahi_browse_output,
};
pub use jitter::{AudioChunk, JitterBuffer, JitterStep};
pub use queue::BoundedMediaQueue;
pub use session::{
    AudioSink, ConnectTarget, NullAudioSink, NullVideoSink, SessionConfig, SessionController,
    SessionState, StreamSession, USB_AUDIO_BUFFER, VideoSink, WIFI_AUDIO_BUFFER,
};
pub use stats::{AudioLevel, SessionSnapshot, StatsTracker, StreamStats, compute_pcm_s16le_level};
pub use transport::{
    DEFAULT_CONNECT_TIMEOUT, StreamEndpoint, TransportError, USBMUXD_SOCKET_PATH, UsbmuxDevice,
    build_connect_plist, build_list_devices_plist, connect_iproxy_fallback, connect_tcp,
    connect_usbmux, list_usbmux_devices, parse_list_devices_xml, parse_result_code_xml,
    parse_socket_addr, port_to_usbmuxd,
};
