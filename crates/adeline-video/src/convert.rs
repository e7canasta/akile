use crate::annexb::{iter_nal_units, AnnexBWriter, ANNEXB_START_CODE};
use crate::avcc::AvccConfig;

#[derive(Clone, Copy)]
pub struct AvccToAnnexB {
    nal_length_size: u8,
}

impl AvccToAnnexB {
    pub fn new(config: &AvccConfig) -> Self {
        Self {
            nal_length_size: config.nal_length_size,
        }
    }

    pub fn with_nal_length_size(nal_length_size: u8) -> Self {
        Self { nal_length_size }
    }

    pub fn convert_packet(&self, avcc_data: &[u8]) -> Vec<u8> {
        if avcc_data.is_empty() {
            return Vec::new();
        }

        let mut output = Vec::with_capacity(avcc_data.len() + 64);
        let mut pos = 0;
        let ls = self.nal_length_size as usize;

        while pos + ls <= avcc_data.len() {
            let nalu_len = match ls {
                1 => avcc_data[pos] as usize,
                2 => u16::from_be_bytes([avcc_data[pos], avcc_data[pos + 1]]) as usize,
                4 => u32::from_be_bytes([
                    avcc_data[pos],
                    avcc_data[pos + 1],
                    avcc_data[pos + 2],
                    avcc_data[pos + 3],
                ]) as usize,
                _ => break,
            };

            pos += ls;

            if nalu_len == 0 {
                continue;
            }

            if pos + nalu_len > avcc_data.len() {
                break;
            }

            output.extend_from_slice(&ANNEXB_START_CODE);
            output.extend_from_slice(&avcc_data[pos..pos + nalu_len]);
            pos += nalu_len;
        }

        if output.is_empty() && !avcc_data.is_empty() {
            output.extend_from_slice(&ANNEXB_START_CODE);
            output.extend_from_slice(avcc_data);
        }

        output
    }

    pub fn convert_extradata(&self, config: &AvccConfig) -> Vec<u8> {
        let mut writer = AnnexBWriter::with_capacity(
            config.sps_list.iter().map(|s| s.len() + 4).sum::<usize>()
                + config.pps_list.iter().map(|p| p.len() + 4).sum::<usize>(),
        );

        for sps in &config.sps_list {
            writer.write_nal_unit(sps);
        }
        for pps in &config.pps_list {
            writer.write_nal_unit(pps);
        }

        writer.into_bytes()
    }

    pub fn nal_length_size(&self) -> u8 {
        self.nal_length_size
    }
}

pub struct ConvertedPacket {
    pub data: Vec<u8>,
    pub nal_unit_count: usize,
    pub has_idr: bool,
    pub has_sps: bool,
    pub has_pps: bool,
}

impl AvccToAnnexB {
    pub fn convert_packet_inspect(&self, avcc_data: &[u8]) -> ConvertedPacket {
        let annexb_data = self.convert_packet(avcc_data);

        let mut count = 0;
        let mut has_idr = false;
        let mut has_sps = false;
        let mut has_pps = false;

        for nal in iter_nal_units(&annexb_data) {
            count += 1;
            match nal.nal_type {
                crate::nal::NalType::Idr => has_idr = true,
                crate::nal::NalType::Sps => has_sps = true,
                crate::nal::NalType::Pps => has_pps = true,
                _ => {}
            }
        }

        ConvertedPacket {
            data: annexb_data,
            nal_unit_count: count,
            has_idr,
            has_sps,
            has_pps,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convert_single_nalu_4byte_length() {
        let converter = AvccToAnnexB::with_nal_length_size(4);
        let nalu = vec![0x65, 0x88, 0x84, 0x00, 0x10];
        let mut input = Vec::new();
        input.extend_from_slice(&(nalu.len() as u32).to_be_bytes());
        input.extend_from_slice(&nalu);

        let output = converter.convert_packet(&input);
        assert!(output.starts_with(&ANNEXB_START_CODE));
        assert_eq!(&output[4..], &nalu);
    }

    #[test]
    fn convert_multi_nalu_packet() {
        let converter = AvccToAnnexB::with_nal_length_size(4);
        let nalu1 = vec![0x67, 0x42, 0x00];
        let nalu2 = vec![0x68, 0xce, 0x01];
        let mut input = Vec::new();
        input.extend_from_slice(&(nalu1.len() as u32).to_be_bytes());
        input.extend_from_slice(&nalu1);
        input.extend_from_slice(&(nalu2.len() as u32).to_be_bytes());
        input.extend_from_slice(&nalu2);

        let result = converter.convert_packet_inspect(&input);
        assert_eq!(result.nal_unit_count, 2);
        assert!(result.has_sps);
        assert!(result.has_pps);
    }

    #[test]
    fn convert_empty_packet() {
        let converter = AvccToAnnexB::with_nal_length_size(4);
        let output = converter.convert_packet(&[]);
        assert!(output.is_empty());
    }

    #[test]
    fn convert_2byte_length_prefix() {
        let converter = AvccToAnnexB::with_nal_length_size(2);
        let nalu = vec![0x65, 0x88];
        let mut input = Vec::new();
        input.extend_from_slice(&(nalu.len() as u16).to_be_bytes());
        input.extend_from_slice(&nalu);

        let output = converter.convert_packet(&input);
        assert_eq!(&output[4..], &nalu);
    }
}
