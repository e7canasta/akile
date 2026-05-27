use tokio_util::sync::CancellationToken;
use adeline_demux::demuxer::{Demuxer, FrameType};

use crate::error::EngineError;
use crate::publisher::StreamPublisher;
use crate::reorder::BFrameReorderer;
use crate::timing::TimingController;

pub struct Engine {
    demuxer: Demuxer,
    speed: f64,
    loop_playback: bool,
    publisher: Box<dyn StreamPublisher>,
    shutdown: CancellationToken,
}

#[derive(Debug, Copy, Clone)]
pub struct EngineConfig {
    pub speed: f64,
    pub loop_playback: bool,
}

impl Engine {
    pub fn new(
        demuxer: Demuxer,
        publisher: Box<dyn StreamPublisher>,
        config: EngineConfig,
        shutdown: CancellationToken,
    ) -> Self {
        Self {
            demuxer,
            speed: config.speed,
            loop_playback: config.loop_playback,
            publisher,
            shutdown,
        }
    }

    pub fn run(&mut self) -> Result<(), EngineError> {
        let info = self.demuxer.stream_info().clone();
        let time_base_num = info.time_base.0 as i64;
        let time_base_den = info.time_base.1 as i64;

        let mut reorderer = BFrameReorderer::new(info.sps_info.max_num_reorder_frames);
        let mut timing = TimingController::new(info.time_base, self.speed);
        let sps_pps = self.demuxer.sps_pps();

        self.publisher.publish_codec_params(sps_pps.clone())?;

        let mut loop_count = 0u64;
        let mut frame_count = 0u64;

        loop {
            let mut iter = self.demuxer.video_packets();

            for packet in iter.by_ref() {
                if self.shutdown.is_cancelled() {
                    let remaining = reorderer.flush();
                    for pkt in remaining {
                        let pts = pkt.pts;
                        timing.wait(pts);
                        let rtp_ts = Self::pts_to_rtp(pts, time_base_num, time_base_den);
                        self.publisher.publish_video(rtp_ts, pkt.data)?;
                    }
                    self.publisher.close()?;
                    return Ok(());
                }

                match packet.frame_type() {
                    FrameType::Unknown => {}
                    FrameType::I | FrameType::P | FrameType::B => {
                        let emitted = reorderer.push(packet);
                        for ready in emitted {
                            frame_count += 1;
                            let pts = ready.pts;
                            let ft = ready.frame_type();
                            timing.wait(pts);
                            let rtp_ts = Self::pts_to_rtp(pts, time_base_num, time_base_den);
                            self.publisher.publish_video(rtp_ts, ready.data)?;
                            Self::log_metrics(frame_count, pts, ft, &reorderer, &timing);
                        }
                    }
                }
            }

            let remaining = reorderer.flush();
            for pkt in remaining {
                frame_count += 1;
                let pts = pkt.pts;
                let ft = pkt.frame_type();
                timing.wait(pts);
                let rtp_ts = Self::pts_to_rtp(pts, time_base_num, time_base_den);
                self.publisher.publish_video(rtp_ts, pkt.data)?;
                Self::log_metrics(frame_count, pts, ft, &reorderer, &timing);
            }

            if !self.loop_playback {
                break;
            }

            loop_count += 1;
            log::info!("Loop: {}", loop_count);
            self.demuxer.seek_to_start()?;
            timing.reset();
            self.publisher.publish_codec_params(sps_pps.clone())?;
        }

        self.publisher.close()?;
        let (report_frames, report_bytes) = self
            .publisher
            .stats()
            .unwrap_or((frame_count, 0));
        log::info!(
            "Engine finished: {} frames, {} bytes, {} loop(s)",
            report_frames,
            report_bytes,
            loop_count,
        );
        Ok(())
    }

    fn log_metrics(
        frame_count: u64,
        pts: i64,
        frame_type: FrameType,
        reorderer: &BFrameReorderer,
        timing: &TimingController,
    ) {
        if frame_count.is_multiple_of(300) {
            let stats = timing.stats();
            log::info!(
                "Frames emitted: {n} | PTS: {pts} | Type: {ft:?} | Buffer: {depth} | Wait: {wait:?}",
                n = frame_count,
                pts = pts,
                ft = frame_type,
                depth = reorderer.buffered_count(),
                wait = stats.total_wait,
            );
        }
    }

    fn pts_to_rtp(pts: i64, time_base_num: i64, time_base_den: i64) -> u32 {
        let rtp = pts.wrapping_mul(90000).wrapping_mul(time_base_num) / time_base_den;
        rtp as u32
    }
}
