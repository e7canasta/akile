use clap::{Parser, Subcommand};

mod commands;

#[derive(Parser)]
#[command(name = "adeline-tools", about = "Video manipulation CLI tools")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    Probe(commands::probe::ProbeArgs),
    Head(commands::head::HeadArgs),
    Validate(commands::validate::ValidateArgs),
}

fn main() -> anyhow::Result<()> {
    adeline_demux::ensure_ffmpeg_initialized();
    env_logger::init();
    let cli = Cli::parse();

    match cli.command {
        Commands::Probe(args) => commands::probe::run(args),
        Commands::Head(args) => commands::head::run(args),
        Commands::Validate(args) => commands::validate::run(args),
    }
}
