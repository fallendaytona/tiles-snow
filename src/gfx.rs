//! Draws the snow with Direct3D into see-through windows that the desktop compositor blends over everything else.

use crate::snow::{Inst, Rect};
use crate::sprites::{GRID, Sprite};
use crate::stage::Frame;
use std::{ffi::c_void, mem::size_of_val, ptr::copy_nonoverlapping, slice};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Direct3D::*, Direct3D11::*, DirectComposition::*, Dxgi::Common::*, Dxgi::*},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::*,
};
pub use windows::core::Result;

const CLASS: PCWSTR = w!("SnowWindowOverlay");

unsafe extern "system" fn overlay_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_NCHITTEST { LRESULT(HTTRANSPARENT as isize) } else { unsafe { DefWindowProcW(h, msg, w, l) } }
}

/// A GPU buffer that is rewritten often and grows when needed.
#[derive(Default)]
struct Stream {
    buffer: Option<ID3D11Buffer>,
    bytes: usize,
}

/// One monitor's see-through window.
pub struct Overlay {
    hwnd: HWND,
    area: Rect,
    /// Signalled when the compositor wants the next frame
    ready: HANDLE,
    swap: IDXGISwapChain2,
    view: ID3D11RenderTargetView,
    flakes: Stream,
    count: u32,
    /// Refreshes for which the last picture still has to stay
    rest: u32,
    _target: IDCompositionTarget,
}

impl Overlay {
    /// Puts it in front of everything, or takes it away. Hidden windows cost the compositor nothing, so games get the screen to themselves.
    pub fn show(&self, on: bool) {
        let how = if on { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
        _ = unsafe { SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, how | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }
}

/// Waits until one of these overlays wants its next frame, and tells which one. Gives up after `ms`, or when Windows has something to say.
pub fn wait(overlays: &[&Overlay], ms: u32) -> Result<Option<usize>> {
    // Windows takes 63 at most.
    let ready: Vec<HANDLE> = overlays.iter().take(63).map(|o| o.ready).collect();
    unsafe {
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&m);
        }
        let woke = MsgWaitForMultipleObjectsEx(Some(&ready), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        if woke == WAIT_FAILED {
            // Never expected, but without this the snow's loop would run at full speed.
            return Err(Error::from_win32());
        }
        Ok(Some((woke.0 - WAIT_OBJECT_0.0) as usize).filter(|&i| i < ready.len()))
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            _ = CloseHandle(self.ready);
            _ = DestroyWindow(self.hwnd);
        }
    }
}

pub struct Gfx {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    factory: IDXGIFactory2,
    comp: IDCompositionDevice,
    frame: ID3D11Buffer,
    flake: (ID3D11VertexShader, ID3D11PixelShader, ID3D11InputLayout),
    pile: (ID3D11VertexShader, ID3D11PixelShader),
    depths: Stream,
}

macro_rules! shader {
    ($name:literal) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/", $name))
    };
}

/// Calls a Direct3D "create" function that hands its result back through a pointer.
fn made<T>(f: impl FnOnce(Option<*mut Option<T>>) -> Result<()>) -> Result<T> {
    let mut out = None;
    f(Some(&mut out))?;
    out.ok_or_else(|| E_POINTER.into())
}

impl Gfx {
    pub fn new() -> Result<Gfx> {
        unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(overlay_proc), hInstance: GetModuleHandleW(None).unwrap_or_default().into(), lpszClassName: CLASS, ..Default::default() };
            // Fails from the second time on, when it is there already.
            RegisterClassW(&class);
            let (mut dev, mut ctx) = (None, None);
            // One thread draws a few dozen triangles' worth of work: driver threads would only cost memory.
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
            let levels = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
            let mut create = |kind| {
                D3D11CreateDevice(None, kind, None, flags, Some(&levels), D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))
            };
            // WARP draws on the processor. It is only for PCs without a working graphics driver.
            create(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| create(D3D_DRIVER_TYPE_WARP))?;
            let (dev, ctx) = (dev.unwrap(), ctx.unwrap());
            let dxgi: IDXGIDevice1 = dev.cast()?;

            let flake_vs = shader!("flake_vs");
            let part = |name: PCSTR, format, at| D3D11_INPUT_ELEMENT_DESC {
                SemanticName: name,
                Format: format,
                AlignedByteOffset: at,
                InputSlotClass: D3D11_INPUT_PER_INSTANCE_DATA,
                InstanceDataStepRate: 1,
                ..Default::default()
            };
            let layout = [
                part(s!("PATH"), DXGI_FORMAT_R32G32B32A32_FLOAT, 0),
                part(s!("HALF"), DXGI_FORMAT_R32G32_FLOAT, 16),
                part(s!("TURN"), DXGI_FORMAT_R32G32_FLOAT, 24),
                part(s!("COLOR"), DXGI_FORMAT_R8G8B8A8_UNORM, 32),
                part(s!("TILE"), DXGI_FORMAT_R8G8B8A8_UINT, 36),
            ];
            let blend = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: 15,
            };
            let blend = D3D11_BLEND_DESC { RenderTarget: [blend; 8], ..Default::default() };
            let smooth = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let gfx = Gfx {
                factory: dxgi.GetAdapter()?.GetParent()?,
                comp: DCompositionCreateDevice(&dxgi)?,
                frame: made(|o| dev.CreateBuffer(&dynamic(size_of::<Frame>(), D3D11_BIND_CONSTANT_BUFFER), None, o))?,
                flake: (
                    made(|o| dev.CreateVertexShader(flake_vs, None, o))?,
                    made(|o| dev.CreatePixelShader(shader!("flake_ps"), None, o))?,
                    made(|o| dev.CreateInputLayout(&layout, flake_vs, o))?,
                ),
                pile: (
                    made(|o| dev.CreateVertexShader(shader!("pile_vs"), None, o))?,
                    made(|o| dev.CreatePixelShader(shader!("pile_ps"), None, o))?,
                ),
                depths: Stream::default(),
                dev,
                ctx,
            };
            // All of this stays the same for every frame, so it is set once.
            let blend = made(|o| gfx.dev.CreateBlendState(&blend, o))?;
            let smooth = made(|o| gfx.dev.CreateSamplerState(&smooth, o))?;
            let c = &gfx.ctx;
            c.OMSetBlendState(&blend, None, u32::MAX);
            c.PSSetSamplers(0, Some(&[Some(smooth)]));
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            c.VSSetConstantBuffers(0, Some(&[Some(gfx.frame.clone())]));
            c.PSSetConstantBuffers(0, Some(&[Some(gfx.frame.clone())]));
            Ok(gfx)
        }
    }

    /// Puts a see-through, click-through window over `area`. A `secret` one is left out of screen sharing and screenshots.
    pub fn overlay(&self, area: Rect, secret: bool) -> Result<Overlay> {
        let (w, h) = ((area.r - area.l) as i32, (area.b - area.t) as i32);
        unsafe {
            let style = WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let hwnd = CreateWindowExW(style, CLASS, w!("Snow"), WS_POPUP, area.l as i32, area.t as i32, w, h, None, None, None, None)?;
            // From here on a failure must not leave a dead window on the desktop.
            let made = self.surface(hwnd, w as u32, h as u32);
            let (swap, view, target) = made.inspect_err(|_| _ = DestroyWindow(hwnd))?;
            // Tells the taskbar this is not a full-screen app it has to get out of the way for.
            _ = SetPropW(hwnd, w!("NonRudeHWND"), HANDLE(1 as _));
            // Fails on Windows versions from before 2020, where the snow simply stays visible in captures.
            _ = SetWindowDisplayAffinity(hwnd, if secret { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });
            Ok(Overlay { hwnd, area, ready: swap.GetFrameLatencyWaitableObject(), swap, view, flakes: Stream::default(), count: 0, rest: 0, _target: target })
        }
    }

    unsafe fn surface(&self, hwnd: HWND, w: u32, h: u32) -> Result<(IDXGISwapChain2, ID3D11RenderTargetView, IDCompositionTarget)> {
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: w,
            Height: h,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
            ..Default::default()
        };
        let swap: IDXGISwapChain2 = self.factory.CreateSwapChainForComposition(&self.dev, &desc, None)?.cast()?;
        swap.SetMaximumFrameLatency(1)?;
        let back: ID3D11Texture2D = swap.GetBuffer(0)?;
        let view = made(|o| self.dev.CreateRenderTargetView(&back, None, o))?;
        let target = self.comp.CreateTargetForHwnd(hwnd, true)?;
        let visual = self.comp.CreateVisual()?;
        visual.SetContent(&swap)?;
        target.SetRoot(&visual)?;
        self.comp.Commit()?;
        Ok((swap, view, target))
    }

    pub fn set_sprites(&self, sprites: &[Sprite]) -> Result<()> {
        let side = sprites[0].px.len().isqrt() as u32;
        // Smooth sprites are drawn at many sizes and need smaller copies; clumps are only ever drawn at whole pixels.
        let (levels, bind, misc) = if side > GRID as u32 {
            (side.ilog2() + 1, D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET, D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32)
        } else {
            (1, D3D11_BIND_SHADER_RESOURCE, 0)
        };
        let desc = D3D11_TEXTURE2D_DESC {
            Width: side,
            Height: side,
            MipLevels: levels,
            ArraySize: sprites.len() as u32,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BindFlags: bind.0 as u32,
            MiscFlags: misc,
            ..Default::default()
        };
        unsafe {
            let texture = made(|o| self.dev.CreateTexture2D(&desc, None, o))?;
            for (i, s) in sprites.iter().enumerate() {
                self.ctx.UpdateSubresource(&texture, i as u32 * levels, None, s.px.as_ptr().cast(), side * 4, 0);
            }
            let view = made(|o| self.dev.CreateShaderResourceView(&texture, None, o))?;
            if levels > 1 {
                self.ctx.GenerateMips(&view);
            }
            self.ctx.PSSetShaderResources(0, Some(&[Some(view)]));
        }
        Ok(())
    }

    /// Takes the depth of every pile column one physics step ago and now, and the edges of pieces in the air.
    pub fn set_depths(&mut self, depths: &[[f32; 2]]) -> Result<()> {
        let mut stream = std::mem::take(&mut self.depths);
        let grown = self.fill(&mut stream, D3D11_BIND_SHADER_RESOURCE, depths)?;
        if let (true, Some(buffer)) = (grown, &stream.buffer) {
            let mut desc = D3D11_SHADER_RESOURCE_VIEW_DESC { Format: DXGI_FORMAT_R32G32_FLOAT, ViewDimension: D3D11_SRV_DIMENSION_BUFFER, ..Default::default() };
            desc.Anonymous.Buffer.Anonymous2.NumElements = (stream.bytes / 8) as u32;
            unsafe {
                let view = made(|o| self.dev.CreateShaderResourceView(buffer, Some(&desc), o))?;
                self.ctx.PSSetShaderResources(1, Some(&[Some(view)]));
            }
        }
        self.depths = stream;
        Ok(())
    }

    pub fn set_flakes(&self, o: &mut Overlay, flakes: &[Inst]) -> Result<()> {
        o.count = flakes.len() as u32;
        self.fill(&mut o.flakes, D3D11_BIND_VERTEX_BUFFER, flakes)?;
        Ok(())
    }

    /// Shows a new picture for `wait` refreshes of the monitor.
    pub fn draw(&self, o: &mut Overlay, frame: &Frame, piles: u32, wait: u32) -> Result<()> {
        self.render(&o.view, o.area, &o.flakes, o.count, frame, piles)?;
        o.rest = wait;
        self.present(o, DXGI_PRESENT(0))
    }

    /// Lets the last picture stay if its time is not over yet. Returns whether it was so.
    pub fn hold(&self, o: &mut Overlay) -> Result<bool> {
        let stays = o.rest > 0;
        if stays {
            self.present(o, DXGI_PRESENT_DO_NOT_SEQUENCE)?;
        }
        Ok(stays)
    }

    fn present(&self, o: &mut Overlay, how: DXGI_PRESENT) -> Result<()> {
        // Windows takes no more than four refreshes at a time.
        let part = o.rest.min(4);
        o.rest -= part;
        unsafe { o.swap.Present(part, how).ok() }
    }

    fn render(&self, view: &ID3D11RenderTargetView, area: Rect, flakes: &Stream, count: u32, frame: &Frame, piles: u32) -> Result<()> {
        self.write(&self.frame, slice::from_ref(frame))?;
        let c = &self.ctx;
        unsafe {
            c.OMSetRenderTargets(Some(&[Some(view.clone())]), None);
            c.ClearRenderTargetView(view, &[0.0; 4]);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: area.r - area.l, Height: area.b - area.t, MaxDepth: 1.0, ..Default::default() }]));
            if piles > 0 {
                c.IASetInputLayout(None);
                c.VSSetShader(&self.pile.0, None);
                c.PSSetShader(&self.pile.1, None);
                c.DrawInstanced(4, piles, 0, 0);
            }
            if count > 0 {
                c.IASetInputLayout(&self.flake.2);
                c.IASetVertexBuffers(0, 1, Some(&flakes.buffer), Some(&(size_of::<Inst>() as u32)), Some(&0));
                c.VSSetShader(&self.flake.0, None);
                c.PSSetShader(&self.flake.1, None);
                c.DrawInstanced(4, count, 0, 0);
            }
        }
        Ok(())
    }

    /// Draws one frame into memory instead of onto the screen. Returns premultiplied BGRA.
    #[cfg(test)]
    pub fn picture(&self, area: Rect, flakes: &[Inst], frame: &Frame, piles: u32) -> Vec<u8> {
        let (w, h) = ((area.r - area.l) as u32, (area.b - area.t) as u32);
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let read = D3D11_TEXTURE2D_DESC { Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, ..desc };
        unsafe {
            let target = made(|o| self.dev.CreateTexture2D(&desc, None, o)).unwrap();
            let copy = made(|o| self.dev.CreateTexture2D(&read, None, o)).unwrap();
            let view = made(|o| self.dev.CreateRenderTargetView(&target, None, o)).unwrap();
            let mut stream = Stream::default();
            self.fill(&mut stream, D3D11_BIND_VERTEX_BUFFER, flakes).unwrap();
            self.render(&view, area, &stream, flakes.len() as u32, frame, piles).unwrap();
            self.ctx.CopyResource(&copy, &target);
            let mut from = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut from)).unwrap();
            let row = |y: u32| slice::from_raw_parts(from.pData.cast::<u8>().add((y * from.RowPitch) as usize), w as usize * 4);
            let all = (0..h).flat_map(row).copied().collect();
            self.ctx.Unmap(&copy, 0);
            all
        }
    }

    fn write<T: Copy>(&self, buffer: &ID3D11Buffer, data: &[T]) -> Result<()> {
        let mut to = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.ctx.Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut to))?;
            copy_nonoverlapping(data.as_ptr().cast::<c_void>(), to.pData, size_of_val(data));
            self.ctx.Unmap(buffer, 0);
        }
        Ok(())
    }

    /// Returns true if a bigger buffer had to be made.
    fn fill<T: Copy>(&self, s: &mut Stream, bind: D3D11_BIND_FLAG, data: &[T]) -> Result<bool> {
        let grow = size_of_val(data) > s.bytes;
        if grow {
            s.bytes = size_of_val(data).next_power_of_two().max(4096);
            s.buffer = Some(made(|o| unsafe { self.dev.CreateBuffer(&dynamic(s.bytes, bind), None, o) })?);
        }
        match &s.buffer {
            Some(b) if !data.is_empty() => self.write(b, data)?,
            _ => {}
        }
        Ok(grow)
    }
}

fn dynamic(bytes: usize, bind: D3D11_BIND_FLAG) -> D3D11_BUFFER_DESC {
    D3D11_BUFFER_DESC {
        ByteWidth: bytes as u32,
        Usage: D3D11_USAGE_DYNAMIC,
        BindFlags: bind.0 as u32,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        ..Default::default()
    }
}
