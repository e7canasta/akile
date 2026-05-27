use adeline_video::avcc::AvccConfig;
use adeline_video::sps::SpsInfo;
use ffmpeg_next as ffmpeg;
use ffmpeg::Rational;

#[derive(Debug, Clone)]
pub struct StreamInfo {
    pub codec: String,
    pub time_base: Rational,
    pub r_frame_rate: Rational,
    pub duration_secs: f64,
    pub width: u32,
    pub height: u32,
    pub profile_idc: u8,
    pub level_idc: u8,
    pub avcc_config: AvccConfig,
    pub sps_info: SpsInfo,
    pub nb_frames: i64,
}

impl StreamInfo {
    pub fn time_base_f64(&self) -> f64 {
        f64::from(self.time_base)
    }

    pub fn fps(&self) -> f64 {
        if self.r_frame_rate.denominator() == 0 {
            return 0.0;
        }
        self.r_frame_rate.numerator() as f64 / self.r_frame_rate.denominator() as f64
    }

    pub fn description(&self) -> String {
        format!(
            "{} {}x{} {:.2}fps time_base={}/{}",
            self.codec,
            self.width,
            self.height,
            self.fps(),
            self.time_base.numerator(),
            self.time_base.denominator()
        )
    }
}
