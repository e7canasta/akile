use std::path::PathBuf;

use clap::{Parser, Subcommand};

use adeline_engine::engine::EngineConfig;

mod commands;

#[derive(Parser)]
#[command(name = "adeline", about = "Video file to RTSP live stream")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Stream one or more MP4 video files via RTSP
    Serve {
        /// One or more MP4 video files to stream
        #[arg(value_name = "FILES")]
        files: Vec<PathBuf>,

        /// Playback speed: 1.0 = real-time, 0.0 = as fast as possible, 2.0 = double speed
        #[arg(long, default_value = "1.0")]
        speed: f64,

        /// Loop the video on EOF
        #[arg(long)]
        r#loop: bool,

        /// Dry run: process frames without network (NullPublisher)
        #[arg(long)]
        dry_run: bool,

        /// TOML config file with additional streams
        #[arg(long)]
        config: Option<PathBuf>,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    adeline_demux::ensure_ffmpeg_initialized();
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("info"),
    )
    .init();

    let cli = Cli::parse();

    match cli.command {
        Commands::Serve {
            files,
            speed,
            r#loop: loop_playback,
            dry_run,
            config,
        } => {
            if files.is_empty() && config.is_none() {
                anyhow::bail!("At least one FILES argument or --config <toml> is required");
            }

            let global_config = EngineConfig {
                speed,
                loop_playback,
            };

            let mut all_streams: Vec<(PathBuf, Option<String>, EngineConfig)> = Vec::new();

            for file in &files {
                all_streams.push((file.clone(), None, global_config));
            }

            if let Some(config_path) = &config {
                let content = std::fs::read_to_string(config_path)?;
                let cfg: adeline_core::config::AdelineConfig = toml::from_str(&content)?;
                let rtsp_addr = cfg
                    .server
                    .as_ref()
                    .and_then(|s| s.rtsp_address.clone())
                    .unwrap_or_else(|| "0.0.0.0:8554".to_string());

                for stream in &cfg.streams {
                    let sc = EngineConfig {
                        speed: stream.speed.unwrap_or(1.0),
                        loop_playback: stream.loop_playback.unwrap_or(false),
                    };
                    all_streams.push((stream.path.clone(), stream.name.clone(), sc));
                }

                if dry_run {
                    return commands::serve::run_dry(all_streams).await;
                } else {
                    return commands::serve::run_live(all_streams, &rtsp_addr).await;
                }
            }

            if dry_run {
                commands::serve::run_dry(all_streams).await
            } else {
                commands::serve::run_live(all_streams, "0.0.0.0:8554").await
            }
        }
    }
}
