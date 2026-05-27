pub mod demuxer;
pub mod error;
pub mod params;
pub mod stream_info;

use std::sync::OnceLock;

static FFMPEG_INITIALIZED: OnceLock<()> = OnceLock::new();

pub fn ensure_ffmpeg_initialized() {
    FFMPEG_INITIALIZED.get_or_init(|| {
        ffmpeg_next::init().expect("failed to initialize FFmpeg");
    });
}
