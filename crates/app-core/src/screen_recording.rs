//! Records one area of the Windows desktop as MP4 (H.264, encoded by Windows) or GIF.
//! One worker thread takes the pictures; nothing runs while no recording is active.

use crate::{
    gif_recording::GifRecording,
    recording_camera::Camera,
    recording_sound::{RATE, Sound},
    screen_area::{Grabber, PhysicalPixels, ScreenArea},
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::BufWriter,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
        mpsc::{TrySendError, sync_channel},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
    },
    core::HSTRING,
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
    System::LibraryLoader::{GetModuleHandleW, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    UI::WindowsAndMessaging::*,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingFormat {
    Video,
    Gif,
}

impl RecordingFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Video => "mp4",
            Self::Gif => "gif",
        }
    }

    pub(crate) fn frames_per_second(self) -> u32 {
        match self {
            Self::Video => 30,
            Self::Gif => 12,
        }
    }

    /// Recordings end on their own here, so a forgotten one cannot fill the disk.
    pub fn longest(self) -> Duration {
        match self {
            Self::Video => Duration::from_secs(60 * 60),
            Self::Gif => Duration::from_secs(60),
        }
    }
}

/// What belongs into a recording besides the picture. Sound applies to videos only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordingOptions {
    pub format: RecordingFormat,
    pub pointer: bool,
    pub computer_sound: bool,
    pub microphone: bool,
    pub camera: bool,
    /// Waits this long before the first picture.
    pub countdown: Duration,
    /// Ends on its own after this time; the format may end earlier.
    pub length: Option<Duration>,
}

impl RecordingOptions {
    pub fn new(format: RecordingFormat) -> Self {
        Self {
            format,
            pointer: true,
            computer_sound: false,
            microphone: false,
            camera: false,
            countdown: Duration::ZERO,
            length: None,
        }
    }

    pub fn longest(&self) -> Duration {
        let limit = self.format.longest();
        self.length.map_or(limit, |length| length.min(limit))
    }
}

#[derive(Default)]
struct ControlState {
    decision: AtomicU8,
    paused: AtomicBool,
    /// Recorded time in milliseconds plus one; zero before the first picture.
    recorded: AtomicU64,
}

/// Shared with the window that shows the stop button.
#[derive(Clone, Default)]
pub struct RecordingControl(Arc<ControlState>);

impl RecordingControl {
    /// Ends the recording and keeps the file.
    pub fn stop(&self) {
        self.0.decision.fetch_max(1, Ordering::Relaxed);
    }
    /// Ends the recording and removes the file.
    pub fn discard(&self) {
        self.0.decision.store(2, Ordering::Relaxed);
    }
    pub fn ended(&self) -> bool {
        self.0.decision.load(Ordering::Relaxed) > 0
    }
    pub fn discarded(&self) -> bool {
        self.0.decision.load(Ordering::Relaxed) > 1
    }
    /// The time of a pause is missing from the recording.
    pub fn pause(&self, paused: bool) {
        self.0.paused.store(paused, Ordering::Relaxed);
    }
    pub fn paused(&self) -> bool {
        self.0.paused.load(Ordering::Relaxed)
    }
    /// How much is recorded; none before the first picture.
    pub fn recorded(&self) -> Option<Duration> {
        let value = self.0.recorded.load(Ordering::Relaxed);
        value.checked_sub(1).map(Duration::from_millis)
    }
    pub(crate) fn set_recorded(&self, at: Duration) {
        self.0.recorded.store(at.as_millis() as u64 + 1, Ordering::Relaxed);
    }
}

#[derive(Clone, Debug)]
pub struct FinishedRecording {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub length: Duration,
    pub bytes: u64,
}

/// Blocks until the control ends it. `None` means the user discarded the recording.
pub fn record_screen_area(
    mut area: ScreenArea,
    options: RecordingOptions,
    path: PathBuf,
    control: &RecordingControl,
) -> Result<Option<FinishedRecording>> {
    let format = options.format;
    if format == RecordingFormat::Video {
        // H.264 stores colors for pairs of pixels.
        area.width &= !1;
        area.height &= !1;
    }
    ensure!(
        area.width >= 64 && area.height >= 64,
        "Choose an area of at least 64 × 64 pixels"
    );
    ensure!(
        area.width <= 4096 && area.height <= 2304,
        "Choose an area of at most 4096 × 2304 pixels"
    );
    let folder = path.parent().context("The recording has no folder")?;
    std::fs::create_dir_all(folder)?;
    let staging = Staging::beside(folder, format);
    let length = std::thread::scope(|scope| {
        // Its own thread: the frame around the area and the encoder belong to it.
        std::thread::Builder::new()
            .name("screen-recording".into())
            .spawn_scoped(scope, || record(area, options, &staging.0, control))?
            .join()
            .map_err(|_| anyhow::anyhow!("The recording ended unexpectedly"))?
    })?;
    if control.discarded() {
        return Ok(None);
    }
    let bytes = staging.publish(&path)?;
    Ok(Some(FinishedRecording {
        bytes,
        path,
        width: area.width,
        height: area.height,
        length,
    }))
}

/// Removes an unfinished file; after a successful rename there is nothing left to remove.
pub(crate) struct Staging(pub(crate) PathBuf);

impl Staging {
    pub(crate) fn beside(folder: &Path, format: RecordingFormat) -> Self {
        Self(folder.join(format!(".recording-{}.{}", uuid::Uuid::new_v4(), format.extension())))
    }

    /// Gives the finished file its name and returns its size. Never replaces another file.
    pub(crate) fn publish(&self, path: &Path) -> Result<u64> {
        ensure!(!path.exists(), "A file with this name already exists");
        std::fs::rename(&self.0, path).context("The recording could not be saved")?;
        Ok(path.metadata().map(|data| data.len()).unwrap_or_default())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

enum Step<'a> {
    Picture(&'a [u8], Duration),
    /// The screen could not be read; the last picture stays.
    NoPicture(Duration),
    Paused,
}

fn wait(countdown: Duration, control: &RecordingControl) {
    let started = Instant::now();
    while started.elapsed() < countdown && !control.ended() {
        pump();
        std::thread::sleep(Duration::from_millis(20));
    }
    if control.ended() {
        // Nothing was recorded yet, so there is nothing to keep.
        control.discard();
    }
}

fn record(
    area: ScreenArea,
    options: RecordingOptions,
    path: &Path,
    control: &RecordingControl,
) -> Result<Duration> {
    let format = options.format;
    let _pixels = PhysicalPixels::enter();
    let mut grabber = Grabber::new(area)?;
    let _frame = AreaFrame::show(area);
    let camera = options
        .camera
        .then(|| Camera::open((area.width, area.height), &|| control.ended()))
        .transpose()?;
    let mut take = |step_done: &mut dyn FnMut(Step<'_>) -> Result<()>| -> Result<Duration> {
        let step = Duration::from_secs(1) / format.frames_per_second();
        let mut with_camera = Vec::new();
        let (mut started, mut next) = (Instant::now(), step);
        let (mut recorded, mut unreadable) = (false, false);
        loop {
            if control.paused() && !control.ended() {
                let paused = Instant::now();
                while control.paused() && !control.ended() {
                    step_done(Step::Paused)?;
                    pump();
                    std::thread::sleep(Duration::from_millis(30));
                }
                // Moving the start leaves the pause out of every later time.
                started += paused.elapsed();
            }
            let at = started.elapsed();
            control.set_recorded(at);
            match grabber.grab(options.pointer) {
                Ok(pixels) => {
                    let pixels = match &camera {
                        Some(camera) => {
                            with_camera.clear();
                            with_camera.extend_from_slice(pixels);
                            camera.draw(&mut with_camera, area.width as usize);
                            with_camera.as_slice()
                        }
                        None => pixels,
                    };
                    step_done(Step::Picture(pixels, at))?;
                    (recorded, unreadable) = (true, false);
                }
                // The lock screen or an elevation prompt must not cost the whole recording;
                // the last picture stays visible until the screen can be read again.
                Err(error) if recorded => {
                    if !unreadable {
                        tracing::warn!(%error, "the recording continues without a new picture");
                    }
                    unreadable = true;
                    step_done(Step::NoPicture(at))?;
                }
                Err(error) => return Err(error),
            }
            pump();
            if control.ended() || at >= options.longest() {
                return Ok(started.elapsed());
            }
            let now = started.elapsed();
            if next > now {
                std::thread::sleep(next - now);
                next += step;
            } else {
                // Too slow for this rate: continue from here instead of catching up.
                next = now + step;
            }
        }
    };
    match format {
        RecordingFormat::Video => {
            let with_sound = options.computer_sound || options.microphone;
            let mut video = VideoFile::new(
                path,
                area.width,
                area.height,
                format.frames_per_second(),
                with_sound,
            )?;
            let mut sound = with_sound
                .then(|| Sound::open(options.computer_sound, options.microphone))
                .transpose()?;
            wait(options.countdown, control);
            if control.discarded() {
                return Ok(Duration::ZERO);
            }
            if let Some(sound) = &mut sound {
                sound.skip();
            }
            let length = take(&mut |step| {
                let at = match step {
                    Step::Picture(picture, at) => {
                        video.push(picture, at)?;
                        at
                    }
                    Step::NoPicture(at) => at,
                    Step::Paused => {
                        if let Some(sound) = &mut sound {
                            sound.skip();
                        }
                        return Ok(());
                    }
                };
                match &mut sound {
                    Some(sound) => video.push_sound(sound.until(at, false)),
                    None => Ok(()),
                }
            })?;
            if !control.discarded() {
                if let Some(sound) = &mut sound {
                    video.push_sound(sound.until(length, true))?;
                }
                video.finish()?;
            }
            Ok(length)
        }
        RecordingFormat::Gif => {
            wait(options.countdown, control);
            if control.discarded() {
                return Ok(Duration::ZERO);
            }
            let file = BufWriter::new(File::create_new(path)?);
            let mut gif = GifRecording::new(file, area.width, area.height)?;
            std::thread::scope(|scope| {
                // Choosing colors takes longer than taking a picture. At most two wait; further
                // ones are left out and the one before stays visible longer.
                let (send, receive) = sync_channel::<(Vec<u8>, Duration)>(2);
                let writer = scope.spawn(move || -> Result<GifRecording<_>> {
                    for (picture, at) in receive {
                        gif.push(&picture, at)?;
                    }
                    Ok(gif)
                });
                let mut writing = true;
                let length = take(&mut |step| {
                    if let Step::Picture(picture, at) = step
                        && let Err(TrySendError::Disconnected(_)) =
                            send.try_send((picture.to_vec(), at))
                    {
                        writing = false;
                        control.stop();
                    }
                    Ok(())
                });
                drop(send);
                let gif = writer
                    .join()
                    .map_err(|_| anyhow::anyhow!("The GIF ended unexpectedly"))??;
                ensure!(writing, "The GIF could not be written");
                let length = length?;
                gif.finish(length)?
                    .into_inner()
                    .map_err(|error| error.into_error())?
                    .sync_all()?;
                Ok(length)
            })
        }
    }
}

const NO_VIDEO: &str =
    "Windows has no video support here. On N editions install the Media Feature Pack";

/// Whether Windows has this library. The app loads the video libraries with their first call,
/// which would end the process if one were missing. A found library stays loaded.
pub(crate) fn system_library(name: &str) -> bool {
    let name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    // SAFETY: a terminated name; only the Windows system folder is searched.
    !unsafe { LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) }
        .is_null()
}

/// Media Foundation for the current thread.
pub(crate) struct Media;

impl Media {
    pub(crate) fn start() -> Result<Self> {
        ensure!(["mfplat.dll", "mfreadwrite.dll"].into_iter().all(system_library), NO_VIDEO);
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(error) = MFStartup(MF_VERSION, MFSTARTUP_LITE) {
                CoUninitialize();
                return Err(error).context(NO_VIDEO);
            }
        }
        Ok(Self)
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

pub(crate) struct VideoFile {
    writer: IMFSinkWriter,
    stream: u32,
    sound: Option<u32>,
    bytes: u32,
    step: i64,
    // Last: the writer must be gone before Media Foundation stops.
    _media: Media,
}

fn pair(high: u32, low: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}

/// AAC with 160 kbit/s.
unsafe fn add_sound(writer: &IMFSinkWriter) -> Result<u32> {
    unsafe {
        let kind = |subtype, bytes_per_second| -> Result<IMFMediaType> {
            let kind = MFCreateMediaType()?;
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            kind.SetGUID(&MF_MT_SUBTYPE, subtype)?;
            kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
            kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
            kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            kind.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_per_second)?;
            Ok(kind)
        };
        let source = kind(&MFAudioFormat_PCM, RATE * 4)?;
        source.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
        let stream = writer
            .AddStream(&kind(&MFAudioFormat_AAC, 20_000)?)
            .context("Windows cannot save sound here")?;
        writer
            .SetInputMediaType(stream, &source, None)
            .context("Windows cannot save sound here")?;
        Ok(stream)
    }
}

impl VideoFile {
    pub(crate) fn new(path: &Path, width: u32, height: u32, rate: u32, sound: bool) -> Result<Self> {
        let media = Media::start()?;
        unsafe {
            let kind = |subtype| -> Result<IMFMediaType> {
                let kind = MFCreateMediaType()?;
                kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                kind.SetGUID(&MF_MT_SUBTYPE, subtype)?;
                kind.SetUINT64(&MF_MT_FRAME_SIZE, pair(width, height))?;
                kind.SetUINT64(&MF_MT_FRAME_RATE, pair(rate, 1))?;
                kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
                kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                Ok(kind)
            };
            // Without it the encoder looks ahead and keeps about 70 full pictures in memory.
            let mut options = None;
            MFCreateAttributes(&mut options, 1)?;
            let options = options.context("Windows cannot prepare the video")?;
            options.SetUINT32(&MF_LOW_LATENCY, 1)?;
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, &options)?;
            let target = kind(&MFVideoFormat_H264)?;
            // Sharp text needs more than camera video of the same size.
            let bits = u64::from(width) * u64::from(height) * u64::from(rate) * 15 / 100;
            target.SetUINT32(&MF_MT_AVG_BITRATE, bits.clamp(1_000_000, 40_000_000) as u32)?;
            let stream = writer
                .AddStream(&target)
                .context("Windows cannot record an area of this size")?;
            let source = kind(&MFVideoFormat_RGB32)?;
            // Positive: the first row is the top one.
            source.SetUINT32(&MF_MT_DEFAULT_STRIDE, width * 4)?;
            writer
                .SetInputMediaType(stream, &source, None)
                .context("Windows cannot record an area of this size")?;
            let sound = sound.then(|| add_sound(&writer)).transpose()?;
            writer.BeginWriting()?;
            Ok(Self {
                writer,
                stream,
                sound,
                bytes: width * height * 4,
                step: 10_000_000 / i64::from(rate),
                _media: media,
            })
        }
    }

    pub(crate) fn push(&mut self, picture: &[u8], at: Duration) -> Result<()> {
        ensure!(picture.len() == self.bytes as usize, "The recorded area changed");
        unsafe {
            let buffer = MFCreateMemoryBuffer(self.bytes)?;
            let mut target = std::ptr::null_mut();
            buffer.Lock(&mut target, None, None)?;
            std::ptr::copy_nonoverlapping(picture.as_ptr(), target, picture.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(self.bytes)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime((at.as_nanos() / 100) as i64)?;
            sample.SetSampleDuration(self.step)?;
            // Waits when the encoder is behind, so pictures never pile up.
            self.writer
                .WriteSample(self.stream, &sample)
                .context("The video could not be written")
        }
    }

    pub(crate) fn push_sound(&mut self, (samples, start): (Vec<i16>, u64)) -> Result<()> {
        let Some(stream) = self.sound.filter(|_| !samples.is_empty()) else {
            return Ok(());
        };
        let bytes = u32::try_from(samples.len() * 2)?;
        let time = |frames: u64| (frames * 10_000_000 / u64::from(RATE)) as i64;
        unsafe {
            let buffer = MFCreateMemoryBuffer(bytes)?;
            let mut target = std::ptr::null_mut();
            buffer.Lock(&mut target, None, None)?;
            std::ptr::copy_nonoverlapping(samples.as_ptr().cast(), target, bytes as usize);
            buffer.Unlock()?;
            buffer.SetCurrentLength(bytes)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(time(start))?;
            sample.SetSampleDuration(time(samples.len() as u64 / 2))?;
            self.writer
                .WriteSample(stream, &sample)
                .context("The sound could not be written")
        }
    }

    pub(crate) fn finish(self) -> Result<()> {
        unsafe { self.writer.Finalize() }.context("The video could not be finished")
    }
}

/// A thin red line just outside the recorded area. It ignores the mouse and is not recorded.
struct AreaFrame(HWND);

impl AreaFrame {
    fn show(area: ScreenArea) -> Option<Self> {
        const LINE: i32 = 3;
        let class: Vec<u16> = "ScreenshotsRecordingFrame\0".encode_utf16().collect();
        let (width, height) = (area.width as i32, area.height as i32);
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let mut kind: WNDCLASSW = std::mem::zeroed();
            kind.lpfnWndProc = Some(DefWindowProcW);
            kind.hInstance = instance;
            kind.lpszClassName = class.as_ptr();
            kind.hbrBackground = CreateSolidBrush(0x0035_35e5);
            // Registering again keeps the first class.
            if RegisterClassW(&kind) == 0 {
                DeleteObject(kind.hbrBackground);
            }
            let window = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                area.x - LINE,
                area.y - LINE,
                width + 2 * LINE,
                height + 2 * LINE,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            if window.is_null() {
                return None;
            }
            let frame = Self(window);
            let outer = CreateRectRgn(0, 0, width + 2 * LINE, height + 2 * LINE);
            let inner = CreateRectRgn(LINE, LINE, width + LINE, height + LINE);
            CombineRgn(outer, outer, inner, RGN_DIFF);
            DeleteObject(inner);
            // The window owns the region from here on.
            SetWindowRgn(window, outer, 0);
            SetLayeredWindowAttributes(window, 0, 255, LWA_ALPHA);
            SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
            ShowWindow(window, SW_SHOWNOACTIVATE);
            let mut client: RECT = std::mem::zeroed();
            GetClientRect(window, &mut client);
            pump();
            Some(frame)
        }
    }
}

impl Drop for AreaFrame {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

/// Answers messages for the frame between two pictures.
fn pump() {
    unsafe {
        let mut message: MSG = std::mem::zeroed();
        while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            DispatchMessageW(&message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording_edit::video_picture;

    #[test]
    fn a_drawn_video_is_encoded_upright_with_its_colors_and_times() -> Result<()> {
        let path = std::env::temp_dir().join(format!("recording-{}.mp4", uuid::Uuid::new_v4()));
        let staging = Staging(path.clone());
        let (width, height) = (320usize, 200usize);
        // Red above, blue below.
        let mut picture = Vec::new();
        for y in 0..height {
            for _ in 0..width {
                picture.extend_from_slice(if y < height / 2 {
                    &[0, 0, 255, 0]
                } else {
                    &[255, 0, 0, 0]
                });
            }
        }
        let mut video = VideoFile::new(&path, width as u32, height as u32, 30, true)?;
        for frame in 0..30u64 {
            // The second half is slower than the first.
            let at = if frame < 15 { frame * 33 } else { 500 + (frame - 15) * 100 };
            video.push(&picture, Duration::from_millis(at))?;
            video.push_sound((vec![0; 3200], frame * 1600))?;
        }
        video.finish()?;
        let (shot, length) = video_picture(&path, (width as u32, height as u32), Duration::ZERO)?;
        assert_eq!(shot.dimensions(), (320, 200));
        let at = |y: u32| shot.get_pixel(160, y).0;
        assert!(at(20)[0] > 180 && at(20)[2] < 80, "top {:?}", at(20));
        assert!(at(180)[2] > 180 && at(180)[0] < 80, "bottom {:?}", at(180));
        assert!(length.as_millis().abs_diff(1933) < 80, "{length:?}");
        drop(staging);
        assert!(!path.exists());
        Ok(())
    }

    #[test]
    fn a_missing_system_library_is_reported_instead_of_ending_the_app() {
        assert!(system_library("mfplat.dll"));
        assert!(!system_library("screenshots-missing.dll"));
    }

    #[test]
    fn small_areas_and_a_second_decision_are_handled() {
        let control = RecordingControl::default();
        assert!(!control.ended());
        control.discard();
        control.stop();
        assert!(control.discarded() && control.recorded().is_none());
        let mut options = RecordingOptions::new(RecordingFormat::Gif);
        options.length = Some(Duration::from_secs(600));
        assert_eq!(options.longest(), Duration::from_secs(60));
        let area = ScreenArea { x: 0, y: 0, width: 20, height: 20 };
        assert!(
            record_screen_area(area, RecordingOptions::new(RecordingFormat::Gif), "missing/a.gif".into(), &control)
                .is_err()
        );
    }

    /// Records only the test's own topmost window, never the desktop behind it.
    #[test]
    #[ignore = "shows a small colored window for a moment and records only that window"]
    fn an_own_window_is_recorded_and_the_frame_is_not() -> Result<()> {
        use std::sync::mpsc;
        let area = ScreenArea { x: 200, y: 200, width: 160, height: 120 };
        let (ready, wait) = mpsc::channel();
        let (end, ended) = mpsc::channel::<()>();
        let window = std::thread::spawn(move || unsafe {
            let _pixels = PhysicalPixels::enter();
            let class: Vec<u16> = "ScreenshotsRecordingTest\0".encode_utf16().collect();
            let mut kind: WNDCLASSW = std::mem::zeroed();
            kind.lpfnWndProc = Some(DefWindowProcW);
            kind.lpszClassName = class.as_ptr();
            kind.hbrBackground = CreateSolidBrush(0x0000_ff00);
            RegisterClassW(&kind);
            // Larger than the area, so nothing else can be seen in it.
            let window = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                area.x - 20,
                area.y - 20,
                area.width as i32 + 40,
                area.height as i32 + 40,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            ShowWindow(window, SW_SHOWNOACTIVATE);
            UpdateWindow(window);
            let shown = Instant::now();
            while shown.elapsed() < Duration::from_millis(300) {
                pump();
                std::thread::sleep(Duration::from_millis(5));
            }
            ready.send(()).unwrap();
            while ended.try_recv().is_err() {
                pump();
                std::thread::sleep(Duration::from_millis(5));
            }
            DestroyWindow(window);
        });
        wait.recv()?;
        let folder = std::env::temp_dir().join(format!("recording-{}", uuid::Uuid::new_v4()));
        let run = |format: RecordingFormat| {
            let control = RecordingControl::default();
            let stop = control.clone();
            let timer = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(1500));
                stop.stop();
            });
            let path = folder.join(format!("own.{}", format.extension()));
            let result = record_screen_area(area, RecordingOptions::new(format), path, &control);
            timer.join().unwrap();
            result
        };
        let results = [RecordingFormat::Video, RecordingFormat::Gif].map(run);
        end.send(())?;
        window.join().unwrap();
        let [video, gif] = results;
        let video = video?.context("video")?;
        assert_eq!((video.width, video.height), (160, 120));
        assert!(video.length.as_millis().abs_diff(1500) < 300, "{video:?}");
        let (shot, length) = video_picture(&video.path, (160, 120), Duration::ZERO)?;
        assert!(length.as_millis() > 1200, "{length:?}");
        // The edges are the first place where the red line would show.
        for (x, y) in [(1, 1), (158, 1), (80, 60), (1, 118)] {
            let pixel = shot.get_pixel(x, y).0;
            assert!(pixel[1] > 180 && pixel[0] < 90, "{x} {y} {pixel:?}");
        }
        let gif = gif?.context("gif")?;
        assert!(gif.bytes > 100);
        assert_eq!(std::fs::read_dir(&folder)?.count(), 2, "no unfinished files");
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
