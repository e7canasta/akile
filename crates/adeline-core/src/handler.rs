use std::sync::Arc;
use tokio::sync::Mutex;
use bytes::Bytes;
use bytes::BytesMut;

use async_trait::async_trait;
use base64::Engine;
use streamhub::define::{
    DataSender, FrameData, Information, SubscribeType, InformationSender, MediaInfo,
    TStreamHandler, VideoCodecType,
};
use streamhub::errors::StreamHubError;
use streamhub::statistics::StatisticsStream;
use adeline_video::annexb::iter_nal_units;

pub struct AdelineStreamHandler {
    sps_pps: Arc<Mutex<Bytes>>,
    media_info: MediaInfo,
    sdp_string: String,
}

impl AdelineStreamHandler {
    pub fn new(sps_pps: Bytes) -> Self {
        let sdp_string = Self::build_sdp(&sps_pps);

        Self {
            sps_pps: Arc::new(Mutex::new(sps_pps)),
            media_info: MediaInfo {
                video_clock_rate: 90000,
                audio_clock_rate: 0,
                vcodec: VideoCodecType::H264,
            },
            sdp_string,
        }
    }

    fn build_sdp(sps_pps: &Bytes) -> String {
        let mut sps_nal = Vec::new();
        let mut pps_nal = Vec::new();
        let mut seen_sps = false;

        for nal in iter_nal_units(sps_pps) {
            if !seen_sps {
                sps_nal.extend_from_slice(nal.data);
                seen_sps = true;
            } else {
                pps_nal.extend_from_slice(nal.data);
            }
        }

        let sps_base64 = base64::engine::general_purpose::STANDARD.encode(&sps_nal);
        let pps_base64 = base64::engine::general_purpose::STANDARD.encode(&pps_nal);

        let profile_level_id = if sps_nal.len() >= 4 {
            format!(
                "{:02x}{:02x}{:02x}",
                sps_nal[1], sps_nal[2], sps_nal[3]
            )
        } else {
            String::from("42001e")
        };

        format!(
            "v=0\r\n\
             o=- 0 0 IN IP4 127.0.0.1\r\n\
             s=Adeline Stream\r\n\
             c=IN IP4 0.0.0.0\r\n\
             t=0 0\r\n\
             m=video 0 RTP/AVP 96\r\n\
             a=rtpmap:96 H264/90000\r\n\
             a=fmtp:96 packetization-mode=1;profile-level-id={profile_id};sprop-parameter-sets={sps},{pps}\r\n\
             a=control:track1\r\n",
            profile_id = profile_level_id,
            sps = sps_base64,
            pps = pps_base64,
        )
    }
}

#[async_trait]
impl TStreamHandler for AdelineStreamHandler {
    async fn send_prior_data(
        &self,
        sender: DataSender,
        sub_type: SubscribeType,
    ) -> Result<(), StreamHubError> {
        let _ = sub_type;
        if let DataSender::Frame { sender } = sender {
            let _ = sender.send(FrameData::MediaInfo {
                media_info: self.media_info.clone(),
            });
            let sps_pps = self.sps_pps.lock().await.clone();
            let data = BytesMut::from(&sps_pps[..]);
            let _ = sender.send(FrameData::Video {
                timestamp: 0,
                data,
            });
        }
        Ok(())
    }

    async fn get_statistic_data(&self) -> Option<StatisticsStream> {
        None
    }

    async fn send_information(&self, sender: InformationSender) {
        let _ = sender.send(Information::Sdp {
            data: self.sdp_string.clone(),
        });
    }
}
