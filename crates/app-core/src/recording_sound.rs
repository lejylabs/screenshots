//! Sound of the computer and the microphone for a recording: 48 kHz, two channels, 16 bit.
//! The recording loop reads both, so there is no further thread and nothing runs afterwards.

use crate::screen_recording::RecordingOptions;
use anyhow::{Context, Result};
use std::{collections::VecDeque, time::Duration};
use windows::{
    Win32::{
        Media::Audio::*,
        System::Com::{CLSCTX_ALL, CoCreateInstance},
    },
    core::HSTRING,
};

pub(crate) const RATE: u32 = 48_000;
/// Sound arrives a little after it was heard; this much of it stays open for mixing.
const LATE: u64 = RATE as u64 / 10;
/// Smaller holes are normal between two packets.
const GAP: u64 = RATE as u64 / 25;

fn frames(at: Duration) -> u64 {
    (at.as_nanos() * u128::from(RATE) / 1_000_000_000) as u64
}

/// Places the packets of every source on one time line. Two samples make one frame.
struct Mixer {
    tracks: Vec<VecDeque<i16>>,
    written: u64,
}

impl Mixer {
    /// `now` is when the last of these samples was heard.
    fn receive(&mut self, track: usize, samples: &[i16], now: u64) {
        let queue = &mut self.tracks[track];
        let end = self.written + queue.len() as u64 / 2;
        let start = now.saturating_sub(samples.len() as u64 / 2);
        // The computer sends nothing while nothing plays.
        if start > end + GAP {
            queue.extend(std::iter::repeat_n(0, (start - end) as usize * 2));
        }
        queue.extend(samples);
        let end = self.written + queue.len() as u64 / 2;
        if end > now + LATE {
            // This device counts faster than our clock.
            queue.drain(..((end - now) as usize * 2).min(queue.len()));
        }
    }

    fn take(&mut self, until: u64) -> Vec<i16> {
        let count = until.saturating_sub(self.written) as usize * 2;
        let mut mixed = vec![0i16; count];
        for queue in &mut self.tracks {
            let ready = queue.len().min(count);
            for (target, sample) in mixed.iter_mut().zip(queue.drain(..ready)) {
                *target = target.saturating_add(sample);
            }
        }
        self.written += count as u64 / 2;
        mixed
    }
}

struct Source {
    client: IAudioClient,
    reader: IAudioCaptureClient,
    lost: bool,
}

/// What a source listens to.
#[derive(Clone, Copy)]
enum Heard<'a> {
    Computer,
    /// The one with this name for Windows, or the default one.
    Microphone(Option<&'a str>),
}

impl Source {
    fn open(heard: Heard<'_>) -> Result<Self> {
        let missing = match heard {
            Heard::Computer => "The sound of this computer cannot be recorded",
            Heard::Microphone(None) => {
                "No microphone is available. Check it in the Windows sound and privacy settings"
            }
            // Another one could record what nobody meant to record.
            Heard::Microphone(Some(_)) => {
                "The chosen microphone is not available. Connect it or choose another one"
            }
        };
        let open = || -> windows::core::Result<Self> {
            unsafe {
                let devices: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let device = match heard {
                    Heard::Computer => devices.GetDefaultAudioEndpoint(eRender, eConsole)?,
                    Heard::Microphone(None) => {
                        devices.GetDefaultAudioEndpoint(eCapture, eConsole)?
                    }
                    Heard::Microphone(Some(id)) => devices.GetDevice(&HSTRING::from(id))?,
                };
                let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
                let format = WAVEFORMATEX {
                    wFormatTag: WAVE_FORMAT_PCM as u16,
                    nChannels: 2,
                    nSamplesPerSec: RATE,
                    nAvgBytesPerSec: RATE * 4,
                    nBlockAlign: 4,
                    wBitsPerSample: 16,
                    cbSize: 0,
                };
                let mut flags =
                    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
                if matches!(heard, Heard::Computer) {
                    flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
                }
                // One second, in units of 100 nanoseconds.
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 10_000_000, 0, &format, None)?;
                let reader = client.GetService()?;
                client.Start()?;
                Ok(Self { client, reader, lost: false })
            }
        };
        open().context(missing)
    }

    fn read(&mut self) -> Vec<i16> {
        let mut samples = Vec::new();
        let mut read = || -> windows::core::Result<()> {
            unsafe {
                while self.reader.GetNextPacketSize()? > 0 {
                    let (mut data, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
                    self.reader.GetBuffer(&mut data, &mut count, &mut flags, None, None)?;
                    let length = count as usize * 2;
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                        samples.resize(samples.len() + length, 0);
                    } else {
                        samples
                            .extend_from_slice(std::slice::from_raw_parts(data.cast(), length));
                    }
                    self.reader.ReleaseBuffer(count)?;
                }
            }
            Ok(())
        };
        if !self.lost
            && let Err(error) = read()
        {
            // An unplugged headset must not cost the recording; it stays silent from here.
            tracing::warn!(%error, "a sound device is gone, the recording continues without it");
            self.lost = true;
        }
        samples
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}

pub(crate) struct Sound {
    sources: Vec<Source>,
    mixer: Mixer,
}

impl Sound {
    /// Needs COM on this thread. `None` when the recording has no sound.
    pub(crate) fn open(options: &RecordingOptions) -> Result<Option<Self>> {
        let microphone = Heard::Microphone(options.microphone_device.as_deref());
        let mut sources = Vec::new();
        for (wanted, heard) in
            [(options.computer_sound, Heard::Computer), (options.microphone, microphone)]
        {
            if wanted {
                sources.push(Source::open(heard)?);
            }
        }
        if sources.is_empty() {
            return Ok(None);
        }
        let tracks = vec![VecDeque::new(); sources.len()];
        Ok(Some(Self { sources, mixer: Mixer { tracks, written: 0 } }))
    }

    /// Everything that is complete at this point of the recording, with its start.
    pub(crate) fn until(&mut self, at: Duration, last: bool) -> (Vec<i16>, u64) {
        let now = frames(at);
        for (index, source) in self.sources.iter_mut().enumerate() {
            let samples = source.read();
            if !samples.is_empty() {
                self.mixer.receive(index, &samples, now);
            }
        }
        let start = self.mixer.written;
        (self.mixer.take(if last { now } else { now.saturating_sub(LATE) }), start)
    }

    /// Nothing heard before the recording or during a pause belongs into it.
    pub(crate) fn skip(&mut self) {
        for source in &mut self.sources {
            source.read();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_are_mixed_in_time_without_growing() {
        let mut mixer = Mixer { tracks: vec![VecDeque::new(); 2], written: 0 };
        // The first source starts one second late, the second is there from the beginning.
        mixer.receive(1, &[5; 4800 * 2], 4800);
        assert_eq!(mixer.take(4800), [5; 9600]);
        mixer.receive(0, &[100; 480 * 2], 48_000);
        mixer.receive(1, &[i16::MAX; 480 * 2], 48_000);
        let mixed = mixer.take(48_000);
        assert_eq!(mixed.len(), (48_000 - 4800) * 2);
        assert_eq!(mixed[..(48_000 - 4800 - 480) * 2].iter().max(), Some(&0));
        assert_eq!(mixed.last(), Some(&i16::MAX));
        for step in 0..100 {
            // Ten percent too fast.
            mixer.receive(0, &[1; 528 * 2], 48_000 + step * 480);
        }
        assert!(mixer.tracks[0].len() as u64 / 2 <= 99 * 480 + LATE);
        assert_eq!(frames(Duration::from_millis(500)), 24_000);
        assert!(mixer.take(10).is_empty());
    }
}
