use adeline_demux::demuxer::{FrameType, VideoPacket};

pub struct BFrameReorderer {
    buffer: Vec<VideoPacket>,
    max_reorder: usize,
    last_emitted_pts: Option<i64>,
}

impl BFrameReorderer {
    pub fn new(max_reorder_frames: usize) -> Self {
        let max_reorder = if max_reorder_frames == 0 {
            1
        } else {
            max_reorder_frames + 1
        };

        Self {
            buffer: Vec::with_capacity(max_reorder),
            max_reorder,
            last_emitted_pts: None,
        }
    }

    pub fn push(&mut self, packet: VideoPacket) -> Vec<VideoPacket> {
        match packet.frame_type() {
            FrameType::Unknown => {
                vec![]
            }
            FrameType::I => {
                let mut flushed = self.flush();
                self.buffer.push(packet);
                flushed.append(&mut self.try_emit());
                flushed
            }
            FrameType::P | FrameType::B => {
                self.buffer.push(packet);
                self.try_emit()
            }
        }
    }

    pub fn flush(&mut self) -> Vec<VideoPacket> {
        if self.buffer.is_empty() {
            return vec![];
        }
        self.buffer.sort_by_key(|p| p.pts);
        let drained = std::mem::take(&mut self.buffer);
        if let Some(last) = drained.last() {
            self.last_emitted_pts = Some(last.pts);
        }
        drained
    }

    pub fn buffered_count(&self) -> usize {
        self.buffer.len()
    }

    fn try_emit(&mut self) -> Vec<VideoPacket> {
        let mut emitted = Vec::new();
        while self.buffer.len() >= self.max_reorder {
            let min_idx = self
                .buffer
                .iter()
                .enumerate()
                .min_by_key(|(_, p)| p.pts)
                .map(|(i, _)| i)
                .unwrap();
            emitted.push(self.buffer.remove(min_idx));
        }
        emitted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;

    fn make_packet(pts: i64, is_key: bool, nal_ref_idc: u8) -> VideoPacket {
        VideoPacket {
            data: Bytes::from(format!("pkt_{}", pts)),
            pts,
            dts: pts,
            duration: 1,
            is_key,
            is_corrupt: false,
            is_codec_params: false,
            nal_ref_idc,
        }
    }

    #[test]
    fn reorder_ipbb_sequence() {
        let mut reorderer = BFrameReorderer::new(2);

        let i = make_packet(0, true, 3);
        let p = make_packet(3, false, 2);
        let b1 = make_packet(1, false, 0);
        let b2 = make_packet(2, false, 0);

        let out = reorderer.push(i);
        assert!(out.is_empty());

        let _out = reorderer.push(p);

        let out = reorderer.push(b1);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].pts, 0);

        let out = reorderer.push(b2);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].pts, 1);

        let out = reorderer.flush();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].pts, 2);
        assert_eq!(out[1].pts, 3);
    }

    #[test]
    fn reorder_no_bframes() {
        let mut reorderer = BFrameReorderer::new(0);

        let i = make_packet(0, true, 3);
        let p1 = make_packet(1, false, 2);

        let out = reorderer.push(i);
        assert!(!out.is_empty());

        let out = reorderer.push(p1);
        assert!(!out.is_empty());
    }

    #[test]
    fn idr_triggers_flush() {
        let mut reorderer = BFrameReorderer::new(4);

        for i in 0..5 {
            let p = make_packet(i * 2, false, 2);
            reorderer.push(p);
        }

        let idr = make_packet(100, true, 3);
        let flushed = reorderer.push(idr);
        assert!(!flushed.is_empty());
        assert!(reorderer.buffered_count() <= 1);
    }
}
