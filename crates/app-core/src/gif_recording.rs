//! Writes a GIF while it is being recorded. Only the part that changed is stored for each picture,
//! and only the last picture stays in memory.

use anyhow::{Context, Result, ensure};
use std::{borrow::Cow, io::Write, time::Duration};

struct Pending {
    at: u32,
    left: usize,
    top: usize,
    width: usize,
    height: usize,
    rgb: Vec<u8>,
}

pub struct GifRecording<W: Write> {
    encoder: gif::Encoder<W>,
    width: usize,
    last: Vec<u8>,
    pending: Option<Pending>,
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
        })
    }

    /// Takes a full picture as blue, green, red and an unused byte.
    pub fn push(&mut self, picture: &[u8], at: Duration) -> Result<()> {
        ensure!(picture.len() == self.last.len(), "The recorded area changed");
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
        let at = ticks(at);
        // Two changes within one hundredth would need a zero delay.
        if self.pending.as_ref().is_some_and(|pending| at < pending.at + 2) {
            return Ok(());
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
        let (indexes, palette) = crate::gif_colors::choose(&pending.rgb);
        let frame = gif::Frame {
            width: pending.width as u16,
            height: pending.height as u16,
            left: pending.left as u16,
            top: pending.top as u16,
            dispose: gif::DisposalMethod::Keep,
            delay: until.saturating_sub(pending.at).clamp(2, u16::MAX.into()) as u16,
            buffer: Cow::Owned(indexes),
            palette: Some(palette),
            ..gif::Frame::default()
        };
        self.encoder
            .write_frame(&frame)
            .context("Could not write the GIF")
    }

    /// Ends the file; the last picture stays until `at`.
    pub fn finish(mut self, at: Duration) -> Result<W> {
        ensure!(self.pending.is_some(), "Nothing was recorded");
        self.write_pending(ticks(at))?;
        Ok(self.encoder.into_inner()?)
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
}
