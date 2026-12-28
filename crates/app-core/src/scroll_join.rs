//! Joins pictures of one scrolling area from top to bottom.
//! Unlike [`crate::ScrollAssembler`] it accepts what real windows show: a moving scrollbar at the
//! right edge, headers and footers that stay in place, and a few rows that change by themselves.

use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use std::hash::{Hash as _, Hasher as _};

/// Pixels of the finished picture; the same bound as a normal capture group.
const MAX_BYTES: usize = crate::MAX_CAPTURE_BYTES as usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinStep {
    /// Nothing moved.
    Unchanged,
    /// The area moved up by this many rows and the new rows were added.
    Added(u32),
    /// The new picture has nothing in common with the last one. Nothing was added.
    Lost,
    /// The picture reached its size limit. Nothing was added.
    Full,
}

pub struct ScrollJoin {
    width: u32,
    height: usize,
    last: Vec<u64>,
    output: Blocks,
}

/// Bytes of one block, rounded down to whole rows.
const BLOCK_BYTES: usize = 8 * 1024 * 1024;

/// The joined rows. One growing vector would be copied to a larger one again and again, and while
/// that happens it needs three times its size.
struct Blocks {
    blocks: Vec<Vec<u8>>,
    block: usize,
    len: usize,
}

impl Blocks {
    fn new(first: Vec<u8>, stride: usize) -> Self {
        Self {
            block: (BLOCK_BYTES / stride).max(1) * stride,
            len: first.len(),
            blocks: vec![first],
        }
    }

    fn drop_last(&mut self, mut bytes: usize) {
        self.len -= bytes;
        while let Some(block) = self.blocks.last_mut() {
            let removed = bytes.min(block.len());
            block.truncate(block.len() - removed);
            bytes -= removed;
            if bytes == 0 {
                break;
            }
            self.blocks.pop();
        }
    }

    fn add(&mut self, mut rows: &[u8]) {
        self.len += rows.len();
        while !rows.is_empty() {
            let free = self
                .blocks
                .last()
                .map_or(0, |block| block.capacity() - block.len());
            if free == 0 {
                self.blocks.push(Vec::with_capacity(self.block));
                continue;
            }
            let (now, later) = rows.split_at(free.min(rows.len()));
            if let Some(block) = self.blocks.last_mut() {
                block.extend_from_slice(now);
            }
            rows = later;
        }
    }

    /// Frees every block as soon as it is copied, so both copies never exist in full.
    fn into_vec(mut self) -> Vec<u8> {
        if self.blocks.len() == 1 {
            return self.blocks.remove(0);
        }
        let mut joined = Vec::with_capacity(self.len);
        for block in self.blocks {
            joined.extend_from_slice(&block);
        }
        joined
    }
}

/// One hash per row, without the strip where scrollbars are.
fn rows(image: &RgbaImage) -> Vec<u64> {
    let width = image.width();
    let used = (width - (width / 8).min(40)) as usize * 4;
    image
        .as_raw()
        .chunks_exact(width as usize * 4)
        .map(|row| {
            let mut hash = std::hash::DefaultHasher::new();
            row[..used].hash(&mut hash);
            hash.finish()
        })
        .collect()
}

/// Rows where something starts or ends; plain areas say nothing about movement.
fn edge(rows: &[u64], y: usize) -> bool {
    y > 0 && rows[y] != rows[y - 1]
}

impl ScrollJoin {
    pub fn new(first: RgbaImage) -> Result<Self> {
        let (width, height) = first.dimensions();
        crate::validate_image_size(width, height)?;
        ensure!(height >= 32, "Choose a taller area to scroll");
        Ok(Self {
            width,
            height: height as usize,
            last: rows(&first),
            output: Blocks::new(first.into_raw(), width as usize * 4),
        })
    }

    pub fn push(&mut self, next: &RgbaImage) -> Result<JoinStep> {
        ensure!(
            next.dimensions() == (self.width, self.height as u32),
            "The scrolling area changed its size"
        );
        let (last, now, height) = (&self.last, rows(next), self.height);
        if *last == now {
            return Ok(JoinStep::Unchanged);
        }
        let same = |y: &usize| last[*y] == now[*y];
        let top = (0..height).take_while(same).count();
        let bottom = (0..height).rev().take_while(same).count();
        let mut best = (0, 0);
        for moved in 1..height.saturating_sub(top + bottom) {
            let (mut edges, mut found) = (0, 0);
            for y in top..height - bottom - moved {
                if edge(&now, y) {
                    edges += 1;
                    found += usize::from(now[y] == last[y + moved] && now[y - 1] == last[y + moved - 1]);
                }
            }
            if found >= 3 && found * 2 >= edges && found > best.0 {
                best = (found, moved);
            }
        }
        let (_, moved) = best;
        if moved == 0 {
            let edges = (0..height).filter(|y| edge(&now, *y)).count();
            let kept = (0..height).filter(|y| edge(&now, *y) && same(y)).count();
            // A blinking cursor or an animation without any scrolling.
            return Ok(if kept * 2 >= edges {
                JoinStep::Unchanged
            } else {
                JoinStep::Lost
            });
        }
        let stride = self.width as usize * 4;
        let total = self.output.len + moved * stride;
        let rows_total = u32::try_from(total / stride).context("The scrolling picture is too tall")?;
        if total > MAX_BYTES || crate::validate_image_size(self.width, rows_total).is_err() {
            return Ok(JoinStep::Full);
        }
        // A footer that stays in place moves to the new end instead of repeating.
        self.output.drop_last(bottom * stride);
        self.output
            .add(&next.as_raw()[(height - bottom - moved) * stride..]);
        self.last = now;
        Ok(JoinStep::Added(moved as u32))
    }

    pub fn finish(self) -> Result<RgbaImage> {
        let height = self.output.len / (self.width as usize * 4);
        RgbaImage::from_raw(self.width, height as u32, self.output.into_vec())
            .context("The scrolling picture is incomplete")
    }
}

/// Why a scrolling capture ended; every case except an error keeps the picture so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollEnd {
    Bottom,
    Stopped,
    Lost,
    Limit,
}

#[cfg(any(target_os = "windows", test))]
/// The scrolling area; the screen in the app and a drawn page in tests.
pub(crate) trait ScrollArea {
    /// The picture once scrolling came to rest.
    fn settled(&mut self) -> Result<RgbaImage>;
    fn scroll(&mut self, notches: u32) -> Result<()>;
    /// Another way to scroll, for a window that ignored the last one; `false` when none is left.
    fn try_another_way(&mut self) -> bool {
        false
    }
    /// `true` finishes with the picture so far; an error discards it.
    fn stopped(&mut self) -> Result<bool>;
}

#[cfg(any(target_os = "windows", test))]
const MAX_STEPS: u32 = 400;

#[cfg(any(target_os = "windows", test))]
pub(crate) fn scroll_through(area: &mut impl ScrollArea) -> Result<(RgbaImage, ScrollEnd)> {
    let first = area.settled()?;
    let height = first.height();
    let mut join = ScrollJoin::new(first)?;
    let mut notches = 1;
    let mut added = 0;
    let mut still = 0;
    let mut end = ScrollEnd::Limit;
    for _ in 0..MAX_STEPS {
        if area.stopped()? {
            end = ScrollEnd::Stopped;
            break;
        }
        area.scroll(notches)?;
        let next = area.settled()?;
        match join.push(&next)? {
            JoinStep::Added(moved) => {
                added += 1;
                still = 0;
                // Half a page per step leaves enough in common and stays quick.
                notches = (height / 2 * notches / moved.max(1)).clamp(1, 10);
            }
            JoinStep::Unchanged => {
                still += 1;
                // Pages may load more at the end, so look twice.
                if still == 2 {
                    if added == 0 && area.try_another_way() {
                        still = 0;
                        continue;
                    }
                    end = ScrollEnd::Bottom;
                    break;
                }
            }
            JoinStep::Lost => {
                end = ScrollEnd::Lost;
                break;
            }
            JoinStep::Full => break,
        }
    }
    ensure!(
        added > 0 || end == ScrollEnd::Stopped,
        "This area did not scroll. Choose only the part that moves, without fixed side columns"
    );
    Ok((join.finish()?, end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn page(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_fn(width, height, |x, y| {
            // Lines of text with blank space between them.
            if y % 20 > 11 {
                return Rgba([255, 255, 255, 255]);
            }
            let value = (x / 3 * 17 + y * 991).wrapping_mul(0x85eb_ca6b);
            Rgba([value as u8, (value >> 8) as u8, (value >> 16) as u8, 255])
        })
    }

    struct Fake {
        page: RgbaImage,
        view: u32,
        at: u32,
        notch: u32,
        header: u32,
        footer: u32,
        stop_after: Option<u32>,
        shots: u32,
        /// Ways to scroll that this window ignores.
        deaf_to: u32,
    }

    impl ScrollArea for Fake {
        fn settled(&mut self) -> Result<RgbaImage> {
            self.shots += 1;
            let width = self.page.width();
            let body = self.view - self.header - self.footer;
            Ok(RgbaImage::from_fn(width, self.view, |x, y| {
                if x >= width - 10 {
                    // The scrollbar moves differently from the page.
                    return Rgba([(y + self.at / 7) as u8, 0, 0, 255]);
                }
                if y < self.header {
                    Rgba([9, y as u8, 9, 255])
                } else if y >= self.header + body {
                    Rgba([y as u8, 90, 200, 255])
                } else {
                    *self.page.get_pixel(x, self.at + y - self.header)
                }
            }))
        }
        fn scroll(&mut self, notches: u32) -> Result<()> {
            if self.deaf_to > 0 {
                return Ok(());
            }
            let body = self.view - self.header - self.footer;
            self.at = (self.at + notches * self.notch).min(self.page.height() - body);
            Ok(())
        }
        fn try_another_way(&mut self) -> bool {
            let left = self.deaf_to > 0;
            self.deaf_to = self.deaf_to.saturating_sub(1);
            left
        }
        fn stopped(&mut self) -> Result<bool> {
            Ok(self.stop_after.is_some_and(|limit| self.shots > limit))
        }
    }

    fn fake(header: u32, footer: u32) -> Fake {
        Fake {
            page: page(160, 1400),
            view: 300,
            at: 0,
            notch: 53,
            header,
            footer,
            stop_after: None,
            shots: 0,
            deaf_to: 0,
        }
    }

    fn body(image: &RgbaImage, y: u32, height: u32) -> RgbaImage {
        image::imageops::crop_imm(image, 0, y, 150, height).to_image()
    }

    #[test]
    fn rows_stay_in_order_across_blocks() {
        let mut blocks = Blocks::new((0..12).collect(), 4);
        blocks.block = 8;
        blocks.add(&(12..40).collect::<Vec<_>>());
        blocks.drop_last(16);
        blocks.add(&[90, 91, 92, 93]);
        assert!(blocks.blocks.iter().skip(1).all(|block| block.capacity() <= 8));
        let expected: Vec<u8> = (0..24).chain(90..94).collect();
        assert_eq!(blocks.len, expected.len());
        assert_eq!(blocks.into_vec(), expected);
    }

    #[test]
    fn a_page_is_joined_exactly_with_scrollbar_header_and_footer() {
        for (header, footer) in [(0, 0), (40, 0), (0, 30), (40, 30)] {
            let mut area = fake(header, footer);
            let (image, end) = scroll_through(&mut area).unwrap();
            assert_eq!(end, ScrollEnd::Bottom);
            assert_eq!(image.height(), header + 1400 + footer, "{header} {footer}");
            assert_eq!(body(&image, header, 1400), body(&area.page, 0, 1400));
            if footer > 0 {
                assert_eq!(image.get_pixel(5, header + 1400)[1], 90);
            }
        }
    }

    #[test]
    fn a_window_that_ignores_the_wheel_is_scrolled_another_way() {
        let mut area = fake(0, 0);
        area.deaf_to = 2;
        let (image, end) = scroll_through(&mut area).unwrap();
        assert_eq!((image.height(), end), (1400, ScrollEnd::Bottom));
        assert_eq!(body(&image, 0, 1400), body(&area.page, 0, 1400));
    }

    #[test]
    fn stopping_keeps_the_joined_part_and_a_still_area_is_an_error() {
        let mut area = fake(0, 0);
        area.stop_after = Some(3);
        let (image, end) = scroll_through(&mut area).unwrap();
        assert_eq!(end, ScrollEnd::Stopped);
        assert!(image.height() > 300 && image.height() < 1400);
        assert_eq!(
            body(&image, 0, image.height()),
            body(&area.page, 0, image.height())
        );

        let mut area = fake(0, 0);
        area.notch = 0;
        assert!(scroll_through(&mut area).is_err());
    }

    #[test]
    fn an_animation_is_not_scrolling_and_a_new_page_is_lost() {
        let source = page(120, 400);
        let first = image::imageops::crop_imm(&source, 0, 0, 120, 200).to_image();
        let mut join = ScrollJoin::new(first.clone()).unwrap();
        let mut blink = first.clone();
        for y in 80..95 {
            blink.put_pixel(30, y, Rgba([1, 2, 3, 255]));
        }
        assert_eq!(join.push(&blink).unwrap(), JoinStep::Unchanged);
        let other = RgbaImage::from_fn(120, 200, |x, y| {
            Rgba([(x * y) as u8, (x + 3 * y) as u8, 77, 255])
        });
        assert_eq!(join.push(&other).unwrap(), JoinStep::Lost);
        assert_eq!(join.finish().unwrap(), first);
    }
}
