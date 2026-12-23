//! Hears what this PC is playing and finds the beat. Only loudness is worked out; no sound is kept.

use crate::snow::{Music, TICK};
use std::{f32::consts::TAU, ptr::null_mut, slice};
use windows::Win32::{
    Media::Audio::{Endpoints::IAudioMeterInformation, *},
    System::Com::*,
};
use windows::core::Result;

/// Samples per second asked of Windows. Bass and loudness need no more.
const RATE: u32 = 8000;
/// Quieter than this (-66 dB) is silence.
const SILENCE: f32 = 0.0005;

/// Finds beats, one physics step at a time.
#[derive(Default)]
struct Beat {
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
    quiet: f32,
}

impl Beat {
    fn hear(&mut self, sound: &[f32]) {
        const K: f32 = TAU * 150.0 / RATE as f32;
        for &s in sound {
            self.low[0] += (s - self.low[0]) * K;
            self.low[1] += (self.low[0] - self.low[1]) * K;
            self.bass += self.low[1] * self.low[1];
            self.all += s * s;
        }
        self.n += sound.len() as u32;
    }

    fn step(&mut self) -> Music {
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

pub struct Ears {
    outputs: IMMDeviceEnumerator,
    stream: Option<(IAudioClient, IAudioCaptureClient)>,
    beat: Beat,
    /// Steps until the next look at whether something is playing
    wait: u32,
}

impl Ears {
    pub fn new() -> Result<Ears> {
        unsafe {
            _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            Ok(Ears { outputs: CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?, stream: None, beat: Beat::default(), wait: 0 })
        }
    }

    pub fn step(&mut self) -> Music {
        if self.stream.is_none() {
            if self.wait > 0 {
                self.wait -= 1;
                return Music::default();
            }
            self.wait = 20;
            self.beat = Beat::default();
            self.stream = self.open().unwrap_or_default();
        }
        // Fails when headphones are unplugged, for one. The next look finds the new output.
        if self.drain().is_err() {
            self.stream = None;
        }
        let music = self.beat.step();
        // An open stream keeps the PC awake, so it must not outlive the music by much.
        if self.beat.quiet > 5.0 {
            self.stream = None;
        }
        music
    }

    /// Starts listening to the default output, unless it is silent.
    fn open(&self) -> Result<Option<(IAudioClient, IAudioCaptureClient)>> {
        unsafe {
            let output = self.outputs.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            let meter: IAudioMeterInformation = output.Activate(CLSCTX_ALL, None)?;
            if meter.GetPeakValue()? < SILENCE {
                return Ok(None);
            }
            let client: IAudioClient = output.Activate(CLSCTX_ALL, None)?;
            const FLOAT: u16 = 3;
            let format = WAVEFORMATEX { wFormatTag: FLOAT, nChannels: 1, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 4, nBlockAlign: 4, wBitsPerSample: 32, cbSize: 0 };
            let how = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            const BUFFER: i64 = 200 * 10_000; // 200 ms
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, how, BUFFER, 0, &format, None)?;
            let capture = client.GetService()?;
            client.Start()?;
            Ok(Some((client, capture)))
        }
    }

    fn drain(&mut self) -> Result<()> {
        let Some((_, capture)) = &self.stream else { return Ok(()) };
        unsafe {
            while capture.GetNextPacketSize()? > 0 {
                let (mut data, mut n, mut flags) = (null_mut(), 0, 0);
                capture.GetBuffer(&mut data, &mut n, &mut flags, None, None)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 {
                    self.beat.hear(slice::from_raw_parts(data.cast(), n as usize));
                }
                capture.ReleaseBuffer(n)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sprites::Rng;
    use std::time::{Duration, Instant};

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

    /// A drum hit every `gap` seconds.
    fn kick(t: f32, gap: f32) -> f32 {
        let t = t % gap;
        (t * 55.0 * TAU).sin() * (-t * 18.0).exp()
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

    /// Plays drum hits far too quiet to hear and listens for them through Windows: cargo test -- --ignored listen
    #[test]
    #[ignore = "uses the speakers"]
    fn listen() {
        let mut ears = Ears::new().unwrap();
        let look = Instant::now();
        for _ in 0..50 {
            _ = ears.open();
        }
        println!("one look for sound: {:?}", look.elapsed() / 50);
        std::thread::spawn(|| unsafe {
            _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let client: IAudioClient = all.GetDefaultAudioEndpoint(eRender, eMultimedia).unwrap().Activate(CLSCTX_ALL, None).unwrap();
            let format = WAVEFORMATEX { wFormatTag: 3, nChannels: 1, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 4, nBlockAlign: 4, wBitsPerSample: 32, cbSize: 0 };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 2_000_000, 0, &format, None).unwrap();
            let out: IAudioRenderClient = client.GetService().unwrap();
            let size = client.GetBufferSize().unwrap();
            client.Start().unwrap();
            let mut at = 0u32;
            while at < RATE * 9 {
                let n = size - client.GetCurrentPadding().unwrap();
                let to = slice::from_raw_parts_mut(out.GetBuffer(n).unwrap().cast::<f32>(), n as usize);
                for s in to {
                    *s = 0.006 * kick(at as f32 / RATE as f32, 0.5);
                    at += 1;
                }
                out.ReleaseBuffer(n, 0).unwrap();
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let start = Instant::now();
        let (mut found, mut heard) = (vec![], 0);
        for i in 0..240 {
            let m = ears.step();
            heard += (m.level > 0.0) as u32;
            if m.beat {
                found.push(start.elapsed().as_millis());
            }
            std::thread::sleep((start + Duration::from_secs_f32(TICK * (i + 1) as f32)).saturating_duration_since(Instant::now()));
        }
        println!("sound in {heard} of 240 steps, beats at {found:?}");
        assert!(found.len() >= 8, "{} beats in 8 seconds of 120 bpm", found.len());
    }
}
