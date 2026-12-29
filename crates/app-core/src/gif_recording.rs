//! Writes a GIF while it is being recorded. Only the part that changed is stored for each picture,
//! and only the last picture and the few being compressed stay in memory. While a
//! recording runs, pictures that cannot be compressed yet wait in a temporary file.

use anyhow::{Context, Result, ensure};
use std::{
    borrow::Cow,
    collections::VecDeque,
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
    thread::JoinHandle,
    time::Duration,
};

/// Changed parts with fewer pixels are compressed at once when nothing waits before them.
const SMALL: usize = 40_000;
/// Pictures compressed at the same time, each on up to four threads.
const MOST_AT_ONCE: usize = 3;
/// The same once the recording has ended and nothing needs the processors more.
const MOST_AFTERWARDS: usize = 6;
/// The most the temporary file may take on the disk.
const MOST_STORED: u64 = 2 << 30;

struct Pending {
    at: u32,
    left: usize,
    top: usize,
    width: usize,
    height: usize,
    rgb: Vec<u8>,
}

enum Colors {
    Here(Vec<u8>),
    Stored { file: Arc<File>, start: u64, length: usize, bytes: usize },
}

/// A changed part whose time is known.
struct Part {
    left: u16,
    top: u16,
    width: u16,
    height: u16,
    delay: u16,
    colors: Colors,
}

impl Part {
    /// Where the temporary file is still needed.
    fn start(&self) -> Option<u64> {
        match self.colors {
            Colors::Here(_) => None,
            Colors::Stored { start, .. } => Some(start),
        }
    }

    fn compress(self, quick: bool) -> Result<gif::Frame<'static>> {
        let rgb = match self.colors {
            Colors::Here(rgb) => rgb,
            Colors::Stored { file, start, length, bytes } => {
                let mut stored = vec![0; length];
                read_at(&file, &mut stored, start).context("Could not read a stored picture")?;
                lz4_flex::block::decompress(&stored, bytes)
                    .context("A stored picture is damaged")?
            }
        };
        let (indexes, palette) = crate::gif_colors::choose(&rgb, quick);
        drop(rgb);
        let mut frame = gif::Frame {
            width: self.width,
            height: self.height,
            left: self.left,
            top: self.top,
            dispose: gif::DisposalMethod::Keep,
            delay: self.delay,
            buffer: Cow::Owned(indexes),
            palette: Some(palette),
            ..gif::Frame::default()
        };
        frame.make_lzw_pre_encoded();
        Ok(frame)
    }
}

/// A temporary file that is used again from its beginning. The system removes it with its last
/// handle, also after a crash.
struct Backlog {
    folder: PathBuf,
    file: Option<Arc<File>>,
    next: u64,
    most: u64,
}

impl Backlog {
    /// Room for `length` bytes when everything from `oldest` on is still needed.
    fn room(&self, length: u64, oldest: Option<u64>) -> Option<u64> {
        match oldest {
            None => (length <= self.most).then_some(0),
            Some(oldest) if self.next > oldest => {
                if self.next + length <= self.most {
                    Some(self.next)
                } else {
                    (length < oldest).then_some(0)
                }
            }
            Some(oldest) => (self.next + length < oldest).then_some(self.next),
        }
    }

    /// `None` when there is no room for it.
    fn store(&mut self, rgb: &[u8], oldest: Option<u64>) -> Result<Option<Colors>> {
        let stored = lz4_flex::block::compress(rgb);
        let Some(start) = self.room(stored.len() as u64, oldest) else {
            return Ok(None);
        };
        let file = match &self.file {
            Some(file) => file.clone(),
            None => self.file.insert(Arc::new(temporary_file(&self.folder)?)).clone(),
        };
        write_at(&file, &stored, start)?;
        self.next = start + stored.len() as u64;
        Ok(Some(Colors::Stored {
            file,
            start,
            length: stored.len(),
            bytes: rgb.len(),
        }))
    }
}

fn temporary_file(folder: &Path) -> std::io::Result<File> {
    let path = folder.join(format!(".recording-{}.tmp", uuid::Uuid::new_v4()));
    let mut options = File::options();
    options.read(true).write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
        options.share_mode(0).custom_flags(FILE_FLAG_DELETE_ON_CLOSE);
    }
    let file = options.open(&path)?;
    #[cfg(unix)]
    std::fs::remove_file(&path)?;
    Ok(file)
}

#[cfg(unix)]
fn write_at(file: &File, bytes: &[u8], start: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(file, bytes, start)
}

#[cfg(unix)]
fn read_at(file: &File, bytes: &mut [u8], start: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, bytes, start)
}

#[cfg(windows)]
fn write_at(file: &File, mut bytes: &[u8], mut start: u64) -> std::io::Result<()> {
    while !bytes.is_empty() {
        let count = std::os::windows::fs::FileExt::seek_write(file, bytes, start)?;
        if count == 0 {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        bytes = &bytes[count..];
        start += count as u64;
    }
    Ok(())
}

#[cfg(windows)]
fn read_at(file: &File, mut bytes: &mut [u8], mut start: u64) -> std::io::Result<()> {
    while !bytes.is_empty() {
        let count = std::os::windows::fs::FileExt::seek_read(file, bytes, start)?;
        if count == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        bytes = &mut bytes[count..];
        start += count as u64;
    }
    Ok(())
}

struct Work {
    thread: JoinHandle<Result<gif::Frame<'static>>>,
    start: Option<u64>,
}

pub struct GifRecording<W: Write> {
    encoder: gif::Encoder<W>,
    width: usize,
    last: Vec<u8>,
    pending: Option<Pending>,
    /// Being compressed, in the order of the file.
    compressing: VecDeque<Work>,
    /// Come after those, stored in the backlog.
    waiting: VecDeque<Part>,
    /// Only while something is recorded that cannot wait.
    backlog: Option<Backlog>,
    at_once: usize,
}

/// GIF counts in hundredths of a second.
fn ticks(at: Duration) -> u32 {
    (at.as_millis() / 10) as u32
}

impl<W: Write> GifRecording<W> {
    pub fn new(output: W, width: u32, height: u32) -> Result<Self> {
        let (short_width, short_height) = (u16::try_from(width)?, u16::try_from(height)?);
        crate::validate_image_size(width, height)?;
        let mut encoder = gif::Encoder::new(output, short_width, short_height, &[])?;
        encoder.set_repeat(gif::Repeat::Infinite)?;
        Ok(Self {
            encoder,
            width: width as usize,
            last: vec![0; width as usize * height as usize * 4],
            pending: None,
            compressing: VecDeque::new(),
            waiting: VecDeque::new(),
            backlog: None,
            // Leaves processors for what is being recorded.
            at_once: std::thread::available_parallelism()
                .map_or(1, |count| count.get() / 4)
                .clamp(1, MOST_AT_ONCE),
        })
    }

    /// For pictures that arrive on their own: up to 2 GB of them wait in a temporary file in this
    /// folder instead of holding up the next one.
    pub fn while_recording(mut self, folder: &Path) -> Self {
        self.backlog = Some(Backlog {
            folder: folder.to_owned(),
            file: None,
            next: 0,
            most: MOST_STORED,
        });
        self
    }

    /// Takes a full picture as blue, green, red and an unused byte.
    pub fn push(&mut self, picture: &[u8], at: Duration) -> Result<()> {
        ensure!(picture.len() == self.last.len(), "The recorded area changed");
        self.go_on()?;
        let stride = self.width * 4;
        let height = picture.len() / stride;
        let (mut left, mut right, mut top, mut bottom) = (self.width, 0, height, 0);
        if self.pending.is_none() {
            (left, right, top, bottom) = (0, self.width, 0, height);
        } else {
            for (y, (new, old)) in picture
                .chunks_exact(stride)
                .zip(self.last.chunks_exact(stride))
                .enumerate()
                .filter(|(_, (new, old))| new != old)
            {
                let changed = |x: &usize| new[x * 4..x * 4 + 3] != old[x * 4..x * 4 + 3];
                let Some(first) = (0..self.width).find(changed) else {
                    continue;
                };
                let last = (0..self.width).rev().find(changed).unwrap_or(first);
                (left, right) = (left.min(first), right.max(last + 1));
                (top, bottom) = (top.min(y), y + 1);
            }
            if top >= bottom {
                return Ok(());
            }
        }
        let mut at = ticks(at);
        if let Some(pending) = &self.pending {
            if at <= pending.at {
                return Ok(());
            }
            // Browsers slow down pictures shorter than two hundredths. One that came slightly
            // early is shown slightly later instead of being lost.
            at = at.max(pending.at + 2);
        }
        self.write_pending(at)?;
        let mut rgb = Vec::with_capacity((right - left) * (bottom - top) * 3);
        for row in picture.chunks_exact(stride).take(bottom).skip(top) {
            for pixel in row[left * 4..right * 4].as_chunks::<4>().0 {
                rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
            }
        }
        self.last.copy_from_slice(picture);
        self.pending = Some(Pending {
            at,
            left,
            top,
            width: right - left,
            height: bottom - top,
            rgb,
        });
        Ok(())
    }

    fn write_pending(&mut self, until: u32) -> Result<()> {
        let Some(pending) = self.pending.take() else {
            return Ok(());
        };
        let pixels = pending.width * pending.height;
        let mut part = Part {
            left: pending.left as u16,
            top: pending.top as u16,
            width: pending.width as u16,
            height: pending.height as u16,
            delay: until.saturating_sub(pending.at).clamp(2, u16::MAX.into()) as u16,
            colors: Colors::Here(pending.rgb),
        };
        if self.compressing.is_empty() && pixels < SMALL {
            return self.write(&part.compress(false)?);
        }
        loop {
            if self.waiting.is_empty() && self.compressing.len() < self.at_once {
                return self.compress(part);
            }
            let started = self.compressing.iter().find_map(|work| work.start);
            let oldest = started.or_else(|| self.waiting.front()?.start());
            if let (Some(backlog), Colors::Here(rgb)) = (&mut self.backlog, &part.colors) {
                match backlog.store(rgb, oldest) {
                    Ok(Some(colors)) => {
                        part.colors = colors;
                        self.waiting.push_back(part);
                        return Ok(());
                    }
                    Ok(None) => {}
                    // A full disk must not end the recording; it only gets less smooth.
                    Err(error) => {
                        tracing::warn!(%error, "pictures of the GIF can no longer be stored");
                        self.backlog = None;
                    }
                }
            }
            self.write_first()?;
            self.go_on()?;
        }
    }

    /// Writes what is ready and starts what waits.
    fn go_on(&mut self) -> Result<()> {
        while self.compressing.front().is_some_and(|work| work.thread.is_finished()) {
            self.write_first()?;
        }
        while self.compressing.len() < self.at_once
            && let Some(part) = self.waiting.pop_front()
        {
            self.compress(part)?;
        }
        Ok(())
    }

    fn compress(&mut self, part: Part) -> Result<()> {
        let quick = self.backlog.is_some();
        let start = part.start();
        let thread = std::thread::Builder::new()
            .name("gif-picture".into())
            .spawn(move || part.compress(quick))?;
        self.compressing.push_back(Work { thread, start });
        Ok(())
    }

    fn write_first(&mut self) -> Result<()> {
        let Some(work) = self.compressing.pop_front() else {
            return Ok(());
        };
        let frame = work
            .thread
            .join()
            .map_err(|_| anyhow::anyhow!("A GIF picture could not be compressed"))??;
        self.write(&frame)
    }

    fn write(&mut self, frame: &gif::Frame<'_>) -> Result<()> {
        self.encoder
            .write_lzw_pre_encoded_frame(frame)
            .context("Could not write the GIF")
    }

    /// Ends the file; the last picture stays until `at`.
    pub fn finish(self, at: Duration) -> Result<W> {
        self.finish_watched(at, &mut |_| true)?
            .context("The GIF was not finished")
    }

    /// Also tells how much is done, in percent. `None` once `go_on` returns false.
    pub fn finish_watched(
        mut self,
        at: Duration,
        go_on: &mut dyn FnMut(u8) -> bool,
    ) -> Result<Option<W>> {
        ensure!(self.pending.is_some(), "Nothing was recorded");
        self.write_pending(ticks(at))?;
        // Nothing has to keep up any more: better colors and more processors.
        self.backlog = None;
        self.at_once = std::thread::available_parallelism()
            .map_or(1, |count| count.get() / 2)
            .clamp(1, MOST_AFTERWARDS);
        let all = self.compressing.len() + self.waiting.len();
        loop {
            self.go_on()?;
            let left = self.compressing.len() + self.waiting.len();
            if left == 0 {
                return Ok(Some(self.encoder.into_inner()?));
            }
            if !go_on(((all - left) * 100 / all) as u8) {
                return Ok(None);
            }
            self.write_first()?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changes_are_stored_and_the_time_is_kept() -> Result<()> {
        let (width, height) = (40usize, 30usize);
        let mut picture = vec![255u8; width * height * 4];
        let mut recording = GifRecording::new(Vec::new(), width as u32, height as u32)?;
        recording.push(&picture, Duration::ZERO)?;
        recording.push(&picture, Duration::from_millis(80))?;
        // One blue block, given as blue, green, red.
        for y in 5..9 {
            for x in 10..16 {
                picture[(y * width + x) * 4..][..3].copy_from_slice(&[255, 0, 0]);
            }
        }
        recording.push(&picture, Duration::from_millis(500))?;
        let bytes = recording.finish(Duration::from_millis(1200))?;

        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = options.read_info(&bytes[..])?;
        assert_eq!((decoder.width(), decoder.height()), (40, 30));
        let first = decoder.read_next_frame()?.context("first")?.clone();
        assert_eq!((first.width, first.height, first.delay), (40, 30, 50));
        let second = decoder.read_next_frame()?.context("second")?.clone();
        assert_eq!(
            (second.left, second.top, second.width, second.height, second.delay),
            (10, 5, 6, 4, 70)
        );
        assert!(second.buffer[2] > 200 && second.buffer[0] < 50);
        assert!(decoder.read_next_frame()?.is_none());
        assert!(
            GifRecording::new(Vec::new(), 4, 4)?
                .finish(Duration::ZERO)
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn fast_pictures_are_all_kept_in_order_and_on_time() -> Result<()> {
        for (rate, size) in [(30u64, 20usize), (50, 20), (50, 300)] {
            let mut recording = GifRecording::new(Vec::new(), size as u32, size as u32)?;
            for number in 0..rate {
                let shade = (number * 5) as u8;
                // Timers are never exact.
                let at = number * 1_000_000 / rate + [0, 900, 300][number as usize % 3];
                recording.push(&vec![shade; size * size * 4], Duration::from_micros(at))?;
            }
            let bytes = recording.finish(Duration::from_secs(1))?;
            let mut options = gif::DecodeOptions::new();
            options.set_color_output(gif::ColorOutput::RGBA);
            let mut decoder = options.read_info(&bytes[..])?;
            let (mut pictures, mut length) = (0, 0);
            while let Some(frame) = decoder.read_next_frame()? {
                assert_eq!(u64::from(frame.buffer[0]), pictures * 5);
                assert!((2..=4).contains(&frame.delay), "{}", frame.delay);
                length += frame.delay;
                pictures += 1;
            }
            assert_eq!(pictures, rate);
            assert!(length.abs_diff(100) <= 1, "{length}");
        }
        Ok(())
    }

    #[test]
    fn waiting_pictures_keep_their_order_and_leave_no_file() -> Result<()> {
        let folder = std::env::temp_dir().join(format!("backlog-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder)?;
        let size = 220usize;
        // Noise, so that it needs its full size and the small file is used from the start again.
        let picture = |number: usize| {
            let mut value = number as u32 * 977 + 1;
            let mut picture = Vec::with_capacity(size * size * 4);
            for _ in 0..size * size {
                value = value.wrapping_mul(0x0019_660D).wrapping_add(0x3C6E_F35F);
                picture.extend_from_slice(&[number as u8 * 4, value.to_be_bytes()[0] & 0xE0, 9, 0]);
            }
            picture
        };
        for most in [MOST_STORED, 500_000, 0] {
            let mut recording =
                GifRecording::new(Vec::new(), size as u32, size as u32)?.while_recording(&folder);
            recording.at_once = 1;
            recording.backlog.as_mut().unwrap().most = most;
            for number in 0..60 {
                recording.push(&picture(number), Duration::from_millis(number as u64 * 20))?;
            }
            assert_eq!(recording.waiting.is_empty(), most == 0);
            assert!(recording.backlog.as_ref().unwrap().next <= most);
            let mut last = 0;
            let bytes = recording
                .finish_watched(Duration::from_millis(1200), &mut |percent| {
                    assert!((last..=100).contains(&percent));
                    last = percent;
                    true
                })?
                .context("finished")?;
            let mut options = gif::DecodeOptions::new();
            options.set_color_output(gif::ColorOutput::RGBA);
            let mut decoder = options.read_info(&bytes[..])?;
            for number in 0..60 {
                let frame = decoder.read_next_frame()?.context("picture")?;
                assert_eq!(frame.delay, 2);
                assert!(frame.buffer[2].abs_diff(number * 4) < 3, "{number}");
            }
            assert!(decoder.read_next_frame()?.is_none());
        }
        let mut recording = GifRecording::new(Vec::new(), 220, 220)?.while_recording(&folder);
        for number in 0..30 {
            recording.push(&picture(number), Duration::from_millis(number as u64 * 20))?;
        }
        assert!(recording.finish_watched(Duration::from_secs(1), &mut |_| false)?.is_none());
        // The last handle is closed by a picture that is still being compressed.
        let started = std::time::Instant::now();
        while std::fs::read_dir(&folder)?.next().is_some() {
            assert!(started.elapsed() < Duration::from_secs(5), "a file is left");
            std::thread::sleep(Duration::from_millis(5));
        }
        std::fs::remove_dir(&folder)?;
        Ok(())
    }

    #[test]
    fn stored_pictures_never_cover_each_other() {
        let at = |next| Backlog { folder: PathBuf::new(), file: None, next, most: 100 };
        assert_eq!(at(70).room(30, None), Some(0));
        assert_eq!(at(70).room(101, None), None);
        assert_eq!(at(70).room(30, Some(20)), Some(70));
        assert_eq!(at(80).room(30, Some(40)), Some(0));
        assert_eq!(at(80).room(40, Some(40)), None);
        assert_eq!(at(10).room(20, Some(40)), Some(10));
        assert_eq!(at(10).room(30, Some(40)), None);
    }

    /// Prints how long a moving picture takes when everything changes.
    #[test]
    #[ignore = "measurement only: a few seconds of CPU, no windows or files"]
    fn writing_speed() -> Result<()> {
        use std::time::Instant;
        for (width, height) in [(800usize, 600usize), (1280, 720), (1920, 1080), (2560, 1440)] {
            for (name, video) in [("video", true), ("scrolled text", false)] {
                let pictures: Vec<Vec<u8>> = (0..6)
                    .map(|number| {
                        let mut picture = Vec::with_capacity(width * height * 4);
                        for y in 0..height {
                            for x in 0..width {
                                let (a, b) = (x as f32 / 900., (y + number * 9) as f32 / 700.);
                                let y = y + number * 9;
                                let noise = (((x * 7919) ^ (y * 104_729) ^ (x * y)) % 9) as f32;
                                let color = if video {
                                    [
                                        110. + 100. * (a * 7. + b * 3.).sin() + noise,
                                        110. + 90. * (b * 9. - a * 2.).cos() + noise,
                                        120. + 100. * ((a - 0.5) * (b - 0.4) * 9.).sin() + noise,
                                    ]
                                } else if y % 24 < 14 && (x / 3 * 7919 + y / 2 * 104_729) % 5 < 2 {
                                    [52. + (x % 3) as f32 * 40., 44., 40. + (y % 14 * 9) as f32]
                                } else {
                                    [249., 247., 246.]
                                };
                                picture.extend(color.map(|value| value as u8));
                                picture.push(0);
                            }
                        }
                        picture
                    })
                    .collect();
                // At the pace of a recording, as `screen_recording` does it.
                for rate in [30u32, 50] {
                    let folder = std::env::temp_dir();
                    let mut live = GifRecording::new(Vec::new(), width as u32, height as u32)?
                        .while_recording(&folder);
                    let (started, mut kept, mut most) = (Instant::now(), 0, 0);
                    for number in 0..rate * 3 {
                        let due = Duration::from_secs(1) * number / rate;
                        let now = started.elapsed();
                        if now > due + Duration::from_secs(1) / rate {
                            continue;
                        }
                        std::thread::sleep(due.saturating_sub(now));
                        live.push(&pictures[number as usize % 6], due)?;
                        kept += 1;
                        most = most.max(live.backlog.as_ref().map_or(0, |backlog| backlog.next));
                    }
                    let ended = Instant::now();
                    live.finish(Duration::from_secs(3))?;
                    println!(
                        "{width}x{height} {name} at {rate}: {kept} of {}, {} MB stored, {:.1?} afterwards",
                        rate * 3,
                        most >> 20,
                        ended.elapsed()
                    );
                }
                let mut recording = GifRecording::new(Vec::new(), width as u32, height as u32)?;
                let started = Instant::now();
                for number in 0..36 {
                    recording.push(&pictures[number % 6], Duration::from_millis(number as u64 * 40))?;
                }
                let bytes = recording.finish(Duration::from_millis(1440))?.len();
                let each = started.elapsed() / 36;
                println!("{width}x{height} {name}: {each:.1?} a picture, {} KB", bytes / 36_000);
            }
        }
        Ok(())
    }
}
