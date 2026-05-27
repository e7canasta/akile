use crate::error::VideoError;

#[derive(Debug, Clone)]
pub struct AvccConfig {
    pub configuration_version: u8,
    pub profile: u8,
    pub profile_compatibility: u8,
    pub level: u8,
    pub nal_length_size: u8,
    pub sps_list: Vec<Vec<u8>>,
    pub pps_list: Vec<Vec<u8>>,
}

impl AvccConfig {
    pub fn parse(extradata: &[u8]) -> Result<Self, VideoError> {
        if extradata.len() < 7 {
            return Err(VideoError::InvalidAvccExtradata(format!(
                "extradata too short: {} bytes, need at least 7",
                extradata.len()
            )));
        }

        let configuration_version = extradata[0];
        if configuration_version != 1 {
            return Err(VideoError::InvalidAvccExtradata(format!(
                "unsupported configurationVersion: {} (expected 1)",
                configuration_version
            )));
        }

        let profile = extradata[1];
        let profile_compatibility = extradata[2];
        let level = extradata[3];
        let length_size_minus_one = extradata[4] & 0x03;
        let nal_length_size = length_size_minus_one + 1;

        if nal_length_size != 1 && nal_length_size != 2 && nal_length_size != 4 {
            return Err(VideoError::InvalidAvccExtradata(format!(
                "unsupported nal_length_size: {} (expected 1, 2, or 4)",
                nal_length_size
            )));
        }

        let num_sps = (extradata[5] & 0x1f) as usize;
        if num_sps == 0 {
            return Err(VideoError::InvalidAvccExtradata(
                "numSPS is 0, at least one SPS required".into(),
            ));
        }

        let mut pos = 6;
        let mut sps_list = Vec::with_capacity(num_sps);

        for _ in 0..num_sps {
            if pos + 2 > extradata.len() {
                return Err(VideoError::InvalidAvccExtradata(
                    "truncated extradata at SPS length".into(),
                ));
            }
            let sps_len =
                u16::from_be_bytes([extradata[pos], extradata[pos + 1]]) as usize;
            pos += 2;

            if pos + sps_len > extradata.len() {
                return Err(VideoError::InvalidAvccExtradata(format!(
                    "SPS length {} exceeds remaining extradata ({} bytes)",
                    sps_len,
                    extradata.len() - pos
                )));
            }
            sps_list.push(extradata[pos..pos + sps_len].to_vec());
            pos += sps_len;
        }

        if pos >= extradata.len() {
            return Err(VideoError::InvalidAvccExtradata(
                "truncated extradata at numPPS".into(),
            ));
        }

        let num_pps = extradata[pos] as usize;
        pos += 1;

        let mut pps_list = Vec::with_capacity(num_pps);

        for _ in 0..num_pps {
            if pos + 2 > extradata.len() {
                return Err(VideoError::InvalidAvccExtradata(
                    "truncated extradata at PPS length".into(),
                ));
            }
            let pps_len =
                u16::from_be_bytes([extradata[pos], extradata[pos + 1]]) as usize;
            pos += 2;

            if pos + pps_len > extradata.len() {
                return Err(VideoError::InvalidAvccExtradata(format!(
                    "PPS length {} exceeds remaining extradata ({} bytes)",
                    pps_len,
                    extradata.len() - pos
                )));
            }
            pps_list.push(extradata[pos..pos + pps_len].to_vec());
            pos += pps_len;
        }

        Ok(AvccConfig {
            configuration_version,
            profile,
            profile_compatibility,
            level,
            nal_length_size,
            sps_list,
            pps_list,
        })
    }

    pub fn num_sps(&self) -> usize {
        self.sps_list.len()
    }

    pub fn num_pps(&self) -> usize {
        self.pps_list.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_extradata_from_fixture() {
        let extradata = hex::decode(
            "0164002affe1001d6764002aacd100780227e5c05a808080a000\
             007d20003a9801e306224001000468eb8f2c",
        )
        .unwrap();

        let config = AvccConfig::parse(&extradata).unwrap();
        assert_eq!(config.configuration_version, 1);
        assert_eq!(config.profile, 0x64);
        assert_eq!(config.level, 0x2a);
        assert_eq!(config.nal_length_size, 4);
        assert_eq!(config.num_sps(), 1);
        assert_eq!(config.num_pps(), 1);
        assert_eq!(config.sps_list[0].len(), 29);
        assert_eq!(config.pps_list[0].len(), 4);
    }

    #[test]
    fn parse_too_short() {
        let result = AvccConfig::parse(&[0x01, 0x4d, 0x40]);
        assert!(result.is_err());
    }

    #[test]
    fn parse_wrong_version() {
        let mut data = vec![0u8; 10];
        data[0] = 2;
        let result = AvccConfig::parse(&data);
        assert!(result.is_err());
    }
}
