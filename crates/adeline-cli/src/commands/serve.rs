use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use adeline_control::UnixTransport;
use adeline_demux::demuxer::Demuxer;
use adeline_engine::engine::{Engine, EngineConfig};
use adeline_engine::publisher::NullPublisher;
use adeline_core::service::Service;

pub async fn run_dry(
    streams: Vec<(PathBuf, Option<String>, EngineConfig)>,
) -> anyhow::Result<()> {
    for (path, _name, engine_config) in &streams {
        log::info!(
            "Dry run: {} (speed: {}, loop: {})",
            path.display(),
            engine_config.speed,
            engine_config.loop_playback,
        );

        let path = path.clone();
        let config = *engine_config;
        tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
            let demuxer = Demuxer::open(&path)?;
            let publisher = Box::new(NullPublisher::new());
            let mut engine = Engine::new(demuxer, publisher, config, CancellationToken::new());
            engine.run()?;
            Ok(())
        })
        .await??;
    }

    Ok(())
}

const DEFAULT_SOCKET: &str = "/tmp/adeline.sock";

pub async fn run_live(
    streams: Vec<(PathBuf, Option<String>, EngineConfig)>,
    rtsp_address: &str,
) -> anyhow::Result<()> {
    log::info!("Starting RTSP server on {}", rtsp_address);

    let mut service = Service::new(rtsp_address.to_string());
    let mut used_names = HashSet::new();

    // Start Unix socket transport for external control
    let transport = UnixTransport::new(service.bus().clone());
    tokio::spawn(async move {
        if let Err(e) = transport.listen(DEFAULT_SOCKET).await {
            log::error!("Control socket error: {}", e);
        }
    });
    log::info!("Control socket listening on {}", DEFAULT_SOCKET);

    for (path, explicit_name, engine_config) in &streams {
        let name = match explicit_name {
            Some(n) => resolve_name(n, &used_names),
            None => derive_stream_name(path, &used_names),
        };
        used_names.insert(name.clone());

        let stream_path = format!("live/{}", name);
        service
            .publish_stream(&stream_path, path.clone(), *engine_config)
            .await?;
        log::info!(
            "Stream published: rtsp://127.0.0.1:8554/{}",
            stream_path,
        );
    }

    log::info!(
        "{} stream(s) published. Press Ctrl+C to stop.",
        streams.len(),
    );

    // Wrap for shared ownership between control loop and shutdown
    let service = Arc::new(Mutex::new(service));

    // Spawn control loop (command dispatch + reconciliation) in background
    let svc = service.clone();
    let control_handle = tokio::spawn(async move {
        if let Err(e) = svc.lock().await.run_control_loop().await {
            log::error!("Control loop error: {}", e);
        }
    });

    // Wait for shutdown signal
    tokio::signal::ctrl_c().await?;
    log::info!("Shutting down...");

    // Stop control loop by dropping its Arc — it'll break when bus closes.
    // But that's not clean. Let's just wait for the lock and shutdown.
    let mut svc = service.lock().await;
    svc.shutdown().await?;
    drop(svc);
    drop(service); // drop Arc so control loop's recv() returns None

    control_handle.abort();
    let _ = std::fs::remove_file(DEFAULT_SOCKET);
    log::info!("Shutdown complete.");
    Ok(())
}

fn derive_stream_name(path: &Path, used: &HashSet<String>) -> String {
    let base = path
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| n != "." && n != "..")
        .unwrap_or_else(|| {
            path.file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "stream".to_string())
        });

    resolve_name(&base, used)
}

fn resolve_name(base: &str, used: &HashSet<String>) -> String {
    if !used.contains(base) {
        return base.to_string();
    }

    for i in 2..100 {
        let candidate = format!("{}_{}", base, i);
        if !used.contains(&candidate) {
            return candidate;
        }
    }

    format!("{}_{}", base, used.len() + 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derive_name_from_parent_dir() {
        let used = HashSet::new();
        let name = derive_stream_name(
            Path::new("data/videos/paddle/video.mp4"),
            &used,
        );
        assert_eq!(name, "paddle");
    }

    #[test]
    fn derive_name_from_file_stem() {
        let used = HashSet::new();
        let name = derive_stream_name(Path::new("./lone_video.mp4"), &used);
        assert_eq!(name, "lone_video");
    }

    #[test]
    fn derive_name_collision() {
        let mut used = HashSet::new();
        used.insert("paddle".to_string());
        let name = derive_stream_name(
            Path::new("data/videos/paddle/video.mp4"),
            &used,
        );
        assert_eq!(name, "paddle_2");
    }

    #[test]
    fn derive_name_multiple_collisions() {
        let mut used = HashSet::new();
        used.insert("paddle".to_string());
        used.insert("paddle_2".to_string());
        let name = derive_stream_name(
            Path::new("data/videos/paddle/video.mp4"),
            &used,
        );
        assert_eq!(name, "paddle_3");
    }
}
