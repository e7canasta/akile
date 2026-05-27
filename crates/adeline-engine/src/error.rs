use thiserror::Error;

#[derive(Error, Debug)]
pub enum EngineError {
    #[error("demux error: {0}")]
    Demux(#[from] adeline_demux::error::DemuxError),

    #[error("channel closed unexpectedly")]
    ChannelClosed,

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
