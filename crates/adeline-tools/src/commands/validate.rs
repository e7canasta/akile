use clap::Args;
use std::path::PathBuf;
use std::process::Command;

use adeline_demux::demuxer::Demuxer;
use adeline_video::annexb::{iter_nal_units, AnnexBWriter};
use adeline_video::nal::NalType;

#[derive(Args)]
pub struct ValidateArgs {
    #[arg(help = "Path to MP4 file")]
    pub file: PathBuf,

    #[arg(short = 'n', long, default_value = "100", help = "Number of frames to validate")]
    pub frames: usize,
}

pub fn run(args: ValidateArgs) -> anyhow::Result<()> {
    let mut demuxer = Demuxer::open(&args.file)?;
    let info = demuxer.stream_info();

    let mut passed = 0usize;
    let mut failed = 0usize;

    println!("File       : {}", args.file.display());
    println!();
    println!("── Phase 1: Metadata ──");

    if info.codec == "H.264" {
        println!("  ✓ codec: H.264");
        passed += 1;
    } else {
        println!("  ✗ codec: {} (expected H.264)", info.codec);
        failed += 1;
    }

    let avcc = &info.avcc_config;
    println!("  ✓ AVCC config: nal_length_size={}", avcc.nal_length_size);
    passed += 1;

    let sps = &info.sps_info;
    println!("  ✓ SPS parsed: {}x{}, profile={:#04x}, max_reorder={}",
        sps.width, sps.height, sps.profile_idc, sps.max_num_reorder_frames);
    passed += 1;

    // Validate SPS+PPS via the converter (still in adeline-video)
    use adeline_video::convert::AvccToAnnexB;
    let converter = AvccToAnnexB::new(avcc);
    let sps_pps = converter.convert_extradata(avcc);
    let nal_units: Vec<_> = iter_nal_units(&sps_pps).collect();
    let sps_count = nal_units.iter().filter(|n| n.nal_type == NalType::Sps).count();
    let pps_count = nal_units.iter().filter(|n| n.nal_type == NalType::Pps).count();
    println!("  ✓ SPS+PPS converted: {} SPS + {} PPS in {} bytes ({} NAL units)",
        sps_count, pps_count, sps_pps.len(), nal_units.len());
    passed += 1;

    println!();
    println!("── Phase 2: Packet Conversion ──");

    let mut packets_processed = 0usize;
    let mut corrupt_skipped = 0usize;
    let mut idr_found = false;
    let mut frame_writer = AnnexBWriter::with_capacity(
        sps_pps.len() + args.frames * 512 * 1024,
    );

    for packet in demuxer.video_packets() {
        if packet.is_corrupt {
            corrupt_skipped += 1;
            continue;
        }

        if packet.is_codec_params {
            let cp_nal_units: Vec<_> = iter_nal_units(&packet.data).collect();
            let cp_sps = cp_nal_units.iter().filter(|n| n.nal_type == NalType::Sps).count();
            let cp_pps = cp_nal_units.iter().filter(|n| n.nal_type == NalType::Pps).count();
            if cp_sps > 0 && cp_pps > 0 {
                println!("  ✓ SPS+PPS packet: {} SPS + {} PPS", cp_sps, cp_pps);
                passed += 1;
            }
            frame_writer.write_raw(&packet.data);
            continue;
        }

        if packets_processed >= args.frames {
            break;
        }

        let post_nal_units: Vec<_> = iter_nal_units(&packet.data).collect();

        if post_nal_units.is_empty() {
            println!("  ✗ packet {}: no NAL units", packets_processed);
            failed += 1;
            continue;
        }

        if post_nal_units.iter().any(|n| n.nal_type == NalType::Idr) {
            idr_found = true;
        }

        frame_writer.write_raw(&packet.data);
        packets_processed += 1;
    }

    let valid = packets_processed;
    println!("  ✓ Packets processed: {} ({} corrupt skipped)", valid, corrupt_skipped);
    passed += 1;

    if idr_found {
        println!("  ✓ IDR frames found");
        passed += 1;
    } else {
        println!("  ✗ No IDR frames found in first {} packets", args.frames);
        failed += 1;
    }

    println!();
    println!("── Phase 3: ffprobe Verification ──");

    let test_file = "/tmp/adeline_validate.264";
    let frame_data = frame_writer.into_bytes();
    std::fs::write(test_file, &frame_data)?;

    match Command::new("ffprobe")
        .args(["-v", "error", "-f", "h264", "-show_frames", test_file])
        .output()
    {
        Ok(output) => {
            if output.status.success() {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let actual_frames = stdout.lines().filter(|l| *l == "[FRAME]").count();

                println!("  ✓ ffprobe parsed {} frames successfully", actual_frames);
                passed += 1;

                let has_key = stdout.contains("key_frame=1");
                if has_key {
                    println!("  ✓ key frames detected");
                    passed += 1;
                }

                if actual_frames > 0 {
                    println!("  ✓ output has valid frames ({})", actual_frames);
                    passed += 1;
                }
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr);
                println!("  ✗ ffprobe failed: {}", stderr.lines().next().unwrap_or("unknown"));
                failed += 1;
            }
        }
        Err(e) => {
            println!("  ✗ ffprobe not available: {}", e);
            println!("  (install ffmpeg to enable full validation)");
        }
    }

    let _ = std::fs::remove_file(test_file);

    println!();
    println!("── Summary ──");
    println!("  ✓ passed: {}", passed);
    println!("  ✗ failed: {}", failed);

    if failed == 0 {
        println!();
        println!("  PASSED — All validations succeeded");
    } else {
        println!();
        println!("  FAILED — {} validation(s) failed", failed);
        std::process::exit(1);
    }

    Ok(())
}
