use criterion::{black_box, Criterion};
use std::path::Path;
use adeline_demux::demuxer::Demuxer;

fn bench_demux_iter(c: &mut Criterion) {
    adeline_demux::ensure_ffmpeg_initialized();
    let fixture = Path::new("../../data/videos/paddle/video.mp4");

    c.bench_function("demux_iter_100_packets", |b| {
        b.iter(|| {
            let mut demuxer = Demuxer::open(fixture).unwrap();
            let count = demuxer.video_packets().take(100).count();
            black_box(count);
        })
    });
}

criterion::criterion_group!(benches, bench_demux_iter);
criterion::criterion_main!(benches);
