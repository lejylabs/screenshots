//! Records one area of the Windows desktop as MP4 (H.264, encoded by Windows) or GIF.
//! One worker thread takes the pictures; nothing runs while no recording is active.

use crate::{
    gif_recording::GifRecording,
    recording_camera::Camera,
    recording_gpu::ScreenVideo,
    recording_pointer::Pointer,
    recording_sound::{RATE, Sound},
    screen_area::{Grabber, PhysicalPixels, ScreenArea},
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
        mpsc::{Receiver, TrySendError, sync_channel},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
    },
    core::HSTRING,
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
    System::LibraryLoader::{GetModuleHandleW, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    UI::WindowsAndMessaging::*,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RecordingFormat {
    Video,
    Gif,
    /// Sound without a picture.
    Sound,
}

impl RecordingFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Video => "mp4",
            Self::Gif => "gif",
            Self::Sound => "m4a",
        }
    }

    pub(crate) fn frames_per_second(self) -> u32 {
        match self {
            Self::Video => 30,
            Self::Gif => 30,
            // How often the sound is fetched.
            Self::Sound => 10,
        }
    }

    /// Recordings end on their own here, so a forgotten one cannot fill the disk.
    pub fn longest(self) -> Duration {
        match self {
            Self::Video | Self::Sound => Duration::from_secs(60 * 60),
            Self::Gif => Duration::from_secs(60),
        }
    }
}

/// What belongs into a recording besides the picture. A GIF has no sound.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RecordingOptions {
    pub format: RecordingFormat,
    pub pointer: bool,
    /// Marks the pointer and its clicks. Nothing without the pointer itself.
    pub highlight_pointer: bool,
    pub computer_sound: bool,
    pub microphone: bool,
    /// See [`crate::RecordingDevice::id`]; the default one otherwise.
    pub microphone_device: Option<String>,
    pub camera: bool,
    pub camera_device: Option<String>,
    pub camera_corner: crate::ScreenCorner,
    pub camera_shape: crate::CameraShape,
    /// More pictures: 60 instead of 30 a second, or 50 in a GIF.
    pub smooth: bool,
    /// Videos only, like the next one.
    pub quality: crate::VideoQuality,
    /// Where the graphics card can; H.264 otherwise.
    pub h265: bool,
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
            highlight_pointer: false,
            computer_sound: false,
            microphone: false,
            microphone_device: None,
            camera: false,
            camera_device: None,
            camera_corner: crate::ScreenCorner::default(),
            camera_shape: crate::CameraShape::default(),
            smooth: false,
            quality: crate::VideoQuality::default(),
            h265: false,
            countdown: Duration::ZERO,
            length: None,
        }
    }

    pub(crate) fn marks_pointer(&self) -> bool {
        self.pointer && self.highlight_pointer
    }

    pub(crate) fn frames_per_second(&self) -> u32 {
        match (self.smooth, self.format) {
            (true, RecordingFormat::Video) => 60,
            // Browsers play a GIF with more pictures than this at 10 a second.
            (true, RecordingFormat::Gif) => 50,
            (_, format) => format.frames_per_second(),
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
    /// Percent of the work after the end, plus one; zero before.
    finished: AtomicU8,
    /// Why something was done differently, for the log.
    note: Mutex<Option<String>>,
    /// The video is H.264 although H.265 was asked for.
    no_h265: AtomicBool,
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
    /// How much of a GIF is written after its recording ended, in percent.
    pub fn finished(&self) -> Option<u8> {
        self.0.finished.load(Ordering::Relaxed).checked_sub(1)
    }

    fn set_note(&self, note: String) {
        tracing::warn!("{note}");
        if let Ok(mut last) = self.0.note.lock() {
            *last = Some(note);
        }
    }

    pub(crate) fn set_no_h265(&self) {
        self.0.no_h265.store(true, Ordering::Relaxed);
    }

    pub(crate) fn no_h265(&self) -> bool {
        self.0.no_h265.load(Ordering::Relaxed)
    }

    pub(crate) fn take_note(&self) -> Option<String> {
        self.0.note.lock().ok()?.take()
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
    /// The video is H.264 although H.265 was asked for.
    pub no_h265: bool,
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
    if format != RecordingFormat::Sound {
        ensure!(
            area.width >= 64 && area.height >= 64,
            "Choose an area of at least 64 × 64 pixels"
        );
        ensure!(
            area.width <= 4096 && area.height <= 2304,
            "Choose an area of at most 4096 × 2304 pixels"
        );
    }
    let folder = path.parent().context("The recording has no folder")?;
    std::fs::create_dir_all(folder)?;
    let staging = Staging::beside(folder, format);
    // Encoders keep memory after their work; it leaves with its own process.
    let elsewhere = match format {
        RecordingFormat::Video | RecordingFormat::Sound => {
            crate::recording_process::record(area, options.clone(), &staging.0, control)?
        }
        RecordingFormat::Gif => None,
    };
    let length = match elsewhere {
        Some(length) => length,
        None => record_here(area, options, &staging.0, control)?,
    };
    if control.discarded() {
        return Ok(None);
    }
    // Another file may have taken the name while this one was recorded.
    let path = crate::filenames::still_free(&path)?;
    let bytes = staging.publish(&path)?;
    Ok(Some(FinishedRecording {
        bytes,
        no_h265: control.no_h265(),
        path,
        width: area.width,
        height: area.height,
        length,
    }))
}

pub(crate) fn record_here(
    area: ScreenArea,
    options: RecordingOptions,
    path: &Path,
    control: &RecordingControl,
) -> Result<Duration> {
    std::thread::scope(|scope| {
        // Its own thread: the frame around the area and the encoder belong to it.
        std::thread::Builder::new()
            .name("screen-recording".into())
            .spawn_scoped(scope, || record(area, options, path, control))?
            .join()
            .map_err(|_| anyhow::anyhow!("The recording ended unexpectedly"))?
    })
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
        // Also refuses a file that appeared since the check.
        #[cfg(target_os = "windows")]
        crate::capture::publish_output(&self.0, path).context("The recording could not be saved")?;
        #[cfg(not(target_os = "windows"))]
        std::fs::rename(&self.0, path).context("The recording could not be saved")?;
        Ok(path.metadata().map(|data| data.len()).unwrap_or_default())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Pictures on their way to the GIF writer: one being compared and one waiting. The writer keeps
/// a few more while it compresses them.
const GIF_PICTURES: usize = 2;

/// Copies pictures into buffers the writer has finished with.
struct PictureCopies {
    returned: Receiver<Vec<u8>>,
    /// Buffers that are with the writer or on their way back.
    away: usize,
}

impl PictureCopies {
    /// `None` while the writer still has all buffers; nothing is copied then.
    fn copy(&mut self, picture: &[u8]) -> Option<Vec<u8>> {
        let mut buffer = None;
        // Only one buffer is kept for reuse. Others were needed while the writer was behind.
        while let Ok(returned) = self.returned.try_recv() {
            self.away -= 1;
            buffer = Some(returned);
        }
        if self.away == GIF_PICTURES {
            return None;
        }
        self.away += 1;
        let mut buffer = buffer.unwrap_or_default();
        buffer.clear();
        buffer.extend_from_slice(picture);
        Some(buffer)
    }
}

enum Step<'a> {
    Picture(&'a [u8], Duration),
    /// The screen could not be read; the last picture stays.
    NoPicture(Duration),
    Paused,
}

enum Tick {
    At(Duration),
    Paused,
}

/// Calls `tick` at the rate of the recording until it ends and returns the recorded time.
fn keep_time(
    options: &RecordingOptions,
    control: &RecordingControl,
    tick: &mut dyn FnMut(Tick) -> Result<()>,
) -> Result<Duration> {
    let step = Duration::from_secs(1) / options.frames_per_second();
    let (mut started, mut next) = (Instant::now(), step);
    loop {
        if control.paused() && !control.ended() {
            let paused = Instant::now();
            while control.paused() && !control.ended() {
                tick(Tick::Paused)?;
                pump();
                std::thread::sleep(Duration::from_millis(30));
            }
            // Moving the start leaves the pause out of every later time.
            started += paused.elapsed();
        }
        let at = started.elapsed();
        control.set_recorded(at);
        tick(Tick::At(at))?;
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

/// Until then a failure of the graphics card only starts the recording again.
pub(crate) const EARLY: Duration = Duration::from_secs(2);

fn record_on_graphics_card(
    area: ScreenArea,
    options: &RecordingOptions,
    path: &Path,
    control: &RecordingControl,
    camera: Option<&Camera>,
) -> Result<Duration> {
    let mut screen = ScreenVideo::open(path, area, options, &|| control.ended())?;
    if let Some(reason) = screen.no_h265() {
        control.set_note(format!("the video is H.264: {reason}"));
        control.set_no_h265();
    }
    let mut sound = Sound::open(options)?;
    wait(options.countdown, control);
    if control.discarded() {
        return Ok(Duration::ZERO);
    }
    if let Some(sound) = &mut sound {
        sound.skip();
    }
    let recorded = keep_time(options, control, &mut |tick| {
        match (tick, &mut sound) {
            (Tick::At(at), sound) => {
                screen.step(at, camera)?;
                if let Some(sound) = sound {
                    screen.push_sound(sound.until(at, false))?;
                }
            }
            (Tick::Paused, Some(sound)) => sound.skip(),
            (Tick::Paused, None) => {}
        }
        Ok(())
    });
    if control.discarded() {
        return Ok(Duration::ZERO);
    }
    let length = match recorded {
        Ok(length) => length,
        // A driver that restarts must not cost what is recorded already.
        Err(error) => {
            let at = control.recorded().filter(|at| *at >= EARLY);
            let Some(at) = at else {
                return Err(error);
            };
            tracing::error!(error = %format!("{error:#}"), "the recording ended early");
            screen.finish(at).map_err(|_| error)?;
            return Ok(at);
        }
    };
    if let Some(sound) = &mut sound {
        screen.push_sound(sound.until(length, true))?;
    }
    screen.finish(length)?;
    Ok(length)
}

fn record_sound(
    options: &RecordingOptions,
    path: &Path,
    control: &RecordingControl,
) -> Result<Duration> {
    let file = SoundFile::new(path)?;
    let mut sound = Sound::open(options)?.context("Choose what to record: sound or microphone")?;
    wait(options.countdown, control);
    if control.discarded() {
        return Ok(Duration::ZERO);
    }
    sound.skip();
    let length = keep_time(options, control, &mut |tick| {
        match tick {
            Tick::At(at) => file.push(sound.until(at, false))?,
            Tick::Paused => sound.skip(),
        }
        Ok(())
    })?;
    if !control.discarded() {
        file.push(sound.until(length, true))?;
        file.finish(path)?;
    }
    Ok(length)
}

fn record(
    area: ScreenArea,
    options: RecordingOptions,
    path: &Path,
    control: &RecordingControl,
) -> Result<Duration> {
    let format = options.format;
    if format == RecordingFormat::Sound {
        return record_sound(&options, path, control);
    }
    let _pixels = PhysicalPixels::enter();
    let frame = AreaFrame::show(area);
    let camera = options
        .camera
        .then(|| {
            let size = (area.width, area.height);
            let device = options.camera_device.clone();
            Camera::open(size, options.camera_corner, options.camera_shape, device, &|| {
                control.ended()
            })
        })
        .transpose()?;
    if format == RecordingFormat::Video {
        match record_on_graphics_card(area, &options, path, control, camera.as_ref()) {
            Ok(length) => return Ok(length),
            Err(error) if control.recorded().is_none_or(|at| at < EARLY) => {
                control.set_note(format!("the recording uses the processor: {error:#}"));
                if options.h265 {
                    control.set_no_h265();
                }
                let _ = std::fs::remove_file(path);
                if control.ended() {
                    return Err(error);
                }
            }
            Err(error) => return Err(error),
        }
    }
    let mut grabber = Grabber::new(area)?;
    let mut take = |step_done: &mut dyn FnMut(Step<'_>) -> Result<()>| -> Result<Duration> {
        let mut pointer = options.marks_pointer().then(Pointer::new);
        let (mut recorded, mut unreadable) = (false, false);
        keep_time(&options, control, &mut |tick| {
            let Tick::At(at) = tick else {
                return step_done(Step::Paused);
            };
            match grabber.grab(options.pointer) {
                Ok(pixels) => {
                    let width = area.width as usize;
                    if let Some(mark) = pointer.as_mut().and_then(|pointer| pointer.look(area)) {
                        mark.paint(pixels, width, (0, 0));
                    }
                    if let Some(camera) = &camera {
                        camera.draw(pixels, width);
                    }
                    (recorded, unreadable) = (true, false);
                    step_done(Step::Picture(pixels, at))
                }
                // The lock screen or an elevation prompt must not cost the whole recording;
                // the last picture stays visible until the screen can be read again.
                Err(error) if recorded => {
                    if !unreadable {
                        tracing::warn!(%error, "the recording continues without a new picture");
                    }
                    unreadable = true;
                    step_done(Step::NoPicture(at))
                }
                Err(error) => Err(error),
            }
        })
    };
    match format {
        RecordingFormat::Video => {
            let with_sound = options.computer_sound || options.microphone;
            let mut video = VideoFile::new(
                path,
                (area.width, area.height),
                options.frames_per_second(),
                with_sound,
                options.quality,
            )?;
            let mut sound = Sound::open(&options)?;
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
        RecordingFormat::Sound => unreachable!("handled above"),
        RecordingFormat::Gif => {
            wait(options.countdown, control);
            if control.discarded() {
                return Ok(Duration::ZERO);
            }
            let file = BufWriter::new(File::create_new(path)?);
            let folder = path.parent().context("The recording has no folder")?;
            let mut gif =
                GifRecording::new(file, area.width, area.height)?.while_recording(folder);
            let (gif, length) = std::thread::scope(|scope| -> Result<_> {
                // Compressing takes longer than taking a picture, so the writer stores what it
                // cannot do yet. Pictures are left out only when that is not possible either.
                let (send, receive) = sync_channel::<(Vec<u8>, Duration)>(GIF_PICTURES - 1);
                let (give_back, returned) = sync_channel(GIF_PICTURES);
                let mut copies = PictureCopies { returned, away: 0 };
                let writer = scope.spawn(move || -> Result<GifRecording<_>> {
                    for (picture, at) in receive {
                        gif.push(&picture, at)?;
                        let _ = give_back.try_send(picture);
                    }
                    Ok(gif)
                });
                let mut writing = true;
                let length = take(&mut |step| {
                    if let Step::Picture(picture, at) = step {
                        // A writer that failed gives nothing back, so ask it directly.
                        let sent = match copies.copy(picture) {
                            Some(picture) => !matches!(
                                send.try_send((picture, at)),
                                Err(TrySendError::Disconnected(_))
                            ),
                            None => !writer.is_finished(),
                        };
                        if !sent {
                            writing = false;
                            control.stop();
                        }
                    }
                    Ok(())
                });
                drop(send);
                let gif = writer
                    .join()
                    .map_err(|_| anyhow::anyhow!("The GIF ended unexpectedly"))??;
                ensure!(writing, "The GIF could not be written");
                Ok((gif, length?))
            })?;
            // The rest can take a while, and nothing is recorded any more.
            drop(frame);
            drop(camera);
            let file = gif.finish_watched(length, &mut |percent| {
                control.0.finished.store(percent + 1, Ordering::Relaxed);
                !control.discarded()
            })?;
            if let Some(file) = file {
                file.into_inner()
                    .map_err(|error| error.into_error())?
                    .sync_all()?;
            }
            Ok(length)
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

/// Without low latency the encoder looks ahead and keeps about 70 full pictures in memory.
fn writer_options(count: u32) -> Result<IMFAttributes> {
    let mut options = None;
    unsafe { MFCreateAttributes(&mut options, count)? };
    let options = options.context("Windows cannot prepare the video")?;
    unsafe { options.SetUINT32(&MF_LOW_LATENCY, 1)? };
    Ok(options)
}

fn picture_kind(
    subtype: &windows::core::GUID,
    (width, height): (u32, u32),
    rate: u32,
) -> Result<IMFMediaType> {
    unsafe {
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        kind.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        kind.SetUINT64(&MF_MT_FRAME_SIZE, pair(width, height))?;
        kind.SetUINT64(&MF_MT_FRAME_RATE, pair(rate, 1))?;
        kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        Ok(kind)
    }
}

/// Whether the graphics card writes H.265 and Windows can also play it. Media Foundation has to
/// run. The answer only says that it is worth trying.
pub(crate) fn has_h265() -> bool {
    let kind = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_HEVC,
    };
    let found = |category, flags, input, output| {
        let (mut list, mut count) = (std::ptr::null_mut(), 0);
        // SAFETY: the list holds `count` entries, whose references are all released here.
        unsafe {
            if MFTEnumEx(category, flags, input, output, &mut list, &mut count).is_err() {
                return false;
            }
            for index in 0..count as usize {
                drop(std::ptr::read(list.add(index)));
            }
            CoTaskMemFree(Some(list.cast_const().cast()));
        }
        count > 0
    };
    let (kind, any) = (Some(&raw const kind), MFT_ENUM_FLAG_ALL);
    found(MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE, None, kind)
        && found(MFT_CATEGORY_VIDEO_DECODER, any, kind, None)
}

/// What decides about the size of a video file.
#[derive(Clone, Copy)]
pub(crate) struct Detail {
    pub quality: crate::VideoQuality,
    pub h265: bool,
}

impl Detail {
    /// Sharp text needs more than camera video of the same size.
    fn bits_per_second(self, (width, height): (u32, u32), rate: u32) -> u32 {
        let normal = u64::from(width) * u64::from(height) * u64::from(rate) * 15 / 100;
        let normal = normal.clamp(1_000_000, 40_000_000);
        let bits = match self.quality {
            crate::VideoQuality::Small => normal / 2,
            crate::VideoQuality::Normal => normal,
            crate::VideoQuality::High => normal * 2,
        };
        // The same picture takes about a third less.
        (if self.h265 { bits * 2 / 3 } else { bits }) as u32
    }
}

impl VideoFile {
    /// H.264 from the processor.
    pub(crate) fn new(
        path: &Path,
        (width, height): (u32, u32),
        rate: u32,
        sound: bool,
        quality: crate::VideoQuality,
    ) -> Result<Self> {
        let media = Media::start()?;
        let source = picture_kind(&MFVideoFormat_RGB32, (width, height), rate)?;
        // Positive: the first row is the top one.
        unsafe { source.SetUINT32(&MF_MT_DEFAULT_STRIDE, width * 4)? };
        let target = picture_kind(&MFVideoFormat_H264, (width, height), rate)?;
        let detail = Detail { quality, h265: false };
        let options = writer_options(1)?;
        Self::open(path, (width, height), rate, sound, detail, (&source, &target), options, media)
    }

    /// Takes pictures that are in graphics memory; `share` prepares the device for them.
    pub(crate) fn on_device<T>(
        path: &Path,
        (width, height): (u32, u32),
        rate: u32,
        sound: bool,
        detail: Detail,
        share: impl FnOnce(&IMFMediaType) -> Result<(IMFDXGIDeviceManager, T)>,
    ) -> Result<(Self, T)> {
        let media = Media::start()?;
        let source = picture_kind(&MFVideoFormat_NV12, (width, height), rate)?;
        let format = if detail.h265 { MFVideoFormat_HEVC } else { MFVideoFormat_H264 };
        let target = picture_kind(&format, (width, height), rate)?;
        for kind in [&source, &target] {
            unsafe {
                kind.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
                kind.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
                kind.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
                kind.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
            }
        }
        let (manager, shared) = share(&source)?;
        let options = writer_options(3)?;
        unsafe {
            options.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            options.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, &manager)?;
        }
        let size = (width, height);
        let file =
            Self::open(path, size, rate, sound, detail, (&source, &target), options, media)?;
        Ok((file, shared))
    }

    #[allow(clippy::too_many_arguments)]
    fn open(
        path: &Path,
        (width, height): (u32, u32),
        rate: u32,
        sound: bool,
        detail: Detail,
        (source, target): (&IMFMediaType, &IMFMediaType),
        options: IMFAttributes,
        media: Media,
    ) -> Result<Self> {
        unsafe {
            let on_device = options.GetUnknown::<IMFDXGIDeviceManager>(&MF_SINK_WRITER_D3D_MANAGER).is_ok();
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, &options)?;
            let bits = detail.bits_per_second((width, height), rate);
            target.SetUINT32(&MF_MT_AVG_BITRATE, bits)?;
            let mut encoder = None;
            if on_device {
                // Graphics cards otherwise fill the whole rate, also while nothing moves.
                MFCreateAttributes(&mut encoder, 2)?;
                if let Some(encoder) = &encoder {
                    let mode = eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32;
                    encoder.SetUINT32(&CODECAPI_AVEncCommonRateControlMode, mode)?;
                    encoder.SetUINT32(&CODECAPI_AVEncCommonMaxBitRate, bits * 2)?;
                }
            }
            let stream = writer
                .AddStream(target)
                .context("Windows cannot record an area of this size")?;
            writer
                .SetInputMediaType(stream, source, encoder.as_ref())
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
            self.push_sample(&sample, at)
        }
    }

    pub(crate) fn push_sample(&mut self, sample: &IMFSample, at: Duration) -> Result<()> {
        unsafe {
            sample.SetSampleTime((at.as_nanos() / 100) as i64)?;
            sample.SetSampleDuration(self.step)?;
            // Waits when the encoder is behind, so pictures never pile up.
            self.writer
                .WriteSample(self.stream, sample)
                .context("The video could not be written")
        }
    }

    pub(crate) fn push_sound(&mut self, sound: (Vec<i16>, u64)) -> Result<()> {
        match self.sound {
            Some(stream) => write_sound(&self.writer, stream, sound),
            None => Ok(()),
        }
    }

    pub(crate) fn finish(self) -> Result<()> {
        unsafe { self.writer.Finalize() }.context("The video could not be finished")
    }
}

/// An MP4 file with nothing but sound.
struct SoundFile {
    writer: IMFSinkWriter,
    stream: u32,
    // Last: the writer must be gone before Media Foundation stops.
    _media: Media,
}

impl SoundFile {
    fn new(path: &Path) -> Result<Self> {
        let media = Media::start()?;
        let options = writer_options(2)?;
        unsafe {
            options.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, &options)?;
            let stream = add_sound(&writer)?;
            writer.BeginWriting()?;
            Ok(Self { writer, stream, _media: media })
        }
    }

    fn push(&self, sound: (Vec<i16>, u64)) -> Result<()> {
        write_sound(&self.writer, self.stream, sound)
    }

    fn finish(self, path: &Path) -> Result<()> {
        unsafe { self.writer.Finalize() }.context("The sound could not be finished")?;
        drop(self);
        // Windows names the file a video; this kind tells programs and servers that it is sound.
        let mut file = File::options().read(true).write(true).open(path)?;
        let mut head = [0; 8];
        file.read_exact(&mut head)?;
        if &head[4..] == b"ftyp" {
            file.write_all(b"M4A ")?;
        }
        Ok(file.sync_all()?)
    }
}

/// Needs Media Foundation on this thread.
fn write_sound(
    writer: &IMFSinkWriter,
    stream: u32,
    (samples, start): (Vec<i16>, u64),
) -> Result<()> {
    if samples.is_empty() {
        return Ok(());
    }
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
        writer
            .WriteSample(stream, &sample)
            .context("The sound could not be written")
    }
}

/// A thin red line just outside the recorded area. It ignores the mouse and is not recorded.
struct AreaFrame(HWND);

impl AreaFrame {
    fn show(area: ScreenArea) -> Option<Self> {
        const LINE: i32 = 3;
        let class: Vec<u16> = "ShotletRecordingFrame\0".encode_utf16().collect();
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
    fn picture_copies_are_reused_bounded_and_dropped_after_a_backlog() {
        let (give_back, returned) = sync_channel(GIF_PICTURES);
        let mut copies = PictureCopies { returned, away: 0 };
        let first = copies.copy(&[1; 64]).unwrap();
        let address = first.as_ptr();
        give_back.send(first).unwrap();
        let again = copies.copy(&[2; 64]).unwrap();
        assert_eq!((again.as_ptr(), again.as_slice()), (address, [2; 64].as_slice()));
        let waiting = [copies.copy(&[3; 64]).unwrap()];
        assert!(copies.copy(&[5; 64]).is_none());
        for buffer in waiting.into_iter().chain([again]) {
            give_back.send(buffer).unwrap();
        }
        assert_eq!(copies.copy(&[6; 64]).unwrap(), [6; 64]);
        assert_eq!(copies.away, 1);
    }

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
        let mut video = VideoFile::new(
            &path,
            (width as u32, height as u32),
            30,
            true,
            crate::VideoQuality::Normal,
        )?;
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
    fn a_sound_file_says_that_it_is_sound_and_keeps_its_length() -> Result<()> {
        let path = std::env::temp_dir().join(format!("recording-{}.m4a", uuid::Uuid::new_v4()));
        let _staging = Staging(path.clone());
        let file = SoundFile::new(&path)?;
        for part in 0..20u64 {
            file.push((vec![500; 9600], part * 4800))?;
        }
        file.finish(&path)?;
        assert_eq!(&std::fs::read(&path)?[4..12], b"ftypM4A ");
        let length = crate::recording_edit::sound_length(&path)?;
        assert!(length.as_millis().abs_diff(2000) < 100, "{length:?}");
        Ok(())
    }

    #[test]
    fn a_higher_quality_writes_a_larger_file() -> Result<()> {
        use crate::VideoQuality;
        let size = (640u32, 400u32);
        // Soft noise that differs from picture to picture: any detail costs space.
        let mut noise = 1u32;
        let pictures: Vec<Vec<u8>> = (0..4)
            .map(|_| {
                std::iter::repeat_with(|| {
                    noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    112 + (noise >> 27) as u8
                })
                .take((size.0 * size.1 * 4) as usize)
                .collect()
            })
            .collect();
        let mut sizes = Vec::new();
        for quality in VideoQuality::ALL {
            let path = std::env::temp_dir().join(format!("recording-{}.mp4", uuid::Uuid::new_v4()));
            let _staging = Staging(path.clone());
            let mut video = VideoFile::new(&path, size, 30, false, quality)?;
            for frame in 0..60 {
                video.push(&pictures[frame % 4], Duration::from_millis(frame as u64 * 33))?;
            }
            video.finish()?;
            sizes.push(path.metadata()?.len());
        }
        assert!(sizes[0] * 5 < sizes[1] * 4 && sizes[1] * 5 < sizes[2] * 4, "{sizes:?}");
        let bits = |h265| {
            Detail { quality: VideoQuality::High, h265 }.bits_per_second((4096, 2304), 60)
        };
        assert_eq!((bits(false), bits(true)), (80_000_000, 53_333_333));
        Ok(())
    }

    #[test]
    fn a_missing_system_library_is_reported_instead_of_ending_the_app() {
        assert!(system_library("mfplat.dll"));
        assert!(!system_library("shotlet-missing.dll"));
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
            let class: Vec<u16> = "ShotletRecordingTest\0".encode_utf16().collect();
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
