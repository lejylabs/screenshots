//! Pictures of one screen that stay in graphics memory until they are encoded.
//! Windows hands over a picture only when something changed, so a still screen costs almost nothing.
//! Everything ends with the recording; an area or system this cannot do uses the other recorder.

use crate::{
    recording_camera::Camera,
    recording_pointer::{Mark, Part, Pointer},
    screen_area::ScreenArea,
    screen_recording::{RecordingOptions, VideoFile},
};
use anyhow::{Context, Result, ensure};
use std::{
    mem::ManuallyDrop,
    path::Path,
    time::{Duration, Instant},
};
use windows::{
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem,
            GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::*,
            Dxgi::{Common::*, *},
            Gdi::HMONITOR,
        },
        Media::MediaFoundation::*,
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
    },
    core::{Interface, factory},
};

/// Players expect a picture now and then, also while nothing changes.
const LONGEST_STILL: Duration = Duration::from_millis(250);
/// Pictures the encoder may hold at once.
const MOST_PICTURES: u32 = 6;

struct Display {
    adapter: IDXGIAdapter1,
    monitor: HMONITOR,
    left: i32,
    top: i32,
}

/// The display that shows the whole area.
fn display(area: ScreenArea) -> Result<Display> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for index in 0..16 {
            let Ok(adapter) = factory.EnumAdapters1(index) else {
                break;
            };
            for index in 0..16 {
                let Ok(output) = adapter.EnumOutputs(index) else {
                    break;
                };
                let desc = output.GetDesc()?;
                let bounds = desc.DesktopCoordinates;
                if area.x < bounds.left
                    || area.y < bounds.top
                    || i64::from(area.x) + i64::from(area.width) > i64::from(bounds.right)
                    || i64::from(area.y) + i64::from(area.height) > i64::from(bounds.bottom)
                {
                    continue;
                }
                let color = output.cast::<IDXGIOutput6>()?.GetDesc1()?.ColorSpace;
                ensure!(
                    color == DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
                    "HDR displays need the colors of the desktop"
                );
                return Ok(Display {
                    adapter,
                    monitor: desc.Monitor,
                    left: bounds.left,
                    top: bounds.top,
                });
            }
        }
    }
    anyhow::bail!("The area is not on one display")
}

/// Ends the capture before the device goes away.
struct Session {
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

struct Frame(Direct3D11CaptureFrame);

impl Drop for Frame {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}

/// Converts the picture into the colors of the encoder on the graphics card.
struct Converter {
    device: ID3D11VideoDevice,
    context: ID3D11VideoContext,
    kinds: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    input: ID3D11VideoProcessorInputView,
}

impl Converter {
    fn new(
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        picture: &ID3D11Texture2D,
        (width, height): (u32, u32),
        rate: u32,
    ) -> Result<Self> {
        unsafe {
            let device: ID3D11VideoDevice = device.cast()?;
            let context: ID3D11VideoContext = context.cast()?;
            let rate = DXGI_RATIONAL { Numerator: rate, Denominator: 1 };
            let kinds = device.CreateVideoProcessorEnumerator(&D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: rate,
                InputWidth: width,
                InputHeight: height,
                OutputFrameRate: rate,
                OutputWidth: width,
                OutputHeight: height,
                Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
            })?;
            let supports = |format, use_as: i32| -> Result<bool> {
                Ok(kinds.CheckVideoProcessorFormat(format)? & use_as as u32 != 0)
            };
            ensure!(
                supports(
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_INPUT.0
                )? && supports(
                    DXGI_FORMAT_NV12,
                    D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT.0
                )?,
                "The graphics card cannot convert these colors"
            );
            let processor = device.CreateVideoProcessor(&kinds, 0)?;
            context.VideoProcessorSetStreamFrameFormat(
                &processor,
                0,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            );
            // No sharpening or other changes by the driver.
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            // Full range RGB becomes BT.709 with the usual range, as the file says.
            context.VideoProcessorSetStreamColorSpace(
                &processor,
                0,
                &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 },
            );
            context.VideoProcessorSetOutputColorSpace(
                &processor,
                &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 1 << 2 | 1 << 4 },
            );
            let mut input = None;
            device.CreateVideoProcessorInputView(
                picture,
                &kinds,
                &D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                },
                Some(&mut input),
            )?;
            Ok(Self {
                input: input.context("The graphics card cannot read the picture")?,
                device,
                context,
                kinds,
                processor,
            })
        }
    }

    fn convert(&self, sample: &IMFSample) -> Result<()> {
        unsafe {
            let buffer = sample.GetBufferByIndex(0)?;
            let surface: IMFDXGIBuffer = buffer.cast()?;
            let mut target = std::ptr::null_mut();
            surface.GetResource(&ID3D11Texture2D::IID, &mut target)?;
            // GetResource returned one reference, which belongs to this value now.
            let target = ID3D11Texture2D::from_raw(target);
            let mut kind = D3D11_TEXTURE2D_DESC::default();
            target.GetDesc(&mut kind);
            let mut view = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC::default();
            if kind.ArraySize > 1 {
                view.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2DARRAY;
                view.Anonymous.Texture2DArray = D3D11_TEX2D_ARRAY_VPOV {
                    MipSlice: 0,
                    FirstArraySlice: surface.GetSubresourceIndex()?,
                    ArraySize: 1,
                };
            } else {
                view.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2D;
            }
            let mut output = None;
            self.device
                .CreateVideoProcessorOutputView(&target, &self.kinds, &view, Some(&mut output))?;
            let output = output.context("The graphics card cannot write the picture")?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(Some(self.input.clone())),
                ..Default::default()
            };
            let done = self.context.VideoProcessorBlt(
                &self.processor,
                &output,
                0,
                std::slice::from_ref(&stream),
            );
            ManuallyDrop::drop(&mut stream.pInputSurface);
            done?;
            let filled = buffer.GetMaxLength()?;
            Ok(buffer.SetCurrentLength(filled)?)
        }
    }
}

/// A video whose pictures never leave graphics memory.
struct GraphicsVideo {
    context: ID3D11DeviceContext,
    /// What the video shows at the moment.
    picture: ID3D11Texture2D,
    converter: Converter,
    samples: IMFVideoSampleAllocatorEx,
    changed: bool,
    pushed: Option<Duration>,
    step: Duration,
    file: VideoFile,
}

impl GraphicsVideo {
    fn create(
        adapter: &IDXGIAdapter1,
        path: &Path,
        (width, height): (u32, u32),
        options: &RecordingOptions,
    ) -> Result<(ID3D11Device, Self)> {
        let rate = options.frames_per_second();
        unsafe {
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(
                adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device = device.context("The graphics card is not available")?;
            let context = context.context("The graphics card is not available")?;
            // The encoder uses the same device from its own threads.
            let _ = context.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);

            let mut picture = None;
            device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: width,
                    Height: height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut picture),
            )?;
            let picture = picture.context("Not enough graphics memory for the picture")?;
            let converter = Converter::new(&device, &context, &picture, (width, height), rate)?;
            let with_sound = options.computer_sound || options.microphone;
            let (file, samples) =
                VideoFile::on_device(path, width, height, rate, with_sound, |kind| {
                    let (mut token, mut manager) = (0, None);
                    MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
                    let manager = manager.context("The graphics card cannot be shared")?;
                    manager.ResetDevice(&device, token)?;
                    let mut samples = std::ptr::null_mut();
                    MFCreateVideoSampleAllocatorEx(&IMFVideoSampleAllocatorEx::IID, &mut samples)?;
                    let samples = IMFVideoSampleAllocatorEx::from_raw(samples);
                    samples.SetDirectXManager(&manager)?;
                    let mut attributes = None;
                    MFCreateAttributes(&mut attributes, 1)?;
                    let attributes = attributes.context("Windows cannot prepare the video")?;
                    attributes.SetUINT32(
                        &MF_SA_D3D11_BINDFLAGS,
                        (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_VIDEO_ENCODER.0) as u32,
                    )?;
                    samples.InitializeSampleAllocatorEx(2, MOST_PICTURES, &attributes, kind)?;
                    Ok((manager, samples))
                })?;
            Ok((
                device,
                Self {
                    context,
                    picture,
                    converter,
                    samples,
                    changed: false,
                    pushed: None,
                    step: Duration::from_secs(1) / rate,
                    file,
                },
            ))
        }
    }

    /// Replaces a part of the picture with blue, green, red and an unused byte per pixel.
    fn draw(&mut self, (left, top): (usize, usize), width: usize, pixels: &[u8]) {
        let target = D3D11_BOX {
            left: left as u32,
            top: top as u32,
            front: 0,
            right: (left + width) as u32,
            bottom: (top + pixels.len() / (width * 4)) as u32,
            back: 1,
        };
        // SAFETY: every row of the target is in `pixels`; callers stay inside the picture.
        unsafe {
            self.context.UpdateSubresource(
                &self.picture,
                0,
                Some(&target),
                pixels.as_ptr().cast(),
                width as u32 * 4,
                0,
            );
        }
        self.changed = true;
    }

    /// Writes a picture only when that shows something new.
    fn step(&mut self, at: Duration) -> Result<()> {
        if self.changed || self.pushed.is_none_or(|pushed| at >= pushed + LONGEST_STILL) {
            self.push(at)?;
        }
        Ok(())
    }

    fn push(&mut self, at: Duration) -> Result<()> {
        let waiting = Instant::now();
        let sample = loop {
            match unsafe { self.samples.AllocateSample() } {
                Ok(sample) => break sample,
                // The encoder still works on all of them.
                Err(error)
                    if error.code() == MF_E_SAMPLEALLOCATOR_EMPTY
                        && waiting.elapsed() < Duration::from_secs(5) =>
                {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(error) => return Err(error).context("The video could not be written"),
            }
        };
        self.converter.convert(&sample)?;
        self.file.push_sample(&sample, at)?;
        self.changed = false;
        self.pushed = Some(at);
        Ok(())
    }

    /// The last picture stays visible until the end.
    fn finish(mut self, length: Duration) -> Result<()> {
        let last = length.saturating_sub(self.step);
        if self.pushed.is_some_and(|pushed| last > pushed) {
            self.push(last)?;
        }
        self.file.finish()
    }
}

fn texture(
    device: &ID3D11Device,
    (width, height): (u32, u32),
    usage: D3D11_USAGE,
    access: u32,
) -> Result<ID3D11Texture2D> {
    let mut texture = None;
    // SAFETY: a complete description without initial pixels.
    unsafe {
        device.CreateTexture2D(
            &D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: usage,
                CPUAccessFlags: access,
                ..Default::default()
            },
            None,
            Some(&mut texture),
        )?;
    }
    texture.context("Not enough graphics memory for the mouse pointer")
}

/// The mark around the mouse pointer. It moves without a new picture of the display, so the
/// display is kept without it.
struct Highlight {
    pointer: Pointer,
    clean: ID3D11Texture2D,
    /// Only the part around the pointer comes back from the graphics card.
    small: ID3D11Texture2D,
    pixels: Vec<u8>,
    shown: Option<Mark>,
}

impl Highlight {
    fn new(device: &ID3D11Device, size: (u32, u32)) -> Result<Self> {
        let pointer = Pointer::new();
        let side = pointer.side();
        Ok(Self {
            clean: texture(device, size, D3D11_USAGE_DEFAULT, 0)?,
            small: texture(
                device,
                (side, side),
                D3D11_USAGE_STAGING,
                D3D11_CPU_ACCESS_READ.0 as u32,
            )?,
            pointer,
            pixels: Vec::new(),
            shown: None,
        })
    }

    fn restore(&self, video: &GraphicsVideo, part: Part) {
        // SAFETY: both textures have the same size, and the part is inside.
        unsafe {
            video.context.CopySubresourceRegion(
                &video.picture,
                0,
                part.left as u32,
                part.top as u32,
                0,
                &self.clean,
                0,
                Some(&part_box(part)),
            );
        }
    }

    /// Runs once per step. `fresh`: the display changed.
    fn step(&mut self, video: &mut GraphicsVideo, area: ScreenArea, fresh: bool) -> Result<()> {
        let mark = self.pointer.look(area);
        self.show(video, (area.width as usize, area.height as usize), mark, fresh)
    }

    fn show(
        &mut self,
        video: &mut GraphicsVideo,
        size: (usize, usize),
        mark: Option<Mark>,
        fresh: bool,
    ) -> Result<()> {
        if !fresh && mark == self.shown {
            return Ok(());
        }
        if fresh {
            self.restore(video, Part { left: 0, top: 0, width: size.0, height: size.1 });
        } else if let Some(part) = self.shown.and_then(|mark| mark.part(size)) {
            self.restore(video, part);
        }
        video.changed = true;
        self.shown = mark;
        let Some((mark, part)) = mark.and_then(|mark| Some((mark, mark.part(size)?))) else {
            return Ok(());
        };
        let row = part.width * 4;
        // SAFETY: the part fits into the small texture, and each row read lies in the mapping.
        unsafe {
            let context = &video.context;
            let source = part_box(part);
            context.CopySubresourceRegion(&self.small, 0, 0, 0, 0, &self.clean, 0, Some(&source));
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(&self.small, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            self.pixels.clear();
            for y in 0..part.height {
                let start = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
                self.pixels.extend_from_slice(std::slice::from_raw_parts(start, row));
            }
            context.Unmap(&self.small, 0);
        }
        mark.paint(&mut self.pixels, part.width, (part.left, part.top));
        video.draw((part.left, part.top), part.width, &self.pixels);
        Ok(())
    }
}

fn part_box(part: Part) -> D3D11_BOX {
    D3D11_BOX {
        left: part.left as u32,
        top: part.top as u32,
        front: 0,
        right: (part.left + part.width) as u32,
        bottom: (part.top + part.height) as u32,
        back: 1,
    }
}

pub(crate) struct ScreenVideo {
    // First, so that no new pictures arrive while the rest is closed.
    screen: Session,
    source: D3D11_BOX,
    area: ScreenArea,
    highlight: Option<Highlight>,
    /// The display changed since the last step.
    fresh: bool,
    video: GraphicsVideo,
}

impl ScreenVideo {
    /// Waits for the first picture; `ended` stops waiting.
    pub(crate) fn open(
        path: &Path,
        area: ScreenArea,
        options: &RecordingOptions,
        ended: &dyn Fn() -> bool,
    ) -> Result<Self> {
        ensure!(
            GraphicsCaptureSession::IsSupported()?,
            "Windows cannot record displays this way"
        );
        let display = display(area)?;
        let (width, height) = (area.width, area.height);
        let (device, video) =
            GraphicsVideo::create(&display.adapter, path, (width, height), options)?;
        let dxgi: IDXGIDevice = device.cast()?;
        let direct: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item = unsafe { interop.CreateForMonitor::<GraphicsCaptureItem>(display.monitor)? };
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &direct,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            item.Size()?,
        )?;
        let session = match pool.CreateCaptureSession(&item) {
            Ok(session) => session,
            Err(error) => {
                let _ = pool.Close();
                return Err(error.into());
            }
        };
        let screen = Session { session, pool };
        screen.session.SetIsCursorCaptureEnabled(options.pointer)?;
        // Older systems draw a yellow line around the whole display. They keep the old way.
        screen
            .session
            .SetIsBorderRequired(false)
            .context("Windows would draw a border around the display")?;
        screen.session.StartCapture()?;
        let (left, top) = ((area.x - display.left) as u32, (area.y - display.top) as u32);
        let highlight = options
            .marks_pointer()
            .then(|| Highlight::new(&device, (width, height)))
            .transpose()?;
        let mut opened = Self {
            screen,
            area,
            highlight,
            fresh: false,
            source: D3D11_BOX {
                left,
                top,
                front: 0,
                right: left + width,
                bottom: top + height,
                back: 1,
            },
            video,
        };
        let started = Instant::now();
        while !opened.look()? && !ended() {
            ensure!(started.elapsed() < Duration::from_secs(3), "The display sent no picture");
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(opened)
    }

    /// Takes over the newest picture of the display, if there is a new one.
    fn look(&mut self) -> Result<bool> {
        let mut newest = None;
        // The pool holds two; an older one is given back at once.
        for _ in 0..2 {
            match self.screen.pool.TryGetNextFrame() {
                Ok(frame) => newest = Some(Frame(frame)),
                Err(_) => break,
            }
        }
        let Some(frame) = newest else {
            return Ok(false);
        };
        let size = frame.0.ContentSize()?;
        // Another resolution: the last picture stays instead of a wrong part of the display.
        if (size.Width as u32) < self.source.right || (size.Height as u32) < self.source.bottom {
            return Ok(false);
        }
        unsafe {
            let access: IDirect3DDxgiInterfaceAccess = frame.0.Surface()?.cast()?;
            let texture: ID3D11Texture2D = access.GetInterface()?;
            let source = Some(&raw const self.source);
            let video = &self.video;
            let target = self.highlight.as_ref().map_or(&video.picture, |marked| &marked.clean);
            video.context.CopySubresourceRegion(target, 0, 0, 0, 0, &texture, 0, source);
        }
        self.video.changed = true;
        self.fresh = true;
        Ok(true)
    }

    /// Called once per step of the recording.
    pub(crate) fn step(&mut self, at: Duration, camera: Option<&Camera>) -> Result<()> {
        self.look()?;
        // The first pictures came while the recording was opened.
        let fresh = std::mem::take(&mut self.fresh);
        if let Some(highlight) = &mut self.highlight {
            highlight.step(&mut self.video, self.area, fresh)?;
        }
        if let Some(camera) = camera {
            let area = (
                (self.source.right - self.source.left) as usize,
                (self.source.bottom - self.source.top) as usize,
            );
            camera.place(area, |left, top, width, pixels| {
                self.video.draw((left, top), width, pixels);
            });
        }
        self.video.step(at)
    }

    pub(crate) fn push_sound(&mut self, sound: (Vec<i16>, u64)) -> Result<()> {
        self.video.file.push_sound(sound)
    }

    pub(crate) fn finish(self, length: Duration) -> Result<()> {
        let Self { screen, video, .. } = self;
        drop(screen);
        video.finish(length)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        RecordingFormat,
        recording_edit::video_picture,
        screen_recording::{Media, Staging},
    };

    fn adapter() -> Result<IDXGIAdapter1> {
        Ok(unsafe { CreateDXGIFactory1::<IDXGIFactory1>()?.EnumAdapters1(0)? })
    }

    /// Red above, blue below.
    fn picture(width: usize, height: usize) -> Vec<u8> {
        (0..width * height)
            .flat_map(|at| if at / width < height / 2 { [0, 0, 255, 0] } else { [255, 0, 0, 0] })
            .collect()
    }

    /// Uses the graphics card, but no display and no window.
    #[test]
    fn pictures_on_the_graphics_card_keep_colors_place_and_time() -> Result<()> {
        let path = std::env::temp_dir().join(format!("recording-{}.mp4", uuid::Uuid::new_v4()));
        let _staging = Staging(path.clone());
        let options = RecordingOptions::new(RecordingFormat::Video);
        let _media = Media::start()?;
        let opened = adapter().and_then(|adapter| {
            GraphicsVideo::create(&adapter, &path, (640, 400), &options)
        });
        let (_device, mut video) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                // Such computers use the other recorder.
                eprintln!("skipped, no usable graphics card: {error:#}");
                return Ok(());
            }
        };
        video.draw((0, 0), 640, &picture(640, 400));
        for frame in 0..60u64 {
            video.step(Duration::from_millis(frame * 33))?;
        }
        assert!(video.pushed.is_some_and(|at| at < Duration::from_millis(1950)), "still pictures");
        video.finish(Duration::from_secs(2))?;
        let (shot, length) = video_picture(&path, (640, 400), Duration::ZERO)?;
        let at = |y: u32| shot.get_pixel(320, y).0;
        assert!(at(40)[0] > 200 && at(40)[2] < 60, "top {:?}", at(40));
        assert!(at(360)[2] > 200 && at(360)[0] < 60, "bottom {:?}", at(360));
        assert!(length.as_millis().abs_diff(2000) < 80, "{length:?}");
        Ok(())
    }

    /// Uses the graphics card, but no display, no window and not the real mouse.
    #[test]
    fn a_mark_moves_without_leaving_traces() -> Result<()> {
        let path = std::env::temp_dir().join(format!("recording-{}.mp4", uuid::Uuid::new_v4()));
        let _staging = Staging(path.clone());
        let options = RecordingOptions::new(RecordingFormat::Video);
        let _media = Media::start()?;
        let size = (640, 400);
        let opened =
            adapter().and_then(|adapter| GraphicsVideo::create(&adapter, &path, size, &options));
        let (device, mut video) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                eprintln!("skipped, no usable graphics card: {error:#}");
                return Ok(());
            }
        };
        let mut highlight = Highlight::new(&device, size)?;
        let gray = vec![120u8; 640 * 400 * 4];
        // SAFETY: the pixels fill the whole texture.
        unsafe {
            let source = gray.as_ptr().cast();
            video.context.UpdateSubresource(&highlight.clean, 0, None, source, 640 * 4, 0);
        }
        let (first, second) = (Mark::at(100, 100), Mark::at(500, 300));
        highlight.show(&mut video, (640, 400), Some(first), true)?;
        video.step(Duration::ZERO)?;
        highlight.show(&mut video, (640, 400), Some(second), false)?;
        assert!(video.changed);
        for frame in 1..30u64 {
            video.step(Duration::from_millis(frame * 33))?;
            highlight.show(&mut video, (640, 400), Some(second), false)?;
            assert!(!video.changed, "a resting pointer costs no picture");
        }
        video.finish(Duration::from_secs(1))?;
        let (shot, _) = video_picture(&path, (640, 400), Duration::from_millis(700))?;
        let yellow = |x, y| {
            let [red, _, blue, _] = shot.get_pixel(x, y).0;
            red > blue.saturating_add(30)
        };
        assert!(yellow(500, 300) && !yellow(100, 100) && !yellow(300, 200));
        Ok(())
    }

    /// `cargo test --profile release-fast -p app-core --lib measure_encoding -- --ignored
    /// --nocapture --test-threads 1`, with SHOTLET_ENCODER=processor for the other recorder.
    #[test]
    #[ignore = "a measurement of ten seconds, without a display or a window"]
    fn measure_encoding() -> Result<()> {
        use windows_sys::Win32::System::{
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
            Threading::{GetCurrentProcess, GetProcessTimes},
        };
        let used = || unsafe {
            let mut times = [std::mem::zeroed(); 4];
            let [created, ended, kernel, user] = &mut times;
            GetProcessTimes(GetCurrentProcess(), created, ended, kernel, user);
            let time = |time: &windows_sys::Win32::Foundation::FILETIME| {
                u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
            };
            let mut memory: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
            let size = std::mem::size_of_val(&memory) as u32;
            GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut memory).cast(), size);
            (Duration::from_nanos((time(kernel) + time(user)) * 100), memory.PrivateUsage >> 20)
        };
        let (width, height) = (2560, 1440);
        let processor = std::env::var("SHOTLET_ENCODER").is_ok_and(|name| name == "processor");
        let mut options = RecordingOptions::new(RecordingFormat::Video);
        options.smooth = std::env::var_os("SHOTLET_SMOOTH").is_some();
        let rate = options.frames_per_second();
        let path = std::env::temp_dir().join(format!("recording-{}.mp4", uuid::Uuid::new_v4()));
        let _staging = Staging(path.clone());
        let mut pixels = picture(width, height);
        let _media = Media::start()?;
        let (before, memory) = used();
        let size = (width as u32, height as u32);
        let mut other = None;
        let mut video = None;
        if processor {
            other = Some(VideoFile::new(&path, size.0, size.1, rate, false)?);
        } else {
            video = Some(GraphicsVideo::create(&adapter()?, &path, size, &options)?.1);
        }
        let started = Instant::now();
        let (mut most, mut frames) = (0usize, 0);
        while started.elapsed() < Duration::from_secs(10) {
            // A moving band; only that part is copied, as the display pictures are on the card.
            let row = (frames as usize * 8) % (height - 64);
            pixels[row * width * 4..(row + 64) * width * 4].fill(frames as u8);
            let at = started.elapsed();
            if let Some(video) = &mut other {
                video.push(&pixels, at)?;
            } else if let Some(video) = &mut video {
                video.draw((0, row), width, &pixels[row * width * 4..(row + 64) * width * 4]);
                if frames == 0 {
                    video.draw((0, 0), width, &pixels);
                }
                video.step(at)?;
            }
            frames += 1;
            most = most.max(used().1);
            let next = Duration::from_secs(1) * frames / rate;
            std::thread::sleep(next.saturating_sub(started.elapsed()));
        }
        let length = started.elapsed();
        let time = used().0 - before;
        match (other, video) {
            (Some(video), _) => video.finish()?,
            (_, Some(video)) => video.finish(length)?,
            _ => {}
        }
        std::thread::sleep(Duration::from_secs(1));
        println!(
            "processor={processor} rate={rate} frames={frames} cpu={:.1}% peak=+{} MiB after=+{} MiB file={} KiB",
            time.as_secs_f64() / length.as_secs_f64() * 100.,
            most.saturating_sub(memory),
            used().1.saturating_sub(memory),
            path.metadata()?.len() / 1024
        );
        Ok(())
    }
}
