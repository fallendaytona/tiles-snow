//! Hears what this PC is playing. beat.rs finds the beat in it; no sound is kept.

use crate::beat::{Beat, RATE, SILENCE};
use crate::snow::Music;
use std::{ptr::null_mut, slice};
use windows::Win32::{
    Media::Audio::{Endpoints::IAudioMeterInformation, *},
    System::Com::*,
};
use windows::core::Result;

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
    use crate::beat::kick;
    use crate::snow::TICK;
    use std::time::{Duration, Instant};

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
