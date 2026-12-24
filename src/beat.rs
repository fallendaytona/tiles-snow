//! Finds the beat in what the computer is playing. Only loudness is worked out; no sound is kept.

use crate::snow::{Music, TICK};
use std::f32::consts::TAU;

/// Samples per second this needs. Bass and loudness need no more.
pub const RATE: u32 = 8000;
/// Quieter than this (-66 dB) is silence.
pub const SILENCE: f32 = 0.0005;

/// Finds beats, one physics step at a time.
#[derive(Default)]
pub struct Beat {
    /// Two low-pass stages that leave only the bass
    low: [f32; 2],
    /// Energy and sample count since the last step
    bass: f32,
    all: f32,
    n: u32,
    /// What the pulse is normally like, and how far it normally strays
    usual: f32,
    stray: f32,
    last: f32,
    loudest: f32,
    /// Seconds since the last beat, and of silence so far
    since: f32,
    pub quiet: f32,
}

impl Beat {
    pub fn hear(&mut self, sound: &[f32]) {
        const K: f32 = TAU * 150.0 / RATE as f32;
        for &s in sound {
            self.low[0] += (s - self.low[0]) * K;
            self.low[1] += (self.low[0] - self.low[1]) * K;
            self.bass += self.low[1] * self.low[1];
            self.all += s * s;
        }
        self.n += sound.len() as u32;
    }

    pub fn step(&mut self) -> Music {
        let n = self.n.max(1) as f32;
        let (bass, all) = ((self.bass / n).sqrt(), (self.all / n).sqrt());
        (self.bass, self.all, self.n) = (0.0, 0.0, 0);
        self.since += TICK;
        if !(all >= SILENCE && all.is_finite()) {
            *self = Beat { since: self.since, quiet: self.quiet + TICK, ..Default::default() };
            return Music::default();
        }
        self.quiet = 0.0;
        // Everything is compared with how loud this song has been lately, so the volume knob makes no difference.
        self.loudest = all.max(self.loudest * 0.998);
        let pulse = bass + 0.3 * all;
        let jump = pulse - self.usual;
        let beat = jump > self.stray * 1.2 && pulse > self.usual * 1.25 && pulse > self.last * 1.1 && self.since > 0.22;
        if beat {
            self.since = 0.0;
        }
        self.usual += jump * 0.05;
        self.stray += (jump.abs() - self.stray) * 0.05;
        self.last = pulse;
        Music { level: all / self.loudest, beat }
    }
}

/// A drum hit every `gap` seconds.
#[cfg(test)]
pub fn kick(t: f32, gap: f32) -> f32 {
    let t = t % gap;
    (t * 55.0 * TAU).sin() * (-t * 18.0).exp()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sprites::Rng;

    /// Plays `sound(seconds)` to the beat finder and returns when it heard beats.
    fn beats(secs: f32, mut sound: impl FnMut(f32) -> f32) -> Vec<f32> {
        let mut b = Beat::default();
        let per = (RATE as f32 * TICK) as usize;
        let mut found = vec![];
        for i in 0..(secs / TICK) as usize {
            let part: Vec<f32> = (0..per).map(|k| sound((i * per + k) as f32 / RATE as f32)).collect();
            b.hear(&part);
            let m = b.step();
            assert!((0.0..=1.0).contains(&m.level));
            if m.beat {
                found.push((i + 1) as f32 * TICK);
            }
        }
        found
    }

    #[test]
    fn finds_the_beat_at_any_volume() {
        for bpm in [70.0, 120.0, 174.0] {
            for volume in [0.02, 1.0] {
                let (gap, mut rng) = (60.0 / bpm, Rng::new(5));
                let song = |t: f32| volume * (0.6 * kick(t, gap) + 0.12 * (t * 440.0 * TAU).sin() + 0.1 * (t * 82.0 * TAU).sin() + 0.05 * rng.range(-1.0, 1.0));
                let found = beats(20.0, song);
                let want = 20.0 / gap;
                let near = found.iter().filter(|&&t| { let off = t % gap; off < 0.09 || off > gap - 0.02 }).count();
                assert!((found.len() as f32 - want).abs() < want * 0.1, "{bpm} bpm at {volume}: {} beats, expected {want}", found.len());
                assert!(near as f32 > found.len() as f32 * 0.95, "{bpm} bpm at {volume}: only {near} of {} on time", found.len());
            }
        }
    }

    #[test]
    fn steady_sound_and_silence_have_no_beat() {
        assert_eq!(beats(5.0, |_| 0.0), vec![]);
        let hum = beats(20.0, |t| 0.3 * (t * 100.0 * TAU).sin());
        assert!(hum.len() <= 1, "{hum:?}");
        // Damaged sound must not switch the music wind off for good.
        let song = beats(10.0, |t| if t < 1.0 { f32::NAN } else { kick(t, 0.5) });
        assert!(song.len() > 12, "{} beats after bad data", song.len());
    }
}
