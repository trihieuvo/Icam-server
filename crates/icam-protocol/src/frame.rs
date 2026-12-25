use std::io::{self, Read, Write};

use crate::control::ControlMessage;
use crate::header::{Codec, HEADER_SIZE, PacketHeader, ProtocolError, StreamKind};

/// Một gói tin hoàn chỉnh gồm header 24 byte và payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PacketFrame {
    pub header: PacketHeader,
    pub payload: Vec<u8>,
}

impl PacketFrame {
    pub fn new(header: PacketHeader, payload: Vec<u8>) -> Result<Self, ProtocolError> {
        let mut header = header;
        header.payload_len =
            u32::try_from(payload.len()).map_err(|_| ProtocolError::PayloadTooLarge(u32::MAX))?;
        header.validate()?;
        Ok(Self { header, payload })
    }
}

/// Tạo frame điều khiển JSON UTF-8.
pub fn encode_control_frame(
    sequence: u32,
    pts_us: u64,
    message: &ControlMessage,
) -> Result<PacketFrame, ProtocolError> {
    let payload = message.to_json_bytes()?;
    let payload_len =
        u32::try_from(payload.len()).map_err(|_| ProtocolError::PayloadTooLarge(u32::MAX))?;
    let header = PacketHeader::new(
        StreamKind::Control,
        Codec::JsonUtf8,
        0,
        sequence,
        pts_us,
        payload_len,
    );
    header.validate()?;
    Ok(PacketFrame { header, payload })
}

/// Tạo frame heartbeat rỗng.
pub const fn encode_heartbeat_frame(sequence: u32, pts_us: u64) -> PacketFrame {
    PacketFrame {
        header: PacketHeader::new(StreamKind::Heartbeat, Codec::None, 0, sequence, pts_us, 0),
        payload: Vec::new(),
    }
}

/// Đọc đúng một frame từ luồng byte.
pub fn read_frame<R: Read>(reader: &mut R) -> io::Result<PacketFrame> {
    let mut header_buf = [0u8; HEADER_SIZE];
    reader.read_exact(&mut header_buf)?;
    let header = PacketHeader::decode(&header_buf)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;

    let payload_len = header.payload_len as usize;
    let mut payload = vec![0u8; payload_len];
    if payload_len > 0 {
        reader.read_exact(&mut payload)?;
    }

    Ok(PacketFrame { header, payload })
}

/// Ghi đúng một frame ra luồng byte.
pub fn write_frame<W: Write>(writer: &mut W, frame: &PacketFrame) -> io::Result<()> {
    let expected_len = u32::try_from(frame.payload.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "payload vượt u32"))?;
    let mut header = frame.header;
    header.payload_len = expected_len;
    let encoded = header
        .encode()
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err))?;
    writer.write_all(&encoded)?;
    if !frame.payload.is_empty() {
        writer.write_all(&frame.payload)?;
    }
    writer.flush()
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::control::CameraLens;

    #[test]
    fn roundtrips_control_frame_over_stream() {
        let msg = ControlMessage::set_lens(CameraLens::Telephoto);
        let frame = encode_control_frame(7, 50_000, &msg).expect("encode control frame");

        let mut wire = Vec::new();
        write_frame(&mut wire, &frame).expect("write frame");

        let mut cursor = Cursor::new(wire);
        let decoded = read_frame(&mut cursor).expect("read frame");
        assert_eq!(decoded, frame);

        let parsed =
            ControlMessage::from_json_bytes(&decoded.payload).expect("parse control payload");
        assert_eq!(parsed, msg);
    }

    #[test]
    fn roundtrips_heartbeat_frame() {
        let frame = encode_heartbeat_frame(99, 123_456);
        let mut wire = Vec::new();
        write_frame(&mut wire, &frame).expect("write heartbeat");
        assert_eq!(wire.len(), HEADER_SIZE);

        let decoded = read_frame(&mut Cursor::new(wire)).expect("read heartbeat");
        assert_eq!(decoded, frame);
    }
}
