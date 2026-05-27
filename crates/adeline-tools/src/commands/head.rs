use clap::Args;
use std::path::PathBuf;

use adeline_demux::demuxer::Demuxer;
use adeline_video::annexb::AnnexBWriter;

#[derive(Args)]
pub struct HeadArgs {
    #[arg(help = "Path to MP4 file")]
    pub file: PathBuf,

    #[arg(short = 'n', long, default_value = "100", help = "Number of frames to extract")]
    pub frames: usize,

    #[arg(short = 'o', long, default_value = "/tmp/adeline_head.264", help = "Output file")]
    pub output: PathBuf,
}

pub fn run(args: HeadArgs) -> anyhow::Result<()> {
    let mut demuxer = Demuxer::open(&args.file)?;
    let info = demuxer.stream_info();

    println!("Extracting {} frames from {} to {}",
        args.frames, args.file.display(), args.output.display());
    println!("Stream: {} {}x{} {:.2}fps",
        info.description(),
        info.width, info.height, info.fps());

    let mut writer = AnnexBWriter::with_capacity(args.frames * 512 * 1024);

    let mut frame_count = 0usize;
    let mut idr_count = 0usize;
    let mut corrupt_count = 0usize;

    for packet in demuxer.video_packets() {
        if frame_count >= args.frames {
            break;
        }

        if packet.is_corrupt {
            corrupt_count += 1;
            continue;
        }

        writer.write_raw(&packet.data);

        if packet.is_codec_params {
            continue;
        }

        frame_count += 1;

        if packet.is_key {
            idr_count += 1;
        }
    }

    let output_data = writer.into_bytes();
    std::fs::write(&args.output, &output_data)?;

    println!("Wrote {} bytes ({:.1} MB) to {}",
        output_data.len(),
        output_data.len() as f64 / (1024.0 * 1024.0),
        args.output.display()
    );
    println!("Frames written: {} (IDR: {}, corrupt skipped: {})",
        frame_count, idr_count, corrupt_count);

    Ok(())
}
