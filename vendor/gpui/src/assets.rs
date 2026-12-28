use crate::{DevicePixels, Pixels, Result, SharedString, Size, size};
use smallvec::SmallVec;

use image::{Delay, Frame};
use std::{
    borrow::Cow,
    fmt,
    hash::Hash,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
};

/// A source of assets for this app to use.
pub trait AssetSource: 'static + Send + Sync {
    /// Load the given asset from the source path.
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>>;

    /// List the assets at the given path.
    fn list(&self, path: &str) -> Result<Vec<SharedString>>;
}

impl AssetSource for () {
    fn load(&self, _path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(None)
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

/// A unique identifier for the image cache
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ImageId(pub usize);

#[derive(PartialEq, Eq, Hash, Clone, Copy)]
#[expect(missing_docs)]
pub struct RenderImageParams {
    pub image_id: ImageId,
    pub frame_index: usize,
}

/// A cached and processed image, in BGRA format
pub struct RenderImage {
    /// The ID associated with this image
    pub id: ImageId,
    /// The scale factor of this image on render.
    pub(crate) scale_factor: f32,
    data: ImageData,
}

enum ImageData {
    Frames(SmallVec<[Frame; 1]>),
    /// RGBA pixels that belong to someone else as well; converted while they are uploaded.
    Shared(Arc<image::RgbaImage>),
}

impl PartialEq for RenderImage {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for RenderImage {}

impl RenderImage {
    /// Create a new image from the given data.
    pub fn new(data: impl Into<SmallVec<[Frame; 1]>>) -> Self {
        Self::from_data(ImageData::Frames(data.into()))
    }

    /// Shows RGBA pixels without keeping a second copy in BGRA format.
    pub fn from_shared_rgba(pixels: Arc<image::RgbaImage>) -> Self {
        Self::from_data(ImageData::Shared(pixels))
    }

    fn from_data(data: ImageData) -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

        Self {
            id: ImageId(NEXT_ID.fetch_add(1, SeqCst)),
            scale_factor: 1.0,
            data,
        }
    }

    fn frame(&self, frame_index: usize) -> Option<&Frame> {
        match &self.data {
            ImageData::Frames(frames) => frames.get(frame_index),
            ImageData::Shared(_) => None,
        }
    }

    /// The BGRA pixels of a frame. Shared RGBA pixels are converted into a new buffer.
    pub fn bgra_bytes(&self, frame_index: usize) -> Option<Cow<'_, [u8]>> {
        match &self.data {
            ImageData::Frames(frames) => frames
                .get(frame_index)
                .map(|frame| Cow::Borrowed(frame.buffer().as_raw().as_slice())),
            ImageData::Shared(pixels) => (frame_index == 0).then(|| {
                let (rgba, _) = pixels.as_raw().as_chunks::<4>();
                let bgra: Vec<[u8; 4]> = rgba.iter().map(|[r, g, b, a]| [*b, *g, *r, *a]).collect();
                Cow::Owned(bgra.into_flattened())
            }),
        }
    }

    /// The BGRA pixels of a frame without a conversion; `None` for shared RGBA pixels.
    pub fn as_bytes(&self, frame_index: usize) -> Option<&[u8]> {
        self.frame(frame_index)
            .map(|frame| frame.buffer().as_raw().as_slice())
    }

    /// Get the size of this image, in pixels.
    pub fn size(&self, frame_index: usize) -> Size<DevicePixels> {
        let dimensions = match &self.data {
            ImageData::Frames(frames) => frames
                .get(frame_index)
                .map(|frame| frame.buffer().dimensions()),
            ImageData::Shared(pixels) => (frame_index == 0).then(|| pixels.dimensions()),
        };
        dimensions
            .map(|(width, height)| size(width.into(), height.into()))
            .unwrap_or_default()
    }

    /// Get the size of this image, in pixels for display, adjusted for the scale factor.
    pub(crate) fn render_size(&self, frame_index: usize) -> Size<Pixels> {
        self.size(frame_index)
            .map(|v| (v.0 as f32 / self.scale_factor).into())
    }

    /// Get the delay of this frame from the previous
    pub fn delay(&self, frame_index: usize) -> Delay {
        self.frame(frame_index)
            .map(|frame| frame.delay())
            .unwrap_or(Delay::from_numer_denom_ms(100, 1))
    }

    /// Get the number of frames for this image.
    pub fn frame_count(&self) -> usize {
        match &self.data {
            ImageData::Frames(frames) => frames.len(),
            ImageData::Shared(_) => 1,
        }
    }
}

impl fmt::Debug for RenderImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImageData")
            .field("id", &self.id)
            .field("size", &self.size(0))
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smallvec::SmallVec;

    #[test]
    fn shared_rgba_pixels_are_converted_only_for_the_upload() {
        let pixels = Arc::new(image::RgbaImage::from_raw(2, 1, vec![1, 2, 3, 4, 5, 6, 7, 8]).unwrap());
        let image = RenderImage::from_shared_rgba(pixels.clone());
        assert_eq!(Arc::strong_count(&pixels), 2);
        assert_eq!((image.frame_count(), image.as_bytes(0)), (1, None));
        assert_eq!(image.size(0), size(2.into(), 1.into()));
        assert_eq!(image.bgra_bytes(0).unwrap().as_ref(), [3, 2, 1, 4, 7, 6, 5, 8]);
        assert!(image.bgra_bytes(1).is_none());
    }

    #[test]
    fn empty_render_image_does_not_panic() {
        let image = RenderImage::new(SmallVec::new());
        assert_eq!(image.frame_count(), 0);
        assert_eq!(image.size(0), Size::default());
        assert_eq!(image.as_bytes(0), None);
        assert_eq!(image.render_size(0), Size::default());
        assert_eq!(image.delay(0), Delay::from_numer_denom_ms(100, 1));
        let _ = format!("{image:?}");
    }
}
