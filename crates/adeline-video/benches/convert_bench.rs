use criterion::{black_box, Criterion};
use adeline_video::convert::AvccToAnnexB;

fn bench_convert_single_nalu(c: &mut Criterion) {
    let converter = AvccToAnnexB::with_nal_length_size(4);
    let nalu = vec![0x65, 0x88, 0x84, 0x00, 0x10, 0x00, 0x00, 0x00];
    let mut input = Vec::new();
    input.extend_from_slice(&(nalu.len() as u32).to_be_bytes());
    input.extend_from_slice(&nalu);

    c.bench_function("convert_packet_single_nalu", |b| {
        b.iter(|| converter.convert_packet(black_box(&input)))
    });
}

fn bench_convert_empty(c: &mut Criterion) {
    let converter = AvccToAnnexB::with_nal_length_size(4);

    c.bench_function("convert_packet_empty", |b| {
        b.iter(|| converter.convert_packet(black_box(&[])))
    });
}

fn bench_convert_multi_nalu(c: &mut Criterion) {
    let converter = AvccToAnnexB::with_nal_length_size(4);
    let nalu1 = vec![0x67, 0x42, 0x00, 0x1e, 0xa0];
    let nalu2 = vec![0x68, 0xce, 0x01, 0x0f, 0x20];
    let nalu3 = vec![0x65, 0x88, 0x84, 0x00, 0x10];
    let mut input = Vec::new();
    for nalu in &[&nalu1, &nalu2, &nalu3] {
        input.extend_from_slice(&(nalu.len() as u32).to_be_bytes());
        input.extend_from_slice(nalu);
    }

    c.bench_function("convert_packet_multi_nalu", |b| {
        b.iter(|| converter.convert_packet(black_box(&input)))
    });
}

criterion::criterion_group!(benches, bench_convert_single_nalu, bench_convert_empty, bench_convert_multi_nalu);
criterion::criterion_main!(benches);
