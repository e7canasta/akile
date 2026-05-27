#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    use bytes::Bytes;
    use tokio_util::sync::CancellationToken;

    use adeline_engine::engine::{Engine, EngineConfig};
    use adeline_engine::error::EngineError;
    use adeline_engine::publisher::StreamPublisher;
    use adeline_demux::demuxer::Demuxer;

    struct SpyPublisher {
        frames: Arc<Mutex<Vec<(u32, Vec<u8>)>>>,
        codec_params: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    impl SpyPublisher {
        fn new(
            frames: Arc<Mutex<Vec<(u32, Vec<u8>)>>>,
            codec_params: Arc<Mutex<Vec<Vec<u8>>>>,
        ) -> Self {
            Self { frames, codec_params }
        }
    }

    impl StreamPublisher for SpyPublisher {
        fn publish_video(&mut self, ts: u32, data: Bytes) -> Result<(), EngineError> {
            self.frames.lock().unwrap().push((ts, data.to_vec()));
            Ok(())
        }

        fn publish_codec_params(&mut self, sps_pps: Bytes) -> Result<(), EngineError> {
            self.codec_params.lock().unwrap().push(sps_pps.to_vec());
            Ok(())
        }

        fn close(&mut self) -> Result<(), EngineError> {
            Ok(())
        }
    }

    fn test_video_path() -> &'static Path {
        Path::new("/tmp/test_engine.mp4")
    }

    #[test]
    fn engine_integration_basic() {
        let video_path = test_video_path();
        if !video_path.exists() {
            eprintln!("Skipping: {:?} not found", video_path);
            return;
        }

        adeline_demux::ensure_ffmpeg_initialized();

        let demuxer = Demuxer::open(video_path).expect("open");
        let frames = Arc::new(Mutex::new(Vec::new()));
        let codec_params = Arc::new(Mutex::new(Vec::new()));

        let spy = Box::new(SpyPublisher::new(frames.clone(), codec_params.clone()));
        let config = EngineConfig { speed: 0.0, loop_playback: false };
        let mut engine = Engine::new(demuxer, spy, config, CancellationToken::new());
        engine.run().expect("engine run");

        let fr = frames.lock().unwrap();
        let cp = codec_params.lock().unwrap();

        assert!(!cp.is_empty(), "SPS+PPS must be published");
        assert!(!fr.is_empty(), "frames must be published");

        for (i, (_, data)) in fr.iter().enumerate() {
            assert!(!data.is_empty(), "frame {} is empty", i);
        }
    }

    #[test]
    fn engine_integration_first_frame_has_start_code() {
        let video_path = test_video_path();
        if !video_path.exists() {
            return;
        }

        adeline_demux::ensure_ffmpeg_initialized();

        let demuxer = Demuxer::open(video_path).expect("open");
        let frames = Arc::new(Mutex::new(Vec::new()));
        let codec_params = Arc::new(Mutex::new(Vec::new()));

        let spy = Box::new(SpyPublisher::new(frames.clone(), codec_params.clone()));
        let config = EngineConfig { speed: 0.0, loop_playback: false };
        let mut engine = Engine::new(demuxer, spy, config, CancellationToken::new());
        engine.run().expect("engine run");

        let fr = frames.lock().unwrap();
        let cp = codec_params.lock().unwrap();

        assert_eq!(cp.len(), 1, "exactly one codec params call");
        assert!(cp[0].len() > 10, "SPS+PPS data must be non-trivial");

        let first = &fr[0].1;
        let has_start_code = first.windows(4).any(|w| w == &[0, 0, 0, 1])
            || first.windows(3).any(|w| w == &[0, 0, 1]);
        assert!(has_start_code, "first video frame must have AnnexB start code");
    }
}
