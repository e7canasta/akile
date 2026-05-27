use thiserror::Error;

#[derive(Error, Debug)]
pub enum DemuxError {
    #[error("FFmpeg error: {0}")]
    Ffmpeg(#[from] ffmpeg_next::Error),

    #[error("video error: {0}")]
    Video(#[from] adeline_video::error::VideoError),

    #[error("no video stream found in {path}")]
    NoVideoStream { path: String },

    #[error("unsupported codec in {path}: {codec:?}")]
    UnsupportedCodec { path: String, codec: String },

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl DemuxError {
    pub fn is_no_video_stream(&self) -> bool {
        matches!(self, Self::NoVideoStream { .. })
    }

    pub fn is_unsupported_codec(&self) -> bool {
        matches!(self, Self::UnsupportedCodec { .. })
    }

    pub fn is_ffmpeg_error(&self) -> bool {
        matches!(self, Self::Ffmpeg(_))
    }

    pub fn is_video_error(&self) -> bool {
        matches!(self, Self::Video(_))
    }

    pub fn is_io_error(&self) -> bool {
        matches!(self, Self::Io(_))
    }

    pub fn is_recoverable(&self) -> bool {
        match self {
            Self::Ffmpeg(ffmpeg_next::Error::Other { errno }) => {
                let e = *errno;
                e == ffmpeg_next::error::EAGAIN
                    || e == ffmpeg_next::error::EINTR
                    || e == ffmpeg_next::error::ETIMEDOUT
                    || e == ffmpeg_next::error::EWOULDBLOCK
            }
            Self::Ffmpeg(_) => false,
            Self::Io(err) => matches!(
                err.kind(),
                std::io::ErrorKind::WouldBlock
                    | std::io::ErrorKind::TimedOut
                    | std::io::ErrorKind::Interrupted
            ),
            _ => false,
        }
    }
}
