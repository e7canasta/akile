use bytes::Bytes;
use ffmpeg_next as ffmpeg;
use ffmpeg::codec::id::Id;
use ffmpeg::format::context::input::PacketIter;
use ffmpeg::media;
use std::path::Path;

use adeline_video::convert::AvccToAnnexB;
use crate::error::DemuxError;
use crate::params;
use crate::stream_info::StreamInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameType {
    I,
    P,
    B,
    Unknown,
}

pub struct Demuxer {
    ictx: ffmpeg::format::context::Input,
    video_stream_idx: usize,
    info: StreamInfo,
    converter: AvccToAnnexB,
    sps_pps: Bytes,
    frame_duration: i64,
}

#[derive(Clone)]
pub struct VideoPacket {
    pub data: Bytes,
    pub pts: i64,
    pub dts: i64,
    pub duration: i64,
    pub is_key: bool,
    pub is_corrupt: bool,
    pub is_codec_params: bool,
    pub nal_ref_idc: u8,
}

impl VideoPacket {
    pub fn frame_type(&self) -> FrameType {
        if self.is_codec_params {
            return FrameType::Unknown;
        }
        if self.is_key {
            return FrameType::I;
        }
        if self.nal_ref_idc == 0 {
            return FrameType::B;
        }
        FrameType::P
    }
}

pub struct VideoPacketIterator<'a> {
    packets: PacketIter<'a>,
    video_stream_idx: usize,
    converter: AvccToAnnexB,
    sps_pps: Bytes,
    sps_pps_sent: bool,
    exhausted: bool,
    frame_duration: i64,
}

fn discard_audio_streams(input: &mut ffmpeg::format::context::Input) {
    let audio_indices: Vec<usize> = input
        .streams()
        .filter(|s| s.parameters().medium() == media::Type::Audio)
        .map(|s| s.index())
        .collect();

    if audio_indices.is_empty() {
        return;
    }

    unsafe {
        let format_ctx = input.as_mut_ptr();
        for idx in audio_indices {
            let stream_ptr = *(*format_ctx).streams.add(idx);
            (*stream_ptr).discard = ffmpeg_sys_next::AVDiscard::AVDISCARD_ALL;
        }
    }
}

impl Demuxer {
    pub fn open(path: &Path) -> Result<Self, DemuxError> {
        let ictx = ffmpeg::format::input(&path)?;

        let video_stream = ictx
            .streams()
            .best(media::Type::Video)
            .ok_or_else(|| DemuxError::NoVideoStream {
                path: path.display().to_string(),
            })?;

        let video_idx = video_stream.index();
        let params = video_stream.parameters();

        let codec_id = params.id();
        if codec_id != Id::H264 {
            return Err(DemuxError::UnsupportedCodec {
                path: path.display().to_string(),
                codec: format!("{:?}", codec_id),
            });
        }

        let avcc_config = params::extract_avcc_config(&video_stream)?;
        let sps_info = params::extract_sps_info(&avcc_config)?;

        let converter = AvccToAnnexB::new(&avcc_config);
        let sps_pps = Bytes::from(converter.convert_extradata(&avcc_config));

        let time_base = video_stream.time_base();
        let r_frame_rate = video_stream.rate();
        let duration_secs = ictx.duration() as f64 / 1_000_000.0;

        let frame_duration = {
            let fd = r_frame_rate.invert() / time_base;
            let divisor = fd.denominator() as i64;
            let divided = fd.numerator() as i64;
            if divisor > 0 {
                (divided + divisor / 2) / divisor
            } else {
                0
            }
        };

        let info = StreamInfo {
            codec: "H.264".to_string(),
            time_base,
            r_frame_rate,
            duration_secs,
            width: sps_info.width,
            height: sps_info.height,
            profile_idc: sps_info.profile_idc,
            level_idc: sps_info.level_idc,
            avcc_config,
            sps_info,
            nb_frames: video_stream.frames(),
        };

        let mut ictx = ictx;
        discard_audio_streams(&mut ictx);

        Ok(Self {
            ictx,
            video_stream_idx: video_idx,
            info,
            converter,
            sps_pps,
            frame_duration,
        })
    }

    pub fn stream_info(&self) -> &StreamInfo {
        &self.info
    }

    pub fn sps_pps(&self) -> Bytes {
        self.sps_pps.clone()
    }

    pub fn video_packets(&mut self) -> VideoPacketIterator<'_> {
        VideoPacketIterator {
            packets: self.ictx.packets(),
            video_stream_idx: self.video_stream_idx,
            converter: self.converter,
            sps_pps: self.sps_pps.clone(),
            sps_pps_sent: false,
            exhausted: false,
            frame_duration: self.frame_duration,
        }
    }

    pub fn seek_to_start(&mut self) -> Result<(), DemuxError> {
        self.ictx.seek(0, 0..)?;
        Ok(())
    }

    pub fn video_stream(&mut self) -> VideoPacketStream<'_> {
        let nb_frames = self.info.nb_frames;
        VideoPacketStream {
            inner: self.video_packets(),
            frames_yielded: 0,
            nb_frames,
        }
    }
}

pub struct VideoPacketStream<'a> {
    inner: VideoPacketIterator<'a>,
    frames_yielded: u64,
    nb_frames: i64,
}

impl<'a> VideoPacketStream<'a> {
    pub fn next_packet(&mut self) -> Option<VideoPacket> {
        let packet = self.inner.next()?;
        if !packet.is_codec_params {
            self.frames_yielded += 1;
        }
        Some(packet)
    }

    pub fn frames_yielded(&self) -> u64 {
        self.frames_yielded
    }

    pub fn is_likely_eof(&self) -> bool {
        if !self.inner.exhausted {
            return false;
        }
        let yielded = self.frames_yielded as i64;
        self.nb_frames <= 0 || yielded >= self.nb_frames.saturating_sub(10)
    }

    pub fn is_suspicious_eof(&self) -> bool {
        if !self.inner.exhausted {
            return false;
        }
        let yielded = self.frames_yielded as i64;
        yielded > 0 && self.nb_frames > 0 && yielded < self.nb_frames.saturating_sub(10)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn setup() {
        crate::ensure_ffmpeg_initialized();
    }

    fn fixture_path() -> &'static Path {
        Path::new("../../data/videos/paddle/video.mp4")
    }

    #[test]
    fn audio_packets_are_discarded() {
        setup();
        let mut demuxer = Demuxer::open(fixture_path()).unwrap();
        let mut video_count = 0usize;

        for packet in demuxer.video_packets().take(1000) {
            if !packet.is_codec_params {
                video_count += 1;
            }
        }

        assert!(video_count > 0, "should receive video packets");
    }

    #[test]
    fn seek_to_start_is_idempotent() {
        setup();
        let mut demuxer = Demuxer::open(fixture_path()).unwrap();

        let first_pass: Vec<i64> = demuxer
            .video_packets()
            .filter(|p| !p.is_codec_params)
            .take(10)
            .map(|p| p.pts)
            .collect();

        demuxer.seek_to_start().unwrap();

        let second_pass: Vec<i64> = demuxer
            .video_packets()
            .filter(|p| !p.is_codec_params)
            .take(10)
            .map(|p| p.pts)
            .collect();

        assert_eq!(first_pass, second_pass);
        assert!(!first_pass.is_empty());
    }

    #[test]
    fn open_nonexistent_file_returns_error() {
        setup();
        let result = Demuxer::open(Path::new("nonexistent_file_for_test.mp4"));
        assert!(result.is_err());
        let err = result.err().unwrap();
        assert!(err.is_ffmpeg_error());
        assert!(!err.is_recoverable());
    }

    #[test]
    fn corrupt_file_does_not_crash_iterator() {
        setup();
        let header = std::fs::read(fixture_path()).unwrap();
        let tmp = std::env::temp_dir().join("corrupt_test_adeline.mp4");
        std::fs::write(&tmp, &header[..100]).unwrap();

        let result = Demuxer::open(&tmp);
        if let Ok(mut demuxer) = result {
            let count = demuxer.video_packets().count();
            assert_eq!(count, 0, "truncated file should yield no frames");
        }

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn iterator_exhausted_after_eof() {
        setup();
        let mut demuxer = Demuxer::open(fixture_path()).unwrap();
        let total: Vec<_> = demuxer.video_packets().collect();
        assert!(!total.is_empty(), "should have at least SPS/PPS packet");

        demuxer.seek_to_start().unwrap();
        let second_pass: Vec<_> = demuxer.video_packets().collect();
        assert_eq!(total.len(), second_pass.len());
    }

    #[test]
    fn nal_ref_idc_extracted_for_frames() {
        setup();
        let mut demuxer = Demuxer::open(fixture_path()).unwrap();
        let packets: Vec<_> = demuxer.video_packets().take(5).collect();

        assert!(packets[0].is_codec_params);
        assert_eq!(packets[0].nal_ref_idc, 0);
        assert_eq!(packets[0].frame_type(), FrameType::Unknown);

        for p in &packets[1..] {
            assert!(!p.is_codec_params);
            assert!(p.nal_ref_idc <= 3, "nal_ref_idc must be 0-3");
            assert_ne!(p.frame_type(), FrameType::Unknown);
        }
    }

    #[test]
    fn frame_type_i_frame() {
        let packet = VideoPacket {
            data: Bytes::new(),
            pts: 0,
            dts: 0,
            duration: 0,
            is_key: true,
            is_corrupt: false,
            is_codec_params: false,
            nal_ref_idc: 3,
        };
        assert_eq!(packet.frame_type(), FrameType::I);
    }

    #[test]
    fn frame_type_p_frame() {
        let packet = VideoPacket {
            data: Bytes::new(),
            pts: 0,
            dts: 0,
            duration: 0,
            is_key: false,
            is_corrupt: false,
            is_codec_params: false,
            nal_ref_idc: 2,
        };
        assert_eq!(packet.frame_type(), FrameType::P);
    }

    #[test]
    fn frame_type_b_frame() {
        let packet = VideoPacket {
            data: Bytes::new(),
            pts: 0,
            dts: 0,
            duration: 0,
            is_key: false,
            is_corrupt: false,
            is_codec_params: false,
            nal_ref_idc: 0,
        };
        assert_eq!(packet.frame_type(), FrameType::B);
    }

    #[test]
    fn frame_type_codec_params() {
        let packet = VideoPacket {
            data: Bytes::new(),
            pts: 0,
            dts: 0,
            duration: 0,
            is_key: true,
            is_corrupt: false,
            is_codec_params: true,
            nal_ref_idc: 0,
        };
        assert_eq!(packet.frame_type(), FrameType::Unknown);
    }

    #[test]
    fn sps_pps_has_zero_duration() {
        setup();
        let mut demuxer = Demuxer::open(fixture_path()).unwrap();
        let first = demuxer.video_packets().next().unwrap();
        assert!(first.is_codec_params);
        assert_eq!(first.duration, 0);
    }

    #[test]
    fn video_frames_have_nonzero_duration() {
        setup();
        let mut demuxer = Demuxer::open(fixture_path()).unwrap();
        let frames: Vec<_> = demuxer
            .video_packets()
            .filter(|p| !p.is_codec_params)
            .take(10)
            .collect();
        assert!(!frames.is_empty());
        for f in &frames {
            assert!(f.duration > 0, "video frame should have positive duration");
        }
    }

    #[test]
    fn video_stream_yields_frames() {
        setup();
        let mut demuxer = Demuxer::open(fixture_path()).unwrap();
        let mut stream = demuxer.video_stream();
        let mut count = 0;
        while let Some(_packet) = stream.next_packet() {
            count += 1;
            if count >= 100 {
                break;
            }
        }
        assert!(count > 0);
        assert!(stream.frames_yielded() > 0);
    }

    #[test]
    fn video_stream_not_suspicious_for_valid_file() {
        setup();
        let mut demuxer = Demuxer::open(fixture_path()).unwrap();
        let mut stream = demuxer.video_stream();
        while stream.next_packet().is_some() {}
        assert!(!stream.is_suspicious_eof());
        assert!(stream.is_likely_eof());
    }

    #[test]
    fn video_stream_suspicious_for_truncated_file() {
        setup();
        let header = std::fs::read(fixture_path()).unwrap();
        let tmp = std::env::temp_dir().join("truncated_stream_test.mp4");
        std::fs::write(&tmp, &header[..200]).unwrap();

        let mut demuxer = match Demuxer::open(&tmp) {
            Ok(d) => d,
            Err(_) => {
                let _ = std::fs::remove_file(&tmp);
                return;
            }
        };
        let mut stream = demuxer.video_stream();
        while stream.next_packet().is_some() {}
        if stream.frames_yielded() > 0 {
            assert!(stream.is_suspicious_eof());
        }

        let _ = std::fs::remove_file(&tmp);
    }
}

impl<'a> Iterator for VideoPacketIterator<'a> {
    type Item = VideoPacket;

    fn next(&mut self) -> Option<Self::Item> {
        if self.exhausted {
            return None;
        }

        if !self.sps_pps_sent {
            self.sps_pps_sent = true;
            return Some(VideoPacket {
                data: self.sps_pps.clone(),
                pts: 0,
                dts: 0,
                duration: 0,
                is_key: true,
                is_corrupt: false,
                is_codec_params: true,
                nal_ref_idc: 0,
            });
        }

        loop {
            let (stream, packet) = match self.packets.next() {
                Some(val) => val,
                None => {
                    self.exhausted = true;
                    return None;
                }
            };

            if stream.index() != self.video_stream_idx {
                continue;
            }

            if packet.is_corrupt() {
                continue;
            }

            let raw_data = packet.data().unwrap_or(&[]);
            let annexb_data = self.converter.convert_packet(raw_data);

            if annexb_data.is_empty() {
                continue;
            }

            let nal_ref_idc = if annexb_data.len() > 4 {
                (annexb_data[4] >> 5) & 0x03
            } else {
                0
            };

            return Some(VideoPacket {
                data: Bytes::from(annexb_data),
                pts: packet.pts().unwrap_or(0),
                dts: packet.dts().unwrap_or(0),
                duration: self.frame_duration,
                is_key: packet.is_key(),
                is_corrupt: false,
                is_codec_params: false,
                nal_ref_idc,
            });
        }
    }
}
