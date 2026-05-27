use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use streamhub::define::{
    NotifyInfo, PubDataType, PublishType, PublisherInfo,
    StreamHubEvent, StreamHubEventSender,
};
use streamhub::stream::StreamIdentifier;
use streamhub::utils::{RandomDigitCount, Uuid};
use streamhub::StreamsHub;

use xrtsp::rtsp::RtspServer;

use adeline_control::ControlBus;
use adeline_demux::demuxer::Demuxer;
use adeline_engine::engine::{Engine, EngineConfig};
use adeline_engine::publisher::DirectPublisher;

use crate::error::CoreError;
use crate::handler::AdelineStreamHandler;

const BUS_PREFIX: &str = "adeline/v1";
const MAX_RESTARTS: usize = 3;

struct StreamInstance {
    handle: JoinHandle<Result<(), CoreError>>,
    cancel_token: CancellationToken,
    identifier: StreamIdentifier,
    info: PublisherInfo,
    restart_policy: RestartPolicy,
    video_path: PathBuf,
    config: EngineConfig,
    name: String,
    restart_count: usize,
}

#[derive(Clone, Debug)]
enum RestartPolicy {
    Never,
    OnError { max_retries: usize },
}

impl RestartPolicy {
    fn max_allowed(&self) -> usize {
        match self {
            Self::Never => 0,
            Self::OnError { max_retries } => *max_retries,
        }
    }
}

impl StreamInstance {
    fn status(&self) -> StreamStatus {
        StreamStatus {
            stream_path: self.identifier.to_string(),
            alive: !self.handle.is_finished(),
        }
    }
}

pub struct Service {
    hub_event_sender: StreamHubEventSender,
    _hub_handle: JoinHandle<()>,
    _rtsp_handle: JoinHandle<Result<(), std::io::Error>>,
    bus: ControlBus,
    streams: Vec<StreamInstance>,
}

impl Service {
    pub fn new(rtsp_address: String) -> Self {
        let (event_producer, event_consumer) = mpsc::unbounded_channel();
        let mut hub = StreamsHub::new(None, event_producer.clone(), event_consumer);

        let hub_handle = tokio::spawn(async move {
            hub.run().await;
        });

        let mut rtsp_server = RtspServer::new(rtsp_address, event_producer.clone(), None);
        let rtsp_handle = tokio::spawn(async move {
            rtsp_server.run().await
        });

        let bus = ControlBus::new(256);

        Self {
            hub_event_sender: event_producer,
            _hub_handle: hub_handle,
            _rtsp_handle: rtsp_handle,
            bus,
            streams: Vec::new(),
        }
    }

    pub async fn publish_stream(
        &mut self,
        stream_path: &str,
        video_path: PathBuf,
        config: EngineConfig,
    ) -> Result<(), CoreError> {
        self.publish_stream_with_policy(
            stream_path,
            video_path,
            config,
            RestartPolicy::Never,
        )
        .await
    }

    async fn publish_stream_with_policy(
        &mut self,
        stream_path: &str,
        video_path: PathBuf,
        config: EngineConfig,
        restart_policy: RestartPolicy,
    ) -> Result<(), CoreError> {
        let stream_path = stream_path.to_string();
        let name = stream_path
            .strip_prefix("live/")
            .unwrap_or(&stream_path)
            .to_string();
        let hub_sender = self.hub_event_sender.clone();
        let bus = self.bus.clone();

        let cancel_token = CancellationToken::new();
        let engine_token = cancel_token.clone();

        let identifier = StreamIdentifier::Rtsp {
            stream_path: stream_path.clone(),
        };
        let info = PublisherInfo {
            id: Uuid::new(RandomDigitCount::Four),
            pub_type: PublishType::RtspPush,
            pub_data_type: PubDataType::Frame,
            notify_info: NotifyInfo {
                request_url: format!("rtsp://127.0.0.1:8554/{}", stream_path),
                remote_addr: "local".to_string(),
            },
        };

        let video_path_for_store = video_path.clone();

        let handle: JoinHandle<Result<(), CoreError>> = {
            let identifier = identifier.clone();
            let info = info.clone();
            let name = name.clone();
            tokio::task::spawn_blocking(move || {
            let demuxer = Demuxer::open(&video_path)?;
            let sps_pps = demuxer.sps_pps();
            let handler = Arc::new(AdelineStreamHandler::new(sps_pps));

            let (result_tx, result_rx) = tokio::sync::oneshot::channel();
            let event = StreamHubEvent::Publish {
                identifier: identifier.clone(),
                info: info.clone(),
                result_sender: result_tx,
                stream_handler: handler,
            };

            let rt = tokio::runtime::Handle::current();
            rt.block_on(async {
                hub_sender.send(event).map_err(|_| CoreError::EventChannelClosed)
            })?;

            let (frame_sender, _packet_sender, _stat_sender) = rt.block_on(async {
                result_rx.await.map_err(|_| CoreError::ResultChannelClosed)
            })?
            .map_err(|e| CoreError::StreamHub(format!("{:?}", e)))?;

            let frame_sender = frame_sender.ok_or(CoreError::NoFrameSender)?;

            let status_key = format!("{}/streams/{}/status", BUS_PREFIX, name);
            let error_key = format!("{}/streams/{}/error", BUS_PREFIX, name);

            bus.publish(&status_key, "running");

            let publisher = Box::new(DirectPublisher::new(frame_sender));
            let mut engine = Engine::new(demuxer, publisher, config, engine_token);
            let result = engine.run().map_err(CoreError::from);

            match &result {
                Ok(()) => {
                    bus.publish(&status_key, "stopped");
                }
                Err(e) => {
                    bus.publish(&status_key, "error");
                    bus.publish(&error_key, e.to_string());
                }
            }

            result
        })
        };

        self.streams.push(StreamInstance {
            handle,
            cancel_token,
            identifier,
            info,
            restart_policy,
            video_path: video_path_for_store,
            config,
            name,
            restart_count: 0,
        });
        Ok(())
    }

    async fn stop_stream_by_name(&mut self, name: &str) -> Result<(), CoreError> {
        if let Some(pos) = self.streams.iter().position(|s| s.name == name) {
            let stream = self.streams.remove(pos);
            stream.cancel_token.cancel();
            let _ = stream.handle.await;
            let event = StreamHubEvent::UnPublish {
                identifier: stream.identifier,
                info: stream.info,
            };
            let _ = self.hub_event_sender.send(event);
            let status_key = format!("{}/streams/{}/status", BUS_PREFIX, name);
            self.bus.publish(&status_key, "stopped");
        }
        Ok(())
    }

    async fn restart_stream(&mut self, pos: usize) -> Result<(), CoreError> {
        let stream = &self.streams[pos];
        if stream.restart_count >= stream.restart_policy.max_allowed() {
            log::warn!(
                "Stream {} reached max restarts ({}), stopping",
                stream.name,
                stream.restart_policy.max_allowed(),
            );
            return Ok(());
        }

        let restart_count = stream.restart_count + 1;
        let name = stream.name.clone();
        let stream_path = stream.identifier.to_string();
        let video_path = stream.video_path.clone();
        let config = stream.config;
        let restart_policy = stream.restart_policy.clone();

        log::info!(
            "Restarting stream {} (attempt {}/{})",
            name,
            restart_count,
            stream.restart_policy.max_allowed(),
        );

        // Remove the old errored stream entry
        self.streams.remove(pos);

        // Start a new one (will push a new StreamInstance)
        self.publish_stream_with_policy(
            &stream_path,
            video_path,
            config,
            restart_policy,
        )
        .await?;

        // Update the restart count on the newly pushed entry
        if let Some(s) = self.streams.last_mut() {
            s.restart_count = restart_count;
        }

        Ok(())
    }

    pub async fn run_control_loop(&mut self) -> Result<(), CoreError> {
        self.bus
            .publish(format!("{}/service/status", BUS_PREFIX), "ok");

        let mut cmd_sub = self.bus.subscribe("adeline/v1/control/*")?;
        let mut status_sub = self.bus.subscribe("adeline/v1/streams/*/status")?;

        loop {
            tokio::select! {
                entry = cmd_sub.recv() => {
                    let Some(entry) = entry else { break };
                    self.handle_command(entry).await?;
                }
                entry = status_sub.recv() => {
                    let Some(entry) = entry else { break };
                    self.handle_status(entry).await?;
                }
            }
        }

        Ok(())
    }

    async fn handle_command(&mut self, entry: adeline_control::Entry) -> Result<(), CoreError> {
        let key: &str = entry.key.as_ref();

        if key.ends_with("/control/start") {
            let raw = String::from_utf8_lossy(&entry.value);
            let cmd: StartCommand = serde_json::from_str(&raw).unwrap_or_else(|e| {
                log::error!("Invalid start command: {}", e);
                serde_json::from_value(serde_json::json!({"path": raw.to_string()})).unwrap()
            });

            let name = cmd.name.unwrap_or_else(|| {
                PathBuf::from(&cmd.path)
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "unnamed".to_string())
            });

            let engine_config = EngineConfig {
                speed: cmd.speed.unwrap_or(1.0),
                loop_playback: cmd.r#loop.unwrap_or(false),
            };

            let stream_path = format!("live/{}", name);
            log::info!("Control: starting stream {}", stream_path);

            self.publish_stream_with_policy(
                &stream_path,
                PathBuf::from(&cmd.path),
                engine_config,
                RestartPolicy::OnError {
                    max_retries: MAX_RESTARTS,
                },
            )
            .await?;
        } else if key.ends_with("/control/stop") {
            let name = String::from_utf8_lossy(&entry.value).to_string();
            log::info!("Control: stopping stream {}", name);
            self.stop_stream_by_name(&name).await?;
        }

        Ok(())
    }

    async fn handle_status(&mut self, entry: adeline_control::Entry) -> Result<(), CoreError> {
        let value = String::from_utf8_lossy(&entry.value);

        if value != "error" {
            return Ok(());
        }

        let key: &str = entry.key.as_ref();
        let prefix = format!("{}/streams/", BUS_PREFIX);
        let suffix = "/status";

        let name = key
            .strip_prefix(&prefix)
            .and_then(|rest| rest.strip_suffix(suffix));

        let Some(name) = name else {
            return Ok(());
        };

        if let Some(pos) = self.streams.iter().position(|s| s.name == name) {
            let max_allowed = self.streams[pos].restart_policy.max_allowed();
            let restart_count = self.streams[pos].restart_count;
            log::warn!(
                "Stream {} errored (restarts: {}/{})",
                name,
                restart_count,
                max_allowed,
            );

            if restart_count < max_allowed {
                self.restart_stream(pos).await?;
            } else {
                log::error!("Stream {} exhausted restarts, stopping permanently", name);
            }
        }

        Ok(())
    }

    pub async fn shutdown(&mut self) -> Result<(), CoreError> {
        self.bus
            .publish(format!("{}/service/status", BUS_PREFIX), "shutting_down");

        for stream in &self.streams {
            stream.cancel_token.cancel();
        }

        for stream in self.streams.drain(..) {
            let _ = stream.handle.await;
            let event = StreamHubEvent::UnPublish {
                identifier: stream.identifier,
                info: stream.info,
            };
            let _ = self.hub_event_sender.send(event);
        }

        self.bus
            .publish(format!("{}/service/status", BUS_PREFIX), "stopped");

        Ok(())
    }

    pub fn stream_status(&self) -> Vec<StreamStatus> {
        self.streams.iter().map(|s| s.status()).collect()
    }

    pub fn bus(&self) -> &ControlBus {
        &self.bus
    }
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
struct StartCommand {
    path: String,
    name: Option<String>,
    speed: Option<f64>,
    #[serde(rename = "loop")]
    r#loop: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct StreamStatus {
    pub stream_path: String,
    pub alive: bool,
}
