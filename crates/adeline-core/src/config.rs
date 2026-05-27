use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
pub struct AdelineConfig {
    pub server: Option<ServerConfig>,
    #[serde(default)]
    pub streams: Vec<StreamConfig>,
}

#[derive(Debug, Deserialize)]
pub struct ServerConfig {
    pub rtsp_address: Option<String>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct StreamConfig {
    pub path: PathBuf,
    pub name: Option<String>,
    pub speed: Option<f64>,
    #[serde(rename = "loop")]
    pub loop_playback: Option<bool>,
}
