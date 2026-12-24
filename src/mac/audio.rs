//! Hears what this Mac is playing. beat.rs finds the beat in it; no sound is kept.
//! macOS asks the user for permission the first time. Without it, everything sounds silent.

use crate::beat::{Beat, RATE};
use crate::snow::Music;
use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_core_audio::*;
use objc2_core_audio_types::{AudioBufferList, AudioStreamBasicDescription};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, ns_string};
use std::ptr::{NonNull, null};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::{mem, slice};

pub struct Ears {
    stream: Option<Stream>,
    /// Opens the stream. This can take as long as the user thinks about the permission, and it must not stop snowing meanwhile.
    opening: Option<JoinHandle<Result<Stream, i32>>>,
    beat: Beat,
    /// Steps until the next look at whether something is playing
    wait: u32,
}

impl Ears {
    pub fn new() -> Result<Ears, i32> {
        Ok(Ears { stream: None, opening: None, beat: Beat::default(), wait: 0 })
    }

    pub fn step(&mut self) -> Music {
        if let Some(o) = self.opening.take_if(|o| o.is_finished()) {
            self.stream = o.join().ok().and_then(Result::ok);
        }
        if self.opening.is_some() {
            return Music::default();
        }
        if self.stream.is_none() {
            if self.wait > 0 {
                self.wait -= 1;
                return Music::default();
            }
            self.wait = 20;
            self.beat = Beat::default();
            if playing() {
                self.opening = Some(thread::spawn(Stream::open));
            }
        }
        if let Some(s) = &self.stream {
            self.beat.hear(&mem::take(&mut s.heard.lock().unwrap().ready));
        }
        let music = self.beat.step();
        // macOS shows that an app is listening, so it must not go on much longer than the music.
        if self.beat.quiet > 5.0 {
            self.stream = None;
            // Browsers keep the output open without playing anything. Those get another look after ten seconds.
            self.wait = 300;
        }
        music
    }
}

/// Is any app sending sound to the output, be it silence?
fn playing() -> bool {
    let output: Option<u32> = ask(kAudioObjectSystemObject as u32, kAudioHardwarePropertyDefaultOutputDevice);
    output.and_then(|o| ask::<u32>(o, kAudioDevicePropertyDeviceIsRunningSomewhere)).is_some_and(|on| on != 0)
}

/// Reads a fact about a sound device. `T` has to be what macOS answers with for `what`.
fn ask<T: Copy>(who: AudioObjectID, what: AudioObjectPropertySelector) -> Option<T> {
    let mut at = AudioObjectPropertyAddress { mSelector: what, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain };
    let (mut size, mut to) = (size_of::<T>() as u32, mem::MaybeUninit::<T>::zeroed());
    unsafe {
        let got = AudioObjectGetPropertyData(who, NonNull::from(&mut at), 0, null(), NonNull::from(&mut size), NonNull::from(&mut to).cast());
        (got == 0 && size as usize == size_of::<T>()).then(|| to.assume_init())
    }
}

/// Turns sound into `RATE` samples per second by taking averages.
#[derive(Default)]
struct Heard {
    ready: Vec<f32>,
    sum: f32,
    n: f32,
    part: f32,
}

impl Heard {
    fn add(&mut self, sound: &[f32], rate: f32) {
        for s in sound {
            self.sum += s;
            self.n += 1.0;
            self.part += RATE as f32 / rate;
            if self.part >= 1.0 {
                self.part -= 1.0;
                self.ready.push(self.sum / self.n);
                (self.sum, self.n) = (0.0, 0.0);
            }
        }
    }
}

/// A tap on what all apps play, and the pretended device that is needed to read it. 0 and None stand for what is not there yet.
struct Stream {
    tap: AudioObjectID,
    device: AudioObjectID,
    reader: AudioDeviceIOProcID,
    heard: Arc<Mutex<Heard>>,
}

impl Stream {
    fn open() -> Result<Stream, i32> {
        let worked = |code: i32| if code == 0 { Ok(()) } else { Err(code) };
        let mut s = Stream { tap: 0, device: 0, reader: None, heard: Arc::default() };
        unsafe {
            let what = CATapDescription::initMonoGlobalTapButExcludeProcesses(CATapDescription::alloc(), &NSArray::new());
            what.setPrivate(true);
            worked(AudioHardwareCreateProcessTap(Some(&what), &mut s.tap))?;
            let format: AudioStreamBasicDescription = ask(s.tap, kAudioTapPropertyFormat).ok_or(-1)?;
            let rate = format.mSampleRate as f32;

            let key = |k: &std::ffi::CStr| NSString::from_str(k.to_str().unwrap());
            let id = what.UUID().UUIDString();
            let tap: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::from_slices(&[&*key(kAudioSubTapUIDKey)], &[id.as_ref()]);
            let about: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::from_slices(
                &[&*key(kAudioAggregateDeviceUIDKey), &*key(kAudioAggregateDeviceNameKey), &*key(kAudioAggregateDeviceIsPrivateKey), &*key(kAudioAggregateDeviceTapListKey)],
                &[id.as_ref(), ns_string!("Snow Window").as_ref(), NSNumber::new_bool(true).as_ref(), NSArray::from_retained_slice(&[tap]).as_ref()],
            );
            // The two kinds of dictionary are the same thing to macOS.
            worked(AudioHardwareCreateAggregateDevice(&*Retained::as_ptr(&about).cast(), NonNull::from(&mut s.device)))?;

            let heard = s.heard.clone();
            let read = RcBlock::new(move |_, sound: NonNull<AudioBufferList>, _, _, _| {
                let list = sound.as_ref();
                let b = &list.mBuffers[0];
                if list.mNumberBuffers > 0 && !b.mData.is_null() {
                    heard.lock().unwrap().add(slice::from_raw_parts(b.mData.cast(), b.mDataByteSize as usize / 4), rate);
                }
            });
            worked(AudioDeviceCreateIOProcIDWithBlock(NonNull::from(&mut s.reader), s.device, None, RcBlock::as_ptr(&read)))?;
            worked(AudioDeviceStart(s.device, s.reader))?;
        }
        Ok(s)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let (tap, device, reader) = (self.tap, self.device, self.reader);
        // What was never made is refused, which does no harm. Nobody has to wait for this either.
        thread::spawn(move || unsafe {
            AudioDeviceStop(device, reader);
            AudioDeviceDestroyIOProcID(device, reader);
            AudioHardwareDestroyAggregateDevice(device);
            AudioHardwareDestroyProcessTap(tap);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::beat::kick;
    use crate::snow::TICK;
    use std::time::{Duration, Instant};

    #[test]
    fn sound_is_thinned_out() {
        for rate in [44100.0, 48000.0, 96000.0] {
            let mut h = Heard::default();
            let hum: Vec<f32> = (0..rate as usize).map(|i| (i as f32 / rate * 100.0 * std::f32::consts::TAU).sin()).collect();
            hum.chunks(512).for_each(|c| h.add(c, rate));
            assert!(h.ready.len().abs_diff(RATE as usize) < 20, "{} samples out of a second at {rate}", h.ready.len());
            let loud = (h.ready.iter().map(|s| s * s).sum::<f32>() / h.ready.len() as f32).sqrt();
            assert!((loud - 0.707).abs() < 0.01, "a hum keeps its loudness, {loud}");
        }
    }

    /// Plays drum hits far too quiet to hear and listens for them through macOS. It has to run inside an app that may listen:
    /// scripts/mac-app.sh listen
    #[test]
    #[ignore = "uses the speakers and needs a permission"]
    fn listen() {
        let look = Instant::now();
        (0..50).for_each(|_| _ = playing());
        println!("one look for sound: {:?}", look.elapsed() / 50);
        let open = Instant::now();
        // Waits here until the permission is given or refused.
        println!("opened with {:?} in {:?}", Stream::open().err(), open.elapsed());
        let sound: Vec<u8> = (0..RATE * 9).flat_map(|i| ((0.006 * kick(i as f32 / RATE as f32, 0.5) * 32767.0) as i16).to_le_bytes()).collect();
        let (n, mut wav) = (sound.len() as u32, b"RIFF".to_vec());
        wav.extend((36 + n).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        wav.extend([RATE, RATE * 2].map(u32::to_le_bytes).concat());
        wav.extend(b"\x02\0\x10\0data");
        wav.extend(n.to_le_bytes());
        wav.extend(sound);
        let file = std::env::temp_dir().join("snow-window-kick.wav");
        std::fs::write(&file, wav).unwrap();
        let mut player = std::process::Command::new("afplay").arg(&file).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(700));

        let (mut ears, start) = (Ears::new().unwrap(), Instant::now());
        let (mut found, mut heard, mut slowest) = (vec![], 0, Duration::ZERO);
        for i in 0..240 {
            let one = Instant::now();
            let m = ears.step();
            slowest = slowest.max(one.elapsed());
            heard += (m.level > 0.0) as u32;
            if m.beat {
                found.push(start.elapsed().as_millis());
            }
            std::thread::sleep((start + Duration::from_secs_f32(TICK * (i + 1) as f32)).saturating_duration_since(Instant::now()));
        }
        _ = (player.kill(), player.wait(), std::fs::remove_file(file));
        println!("sound in {heard} of 240 steps, slowest step {slowest:?}, beats at {found:?}");
        assert!(found.len() >= 8, "{} beats in 8 seconds of 120 bpm", found.len());
    }
}
