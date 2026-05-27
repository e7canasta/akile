use criterion::{black_box, Criterion};
use std::path::Path;
use tokio_util::sync::CancellationToken;
use bytes::Bytes;

use adeline_demux::demuxer::{Demuxer, VideoPacket};
use adeline_engine::engine::{Engine, EngineConfig};
use adeline_engine::publisher::NullPublisher;
use adeline_engine::reorder::BFrameReorderer;

fn fixture_path() -> &'static Path {
    Path::new("../../data/videos/paddle/video.mp4")
}

fn bench_engine_pipeline(c: &mut Criterion) {
    adeline_demux::ensure_ffmpeg_initialized();
    let fixture = fixture_path();
    if !fixture.exists() {
        eprintln!("Skipping engine_pipeline: fixture not found at {:?}", fixture);
        return;
    }

    c.bench_function("engine_pipeline_full", |b| {
        b.iter(|| {
            let demuxer = Demuxer::open(fixture).unwrap();
            let publisher = Box::new(NullPublisher::new());
            let config = EngineConfig {
                speed: 0.0,
                loop_playback: false,
            };
            let mut engine = Engine::new(demuxer, publisher, config, CancellationToken::new());
            black_box(engine.run().unwrap());
        })
    });
}

fn bench_reorderer_push(c: &mut Criterion) {
    let packets: Vec<VideoPacket> = (0..200)
        .map(|i| {
            let pts = i * 3000;
            let (is_key, nal_ref_idc) = if i % 30 == 0 {
                (true, 3)
            } else if i % 3 == 0 {
                (false, 2)
            } else {
                (false, 0)
            };
            VideoPacket {
                data: Bytes::from(format!("frame_{}", i)),
                pts,
                dts: pts,
                duration: 3000,
                is_key,
                is_corrupt: false,
                is_codec_params: false,
                nal_ref_idc,
            }
        })
        .collect();

    c.bench_function("reorderer_push_ipbb", |b| {
        b.iter(|| {
            let mut reorderer = BFrameReorderer::new(2);
            let mut total_emitted = 0;
            for pkt in &packets {
                let emitted = reorderer.push(pkt.clone());
                total_emitted += emitted.len();
            }
            let flushed = reorderer.flush();
            total_emitted += flushed.len();
            black_box(total_emitted);
        })
    });
}

criterion::criterion_group!(benches, bench_engine_pipeline, bench_reorderer_push);
criterion::criterion_main!(benches);
