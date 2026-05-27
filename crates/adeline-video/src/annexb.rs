pub const ANNEXB_START_CODE: [u8; 4] = [0x00, 0x00, 0x00, 0x01];

use crate::nal::{NalType, NalUnit};

pub struct AnnexBNalIterator<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> AnnexBNalIterator<'a> {
    fn find_next_start_code(data: &[u8], start: usize) -> Option<usize> {
        let mut i = start;
        while i + 3 < data.len() {
            if data[i] == 0x00 && data[i + 1] == 0x00 {
                if data[i + 2] == 0x00 && data[i + 3] == 0x01 {
                    return Some(i);
                }
                if data[i + 2] == 0x01 {
                    return Some(i);
                }
            }
            i += 1;
        }
        None
    }
}

impl<'a> Iterator for AnnexBNalIterator<'a> {
    type Item = NalUnit<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.pos >= self.data.len() {
            return None;
        }

        let start_code_start = Self::find_next_start_code(self.data, self.pos)?;

        let start_code_len = if self.data[start_code_start + 2] == 0x01 {
            3
        } else {
            4
        };

        let nal_start = start_code_start + start_code_len;

        if nal_start >= self.data.len() {
            return None;
        }

        let nal_end = Self::find_next_start_code(self.data, nal_start).unwrap_or(self.data.len());

        let nal_data = &self.data[nal_start..nal_end];
        self.pos = nal_end;

        if nal_data.is_empty() {
            return self.next();
        }

        let header = nal_data[0];
        let nal_type = NalType::from_nal_unit_header(header);
        let nal_ref_idc = (header >> 5) & 0x03;

        Some(NalUnit {
            data: nal_data,
            nal_type,
            nal_ref_idc,
        })
    }
}

pub fn iter_nal_units(data: &[u8]) -> AnnexBNalIterator<'_> {
    AnnexBNalIterator { data, pos: 0 }
}

pub struct AnnexBWriter {
    buffer: Vec<u8>,
}

impl AnnexBWriter {
    pub fn new() -> Self {
        Self { buffer: Vec::new() }
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buffer: Vec::with_capacity(capacity),
        }
    }

    pub fn write_nal_unit(&mut self, nal_data: &[u8]) {
        self.buffer.extend_from_slice(&ANNEXB_START_CODE);
        self.buffer.extend_from_slice(nal_data);
    }

    pub fn write_raw(&mut self, data: &[u8]) {
        self.buffer.extend_from_slice(data);
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.buffer
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.buffer
    }

    pub fn flush_to(&self, writer: &mut impl std::io::Write) -> std::io::Result<()> {
        writer.write_all(&self.buffer)
    }

    pub fn drain_to(&mut self, writer: &mut impl std::io::Write) -> std::io::Result<()> {
        writer.write_all(&self.buffer)?;
        self.buffer.clear();
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.buffer.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }
}

impl Default for AnnexBWriter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_code_constant_matches_xiu() {
        assert_eq!(ANNEXB_START_CODE, [0x00, 0x00, 0x00, 0x01]);
    }

    #[test]
    fn iter_single_nal_unit() {
        let data = &[0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0x00];
        let units: Vec<_> = iter_nal_units(data).collect();
        assert_eq!(units.len(), 1);
        assert_eq!(units[0].nal_type, NalType::Sps);
        assert_eq!(units[0].data, &[0x67, 0x42, 0x00]);
    }

    #[test]
    fn iter_multiple_nal_units() {
        let mut writer = AnnexBWriter::new();
        writer.write_nal_unit(&[0x67, 0x42]);
        writer.write_nal_unit(&[0x68, 0xce]);
        writer.write_nal_unit(&[0x65, 0x88]);

        let units: Vec<_> = iter_nal_units(writer.as_bytes()).collect();
        assert_eq!(units.len(), 3);
        assert_eq!(units[0].nal_type, NalType::Sps);
        assert_eq!(units[1].nal_type, NalType::Pps);
        assert_eq!(units[2].nal_type, NalType::Idr);
    }

    #[test]
    fn iter_empty_data() {
        let units: Vec<_> = iter_nal_units(&[]).collect();
        assert!(units.is_empty());
    }

    #[test]
    fn writer_roundtrip() {
        let mut writer = AnnexBWriter::new();
        writer.write_nal_unit(&[0x65, 0x88, 0x84]);
        let bytes = writer.into_bytes();

        let units: Vec<_> = iter_nal_units(&bytes).collect();
        assert_eq!(units.len(), 1);
        assert_eq!(units[0].data, &[0x65, 0x88, 0x84]);
    }

    #[test]
    fn drain_to_clears_buffer() {
        let mut writer = AnnexBWriter::new();
        writer.write_nal_unit(&[0x67, 0x42]);
        assert!(!writer.is_empty());

        let mut buf = Vec::new();
        writer.drain_to(&mut buf).unwrap();
        assert!(!buf.is_empty());
        assert!(writer.is_empty());
        assert_eq!(writer.len(), 0);
    }

    #[test]
    fn flush_to_preserves_buffer() {
        let mut writer = AnnexBWriter::new();
        writer.write_nal_unit(&[0x67, 0x42]);
        let original_len = writer.len();

        let mut buf = Vec::new();
        writer.flush_to(&mut buf).unwrap();
        assert_eq!(buf.len(), original_len);
        assert_eq!(writer.len(), original_len);
    }

    #[test]
    fn streaming_writes_to_file() {
        let mut writer = AnnexBWriter::new();
        writer.write_nal_unit(&[0x67, 0x42]);

        let tmp = std::env::temp_dir().join("annexb_streaming_test.264");
        {
            let mut file = std::fs::File::create(&tmp).unwrap();
            writer.drain_to(&mut file).unwrap();
        }
        let written = std::fs::read(&tmp).unwrap();
        assert!(!written.is_empty());

        let _ = std::fs::remove_file(&tmp);
    }
}
