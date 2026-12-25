//! Giao thức khung nhị phân 24-byte big-endian và thông điệp điều khiển JSON cho Icam (v1).

mod control;
mod frame;
mod header;

pub use control::{
    AudioMode, CameraLens, ControlMessage, DEFAULT_AUDIO_CODEC, DEFAULT_AUDIO_SAMPLE_RATE,
    HelloPayload, SetAudioPayload, SetCameraPayload, SetDimScreenPayload, SetVideoPayload,
    StatusPayload, StreamOrientation, VideoPreset,
};
pub use frame::{
    PacketFrame, encode_control_frame, encode_heartbeat_frame, read_frame, write_frame,
};
pub use header::{
    Codec, DEFAULT_PORT, FLAG_CONFIG, FLAG_END_OF_STREAM, FLAG_KEYFRAME, HEADER_SIZE, MAGIC,
    MAX_PAYLOAD_LEN, PROTOCOL_VERSION, PacketHeader, ProtocolError, StreamKind,
};
