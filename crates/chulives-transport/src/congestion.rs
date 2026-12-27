//! Adaptive bitrate congestion controller matching `screen-share/web/src/lib/congestion.ts`.
//! Steps bitrate down by 10% (down to 45% floor) after 3 consecutive congested reads
//! and recovers +25% (up to 100%) after 2 consecutive healthy reads.

pub const MIN_CONGESTION_RATIO: f64 = 0.45;

#[derive(Debug, Clone, Copy)]
pub struct CongestionState {
    pub ratio: f64,
    pub healthy_streak: u32,
    pub bad_streak: u32,
    pub rtt_floor_secs: f64,
}

impl Default for CongestionState {
    fn default() -> Self {
        Self {
            ratio: 1.0,
            healthy_streak: 0,
            bad_streak: 0,
            rtt_floor_secs: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CongestionSample {
    /// 0.0..=1.0 packet loss fraction.
    pub fraction_lost: f64,
    /// Round-trip time in seconds.
    pub rtt_secs: f64,
    /// Whether the link or encoder is currently constrained.
    pub limited: bool,
}

impl CongestionState {
    pub fn step(self, sample: CongestionSample) -> Self {
        let rtt_floor = if sample.rtt_secs <= 0.0 {
            self.rtt_floor_secs
        } else if self.rtt_floor_secs == 0.0 || sample.rtt_secs < self.rtt_floor_secs {
            sample.rtt_secs
        } else {
            sample.rtt_secs.min(self.rtt_floor_secs * 1.02)
        };

        let queue_delay = if rtt_floor > 0.0 {
            (sample.rtt_secs - rtt_floor).max(0.0)
        } else {
            0.0
        };

        if sample.limited && (sample.fraction_lost > 0.04 || queue_delay > 0.15) {
            let bad_streak = self.bad_streak + 1;
            if bad_streak < 3 {
                return Self {
                    rtt_floor_secs: rtt_floor,
                    healthy_streak: 0,
                    bad_streak,
                    ..self
                };
            }
            return Self {
                rtt_floor_secs: rtt_floor,
                healthy_streak: 0,
                bad_streak: 0,
                ratio: (self.ratio * 0.90).max(MIN_CONGESTION_RATIO),
            };
        }

        if sample.fraction_lost <= 0.01 && queue_delay < 0.05 {
            let healthy_streak = self.healthy_streak + 1;
            if healthy_streak < 2 || self.ratio >= 1.0 {
                return Self {
                    rtt_floor_secs: rtt_floor,
                    bad_streak: 0,
                    healthy_streak,
                    ..self
                };
            }
            return Self {
                rtt_floor_secs: rtt_floor,
                bad_streak: 0,
                healthy_streak: 0,
                ratio: (self.ratio * 1.25).min(1.0),
            };
        }

        Self {
            rtt_floor_secs: rtt_floor,
            bad_streak: 0,
            ..self
        }
    }

    pub fn effective_bitrate(&self, base_bitrate_bps: u32) -> u32 {
        ((base_bitrate_bps as f64 * self.ratio).round() as u32).max(300_000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_down_on_loss_and_recovers_on_clean_link() {
        let mut s = CongestionState::default();
        for _ in 0..3 {
            s = s.step(CongestionSample {
                fraction_lost: 0.08,
                rtt_secs: 0.05,
                limited: true,
            });
        }
        assert!((s.ratio - 0.9).abs() < 1e-6);

        for _ in 0..2 {
            s = s.step(CongestionSample {
                fraction_lost: 0.0,
                rtt_secs: 0.04,
                limited: false,
            });
        }
        assert!((s.ratio - 1.0).abs() < 1e-6);
    }
}
