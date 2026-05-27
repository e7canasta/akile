use clap::{Parser, Subcommand};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

#[derive(Parser)]
#[command(name = "adeline-ctl", about = "Control adeline streams")]
struct Cli {
    /// Unix socket path [default: /tmp/adeline.sock]
    #[arg(long, default_value = "/tmp/adeline.sock")]
    socket: String,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Observe live stream status changes
    Observe {
        /// Key expression to subscribe to
        #[arg(default_value = "adeline/v1/**")]
        key_expr: String,
    },
    /// Query current stream state
    List,
    /// Start a new stream
    Start {
        /// Path to MP4 file
        path: String,
        /// Stream name (default: derived from path)
        #[arg(long)]
        name: Option<String>,
        /// Playback speed
        #[arg(long, default_value = "1.0")]
        speed: f64,
        /// Loop on EOF
        #[arg(long)]
        r#loop: bool,
    },
    /// Stop a running stream
    Stop {
        /// Stream name
        name: String,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Command::Observe { key_expr } => observe(&cli.socket, &key_expr).await,
        Command::List => list(&cli.socket).await,
        Command::Start { path, name, speed, r#loop } => {
            start(&cli.socket, &path, name, speed, r#loop).await
        }
        Command::Stop { name } => stop(&cli.socket, &name).await,
    }
}

async fn connect(socket: &str) -> anyhow::Result<UnixStream> {
    Ok(UnixStream::connect(socket).await?)
}

async fn observe(socket: &str, key_expr: &str) -> anyhow::Result<()> {
    let stream = connect(socket).await?;
    let (reader, mut writer) = stream.into_split();

    writer
        .write_all(format!("SUBSCRIBE {}\n", key_expr).as_bytes())
        .await?;

    let mut lines = BufReader::new(reader).lines();
    while let Some(line) = lines.next_line().await? {
        println!("{}", line);
    }

    Ok(())
}

async fn list(socket: &str) -> anyhow::Result<()> {
    let stream = connect(socket).await?;
    let (reader, mut writer) = stream.into_split();

    writer
        .write_all(b"QUERY adeline/v1/streams/*/status\n")
        .await?;

    let mut lines = BufReader::new(reader).lines();
    while let Some(line) = lines.next_line().await? {
        if line == "." {
            break;
        }
        println!("{}", line);
    }

    Ok(())
}

async fn start(
    socket: &str,
    path: &str,
    name: Option<String>,
    speed: f64,
    loop_playback: bool,
) -> anyhow::Result<()> {
    let stream = connect(socket).await?;
    let (reader, mut writer) = stream.into_split();

    let cmd = serde_json::json!({
        "path": path,
        "name": name,
        "speed": speed,
        "loop": loop_playback,
    });

    writer
        .write_all(format!("PUBLISH adeline/v1/control/start {}\n", cmd).as_bytes())
        .await?;

    let mut lines = BufReader::new(reader).lines();
    while let Some(line) = lines.next_line().await? {
        println!("{}", line);
    }

    Ok(())
}

async fn stop(socket: &str, name: &str) -> anyhow::Result<()> {
    let stream = connect(socket).await?;
    let (reader, mut writer) = stream.into_split();

    writer
        .write_all(format!("PUBLISH adeline/v1/control/stop {}\n", name).as_bytes())
        .await?;

    let mut lines = BufReader::new(reader).lines();
    while let Some(line) = lines.next_line().await? {
        println!("{}", line);
    }

    Ok(())
}
