//! One in-process signal shared by the overlay and the two panel views.
//! The only producer is the speech device callback. No samples are stored.
use std::{
    sync::{
        LazyLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

static CLOCK: LazyLock<Instant> = LazyLock::new(Instant::now);
static SPEECH: Peak = Peak(AtomicU64::new(0));

// Low 16 bits are the magnitude. The rest are monotonic milliseconds.
// Hold short peaks across render frames without making the readers consume
// each other's events. Stopped/failed streams never leave the Orb lit.
struct Peak(AtomicU64);
const HOLD_MS: u64 = 50;

impl Peak {
    fn publish(&self, millis: u64, level: f32) {
        if !level.is_finite() || level <= 0.002 {
            return;
        }
        let amplitude = (level.min(1.) * 65535.).round() as u64;
        let last = self.0.load(Ordering::Relaxed);
        if amplitude >= last & 0xffff || millis.saturating_sub(last >> 16) >= HOLD_MS {
            self.0.store((millis << 16) | amplitude, Ordering::Relaxed);
        }
    }

    fn read(&self, millis: u64) -> f32 {
        let packet = self.0.load(Ordering::Relaxed);
        if millis.saturating_sub(packet >> 16) >= HOLD_MS {
            return 0.;
        }
        (packet & 0xffff) as f32 / 65535.
    }
}

/// Publish the peak sent to the speaker, after resampling and gain.
pub fn speech_output(peak: f32) {
    SPEECH.publish(CLOCK.elapsed().as_millis() as u64, peak);
}

pub fn speech_level() -> f32 {
    SPEECH.read(CLOCK.elapsed().as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readers_share_peaks_and_a_stopped_stream_expires() {
        let peak = Peak(AtomicU64::new(0));
        peak.publish(123, 0.72);
        peak.publish(133, 0.05);
        assert!((peak.read(142) - 0.72).abs() < 0.001);
        assert!((peak.read(158) - 0.72).abs() < 0.001);
        assert_eq!(peak.read(173), 0.);
        peak.publish(174, 0.1);
        assert!((peak.read(175) - 0.1).abs() < 0.001);
        peak.publish(183, 0.93);
        assert!((peak.read(184) - 0.93).abs() < 0.001);
    }

    #[test]
    fn silence_and_invalid_levels_cannot_animate_the_orb() {
        let peak = Peak(AtomicU64::new(0));
        for f in [0., 0.001, -0.5, f32::NAN, f32::INFINITY] {
            peak.publish(1234, f);
            assert_eq!(peak.read(1234), 0.);
        }
    }
}
