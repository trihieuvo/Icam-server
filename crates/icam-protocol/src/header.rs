use std::error::Error;
use std::fmt;

/// Magic ASCII bytes ở đầu mỗi frame (`"ICAM"`).
pub const MAGIC: [u8; 4] = *b"ICAM";

/// Phiên bản giao thức hiện tại.
pub const PROTOCOL_VERSION: u8 = 1;

/// Kích thước cố định của header (byte).
pub const HEADER_SIZE: usize = 24;

/// Giới hạn độ dài payload tối đa (16 MiB).
pub const MAX_PAYLOAD_LEN: u32 = 16 * 1024 * 1024;

/// Cổng TCP mặc định cho cả Wi-Fi LAN và USB (`usbmuxd`).
pub const DEFAULT_PORT: u16 = 54321;

/// Cờ frame chứa keyframe video (IDR).
pub const FLAG_KEYFRAME: u8 = 0x01;

/// Cờ frame chứa thông tin cấu hình (SPS/PPS).
pub const FLAG_CONFIG: u8 = 0x02;

/// Cờ kết thúc luồng.
pub const FLAG_END_OF_STREAM: u8 = 0x04;

/// Loại luồng bên trong frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum StreamKind {
    Video = 1,
    Audio = 2,
    Control = 3,
    Heartbeat = 4,
}

impl StreamKind {
    pub const fn from_byte(value: u8) -> Result<Self, ProtocolError> {
        match value {
            1 => Ok(Self::Video),
            2 => Ok(Self::Audio),
            3 => Ok(Self::Control),
            4 => Ok(Self::Heartbeat),
            other => Err(ProtocolError::UnknownStreamKind(other)),
        }
    }

    pub const fn as_byte(self) -> u8 {
        self as u8
    }
}

/// Mã định dạng dữ liệu bên trong payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Codec {
    None = 0,
    H264AnnexB = 1,
    HevcAnnexB = 2,
    PcmS16Le = 16,
    Opus = 17,
    JsonUtf8 = 32,
}

impl Codec {
    pub const fn from_byte(value: u8) -> Result<Self, ProtocolError> {
        match value {
            0 => Ok(Self::None),
            1 => Ok(Self::H264AnnexB),
            2 => Ok(Self::HevcAnnexB),
            16 => Ok(Self::PcmS16Le),
            17 => Ok(Self::Opus),
            32 => Ok(Self::JsonUtf8),
            other => Err(ProtocolError::UnknownCodec(other)),
        }
    }

    pub const fn as_byte(self) -> u8 {
        self as u8
    }

    /// Kiểm tra codec có khớp với loại luồng theo đặc tả Icam v1.
    pub const fn matches_kind(self, kind: StreamKind) -> bool {
        matches!(
            (kind, self),
            (StreamKind::Video, Self::H264AnnexB)
                | (StreamKind::Video, Self::HevcAnnexB)
                | (StreamKind::Audio, Self::PcmS16Le)
                | (StreamKind::Audio, Self::Opus)
                | (StreamKind::Control, Self::JsonUtf8)
                | (StreamKind::Heartbeat, Self::None)
        )
    }
}

/// Lỗi giải mã hoặc kiểm tra hợp lệ của giao thức Icam.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    BufferTooShort { expected: usize, actual: usize },
    InvalidMagic([u8; 4]),
    UnsupportedVersion(u8),
    UnknownStreamKind(u8),
    UnknownCodec(u8),
    CodecKindMismatch { kind: StreamKind, codec: Codec },
    PayloadTooLarge(u32),
    InvalidJson(String),
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BufferTooShort { expected, actual } => {
                write!(f, "header quá ngắn: cần {expected} byte, có {actual} byte")
            }
            Self::InvalidMagic(bytes) => {
                write!(
                    f,
                    "magic không hợp lệ: {:02X} {:02X} {:02X} {:02X}",
                    bytes[0], bytes[1], bytes[2], bytes[3]
                )
            }
            Self::UnsupportedVersion(ver) => write!(f, "phiên bản giao thức không hỗ trợ: {ver}"),
            Self::UnknownStreamKind(kind) => write!(f, "loại luồng không xác định: {kind}"),
            Self::UnknownCodec(codec) => write!(f, "codec không xác định: {codec}"),
            Self::CodecKindMismatch { kind, codec } => {
                write!(f, "codec {codec:?} không khớp với loại luồng {kind:?}")
            }
            Self::PayloadTooLarge(len) => {
                write!(
                    f,
                    "payload vượt giới hạn {MAX_PAYLOAD_LEN} byte (nhận {len} byte)"
                )
            }
            Self::InvalidJson(msg) => write!(f, "JSON điều khiển không hợp lệ: {msg}"),
        }
    }
}

impl Error for ProtocolError {}

/// Header 24 byte big-endian của mỗi gói tin Icam.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PacketHeader {
    pub version: u8,
    pub kind: StreamKind,
    pub codec: Codec,
    pub flags: u8,
    pub sequence: u32,
    pub pts_us: u64,
    pub payload_len: u32,
}

impl PacketHeader {
    pub const fn new(
        kind: StreamKind,
        codec: Codec,
        flags: u8,
        sequence: u32,
        pts_us: u64,
        payload_len: u32,
    ) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            kind,
            codec,
            flags,
            sequence,
            pts_us,
            payload_len,
        }
    }

    pub const fn is_keyframe(&self) -> bool {
        (self.flags & FLAG_KEYFRAME) != 0
    }

    pub const fn is_config(&self) -> bool {
        (self.flags & FLAG_CONFIG) != 0
    }

    pub const fn is_eos(&self) -> bool {
        (self.flags & FLAG_END_OF_STREAM) != 0
    }

    pub const fn validate(&self) -> Result<(), ProtocolError> {
        if self.version != PROTOCOL_VERSION {
            return Err(ProtocolError::UnsupportedVersion(self.version));
        }
        if !self.codec.matches_kind(self.kind) {
            return Err(ProtocolError::CodecKindMismatch {
                kind: self.kind,
                codec: self.codec,
            });
        }
        if self.payload_len > MAX_PAYLOAD_LEN {
            return Err(ProtocolError::PayloadTooLarge(self.payload_len));
        }
        Ok(())
    }

    /// Mã hóa header thành đúng 24 byte big-endian.
    pub fn encode(&self) -> Result<[u8; HEADER_SIZE], ProtocolError> {
        self.validate()?;
        let mut buf = [0u8; HEADER_SIZE];
        buf[0..4].copy_from_slice(&MAGIC);
        buf[4] = self.version;
        buf[5] = self.kind.as_byte();
        buf[6] = self.codec.as_byte();
        buf[7] = self.flags;
        buf[8..12].copy_from_slice(&self.sequence.to_be_bytes());
        buf[12..20].copy_from_slice(&self.pts_us.to_be_bytes());
        buf[20..24].copy_from_slice(&self.payload_len.to_be_bytes());
        Ok(buf)
    }

    /// Giải mã header từ slice tối thiểu 24 byte big-endian.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() < HEADER_SIZE {
            return Err(ProtocolError::BufferTooShort {
                expected: HEADER_SIZE,
                actual: bytes.len(),
            });
        }
        let magic = [bytes[0], bytes[1], bytes[2], bytes[3]];
        if magic != MAGIC {
            return Err(ProtocolError::InvalidMagic(magic));
        }
        let version = bytes[4];
        if version != PROTOCOL_VERSION {
            return Err(ProtocolError::UnsupportedVersion(version));
        }
        let kind = StreamKind::from_byte(bytes[5])?;
        let codec = Codec::from_byte(bytes[6])?;
        let flags = bytes[7];
        let sequence = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        let pts_us = u64::from_be_bytes([
            bytes[12], bytes[13], bytes[14], bytes[15], bytes[16], bytes[17], bytes[18], bytes[19],
        ]);
        let payload_len = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);

        let header = Self {
            version,
            kind,
            codec,
            flags,
            sequence,
            pts_us,
            payload_len,
        };
        header.validate()?;
        Ok(header)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CROSS_LANGUAGE_VECTOR: [u8; HEADER_SIZE] = [
        0x49, 0x43, 0x41, 0x4D, // "ICAM"
        0x01, // version = 1
        0x01, // kind = Video
        0x01, // codec = H264AnnexB
        0x03, // flags = KEYFRAME | CONFIG
        0x00, 0x00, 0x00, 0x2A, // sequence = 42
        0x00, 0x00, 0x00, 0x00, 0x00, 0x0F, 0x42, 0x40, // pts_us = 1_000_000
        0x00, 0x00, 0x04, 0x00, // payload_len = 1024
    ];

    #[test]
    fn matches_cross_language_vector() {
        let header = PacketHeader::new(
            StreamKind::Video,
            Codec::H264AnnexB,
            FLAG_KEYFRAME | FLAG_CONFIG,
            42,
            1_000_000,
            1024,
        );
        let encoded = header.encode().expect("header hợp lệ phải encode được");
        assert_eq!(encoded, CROSS_LANGUAGE_VECTOR);

        let decoded =
            PacketHeader::decode(&CROSS_LANGUAGE_VECTOR).expect("vector chuẩn phải decode được");
        assert_eq!(decoded, header);
        assert!(decoded.is_keyframe());
        assert!(decoded.is_config());
        assert!(!decoded.is_eos());
    }

    #[test]
    fn rejects_invalid_magic() {
        let mut bytes = CROSS_LANGUAGE_VECTOR;
        bytes[0] = 0x58;
        assert_eq!(
            PacketHeader::decode(&bytes),
            Err(ProtocolError::InvalidMagic([0x58, 0x43, 0x41, 0x4D]))
        );
    }

    #[test]
    fn rejects_unsupported_version() {
        let mut bytes = CROSS_LANGUAGE_VECTOR;
        bytes[4] = 9;
        assert_eq!(
            PacketHeader::decode(&bytes),
            Err(ProtocolError::UnsupportedVersion(9))
        );
    }

    #[test]
    fn rejects_short_buffer() {
        assert_eq!(
            PacketHeader::decode(&CROSS_LANGUAGE_VECTOR[..10]),
            Err(ProtocolError::BufferTooShort {
                expected: HEADER_SIZE,
                actual: 10,
            })
        );
    }

    #[test]
    fn rejects_codec_kind_mismatch() {
        let header = PacketHeader::new(StreamKind::Video, Codec::Opus, 0, 1, 0, 16);
        assert_eq!(
            header.encode(),
            Err(ProtocolError::CodecKindMismatch {
                kind: StreamKind::Video,
                codec: Codec::Opus,
            })
        );
    }

    #[test]
    fn rejects_oversized_payload() {
        let header = PacketHeader::new(
            StreamKind::Video,
            Codec::H264AnnexB,
            0,
            1,
            0,
            MAX_PAYLOAD_LEN + 1,
        );
        assert_eq!(
            header.encode(),
            Err(ProtocolError::PayloadTooLarge(MAX_PAYLOAD_LEN + 1))
        );
    }
}
