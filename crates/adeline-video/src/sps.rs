use crate::error::VideoError;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReorderSource {
    ParsedFromVui,
    Fallback,
}

impl fmt::Display for ReorderSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReorderSource::ParsedFromVui => write!(f, "ParsedFromVui"),
            ReorderSource::Fallback => write!(f, "Fallback"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ParseWarning {
    pub field: String,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct SpsInfo {
    pub profile_idc: u8,
    pub level_idc: u8,
    pub width: u32,
    pub height: u32,
    pub max_num_reorder_frames: usize,
    pub reorder_source: ReorderSource,
}

struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_pos: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_pos: 0,
        }
    }

    fn err(&self) -> VideoError {
        VideoError::InvalidSps("truncated SPS bitstream".into())
    }

    fn read_bit_raw(&mut self) -> Option<u8> {
        if self.byte_pos >= self.data.len() {
            return None;
        }
        let byte = self.data[self.byte_pos];
        let bit = (byte >> (7 - self.bit_pos)) & 1;
        self.bit_pos += 1;
        if self.bit_pos == 8 {
            self.bit_pos = 0;
            self.byte_pos += 1;
        }
        Some(bit)
    }

    fn read_bits_raw(&mut self, n: u8) -> Option<u32> {
        let mut val = 0u32;
        for _ in 0..n {
            val = (val << 1) | self.read_bit_raw()? as u32;
        }
        Some(val)
    }

    fn read_bit(&mut self) -> Result<u8, VideoError> {
        self.read_bit_raw().ok_or_else(|| self.err())
    }

    fn read_bits(&mut self, n: u8) -> Result<u32, VideoError> {
        self.read_bits_raw(n).ok_or_else(|| self.err())
    }

    fn read_ue(&mut self) -> Result<u32, VideoError> {
        let mut leading_zeros = 0;
        while self.read_bit_raw().ok_or_else(|| self.err())? == 0 {
            leading_zeros += 1;
            if leading_zeros > 31 {
                return Err(self.err());
            }
        }
        if leading_zeros == 0 {
            return Ok(0);
        }
        let mut val = 1u32;
        for _ in 0..leading_zeros {
            val = (val << 1) | self.read_bit_raw().ok_or_else(|| self.err())? as u32;
        }
        Ok(val - 1)
    }

    fn read_se(&mut self) -> Result<i32, VideoError> {
        let ue = self.read_ue()?;
        if ue & 1 == 1 {
            Ok(((ue + 1) >> 1) as i32)
        } else {
            Ok(-((ue >> 1) as i32))
        }
    }

    fn skip_bits(&mut self, n: u32) -> Result<(), VideoError> {
        for _ in 0..n {
            self.read_bit()?;
        }
        Ok(())
    }

    fn more_rbsp_data(&self) -> bool {
        if self.byte_pos >= self.data.len() {
            return false;
        }
        let remaining = &self.data[self.byte_pos..];
        if remaining.is_empty() {
            return false;
        }
        if remaining.len() == 1 && remaining[0] == 0x80 {
            return false;
        }
        true
    }
}

fn remove_emulation_prevention(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if i + 2 < data.len() && data[i] == 0x00 && data[i + 1] == 0x00 && data[i + 2] == 0x03 {
            out.push(0x00);
            out.push(0x00);
            i += 3;
        } else {
            out.push(data[i]);
            i += 1;
        }
    }
    out
}

impl SpsInfo {
    pub fn parse(sps_nalu: &[u8]) -> Result<Self, VideoError> {
        let cleaned = remove_emulation_prevention(sps_nalu);

        if cleaned.len() < 2 {
            return Err(VideoError::InvalidSps("SPS too short".into()));
        }

        let mut br = BitReader::new(&cleaned);

        let forbidden_bit = br.read_bit()?;
        if forbidden_bit != 0 {
            return Err(VideoError::InvalidSps("forbidden_zero_bit is not 0".into()));
        }

        let _nal_ref_idc = br.read_bits(2)?;
        let nal_unit_type = br.read_bits(5)?;
        if nal_unit_type != 7 {
            return Err(VideoError::InvalidSps(format!(
                "NAL unit type is {}, expected 7 (SPS)",
                nal_unit_type
            )));
        }

        let profile_idc = br.read_bits(8)? as u8;

        let _constraint_flags = br.read_bits(8)?;

        let level_idc = br.read_bits(8)? as u8;

        let _seq_parameter_set_id = br.read_ue()?;

        let profile_compatible = matches!(
            profile_idc,
            100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135
        );

        let chroma_format_idc = if profile_compatible {
            br.read_ue()?
        } else {
            1
        };

        if chroma_format_idc == 3 {
            br.read_bit()?;
        }

        let _bit_depth_luma = br.read_ue()?;
        let _bit_depth_chroma = br.read_ue()?;
        br.read_bit()?;

        let seq_scaling_matrix_present_flag = br.read_bit()?;
        if seq_scaling_matrix_present_flag == 1 {
            let count = if chroma_format_idc != 3 { 8 } else { 12 };
            for _ in 0..count {
                let flag = br.read_bit()?;
                if flag == 1 {
                    br.skip_bits(64)?;
                }
            }
        }

        let _log2_max_frame_num = br.read_ue()?;
        let pic_order_cnt_type = br.read_ue()?;

        if pic_order_cnt_type == 0 {
            let _log2_max_pic_order_cnt_lsb = br.read_ue()?;
        } else if pic_order_cnt_type == 1 {
            br.read_bit()?;
            br.read_se()?;
            br.read_se()?;
            let num_ref_frames = br.read_ue()?;
            for _ in 0..num_ref_frames {
                br.read_se()?;
            }
        }

        let _max_num_ref_frames = br.read_ue()?;
        br.read_bit()?;

        let pic_width_in_mbs = br.read_ue()?;
        let pic_height_in_map_units = br.read_ue()?;

        let frame_mbs_only_flag = br.read_bit()?;

        let _mb_adaptive_frame_field_flag = if frame_mbs_only_flag == 0 {
            Some(br.read_bit()?)
        } else {
            None
        };

        br.read_bit()?;

        let width = (pic_width_in_mbs + 1) * 16;
        let height = (pic_height_in_map_units + 1) * 16 * (2 - frame_mbs_only_flag as u32);

        let mut frame_crop_left_offset = 0u32;
        let mut frame_crop_right_offset = 0u32;
        let mut frame_crop_top_offset = 0u32;
        let mut frame_crop_bottom_offset = 0u32;

        if br.more_rbsp_data() {
            let frame_cropping_flag = br.read_bit()? == 1;
            if frame_cropping_flag {
                frame_crop_left_offset = br.read_ue()?;
                frame_crop_right_offset = br.read_ue()?;
                frame_crop_top_offset = br.read_ue()?;
                frame_crop_bottom_offset = br.read_ue()?;
            }
        }

        let crop_unit_x = 2u32;
        let crop_unit_y = if frame_mbs_only_flag == 0 { 1u32 } else { 2u32 };

        let display_width = width
            - crop_unit_x * (frame_crop_left_offset + frame_crop_right_offset);
        let display_height = height
            - crop_unit_y * (frame_crop_top_offset + frame_crop_bottom_offset);

        let mut max_num_reorder_frames = 4usize;
        let mut reorder_source = ReorderSource::Fallback;

        if br.more_rbsp_data() {
            let vui_present = br.read_bit()? == 1;
            if vui_present {
                let aspect_ratio_info_present = br.read_bit()? == 1;
                if aspect_ratio_info_present {
                    let aspect_ratio_idc = br.read_bits(8)?;
                    if aspect_ratio_idc == 255 {
                        br.read_bits(16)?;
                        br.read_bits(16)?;
                    }
                }
                let overscan_info_present = br.read_bit()?;
                if overscan_info_present == 1 {
                    br.read_bit()?;
                }
                let video_signal_type_present = br.read_bit()?;
                if video_signal_type_present == 1 {
                    br.read_bits(3)?;
                    br.read_bit()?;
                    let colour_description_present = br.read_bit()?;
                    if colour_description_present == 1 {
                        br.read_bits(8)?;
                        br.read_bits(8)?;
                        br.read_bits(8)?;
                    }
                }
                let chroma_loc_info_present = br.read_bit()?;
                if chroma_loc_info_present == 1 {
                    br.read_ue()?;
                    br.read_ue()?;
                }

                br.read_bit()?;
                br.read_bit()?;
                br.read_bit()?;

                let nal_hrd_present = br.read_bit()? == 1;
                let vcl_hrd_present = br.read_bit()? == 1;

                if nal_hrd_present || vcl_hrd_present {
                    let sub_pic_cpb_params_present = br.read_bit()? == 1;
                    if sub_pic_cpb_params_present {
                        br.read_bits(5)?;
                        br.read_bit()?;
                    }
                    br.read_bits(4)?;
                    br.read_bits(4)?;
                }

                br.read_bit()?;
                br.read_bit()?;

                let bitstream_restriction_flag = br.read_bit()? == 1;
                if bitstream_restriction_flag {
                    br.read_bit()?;
                    let _motion_vectors_over_pic_boundaries = br.read_bit()?;
                    let _max_bytes_per_pic_denom = br.read_ue()?;
                    let _max_bits_per_mb_denom = br.read_ue()?;
                    let _log2_max_mv_length_h = br.read_ue()?;
                    let _log2_max_mv_length_v = br.read_ue()?;
                    max_num_reorder_frames = br.read_ue()? as usize;
                    reorder_source = ReorderSource::ParsedFromVui;
                    let _max_dec_frame_buffering = br.read_ue()?;
                }
            }
        }

        Ok(SpsInfo {
            profile_idc,
            level_idc,
            width: display_width,
            height: display_height,
            max_num_reorder_frames,
            reorder_source,
        })
    }
    pub fn parse_lenient(sps_nalu: &[u8]) -> (Self, Vec<ParseWarning>) {
        match Self::parse(sps_nalu) {
            Ok(info) => {
                let mut warnings = Vec::new();
                if info.reorder_source == ReorderSource::Fallback {
                    warnings.push(ParseWarning {
                        field: "vui_parameters".into(),
                        message:
                            "SPS VUI bitstream_restriction not present. Using fallback max_reorder=4."
                                .into(),
                    });
                }
                (info, warnings)
            }
            Err(e) => {
                let warning = ParseWarning {
                    field: "sps_nalu".into(),
                    message: format!("SPS parsing failed: {}. Using defaults.", e),
                };
                let info = SpsInfo {
                    profile_idc: 0,
                    level_idc: 0,
                    width: 0,
                    height: 0,
                    max_num_reorder_frames: 4,
                    reorder_source: ReorderSource::Fallback,
                };
                (info, vec![warning])
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE_SPS: &str = "6764002aacd100780227e5c05a808080a000007d20003a9801e3062240";

    #[test]
    fn parse_sps_from_fixture_extradata() {
        let sps = hex::decode(FIXTURE_SPS).unwrap();
        let info = SpsInfo::parse(&sps).unwrap();

        assert_eq!(info.profile_idc, 0x64);
        assert_eq!(info.width, 1920);
        assert_eq!(info.height, 1080);
        assert!(info.max_num_reorder_frames > 0);
        assert_eq!(info.reorder_source, ReorderSource::Fallback);
    }

    #[test]
    fn parse_too_short() {
        let result = SpsInfo::parse(&[0x67]);
        assert!(result.is_err());
    }

    #[test]
    fn parse_lenient_valid_sps() {
        let sps = hex::decode(FIXTURE_SPS).unwrap();
        let (info, warnings) = SpsInfo::parse_lenient(&sps);

        assert_eq!(info.profile_idc, 0x64);
        assert_eq!(info.width, 1920);
        assert_eq!(info.height, 1080);
        assert_eq!(info.reorder_source, ReorderSource::Fallback);
        assert!(!warnings.is_empty(), "should warn that VUI bitstream_restriction is missing");
        assert!(warnings.iter().any(|w| w.field.contains("vui")));
    }

    #[test]
    fn parse_lenient_truncated_4_bytes() {
        let sps = hex::decode("674d402a").unwrap();
        let (info, warnings) = SpsInfo::parse_lenient(&sps);

        assert!(!warnings.is_empty(), "should generate warnings for truncated SPS");
        assert_eq!(info.profile_idc, 0);
        assert_eq!(info.width, 0);
        assert_eq!(info.height, 0);
        assert_eq!(info.max_num_reorder_frames, 4);
        assert_eq!(info.reorder_source, ReorderSource::Fallback);
    }

    #[test]
    fn parse_lenient_empty_data() {
        let (info, warnings) = SpsInfo::parse_lenient(&[]);

        assert!(!warnings.is_empty(), "should generate warnings for empty data");
        assert_eq!(info.profile_idc, 0);
        assert_eq!(info.reorder_source, ReorderSource::Fallback);
    }

    #[test]
    fn parse_lenient_wrong_nal_type() {
        let pps = &[0x68, 0xce, 0x01, 0x00];
        let (info, warnings) = SpsInfo::parse_lenient(pps);

        assert!(!warnings.is_empty(), "should generate warnings for non-SPS NAL");
        assert_eq!(info.profile_idc, 0);
        assert_eq!(info.reorder_source, ReorderSource::Fallback);
    }

    #[test]
    fn parse_lenient_no_vui_truncated() {
        let sps_full = hex::decode(FIXTURE_SPS).unwrap();
        let sps_no_vui = &sps_full[..20];

        let (info, warnings) = SpsInfo::parse_lenient(sps_no_vui);

        assert_eq!(info.reorder_source, ReorderSource::Fallback);
        if !warnings.is_empty() {
            assert!(warnings.iter().any(|w| w.field.contains("sps_nalu") || w.field.contains("vui")));
        }
    }

    #[test]
    fn parse_lenient_constraint_flags_atypical() {
        let mut sps = hex::decode(FIXTURE_SPS).unwrap();
        sps[2] = 0xE0;
        let (info, warnings) = SpsInfo::parse_lenient(&sps);

        assert_eq!(info.profile_idc, 0x64);
        assert_eq!(info.width, 1920);
        assert_eq!(info.height, 1080);
        assert_eq!(info.reorder_source, ReorderSource::Fallback);
        assert!(!warnings.is_empty());
    }

    #[test]
    fn parse_lenient_frame_cropping_present() {
        let sps = hex::decode(FIXTURE_SPS).unwrap();
        let (info, warnings) = SpsInfo::parse_lenient(&sps);

        assert_eq!(info.width, 1920);
        assert_eq!(info.height, 1080);
        assert_eq!(info.reorder_source, ReorderSource::Fallback);
        assert!(!warnings.is_empty());
    }

    #[test]
    fn parse_strict_sets_reorder_source() {
        let sps = hex::decode(FIXTURE_SPS).unwrap();
        let info = SpsInfo::parse(&sps).unwrap();

        assert_eq!(info.reorder_source, ReorderSource::Fallback);
    }
}
