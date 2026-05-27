use bytes::Bytes;
use bytes::BytesMut;
use std::io::Write;
use streamhub::define::FrameData;
use streamhub::define::FrameDataSender;

use crate::error::EngineError;

pub trait StreamPublisher: Send + Sync {
    fn publish_video(&mut self, rtp_timestamp: u32, data: Bytes) -> Result<(), EngineError>;
    fn publish_codec_params(&mut self, sps_pps: Bytes) -> Result<(), EngineError>;
    fn close(&mut self) -> Result<(), EngineError>;
    fn stats(&self) -> Option<(u64, u64)> {
        None
    }
}

pub struct DirectPublisher {
    frame_sender: FrameDataSender,
}

impl DirectPublisher {
    pub fn new(frame_sender: FrameDataSender) -> Self {
        Self { frame_sender }
    }
}

impl StreamPublisher for DirectPublisher {
    fn publish_video(&mut self, timestamp: u32, data: Bytes) -> Result<(), EngineError> {
        let data = BytesMut::from(&data[..]);
        self.frame_sender
            .send(FrameData::Video { timestamp, data })
            .map_err(|_| EngineError::ChannelClosed)
    }

    fn publish_codec_params(&mut self, sps_pps: Bytes) -> Result<(), EngineError> {
        self.publish_video(0, sps_pps)
    }

    fn close(&mut self) -> Result<(), EngineError> {
        Ok(())
    }
}

pub struct FilePublisher {
    writer: std::io::BufWriter<std::fs::File>,
    frame_count: u64,
}

impl FilePublisher {
    pub fn new(path: impl AsRef<std::path::Path>) -> Result<Self, std::io::Error> {
        let file = std::fs::File::create(path)?;
        Ok(Self {
            writer: std::io::BufWriter::new(file),
            frame_count: 0,
        })
    }
}

impl StreamPublisher for FilePublisher {
    fn publish_video(&mut self, _rtp_timestamp: u32, data: Bytes) -> Result<(), EngineError> {
        self.writer.write_all(&data)?;
        self.frame_count += 1;
        Ok(())
    }

    fn publish_codec_params(&mut self, sps_pps: Bytes) -> Result<(), EngineError> {
        self.writer.write_all(&sps_pps)?;
        Ok(())
    }

    fn close(&mut self) -> Result<(), EngineError> {
        self.writer.flush()?;
        Ok(())
    }
}

pub struct NullPublisher {
    frame_count: u64,
    bytes_count: u64,
}

impl NullPublisher {
    pub fn new() -> Self {
        Self {
            frame_count: 0,
            bytes_count: 0,
        }
    }
}

impl Default for NullPublisher {
    fn default() -> Self {
        Self::new()
    }
}

impl StreamPublisher for NullPublisher {
    fn publish_video(&mut self, _rtp_timestamp: u32, data: Bytes) -> Result<(), EngineError> {
        self.frame_count += 1;
        self.bytes_count += data.len() as u64;
        Ok(())
    }

    fn publish_codec_params(&mut self, _sps_pps: Bytes) -> Result<(), EngineError> {
        Ok(())
    }

    fn close(&mut self) -> Result<(), EngineError> {
        Ok(())
    }

    fn stats(&self) -> Option<(u64, u64)> {
        Some((self.frame_count, self.bytes_count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_publisher_stats() {
        let mut p = NullPublisher::new();
        p.publish_video(0, Bytes::from("hello")).unwrap();
        p.publish_video(1, Bytes::from("world")).unwrap();
        assert_eq!(p.stats(), Some((2, 10)));
    }
}
