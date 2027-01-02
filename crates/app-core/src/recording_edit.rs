//! Shortens a finished recording or turns it into the other format. The result is always a new
//! file. One picture is held at a time, so the length does not change the memory use.

use crate::{
    gif_recording::GifRecording,
    recording_sound::RATE,
    screen_recording::{
        FinishedRecording, Media, RecordingControl, RecordingFormat, Staging, VideoFile,
    },
};
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use std::{
    fs::File,
    io::{BufReader, BufWriter},
    path::{Path, PathBuf},
    time::Duration,
};
use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::{Com::StructuredStorage::PROPVARIANT, Variant::VT_UI8},
    },
    core::{GUID, HSTRING},
};

/// The part of a recording to keep and the format to save it in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordingCut {
    pub start: Duration,
    pub end: Duration,
    pub format: RecordingFormat,
    /// Of a video; a GIF ignores it.
    pub quality: crate::VideoQuality,
}

/// One picture as blue, green, red and an unused byte without gaps, or sound as stereo samples.
enum Piece {
    Picture(Vec<u8>, Duration),
    Sound(Vec<i16>, Duration),
}

fn time(ticks: i64) -> Duration {
    Duration::from_nanos(ticks.max(0) as u64 * 100)
}

struct VideoReader {
    reader: IMFSourceReader,
    length: Duration,
    size: (u32, u32),
    /// Including the rows that the encoder adds to fill its blocks.
    rows: u32,
    stride: i32,
    video: u32,
    sound: Option<u32>,
    // Last: the reader must be gone before Media Foundation stops.
    _media: Media,
}

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

impl VideoReader {
    /// `width` and `height` are the recorded size.
    fn open(path: &Path, (width, height): (u32, u32), sound: bool) -> Result<Self> {
        let media = Media::start()?;
        unsafe {
            let mut options = None;
            MFCreateAttributes(&mut options, 1)?;
            let options = options.context("Windows cannot read the video")?;
            options.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), &options)?;
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(VIDEO, true)?;
            let length = length_of(&reader)?;
            let kind = MFCreateMediaType()?;
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            reader.SetCurrentMediaType(VIDEO, None, &kind)?;
            let actual = reader.GetCurrentMediaType(VIDEO)?;
            let size = actual.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let (full_width, rows) = ((size >> 32) as u32, size as u32);
            crate::validate_image_size(full_width, rows)?;
            let stride = actual.GetUINT32(&MF_MT_DEFAULT_STRIDE)? as i32;
            let with_sound = sound && reader.GetNativeMediaType(AUDIO, 0).is_ok();
            if with_sound {
                let kind = MFCreateMediaType()?;
                kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                kind.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
                kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
                kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                reader
                    .SetCurrentMediaType(AUDIO, None, &kind)
                    .context("Windows cannot read the sound")?;
                reader.SetStreamSelection(AUDIO, true)?;
            }
            // Samples name their stream by its position in the file.
            let mut video = 0;
            let mut other = None;
            for index in 0..8 {
                let Ok(kind) = reader.GetNativeMediaType(index, 0) else {
                    break;
                };
                match kind.GetGUID(&MF_MT_MAJOR_TYPE)? {
                    kind if kind == MFMediaType_Video => video = index,
                    kind if kind == MFMediaType_Audio && with_sound && other.is_none() => {
                        other = Some(index)
                    }
                    _ => {}
                }
            }
            Ok(Self {
                reader,
                length: Duration::from_nanos(length.saturating_mul(100)),
                size: (width.min(full_width), height.min(rows)),
                rows,
                stride,
                video,
                sound: other,
                _media: media,
            })
        }
    }

    /// Reads from the last full picture before `start` until `take` wants nothing more of a kind.
    fn each(&self, start: Duration, mut take: impl FnMut(Piece) -> Result<bool>) -> Result<()> {
        unsafe {
            if !start.is_zero() {
                let position = PROPVARIANT::from((start.as_nanos() / 100) as i64);
                self.reader.SetCurrentPosition(&GUID::zeroed(), &position)?;
            }
            let mut open: Vec<u32> = [Some(self.video), self.sound].into_iter().flatten().collect();
            while !open.is_empty() {
                let (mut stream, mut flags, mut at, mut sample) = (0, 0, 0, None);
                self.reader.ReadSample(
                    MF_SOURCE_READER_ANY_STREAM.0 as u32,
                    0,
                    Some(&mut stream),
                    Some(&mut flags),
                    Some(&mut at),
                    Some(&mut sample),
                )?;
                let more = match sample {
                    Some(sample) => take(self.piece(stream, &sample, time(at))?)?,
                    None => true,
                };
                if !more || flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    open.retain(|index| *index != stream);
                    self.reader.SetStreamSelection(stream, false)?;
                }
            }
        }
        Ok(())
    }

    unsafe fn piece(&self, stream: u32, sample: &IMFSample, at: Duration) -> Result<Piece> {
        unsafe {
            let buffer: IMFMediaBuffer = sample.ConvertToContiguousBuffer()?;
            let (mut data, mut filled) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut data, None, Some(&mut filled))?;
            let bytes = std::slice::from_raw_parts(data, filled as usize);
            let piece = if stream == self.video {
                tight(bytes, self.stride, self.rows, self.size)
                    .map(|pixels| Piece::Picture(pixels, at))
            } else {
                let samples = bytes
                    .as_chunks::<2>().0.iter()
                    .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
                    .collect();
                Ok(Piece::Sound(samples, at))
            };
            buffer.Unlock()?;
            piece
        }
    }
}

/// The recorded part from top to bottom; a negative stride starts below.
fn tight(data: &[u8], stride: i32, rows: u32, (width, height): (u32, u32)) -> Result<Vec<u8>> {
    let step = stride.unsigned_abs() as usize;
    let row_bytes = width as usize * 4;
    ensure!(
        step >= row_bytes && height <= rows && data.len() >= step * rows as usize,
        "The video picture is incomplete"
    );
    let mut pixels = Vec::with_capacity(row_bytes * height as usize);
    for y in 0..height as usize {
        let row = if stride < 0 { rows as usize - 1 - y } else { y };
        pixels.extend_from_slice(&data[row * step..][..row_bytes]);
    }
    Ok(pixels)
}

/// Swaps between the byte order of videos and of images.
fn swapped(mut pixels: Vec<u8>) -> Vec<u8> {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    pixels
}

/// Every full picture of a GIF with its time; returns the length when nothing ended it early.
fn each_gif_picture(
    path: &Path,
    size: (u32, u32),
    mut take: impl FnMut(Piece) -> Result<bool>,
) -> Result<Duration> {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = options.read_info(BufReader::new(File::open(path)?))?;
    let actual = (u32::from(decoder.width()), u32::from(decoder.height()));
    crate::validate_image_size(actual.0, actual.1)?;
    ensure!(actual == size, "The file has changed since it was recorded");
    let mut picture = RgbaImage::new(size.0, size.1);
    let mut hundredths = 0;
    while let Some(frame) = decoder.read_next_frame()? {
        let part = RgbaImage::from_raw(
            frame.width.into(),
            frame.height.into(),
            frame.buffer.to_vec(),
        )
        .context("The GIF picture is incomplete")?;
        image::imageops::overlay(&mut picture, &part, frame.left.into(), frame.top.into());
        let at = Duration::from_millis(hundredths * 10);
        if !take(Piece::Picture(swapped(picture.as_raw().clone()), at))? {
            return Ok(at);
        }
        hundredths += u64::from(frame.delay);
    }
    Ok(Duration::from_millis(hundredths * 10))
}

fn is_gif(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("gif"))
}

/// In units of 100 nanoseconds.
fn length_of(reader: &IMFSourceReader) -> Result<u64> {
    unsafe {
        let length = reader
            .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)?;
        ensure!(length.Anonymous.Anonymous.vt == VT_UI8, "The recording has no length");
        Ok(length.Anonymous.Anonymous.Anonymous.uhVal)
    }
}

pub(crate) fn sound_length(path: &Path) -> Result<Duration> {
    let _media = Media::start()?;
    let reader = unsafe { MFCreateSourceReaderFromURL(&HSTRING::from(path), None)? };
    Ok(Duration::from_nanos(length_of(&reader)? * 100))
}

/// The picture shown at one time and the length of a video.
pub(crate) fn video_picture(
    path: &Path,
    size: (u32, u32),
    at: Duration,
) -> Result<(RgbaImage, Duration)> {
    let video = VideoReader::open(path, size, false)?;
    let mut shown = None;
    video.each(at, |piece| {
        if let Piece::Picture(pixels, time) = piece {
            if time > at && shown.is_some() {
                return Ok(false);
            }
            shown = Some(pixels);
            return Ok(time < at);
        }
        Ok(true)
    })?;
    let pixels = swapped(shown.context("The video has no picture")?);
    let picture = RgbaImage::from_raw(video.size.0, video.size.1, pixels)
        .context("The video picture is incomplete")?;
    Ok((picture, video.length))
}

/// The picture shown at one time, made smaller to fit into `limit`. Call on a worker.
pub fn recording_picture(
    path: &Path,
    size: (u32, u32),
    at: Duration,
    limit: (u32, u32),
) -> Result<RgbaImage> {
    let picture = if is_gif(path) {
        let mut shown = None;
        each_gif_picture(path, size, |piece| {
            if let Piece::Picture(pixels, time) = piece {
                if time > at && shown.is_some() {
                    return Ok(false);
                }
                shown = Some(pixels);
            }
            Ok(true)
        })?;
        let pixels = swapped(shown.context("The GIF has no picture")?);
        RgbaImage::from_raw(size.0, size.1, pixels).context("The GIF picture is incomplete")?
    } else {
        video_picture(path, size, at)?.0
    };
    let scale = (f64::from(limit.0) / f64::from(picture.width()))
        .min(f64::from(limit.1) / f64::from(picture.height()));
    if scale >= 1. {
        return Ok(picture);
    }
    let side = |pixels: u32| ((f64::from(pixels) * scale).round() as u32).max(1);
    Ok(image::imageops::thumbnail(
        &picture,
        side(picture.width()),
        side(picture.height()),
    ))
}

enum Output {
    Video(VideoFile),
    Gif(Box<GifRecording<BufWriter<File>>>),
}

struct Cutter<'a> {
    cut: RecordingCut,
    output: Output,
    source: (u32, u32),
    size: (u32, u32),
    /// Pictures closer together than this are left out.
    pause: Duration,
    next: Duration,
    /// Shown at the current time; written again where the cut begins and ends.
    held: Option<Vec<u8>>,
    begun: bool,
    control: &'a RecordingControl,
}

/// When the picture after the one at `at` is due, or `None` when this one comes too early.
fn after(at: Duration, due: Duration, pause: Duration) -> Option<Duration> {
    // Times in a file are rounded and vary a little; that must not cost every second picture.
    if at + pause / 4 < due {
        return None;
    }
    Some(if at < due + pause { due + pause } else { at + pause })
}

impl Cutter<'_> {
    fn write(&mut self, pixels: &[u8], at: Duration) -> Result<()> {
        self.begun = true;
        let cropped;
        let pixels = if self.size == self.source {
            pixels
        } else {
            cropped = tight(pixels, self.source.0 as i32 * 4, self.source.1, self.size)?;
            &cropped
        };
        match &mut self.output {
            Output::Video(video) => video.push(pixels, at),
            Output::Gif(gif) => gif.push(pixels, at),
        }
    }

    fn begin(&mut self) -> Result<()> {
        if !self.begun && let Some(held) = self.held.take() {
            self.write(&held, Duration::ZERO)?;
            self.next = self.pause;
            self.held = Some(held);
        }
        Ok(())
    }

    fn take(&mut self, piece: Piece) -> Result<bool> {
        if self.control.ended() {
            return Ok(false);
        }
        match piece {
            Piece::Picture(pixels, at) => {
                if at >= self.cut.end {
                    return Ok(false);
                }
                if at > self.cut.start {
                    self.begin()?;
                    let at = if self.begun { at - self.cut.start } else { Duration::ZERO };
                    self.control.set_recorded(at);
                    if let Some(next) = after(at, self.next, self.pause) {
                        self.write(&pixels, at)?;
                        self.next = next;
                    }
                }
                self.held = Some(pixels);
            }
            Piece::Sound(mut samples, at) => {
                let Output::Video(video) = &mut self.output else {
                    return Ok(false);
                };
                let frames = |at: Duration| (at.as_nanos() * u128::from(RATE) / 1_000_000_000) as i64;
                // Rounded, because the reader cuts off parts of a frame.
                let from = frames(at + Duration::from_micros(10)) - frames(self.cut.start);
                let end = frames(self.cut.end) - frames(self.cut.start);
                if from >= end {
                    return Ok(false);
                }
                samples.truncate((end - from) as usize * 2);
                let early = (-from).max(0) as usize * 2;
                samples.drain(..early.min(samples.len()));
                video.push_sound((samples, from.max(0) as u64))?;
            }
        }
        Ok(true)
    }

    fn finish(mut self, length: Duration) -> Result<()> {
        self.begin()?;
        ensure!(self.begun, "This part has no picture");
        // The last picture stays until the end.
        let last = length.saturating_sub(Duration::from_millis(34));
        if matches!(self.output, Output::Video(_)) && last >= self.next {
            let held = self.held.take().context("This part has no picture")?;
            self.write(&held, last)?;
        }
        match self.output {
            Output::Video(video) => video.finish(),
            Output::Gif(gif) => Ok(gif
                .finish(length)?
                .into_inner()
                .map_err(|error| error.into_error())?
                .sync_all()?),
        }
    }
}

/// A free name beside the original, such as "Recording cut.mp4".
pub fn cut_file_name(source: &Path, format: RecordingFormat) -> PathBuf {
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    let named = |number: u32| {
        let number = if number > 1 { format!(" {number}") } else { String::new() };
        source.with_file_name(format!("{stem} cut{number}.{}", format.extension()))
    };
    (1..).map(named).find(|path| !path.exists()).expect("an endless range")
}

/// Call on a worker. `None` means the control discarded it.
pub fn cut_recording(
    source: &Path,
    size: (u32, u32),
    cut: RecordingCut,
    path: PathBuf,
    control: &RecordingControl,
) -> Result<Option<FinishedRecording>> {
    ensure!(
        cut.end >= cut.start + Duration::from_millis(100),
        "Choose a part of at least 0.1 seconds"
    );
    ensure!(cut.format != RecordingFormat::Sound, "Only videos and GIFs can be cut");
    ensure!(
        cut.end - cut.start <= cut.format.longest(),
        "A GIF can be at most {} seconds long",
        cut.format.longest().as_secs()
    );
    let folder = path.parent().context("The recording has no folder")?;
    let staging = Staging::beside(folder, cut.format);
    let from_gif = is_gif(source);
    let video = (!from_gif)
        .then(|| VideoReader::open(source, size, cut.format == RecordingFormat::Video))
        .transpose()?;
    let input = video.as_ref().map_or(size, |video| video.size);
    let output_size = match cut.format {
        RecordingFormat::Video => (input.0 & !1, input.1 & !1),
        RecordingFormat::Gif | RecordingFormat::Sound => input,
    };
    let (width, height) = output_size;
    let output = match cut.format {
        RecordingFormat::Video => Output::Video(VideoFile::new(
            &staging.0,
            output_size,
            cut.format.frames_per_second(),
            video.as_ref().is_some_and(|video| video.sound.is_some()),
            cut.quality,
        )?),
        RecordingFormat::Gif | RecordingFormat::Sound => {
            let file = BufWriter::new(File::create_new(&staging.0)?);
            Output::Gif(Box::new(GifRecording::new(file, width, height)?))
        }
    };
    let mut cutter = Cutter {
        cut,
        output,
        source: input,
        size: output_size,
        pause: if cut.format == RecordingFormat::Gif && !from_gif {
            Duration::from_secs(1) / cut.format.frames_per_second()
        } else {
            Duration::ZERO
        },
        next: Duration::ZERO,
        held: None,
        begun: false,
        control,
    };
    let source_end = match &video {
        Some(video) => {
            video.each(cut.start, |piece| cutter.take(piece))?;
            video.length
        }
        None => each_gif_picture(source, size, |piece| cutter.take(piece))?,
    };
    if control.discarded() {
        return Ok(None);
    }
    let length = cut.end.min(source_end).saturating_sub(cut.start);
    cutter.finish(length)?;
    let bytes = staging.publish(&path)?;
    Ok(Some(FinishedRecording { path, width, height, length, bytes, no_h265: false }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gif_keeps_thirty_pictures_of_every_second() {
        let pause = Duration::from_secs(1) / 30;
        for rate in [30u64, 60] {
            let mut due = Duration::ZERO;
            let kept = (0..rate)
                .filter(|number| {
                    // Early and late by turns.
                    let at = Duration::from_micros(number * 1_000_000 / rate + number % 3 * 900);
                    after(at, due, pause).inspect(|next| due = *next).is_some()
                })
                .count();
            assert_eq!(kept, 30, "{rate}");
        }
        // Slower pictures all stay, and without a pause nothing is left out.
        let at = Duration::from_millis(500);
        assert_eq!(after(at, pause, pause), Some(at + pause));
        assert_eq!(after(at, at, Duration::ZERO), Some(at));
    }

    #[test]
    fn a_part_is_cut_out_and_turned_into_the_other_format() -> Result<()> {
        let folder = std::env::temp_dir().join(format!("cut-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder)?;
        let source = folder.join("Recording.mp4");
        let size = (320, 200);
        // One second each of red, green and blue, given as blue, green, red.
        let colors = [[0u8, 0, 255, 0], [0, 255, 0, 0], [255, 0, 0, 0]];
        let mut video = VideoFile::new(&source, size, 30, true, crate::VideoQuality::Normal)?;
        for frame in 0..90u64 {
            let picture = colors[frame as usize / 30].repeat((size.0 * size.1) as usize);
            video.push(&picture, Duration::from_millis(frame * 1000 / 30))?;
            video.push_sound((vec![0; 3200], frame * 1600))?;
        }
        video.finish()?;
        let millis = Duration::from_millis;
        let strongest = |path: &Path, at| -> Result<usize> {
            let picture = recording_picture(path, size, millis(at), (160, 160))?;
            assert_eq!(picture.dimensions(), (160, 100));
            let pixel = picture.get_pixel(80, 50).0;
            Ok((0..3).max_by_key(|index| pixel[*index]).unwrap())
        };
        assert_eq!(
            [strongest(&source, 200)?, strongest(&source, 1500)?, strongest(&source, 2900)?],
            [0, 1, 2]
        );
        // An uploaded video does not say its size.
        let (preview, _) = crate::load_recording_preview(&source, u32::MAX, u32::MAX, || false)?;
        assert!(preview.width() >= size.0 && preview.get_pixel(80, 50).0[0] > 200);
        let control = RecordingControl::default();
        let cut = |source: &Path, start, end, format| {
            let quality = crate::VideoQuality::Normal;
            let part = RecordingCut { start: millis(start), end: millis(end), format, quality };
            let name = cut_file_name(source, format);
            cut_recording(source, size, part, name, &control)
        };
        let part = cut(&source, 700, 2300, RecordingFormat::Video)?.context("video")?;
        assert_eq!(part.path, folder.join("Recording cut.mp4"));
        assert_eq!(cut_file_name(&source, RecordingFormat::Video), folder.join("Recording cut 2.mp4"));
        let reader = VideoReader::open(&part.path, size, true)?;
        assert!(reader.sound.is_some());
        assert!(reader.length.as_millis().abs_diff(1600) < 80, "{:?}", reader.length);
        drop(reader);
        let seen = [100, 800, 1500].map(|at| strongest(&part.path, at));
        assert_eq!(seen.into_iter().collect::<Result<Vec<_>>>()?, [0, 1, 2]);

        let gif = cut(&part.path, 0, 1600, RecordingFormat::Gif)?.context("gif")?;
        assert_eq!(gif.length, millis(1600));
        assert_eq!([strongest(&gif.path, 100)?, strongest(&gif.path, 1500)?], [0, 2]);
        let short = cut(&gif.path, 800, 1600, RecordingFormat::Gif)?.context("shorter gif")?;
        assert_eq!([strongest(&short.path, 0)?, strongest(&short.path, 790)?], [1, 2]);
        let back = cut(&gif.path, 200, 1200, RecordingFormat::Video)?.context("gif as video")?;
        assert_eq!([strongest(&back.path, 0)?, strongest(&back.path, 900)?], [0, 1]);

        assert!(cut(&source, 500, 500, RecordingFormat::Video).is_err());
        control.discard();
        assert!(cut(&source, 0, 900, RecordingFormat::Video)?.is_none());
        assert_eq!(std::fs::read_dir(&folder)?.count(), 5, "no unfinished files");
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
