//! Draws the pictures that come over the cable: the decoder of Windows, on the graphics card where it can, into a square
//! window beyond the screen. It has the name that the receiver gives its own, so whatever takes the picture from there
//! takes it from here as well.

use std::mem::ManuallyDrop;
use windows::core::{w, Interface, Result, GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_ERASEBKGND {
        return LRESULT(1);
    }
    // SAFETY: handed on as it came.
    unsafe { DefWindowProcW(h, m, w, l) }
}
struct FrameSlot(HANDLE);
impl FrameSlot {
    fn wait(slot: Option<&Self>) {
        if let Some(slot) = slot {
            // SAFETY: only wait before painting. A decoder with no output must never consume a slot.
            unsafe {
                let _ = windows::Win32::System::Threading::WaitForSingleObject(slot.0, 16);
            }
        }
    }
}
impl Drop for FrameSlot {
    fn drop(&mut self) {
        // SAFETY: DXGI transfers this handle to the caller.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: made by this thread.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

pub struct Screen {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    video: ID3D11VideoDevice,
    paint: ID3D11VideoContext1,
    chain: IDXGISwapChain1,
    ready: Option<FrameSlot>,
    pending: Option<IMFSample>,
    batch_end: bool,
    manager: IMFDXGIDeviceManager,
    decoder: Option<Decoder>,
    software: Option<super::software::Software>,
    window: Window,
    side: u32,
    _media: Media,
}
// Released after the last Media Foundation object, including on early returns.
struct Media;
impl Drop for Media {
    fn drop(&mut self) {
        // SAFETY: one guard per successful startup.
        unsafe {
            let _ = MFShutdown();
        }
    }
}
struct Decoder {
    mft: IMFTransform,
    /// What turns its pictures into those of the window, for pictures of this size.
    turn: Option<(ID3D11VideoProcessorEnumerator, ID3D11VideoProcessor, (u32, u32))>,
    full: bool,
    #[cfg(test)]
    sets: Vec<u8>,
    #[cfg(test)]
    hevc: bool,
    #[cfg(test)]
    first: bool,
}

#[cfg(test)]
/// Every part begins with three signs for the decoder; the phone gives each its length instead.
pub fn marked(data: &[u8], out: &mut Vec<u8>) {
    let mut at = 0;
    while let Some(len) = data.get(at..at + 4) {
        let len = u32::from_be_bytes([len[0], len[1], len[2], len[3]]) as usize;
        let Some(one) = data.get(at + 4..at + 4 + len) else { return };
        out.extend([0, 0, 0, 1]);
        out.extend(one);
        at += 4 + len;
    }
}
#[cfg(test)]
/// Whether a picture stands for itself. A decoder has to begin with one.
fn is_whole(data: &[u8], hevc: bool) -> bool {
    let mut at = 0;
    while let Some(b) = data.get(at..at + 5) {
        let kind = if hevc { (b[4] >> 1) & 0x3F } else { b[4] & 0x1F };
        if if hevc { (16..=21).contains(&kind) } else { kind == 5 } {
            return true;
        }
        at += 4 + u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
    }
    false
}
/// The largest that fits in the square, in the middle of it.
fn within(side: u32, (w, h): (u32, u32)) -> RECT {
    let by = f64::from(side) / f64::from(w.max(h).max(1));
    let (w, h) = ((f64::from(w) * by).round() as i32, (f64::from(h) * by).round() as i32);
    let (x, y) = ((side as i32 - w) / 2, (side as i32 - h) / 2);
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

impl Decoder {
    fn new(hevc: bool, sets: &[Vec<u8>], size: (u32, u32), manager: &IMFDXGIDeviceManager) -> Result<Self> {
        let kind = if hevc { MFVideoFormat_HEVC } else { MFVideoFormat_H264 };
        // SAFETY: the system gives a list that is given back here; every interface is counted.
        unsafe {
            let want = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: kind };
            let (mut list, mut n) = (std::ptr::null_mut(), 0);
            let how = MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER;
            MFTEnumEx(MFT_CATEGORY_VIDEO_DECODER, how, Some(&want), None, &mut list, &mut n)?;
            let all: Vec<_> = (0..n as usize).filter_map(|i| (*list.add(i)).take()).collect();
            CoTaskMemFree(Some(list.cast()));
            let found = all.first().ok_or_else(|| windows::core::Error::from(MF_E_TOPO_CODEC_NOT_FOUND))?;
            let mft: IMFTransform = found.ActivateObject()?;
            if let Ok(a) = mft.GetAttributes() {
                // Each picture as soon as it can be.
                let _ = a.SetUINT32(&MF_LOW_LATENCY, 1);
                let _ = a.SetUINT32(&CODECAPI_AVLowLatencyMode, 1);
            }
            mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)?;
            let input = MFCreateMediaType()?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            input.SetGUID(&MF_MT_SUBTYPE, &kind)?;
            input.SetUINT64(&MF_MT_FRAME_SIZE, u64::from(size.0) << 32 | u64::from(size.1))?;
            mft.SetInputType(0, &input, 0)?;
            let mut all = Vec::new();
            for s in sets {
                all.extend([0, 0, 0, 1]);
                all.extend(s);
            }
            let mut d = Self {
                mft,
                turn: None,
                full: false,
                #[cfg(test)]
                sets: all,
                #[cfg(test)]
                hevc,
                #[cfg(test)]
                first: true,
            };
            d.choose()?;
            d.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            d.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(d)
        }
    }
    /// The form in which the graphics card holds pictures.
    fn choose(&mut self) -> Result<()> {
        // SAFETY: only interfaces that are counted.
        unsafe {
            for i in 0.. {
                let t = self.mft.GetOutputAvailableType(0, i)?;
                let form: GUID = t.GetGUID(&MF_MT_SUBTYPE)?;
                if form == MFVideoFormat_NV12 || form == MFVideoFormat_P010 {
                    self.full =
                        t.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).is_ok_and(|r| r == MFNominalRange_0_255.0 as u32);
                    self.turn = None;
                    return self.mft.SetOutputType(0, &t, 0);
                }
            }
        }
        Ok(())
    }
}

fn graphics() -> Result<(ID3D11Device, ID3D11DeviceContext, IMFDXGIDeviceManager)> {
    // SAFETY: every output lives for the call. The manager keeps a reference to the device.
    unsafe {
        let (mut device, mut context) = (None, None);
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let (device, context) = (device.ok_or(E_FAIL)?, context.ok_or(E_FAIL)?);
        // The decoder uses it from threads of its own.
        let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        let (mut token, mut manager) = (0, None);
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager: IMFDXGIDeviceManager = manager.ok_or(E_FAIL)?;
        manager.ResetDevice(&device, token)?;
        Ok((device, context, manager))
    }
}

/// Check the same transform and graphics path that will receive the first picture.
pub fn video_status() -> &'static str {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    // SAFETY: this worker owns the apartment and drops the decoder before leaving it.
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return "unknown";
        }
        let (width, height) = super::kind::now().pixels;
        let result = (|| -> Result<()> {
            MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
            let _media = Media;
            let (_device, _context, manager) = graphics()?;
            Decoder::new(true, &[], (width as u32, height as u32), &manager).map(drop)
        })();
        let status = match result {
            Ok(()) => "ready",
            Err(e) if e.code() == MF_E_TOPO_CODEC_NOT_FOUND => {
                if super::software::Software::open().is_some() {
                    "ready"
                } else {
                    "missing"
                }
            }
            Err(_) => "failed",
        };
        CoUninitialize();
        status
    }
}

struct Playback(Option<HANDLE>);
impl Playback {
    fn enter() -> Self {
        // SAFETY: synchronous decoder work on the current thread only.
        Self(unsafe {
            windows::Win32::System::Threading::AvSetMmThreadCharacteristicsA(windows::core::s!("Playback"), &mut 0).ok()
        })
    }
}
impl Drop for Playback {
    fn drop(&mut self) {
        if let Some(handle) = self.0 {
            // SAFETY: paired with enter on this thread even on decoder error.
            unsafe {
                let _ = windows::Win32::System::Threading::AvRevertMmThreadCharacteristics(handle);
            }
        }
    }
}
impl Screen {
    /// Its thread has to look after its messages from time to time: `breathe`.
    pub fn new(side: u32) -> Result<Self> {
        // SAFETY: windows and devices of this thread; every structure lives for its call.
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
            let media = Media;
            let module = GetModuleHandleW(None)?;
            let name = w!("ChakPhoneCable");
            let c = WNDCLASSW {
                lpfnWndProc: Some(plain),
                hInstance: module.into(),
                lpszClassName: name,
                ..Default::default()
            };
            RegisterClassW(&c);
            let title = HSTRING::from(super::receiver::TITLE);
            let far = -(side as i32) - 6000;
            let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let title = PCWSTR(title.as_ptr());
            let window = Window(CreateWindowExW(
                ex,
                name,
                title,
                WS_POPUP,
                far,
                0,
                side as i32,
                side as i32,
                None,
                None,
                None,
                None,
            )?);
            let (device, context, manager) = graphics()?;
            let factory: IDXGIFactory2 = device.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
            let mut form = DXGI_SWAP_CHAIN_DESC1 {
                Width: side,
                Height: side,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                ..Default::default()
            };
            form.Flags = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32;
            let chain = factory.CreateSwapChainForHwnd(&device, window.0, &form, None, None).or_else(|_| {
                form.Flags = 0;
                factory.CreateSwapChainForHwnd(&device, window.0, &form, None, None)
            })?;
            let ready = if form.Flags != 0 {
                chain.cast::<IDXGISwapChain2>().ok().and_then(|c| {
                    c.SetMaximumFrameLatency(1).ok()?;
                    let h = c.GetFrameLatencyWaitableObject();
                    (!h.is_invalid()).then_some(h).map(FrameSlot)
                })
            } else {
                None
            };
            if ready.is_none() {
                if let Ok(d) = device.cast::<IDXGIDevice1>() {
                    let _ = d.SetMaximumFrameLatency(1);
                }
            }
            let (video, paint) = (device.cast()?, context.cast()?);
            Ok(Self {
                device,
                context,
                video,
                paint,
                chain,
                ready,
                pending: None,
                batch_end: true,
                manager,
                decoder: None,
                software: None,
                window,
                side,
                _media: media,
            })
        }
    }
    #[cfg(test)]
    pub fn format(&mut self, hevc: bool, sets: &[Vec<u8>], size: (u32, u32)) -> Result<()> {
        self.software = None;
        self.decoder = None;
        self.decoder = Some(Decoder::new(hevc, sets, size, &self.manager)?);
        Ok(())
    }
    /// One that has its marks and everything it needs in it already, as HEVC.
    pub fn bare(&mut self, data: &[u8], at: f64, display: bool) -> Result<u32> {
        let _priority = display.then(Playback::enter);
        self.batch_end = display;
        if self.decoder.is_none() && self.software.is_none() {
            let (w, h) = super::kind::now().pixels;
            // The decoder finds out by itself how large it really is.
            match Decoder::new(true, &[], (w as u32, h as u32), &self.manager) {
                Ok(d) => self.decoder = Some(d),
                Err(e) if e.code() == MF_E_TOPO_CODEC_NOT_FOUND => {
                    self.software = Some(super::software::Software::open().ok_or(e)?);
                }
                Err(e) => return Err(e),
            }
        }
        if let Some(sw) = &mut self.software {
            let Some(pixels) = sw.frame(data, self.side, display)? else { return Ok(0) };
            FrameSlot::wait(self.ready.as_ref());
            // SAFETY: complete square BGRA surface, retained until the upload returns.
            unsafe {
                let page: ID3D11Texture2D = self.chain.GetBuffer(0)?;
                self.context.UpdateSubresource(&page, 0, None, pixels.as_ptr().cast(), self.side * 4, 0);
                self.chain.Present(0, DXGI_PRESENT(0)).ok()?;
                if !IsWindowVisible(self.window.0).as_bool() {
                    let _ = ShowWindow(self.window.0, SW_SHOWNOACTIVATE);
                }
            }
            return Ok(1);
        }
        self.put(data, at)
    }
    /// Takes one and draws what is ready. Says how many were.
    #[cfg(test)]
    pub fn picture(&mut self, data: &[u8], at: f64) -> Result<u32> {
        let Some(d) = self.decoder.as_mut() else { return Ok(0) };
        let whole = is_whole(data, d.hevc);
        if d.first && !whole {
            return Ok(0);
        }
        d.first = false;
        let mut b = if whole { d.sets.clone() } else { Vec::new() };
        marked(data, &mut b);
        self.put(&b, at)
    }
    fn put(&mut self, b: &[u8], at: f64) -> Result<u32> {
        let Some(d) = self.decoder.as_mut() else { return Ok(0) };
        // SAFETY: the memory is as large as was asked for, and is let go before it is used.
        let sample = unsafe {
            let memory = MFCreateMemoryBuffer(b.len() as u32)?;
            let mut to = std::ptr::null_mut();
            memory.Lock(&mut to, None, None)?;
            std::ptr::copy_nonoverlapping(b.as_ptr(), to, b.len());
            memory.Unlock()?;
            memory.SetCurrentLength(b.len() as u32)?;
            let s = MFCreateSample()?;
            s.AddBuffer(&memory)?;
            s.SetSampleTime((at * 1e7) as i64)?;
            s
        };
        ol_near::latency::submit((at * 1e7) as i64);
        let mut shown = 0;
        // SAFETY: a sample of ours.
        if let Err(e) = unsafe { d.mft.ProcessInput(0, &sample, 0) } {
            if e.code() != MF_E_NOTACCEPTING {
                return Err(e);
            }
            let display = std::mem::replace(&mut self.batch_end, false);
            let drained = self.empty();
            self.batch_end = display;
            shown += drained?;
            return Ok(shown + self.again(&sample)?);
        }
        Ok(shown + self.empty()?)
    }
    fn again(&mut self, sample: &IMFSample) -> Result<u32> {
        if let Some(d) = self.decoder.as_ref() {
            // SAFETY: as above.
            unsafe { d.mft.ProcessInput(0, sample, 0)? };
        }
        self.empty()
    }
    /// Draws all that the decoder has ready; of several only the last is seen.
    fn empty(&mut self) -> Result<u32> {
        let mut last: Option<IMFSample> = None;
        let mut n = 0;
        if let Some(d) = self.decoder.as_mut() {
            loop {
                let mut out = [MFT_OUTPUT_DATA_BUFFER::default()];
                let mut state = 0;
                // SAFETY: the decoder gives samples of its own, as it does with a graphics card; both are let go here.
                let got = unsafe {
                    let r = d.mft.ProcessOutput(0, &mut out, &mut state);
                    let [o] = out;
                    drop(ManuallyDrop::into_inner(o.pEvents));
                    r.map(|()| ManuallyDrop::into_inner(o.pSample))
                };
                match got {
                    Ok(s) => {
                        n += u32::from(s.is_some());
                        last = s.or(last);
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => d.choose()?,
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                    Err(e) => return Err(e),
                }
            }
        }
        if last.is_some() {
            self.pending = last;
        }
        if !self.batch_end {
            return Ok(0);
        }
        if let Some(s) = self.pending.take() {
            n = n.max(1);
            // SAFETY: the returned sample is held through presentation.
            let decoded = std::time::Instant::now();
            let timing = unsafe { s.GetSampleTime() }.ok().and_then(ol_near::latency::output);
            FrameSlot::wait(self.ready.as_ref());
            self.draw(&s)?;
            ol_near::latency::present(timing, decoded);
        }
        Ok(n)
    }
    fn draw(&mut self, s: &IMFSample) -> Result<()> {
        let Some(d) = self.decoder.as_mut() else { return Ok(()) };
        // SAFETY: interfaces that are counted, and structures that live for their call.
        unsafe {
            let b: IMFDXGIBuffer = s.GetBufferByIndex(0)?.cast()?;
            let mut texture: Option<ID3D11Texture2D> = None;
            b.GetResource(&ID3D11Texture2D::IID, (&raw mut texture).cast())?;
            let (texture, slice) = (texture.ok_or(E_FAIL)?, b.GetSubresourceIndex()?);
            // What is meant of it: the decoder works in blocks, and the last ones reach beyond the picture.
            let t = d.mft.GetOutputCurrentType(0)?;
            let whole = t.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let mut size = ((whole >> 32) as u32, whole as u32);
            let mut area = MFVideoArea::default();
            let room = std::slice::from_raw_parts_mut((&raw mut area).cast::<u8>(), size_of::<MFVideoArea>());
            if t.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, room, None).is_ok() && area.Area.cx > 0 && area.Area.cy > 0 {
                size = (area.Area.cx as u32, area.Area.cy as u32);
            }
            if d.turn.as_ref().is_none_or(|t| t.2 != size) {
                let form = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                    InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                    InputWidth: size.0,
                    InputHeight: size.1,
                    OutputWidth: self.side,
                    OutputHeight: self.side,
                    Usage: D3D11_VIDEO_USAGE_OPTIMAL_QUALITY,
                    ..Default::default()
                };
                let ways = self.video.CreateVideoProcessorEnumerator(&form)?;
                let turn = self.video.CreateVideoProcessor(&ways, 0)?;
                d.turn = Some((ways, turn, size));
            }
            let Some((ways, turn, _)) = d.turn.as_ref() else { return Ok(()) };
            let page: ID3D11Texture2D = self.chain.GetBuffer(0)?;
            let form = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: slice },
                },
                ..Default::default()
            };
            let mut from = None;
            self.video.CreateVideoProcessorInputView(&texture, ways, &form, Some(&mut from))?;
            let form = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            let mut to = None;
            self.video.CreateVideoProcessorOutputView(&page, ways, &form, Some(&mut to))?;
            let to = to.ok_or(E_FAIL)?;
            let part = RECT { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 };
            let seat = within(self.side, size);
            self.paint.VideoProcessorSetStreamSourceRect(turn, 0, true, Some(&part));
            self.paint.VideoProcessorSetStreamDestRect(turn, 0, true, Some(&seat));
            // The driver may not make it prettier than it is.
            self.paint.VideoProcessorSetStreamAutoProcessingMode(turn, 0, false);
            let colours = if d.full {
                DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P709
            } else {
                DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709
            };
            self.paint.VideoProcessorSetStreamColorSpace1(turn, 0, colours);
            self.paint.VideoProcessorSetOutputColorSpace1(turn, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709);
            let mut stream = [D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(from),
                ..Default::default()
            }];
            let r = self.paint.VideoProcessorBlt(turn, &to, 0, &stream);
            ManuallyDrop::drop(&mut stream[0].pInputSurface);
            r?;
            // Not waiting for the screen: the system takes the newest when it draws.
            self.chain.Present(0, DXGI_PRESENT(0)).ok()?;
            if !IsWindowVisible(self.window.0).as_bool() {
                let _ = ShowWindow(self.window.0, SW_SHOWNOACTIVATE);
            }
        }
        Ok(())
    }
    /// Answers what the system asks of the window.
    pub fn breathe(&self) {
        crate::overlay::drain();
    }
    pub fn handle(&self) -> HWND {
        self.window.0
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        self.decoder = None;
        // SAFETY: nothing of it is used after this.
        unsafe {
            self.context.ClearState();
            let _ = self.device.GetDeviceRemovedReason();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_become_marks_and_whole_pictures_are_known() {
        let mut out = Vec::new();
        marked(&[0, 0, 0, 2, 0x65, 7, 0, 0, 0, 1, 0x41, 0, 0, 0, 9, 1], &mut out);
        // What is cut off at the end is left out.
        assert_eq!(out, [0, 0, 0, 1, 0x65, 7, 0, 0, 0, 1, 0x41]);
        assert!(is_whole(&[0, 0, 0, 1, 6, 0, 0, 0, 2, 0x65, 1], false) && !is_whole(&[0, 0, 0, 2, 0x41, 1], false));
        assert!(is_whole(&[0, 0, 0, 2, 0x26, 1], true) && !is_whole(&[0, 0, 0, 2, 2, 1], true));
        let r = within(1800, (1170, 2532));
        assert_eq!((r.top, r.bottom, r.right - r.left), (0, 1800, 832));
    }
    /// Draws a film that lies in a file, as the phone would send it, and looks whether it is seen.
    #[test]
    #[ignore = "needs OL_FILM, a bare H.264 or HEVC stream"]
    fn a_film_is_seen() {
        let Ok(file) = std::env::var("OL_FILM") else { return };
        let hevc = file.contains("265");
        let b = std::fs::read(&file).unwrap();
        // Between the marks.
        let mut starts: Vec<usize> = (0..b.len() - 3).filter(|&i| b[i..i + 3] == [0, 0, 1]).map(|i| i + 3).collect();
        starts.push(b.len() + 3);
        let parts: Vec<Vec<u8>> = starts
            .windows(2)
            .map(|w| {
                let mut p = b[w[0]..(w[1] - 3).min(b.len())].to_vec();
                while p.last() == Some(&0) {
                    p.pop();
                }
                p
            })
            .collect();
        let kind = |p: &[u8]| if hevc { (p[0] >> 1) & 0x3F } else { p[0] & 0x1F };
        let is_set = |p: &[u8]| if hevc { (32..=34).contains(&kind(p)) } else { (7..=8).contains(&kind(p)) };
        let mut sets: Vec<Vec<u8>> = Vec::new();
        parts.iter().filter(|p| is_set(p)).for_each(|p| {
            if !sets.contains(p) {
                sets.push(p.clone());
            }
        });
        // SAFETY: this thread is the test's own.
        let _ = unsafe {
            windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED)
        };
        let mut s = Screen::new(1800).unwrap();
        s.format(hevc, &sets, (1170, 2532)).unwrap();
        let (mut shown, mut most, mut n) = (0, std::time::Duration::ZERO, 0);
        for p in parts.iter().filter(|p| if hevc { kind(p) < 32 } else { matches!(kind(p), 1 | 5) }) {
            let data = [&(p.len() as u32).to_be_bytes()[..], p].concat();
            let t = std::time::Instant::now();
            shown += s.picture(&data, f64::from(n) / 30.0).unwrap();
            n += 1;
            if n > 5 {
                most = most.max(t.elapsed());
            }
            s.breathe();
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        let l = super::super::look(s.handle()).unwrap();
        let at = |x: i32, y: i32| {
            let p = ((y * l.wide + x) * 4) as usize;
            (l.px[p + 2], l.px[p + 1], l.px[p])
        };
        println!("{n} given, {shown} shown, the longest took {most:.1?}; lies {:?}", super::super::lies(&l));
        println!("beside {:?}, above {:?}, an icon {:?}", at(100, 900), at(900, 60), at(485 + 139, 288));
        assert!(shown + 3 >= n && at(100, 900) == (0, 0, 0) && at(900, 200) != (0, 0, 0));
    }
}
