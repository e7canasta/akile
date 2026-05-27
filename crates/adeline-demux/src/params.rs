use adeline_video::avcc::AvccConfig;
use adeline_video::sps::SpsInfo;
use crate::error::DemuxError;
use ffmpeg_next as ffmpeg;

pub fn extract_extradata<'a>(stream: &'a ffmpeg::Stream<'_>) -> &'a [u8] {
    let params_ptr = unsafe { stream.parameters().as_ptr() };
    unsafe {
        let extradata_ptr = (*params_ptr).extradata;
        let extradata_size = (*params_ptr).extradata_size as usize;
        if extradata_ptr.is_null() || extradata_size == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(extradata_ptr, extradata_size)
        }
    }
}

pub fn extract_avcc_config(stream: &ffmpeg::Stream<'_>) -> Result<AvccConfig, DemuxError> {
    let extradata = extract_extradata(stream);

    if extradata.is_empty() {
        return Err(DemuxError::Video(
            adeline_video::error::VideoError::InvalidAvccExtradata("extradata is empty".into()),
        ));
    }

    let config = AvccConfig::parse(extradata)?;
    Ok(config)
}

pub fn extract_sps_info(config: &AvccConfig) -> Result<SpsInfo, DemuxError> {
    let sps = config.sps_list.first().ok_or_else(|| {
        DemuxError::Video(adeline_video::error::VideoError::InvalidAvccExtradata(
            "no SPS in AVCC config".into(),
        ))
    })?;

    let (info, warnings) = SpsInfo::parse_lenient(sps);
    for w in &warnings {
        log::warn!("SPS parse warning ({}): {}", w.field, w.message);
    }
    Ok(info)
}
