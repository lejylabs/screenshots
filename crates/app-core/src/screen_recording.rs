//! Records one area of the Windows desktop as MP4 (H.264, encoded by Windows) or GIF.
//! One worker thread takes the pictures; nothing runs while no recording is active.

use crate::{
    gif_recording::GifRecording,
    screen_area::{Grabber, PhysicalPixels, ScreenArea},
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::BufWriter,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
        mpsc::{TrySendError, sync_channel},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::{
            Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
            Variant::VT_UI8,
        },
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

    fn frames_per_second(self) -> u32 {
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

/// Shared with the window that shows the stop button.
#[derive(Clone, Default)]
pub struct RecordingControl(Arc<AtomicU8>);

impl RecordingControl {
    /// Ends the recording and keeps the file.
    pub fn stop(&self) {
        self.0.fetch_max(1, Ordering::Relaxed);
    }
    /// Ends the recording and removes the file.
    pub fn discard(&self) {
        self.0.store(2, Ordering::Relaxed);
    }
    pub fn ended(&self) -> bool {
        self.0.load(Ordering::Relaxed) > 0
    }
    pub fn discarded(&self) -> bool {
        self.0.load(Ordering::Relaxed) > 1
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
    format: RecordingFormat,
    path: PathBuf,
    control: &RecordingControl,
) -> Result<Option<FinishedRecording>> {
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
    let staging = Staging(folder.join(format!(
        ".recording-{}.{}",
        uuid::Uuid::new_v4(),
        format.extension()
    )));
    let length = std::thread::scope(|scope| {
        // Its own thread: the frame around the area and the encoder belong to it.
        std::thread::Builder::new()
            .name("screen-recording".into())
            .spawn_scoped(scope, || record(area, format, &staging.0, control))?
            .join()
            .map_err(|_| anyhow::anyhow!("The recording ended unexpectedly"))?
    })?;
    if control.discarded() {
        return Ok(None);
    }
    ensure!(!path.exists(), "A file with this name already exists");
    std::fs::rename(&staging.0, &path).context("The recording could not be saved")?;
    Ok(Some(FinishedRecording {
        bytes: path.metadata().map(|data| data.len()).unwrap_or_default(),
        path,
        width: area.width,
        height: area.height,
        length,
    }))
}

/// Removes an unfinished file; after a successful rename there is nothing left to remove.
struct Staging(PathBuf);

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn record(
    area: ScreenArea,
    format: RecordingFormat,
    path: &Path,
    control: &RecordingControl,
) -> Result<Duration> {
    let _pixels = PhysicalPixels::enter();
    let mut grabber = Grabber::new(area)?;
    let _frame = AreaFrame::show(area);
    let mut take = |started: Instant, picture: &mut dyn FnMut(&[u8], Duration) -> Result<()>| -> Result<Duration> {
        let step = Duration::from_secs(1) / format.frames_per_second();
        let mut next = step;
        let (mut recorded, mut unreadable) = (false, false);
        loop {
            let at = started.elapsed();
            match grabber.grab(true) {
                Ok(pixels) => {
                    picture(pixels, at)?;
                    (recorded, unreadable) = (true, false);
                }
                // The lock screen or an elevation prompt must not cost the whole recording;
                // the last picture stays visible until the screen can be read again.
                Err(error) if recorded => {
                    if !unreadable {
                        tracing::warn!(%error, "the recording continues without a new picture");
                    }
                    unreadable = true;
                }
                Err(error) => return Err(error),
            }
            pump();
            if control.ended() || at >= format.longest() {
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
            let mut video = VideoFile::new(path, area.width, area.height, format.frames_per_second())?;
            let length = take(Instant::now(), &mut |picture, at| video.push(picture, at))?;
            if !control.discarded() {
                video.finish()?;
            }
            Ok(length)
        }
        RecordingFormat::Gif => {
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
                let length = take(Instant::now(), &mut |picture, at| {
                    if let Err(TrySendError::Disconnected(_)) = send.try_send((picture.to_vec(), at))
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
fn system_library(name: &str) -> bool {
    let name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    // SAFETY: a terminated name; only the Windows system folder is searched.
    !unsafe { LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) }
        .is_null()
}

/// Media Foundation for the current thread.
struct Media;

impl Media {
    fn start() -> Result<Self> {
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

/// The first picture and the length of a video, read by Windows.
/// `width` and `height` cut off the rows that H.264 adds to fill its blocks.
pub(crate) fn first_picture(
    path: &Path,
    width: u32,
    height: u32,
) -> Result<(image::RgbaImage, Duration)> {
    let _media = Media::start()?;
    unsafe {
        let mut options = None;
        MFCreateAttributes(&mut options, 1)?;
        let options = options.context("Windows cannot read the video")?;
        options.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), &options)?;
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let length = reader.GetPresentationAttribute(
            MF_SOURCE_READER_MEDIASOURCE.0 as u32,
            &MF_PD_DURATION,
        )?;
        ensure!(length.Anonymous.Anonymous.vt == VT_UI8, "The video has no length");
        let length = length.Anonymous.Anonymous.Anonymous.uhVal;
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        reader.SetCurrentMediaType(stream, None, &kind)?;
        let actual = reader.GetCurrentMediaType(stream)?;
        let size = actual.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (full_width, full_height) = ((size >> 32) as u32, size as u32);
        crate::validate_image_size(full_width, full_height)?;
        let stride = actual.GetUINT32(&MF_MT_DEFAULT_STRIDE)? as i32;
        // The first reads may only report a change; anything longer is not one of our videos.
        for _ in 0..100 {
            let (mut flags, mut sample) = (0, None);
            reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if let Some(sample) = sample {
                let buffer: IMFMediaBuffer = sample.ConvertToContiguousBuffer()?;
                let (mut data, mut filled) = (std::ptr::null_mut(), 0);
                buffer.Lock(&mut data, None, Some(&mut filled))?;
                let picture = upright(
                    std::slice::from_raw_parts(data, filled as usize),
                    stride,
                    full_height,
                    (width.min(full_width), height.min(full_height)),
                );
                buffer.Unlock()?;
                return Ok((picture?, Duration::from_nanos(length.saturating_mul(100))));
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
        }
    }
    anyhow::bail!("The video has no picture")
}

/// Turns blue, green, red and an unused byte into an image; a negative stride starts below.
fn upright(
    data: &[u8],
    stride: i32,
    rows: u32,
    (width, height): (u32, u32),
) -> Result<image::RgbaImage> {
    let step = stride.unsigned_abs() as usize;
    let row_bytes = width as usize * 4;
    ensure!(
        step >= row_bytes && height <= rows && data.len() >= step * rows as usize,
        "The video picture is incomplete"
    );
    let mut pixels = Vec::with_capacity(row_bytes * height as usize);
    for y in 0..height as usize {
        let row = if stride < 0 { rows as usize - 1 - y } else { y };
        for pixel in data[row * step..][..row_bytes].chunks_exact(4) {
            pixels.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
        }
    }
    image::RgbaImage::from_raw(width, height, pixels).context("The video picture is incomplete")
}

struct VideoFile {
    writer: IMFSinkWriter,
    stream: u32,
    bytes: u32,
    step: i64,
    // Last: the writer must be gone before Media Foundation stops.
    _media: Media,
}

fn pair(high: u32, low: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}

impl VideoFile {
    fn new(path: &Path, width: u32, height: u32, rate: u32) -> Result<Self> {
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
            writer.BeginWriting()?;
            Ok(Self {
                writer,
                stream,
                bytes: width * height * 4,
                step: 10_000_000 / i64::from(rate),
                _media: media,
            })
        }
    }

    fn push(&mut self, picture: &[u8], at: Duration) -> Result<()> {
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

    fn finish(self) -> Result<()> {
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
        let mut video = VideoFile::new(&path, width as u32, height as u32, 30)?;
        for frame in 0..30u64 {
            // The second half is slower than the first.
            let at = if frame < 15 { frame * 33 } else { 500 + (frame - 15) * 100 };
            video.push(&picture, Duration::from_millis(at))?;
        }
        video.finish()?;
        let (shot, length) = first_picture(&path, width as u32, height as u32)?;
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
        assert!(control.discarded());
        let area = ScreenArea { x: 0, y: 0, width: 20, height: 20 };
        assert!(
            record_screen_area(area, RecordingFormat::Gif, "missing/a.gif".into(), &control)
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
            let result = record_screen_area(area, format, path, &control);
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
        let (shot, length) = first_picture(&video.path, 160, 120)?;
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
