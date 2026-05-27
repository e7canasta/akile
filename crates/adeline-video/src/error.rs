use thiserror::Error;

#[derive(Error, Debug)]
pub enum VideoError {
    #[error("invalid AVCC extradata: {0}")]
    InvalidAvccExtradata(String),

    #[error("invalid SPS NAL unit: {0}")]
    InvalidSps(String),

    #[error("NAL unit parse error: {0}")]
    NalParse(String),

    #[error("packet overflow: declared length {declared} exceeds remaining bytes {remaining}")]
    PacketOverflow {
        declared: usize,
        remaining: usize,
    },
}

impl VideoError {
    pub fn is_invalid_avcc(&self) -> bool {
        matches!(self, Self::InvalidAvccExtradata(_))
    }

    pub fn is_invalid_sps(&self) -> bool {
        matches!(self, Self::InvalidSps(_))
    }

    pub fn is_nal_parse_error(&self) -> bool {
        matches!(self, Self::NalParse(_))
    }

    pub fn is_packet_overflow(&self) -> bool {
        matches!(self, Self::PacketOverflow { .. })
    }

    pub fn is_recoverable(&self) -> bool {
        false
    }
}
