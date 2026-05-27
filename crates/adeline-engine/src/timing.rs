use std::time::{Duration, Instant};
use ffmpeg_next::Rational;

pub struct TimingController {
    start: Instant,
    start_pts: Option<i64>,
    time_base: Rational,
    speed: f64,
    total_wait: Duration,
    frames_emitted: u64,
}

#[derive(Debug, Clone)]
pub struct TimingStats {
    pub total_wait: Duration,
    pub frames_emitted: u64,
    pub avg_wait_per_frame: Duration,
}

impl TimingController {
    pub fn new(time_base: Rational, speed: f64) -> Self {
        Self {
            start: Instant::now(),
            start_pts: None,
            time_base,
            speed,
            total_wait: Duration::ZERO,
            frames_emitted: 0,
        }
    }

    pub fn wait(&mut self, pts: i64) -> Duration {
        self.frames_emitted += 1;

        if self.speed == 0.0 {
            return Duration::ZERO;
        }

        if self.start_pts.is_none() {
            self.start_pts = Some(pts);
            self.start = Instant::now();
            return Duration::ZERO;
        }

        let delta_pts = pts - self.start_pts.unwrap();
        let time_base_secs = self.time_base.0 as f64 / self.time_base.1 as f64;
        let target_elapsed_secs = delta_pts as f64 * time_base_secs / self.speed;
        let target_elapsed = Duration::from_secs_f64(target_elapsed_secs);
        let actual_elapsed = self.start.elapsed();

        if target_elapsed > actual_elapsed {
            let sleep_time = target_elapsed - actual_elapsed;
            std::thread::sleep(sleep_time);
            self.total_wait += sleep_time;
            sleep_time
        } else {
            Duration::ZERO
        }
    }

    pub fn reset(&mut self) {
        self.start = Instant::now();
        self.start_pts = None;
    }

    pub fn stats(&self) -> TimingStats {
        TimingStats {
            total_wait: self.total_wait,
            frames_emitted: self.frames_emitted,
            avg_wait_per_frame: if self.frames_emitted > 0 {
                self.total_wait / self.frames_emitted as u32
            } else {
                Duration::ZERO
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ffmpeg_next::Rational;

    fn make_timing(speed: f64) -> TimingController {
        TimingController::new(Rational(1, 90000), speed)
    }

    #[test]
    fn first_frame_no_wait() {
        let mut t = make_timing(1.0);
        let waited = t.wait(0);
        assert_eq!(waited, Duration::ZERO);
    }

    #[test]
    fn second_frame_waits_correct_delta() {
        let mut t = make_timing(1.0);
        t.wait(0);
        let start = Instant::now();
        let _waited = t.wait(90000);
        let elapsed = start.elapsed();
        assert!(elapsed.as_millis() >= 900);
        assert!(elapsed.as_millis() <= 1100);
    }

    #[test]
    fn speed_double_waits_half() {
        let mut t = make_timing(2.0);
        t.wait(0);
        let start = Instant::now();
        t.wait(90000);
        let elapsed = start.elapsed();
        assert!(elapsed.as_millis() >= 400);
        assert!(elapsed.as_millis() <= 600);
    }

    #[test]
    fn speed_zero_never_waits() {
        let mut t = make_timing(0.0);
        t.wait(0);
        let start = Instant::now();
        let waited = t.wait(90000);
        assert_eq!(waited, Duration::ZERO);
        assert!(start.elapsed().as_millis() < 50);
    }

    #[test]
    fn late_frame_no_backpressure() {
        let mut t = make_timing(1.0);
        t.wait(0);
        std::thread::sleep(Duration::from_secs(2));
        let waited = t.wait(90000);
        assert_eq!(waited, Duration::ZERO);
    }
}
