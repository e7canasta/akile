use thiserror::Error;

#[derive(Error, Debug)]
pub enum CoreError {
    #[error("demux error: {0}")]
    Demux(#[from] adeline_demux::error::DemuxError),

    #[error("engine error: {0}")]
    Engine(#[from] adeline_engine::error::EngineError),

    #[error("stream hub error: {0}")]
    StreamHub(String),

    #[error("event channel closed")]
    EventChannelClosed,

    #[error("result channel closed")]
    ResultChannelClosed,

    #[error("no frame sender returned from stream hub")]
    NoFrameSender,

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("control bus error: {0}")]
    Control(#[from] adeline_control::ControlError),
}
