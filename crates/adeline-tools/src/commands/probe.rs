use clap::Args;
use std::path::PathBuf;

use adeline_demux::demuxer::Demuxer;

#[derive(Args)]
pub struct ProbeArgs {
    #[arg(help = "Path to MP4 file")]
    pub file: PathBuf,
}

pub fn run(args: ProbeArgs) -> anyhow::Result<()> {
    let demuxer = Demuxer::open(&args.file)?;
    let info = demuxer.stream_info();

    println!("file:        {}", args.file.display());
    println!("codec:       H.264");
    println!("profile:     {} ({:#04x})", profile_name(info.profile_idc), info.profile_idc);
    println!("level:       {}.{}", info.level_idc / 10, info.level_idc % 10);
    println!("resolution:  {}x{}", info.width, info.height);
    println!("framerate:   {}/{} ({:.2} fps)",
        info.r_frame_rate.numerator(),
        info.r_frame_rate.denominator(),
        info.fps()
    );
    println!("time_base:   {}/{}", info.time_base.numerator(), info.time_base.denominator());
    println!("duration:    {:.2}s", info.duration_secs);
    println!("frames:      {}", info.nb_frames);
    println!();

    let avcc = &info.avcc_config;
    println!("avcc:");
    println!("  version:           {}", avcc.configuration_version);
    println!("  nal_length_size:   {}", avcc.nal_length_size);
    println!("  sps_count:         {}", avcc.num_sps());
    println!("  pps_count:         {}", avcc.num_pps());
    println!("  extradata_size:    {} bytes (sps:{} pps:{})",
        avcc.sps_list.iter().map(|s| s.len()).sum::<usize>()
            + avcc.pps_list.iter().map(|p| p.len()).sum::<usize>() + 8,
        avcc.sps_list.iter().map(|s| s.len()).sum::<usize>(),
        avcc.pps_list.iter().map(|p| p.len()).sum::<usize>()
    );

    let sps = &info.sps_info;
    println!("sps:");
    println!("  max_reorder_frames: {} (source: {})", sps.max_num_reorder_frames, sps.reorder_source);

    Ok(())
}

fn profile_name(profile_idc: u8) -> &'static str {
    match profile_idc {
        66 => "Baseline",
        77 => "Main",
        88 => "Extended",
        100 => "High",
        110 => "High 10",
        122 => "High 4:2:2",
        144 => "High 4:4:4",
        _ => "Unknown",
    }
}
