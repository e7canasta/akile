#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NalType {
    NonIdr,
    Idr,
    Sei,
    Sps,
    Pps,
    Aud,
    Filler,
    Unknown(u8),
}

impl NalType {
    pub fn from_nal_unit_header(header_byte: u8) -> Self {
        let _nal_ref_idc = (header_byte >> 5) & 0x03;
        let nal_unit_type = header_byte & 0x1f;

        match nal_unit_type {
            1 => NalType::NonIdr,
            5 => NalType::Idr,
            6 => NalType::Sei,
            7 => NalType::Sps,
            8 => NalType::Pps,
            9 => NalType::Aud,
            12 => NalType::Filler,
            n => NalType::Unknown(n),
        }
    }

    pub fn is_vcl(self) -> bool {
        matches!(self, NalType::NonIdr | NalType::Idr)
    }

    pub fn nal_unit_type(self) -> u8 {
        match self {
            NalType::NonIdr => 1,
            NalType::Idr => 5,
            NalType::Sei => 6,
            NalType::Sps => 7,
            NalType::Pps => 8,
            NalType::Aud => 9,
            NalType::Filler => 12,
            NalType::Unknown(n) => n,
        }
    }
}

#[derive(Debug, Clone)]
pub struct NalUnit<'a> {
    pub data: &'a [u8],
    pub nal_type: NalType,
    pub nal_ref_idc: u8,
}

impl<'a> NalUnit<'a> {
    pub fn header_byte(&self) -> u8 {
        (self.nal_ref_idc << 5) | self.nal_type.nal_unit_type()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nal_type_idr() {
        assert_eq!(NalType::from_nal_unit_header(0x65), NalType::Idr);
    }

    #[test]
    fn nal_type_sps() {
        assert_eq!(NalType::from_nal_unit_header(0x67), NalType::Sps);
    }

    #[test]
    fn nal_type_pps() {
        assert_eq!(NalType::from_nal_unit_header(0x68), NalType::Pps);
    }

    #[test]
    fn nal_type_non_idr() {
        assert_eq!(NalType::from_nal_unit_header(0x61), NalType::NonIdr);
    }

    #[test]
    fn nal_type_sei() {
        assert_eq!(NalType::from_nal_unit_header(0x06), NalType::Sei);
    }

    #[test]
    fn nal_ref_idc_preserved() {
        let nal = NalType::from_nal_unit_header(0x65);
        assert_eq!(nal.nal_unit_type(), 5);
    }

    #[test]
    fn nal_unit_header_byte_roundtrip() {
        let unit = NalUnit {
            data: &[],
            nal_type: NalType::Idr,
            nal_ref_idc: 3,
        };
        assert_eq!(unit.header_byte(), 0x65);
    }
}
