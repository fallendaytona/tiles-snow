//! Draws the snow with Metal into see-through windows that lie in front of all others, but behind the Dock and the menu bar.
#![allow(deprecated, reason = "what replaces CVDisplayLink runs on the main thread, where a busy menu would hold up the snow")]

use super::desktop;
use crate::snow::{Inst, Rect};
use crate::sprites::{GRID, Sprite};
use crate::stage::Frame;
use block2::RcBlock;
use dispatch2::{MainThreadBound, run_on_main};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadOnly, define_class, msg_send};
use objc2_app_kit::*;
use objc2_core_foundation::{CFRetained, CGPoint, CGSize};
use objc2_core_graphics::{CGDisplayBounds, CGGetDisplaysWithPoint, CGMainDisplayID, CGWindowLevelForKey, CGWindowLevelKey};
use objc2_core_video::CVDisplayLink;
use objc2_foundation::{NSObject, NSRect, NSString};
use objc2_metal::*;
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};
use std::ptr::{NonNull, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::thread;
use std::time::{Duration, Instant};

pub type Result<T> = std::result::Result<T, String>;
type Buffer = Retained<ProtocolObject<dyn MTLBuffer>>;
type Texture = Retained<ProtocolObject<dyn MTLTexture>>;
type Program = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;

define_class!(
    // macOS moves windows out from under the menu bar, but the snow starts there.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Pane;

    impl Pane {
        #[unsafe(method(constrainFrameRect:toScreen:))]
        fn constrain(&self, frame: NSRect, _: Option<&NSScreen>) -> NSRect {
            frame
        }
    }
);

/// One monitor's see-through window.
pub struct Overlay {
    panel: MainThreadBound<Retained<Pane>>,
    layer: Retained<CAMetalLayer>,
    /// Sets `ready` at every refresh of the monitor and wakes the snow thread
    clock: CFRetained<CVDisplayLink>,
    ready: Arc<AtomicBool>,
    flakes: Option<Buffer>,
    count: u32,
    /// Refreshes for which the last picture still has to stay
    rest: u32,
}

impl Overlay {
    /// Puts it in front of all windows, or takes it away.
    pub fn show(&self, on: bool) {
        _ = if on { self.clock.start() } else { self.clock.stop() };
        self.panel.get_on_main(|p| if on { p.orderFrontRegardless() } else { p.orderOut(None) });
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.show(false);
    }
}

/// Waits until one of these overlays wants its next frame, and tells which one. Gives up after `ms`.
pub fn wait(overlays: &[&Overlay], ms: u32) -> Result<Option<usize>> {
    let end = Instant::now() + Duration::from_millis(ms as u64);
    loop {
        let ready = overlays.iter().position(|o| o.ready.swap(false, Relaxed));
        let left = end.saturating_duration_since(Instant::now());
        if ready.is_some() || left.is_zero() {
            return Ok(ready);
        }
        thread::park_timeout(left);
    }
}

pub struct Gfx {
    dev: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    flake: Program,
    pile: Program,
    sprites: Option<Texture>,
    depths: Option<Buffer>,
}

/// Metal answers with nothing when it is out of memory.
fn made<T>(got: Option<T>) -> Result<T> {
    got.ok_or_else(|| "Metal could not make something".into())
}

impl Gfx {
    pub fn new() -> Result<Gfx> {
        // Where there are two graphics chips, snow is no reason to wake the strong one.
        let dev = MTLCopyAllDevices().iter().find(|d| d.isLowPower()).or_else(|| MTLCreateSystemDefaultDevice());
        let dev = dev.ok_or("this Mac has no Metal")?;
        let library = dev.newLibraryWithSource_options_error(&NSString::from_str(include_str!("shaders.metal")), None).map_err(|e| e.to_string())?;
        let program = |vertex: &str, pixel: &str| {
            let part = |name| library.newFunctionWithName(&NSString::from_str(name));
            let what = MTLRenderPipelineDescriptor::new();
            what.setVertexFunction(part(vertex).as_deref());
            what.setFragmentFunction(part(pixel).as_deref());
            let to = unsafe { what.colorAttachments().objectAtIndexedSubscript(0) };
            to.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
            to.setBlendingEnabled(true);
            to.setSourceRGBBlendFactor(MTLBlendFactor::One);
            to.setSourceAlphaBlendFactor(MTLBlendFactor::One);
            to.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
            to.setDestinationAlphaBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
            dev.newRenderPipelineStateWithDescriptor_error(&what).map_err(|e| e.to_string())
        };
        Ok(Gfx { flake: program("flake_vs", "flake_ps")?, pile: program("pile_vs", "pile_ps")?, queue: made(dev.newCommandQueue())?, sprites: None, depths: None, dev })
    }

    /// Puts a see-through, click-through window over `area`. A `secret` one is left out of screen sharing and screenshots.
    pub fn overlay(&self, area: Rect, secret: bool) -> Result<Overlay> {
        /// Once the main thread has set the layer up, only the snow thread uses it.
        struct Given(Retained<CAMetalLayer>);
        unsafe impl Send for Given {}

        // AppKit counts in points, and upwards from the bottom of the main monitor.
        let point = |v: f32| (v / desktop::scale()) as f64;
        let size = CGSize::new(point(area.width()), point(area.b - area.t));
        let corner = CGPoint::new(point(area.l), CGDisplayBounds(CGMainDisplayID()).size.height - point(area.b));
        let dev = &self.dev;
        let (panel, Given(layer)) = run_on_main(|mtm| {
            // What belongs to a window is set up on the main thread.
            let layer = CAMetalLayer::new();
            layer.setDevice(Some(dev));
            layer.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
            layer.setOpaque(false);
            layer.setDrawableSize(CGSize::new(area.width() as f64, (area.b - area.t) as f64));
            layer.setMaximumDrawableCount(2);

            let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
            let panel: Retained<Pane> = unsafe { msg_send![Pane::alloc(mtm), initWithContentRect: NSRect::new(corner, size), styleMask: style, backing: NSBackingStoreType::Buffered, defer: false] };
            unsafe { panel.setReleasedWhenClosed(false) };
            panel.setLevel(CGWindowLevelForKey(CGWindowLevelKey::DockWindowLevelKey) as isize - 1);
            panel.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary | NSWindowCollectionBehavior::Stationary | NSWindowCollectionBehavior::IgnoresCycle,
            );
            panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
            panel.setIgnoresMouseEvents(true);
            panel.setHidesOnDeactivate(false);
            panel.setHasShadow(false);
            panel.setOpaque(false);
            panel.setBackgroundColor(Some(&NSColor::clearColor()));
            if secret {
                panel.setSharingType(NSWindowSharingType::None);
            }
            if let Some(view) = panel.contentView() {
                view.setLayer(Some(&layer));
                view.setWantsLayer(true);
            }
            (MainThreadBound::new(panel, mtm), Given(layer))
        });

        let (ready, snow) = (Arc::new(AtomicBool::new(false)), thread::current());
        let (mut display, mut found, mut clock) = (0, 0, null_mut());
        let middle = CGPoint::new(point((area.l + area.r) / 2.0), point((area.t + area.b) / 2.0));
        let clock = unsafe {
            _ = CGGetDisplaysWithPoint(middle, 1, &mut display, &mut found);
            _ = CVDisplayLink::create_with_cg_display(display, NonNull::from(&mut clock));
            CFRetained::from_raw(made(NonNull::new(clock))?)
        };
        let tick = ready.clone();
        let ring = RcBlock::new(move |_, _, _, _, _| {
            tick.store(true, Relaxed);
            snow.unpark();
            0
        });
        _ = unsafe { clock.set_output_handler(RcBlock::as_ptr(&ring)) };
        Ok(Overlay { panel, layer, clock, ready, flakes: None, count: 0, rest: 0 })
    }

    pub fn set_sprites(&mut self, sprites: &[Sprite]) -> Result<()> {
        let side = sprites[0].px.len().isqrt();
        // Smooth sprites are drawn at many sizes and need smaller copies; clumps are only ever drawn at whole pixels.
        let small = side > GRID;
        let what = unsafe { MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(MTLPixelFormat::RGBA8Unorm, side, side, small) };
        what.setTextureType(MTLTextureType::Type2DArray);
        unsafe { what.setArrayLength(sprites.len()) };
        let texture = made(self.dev.newTextureWithDescriptor(&what))?;
        let all = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: side, height: side, depth: 1 } };
        for (i, s) in sprites.iter().enumerate() {
            let px = NonNull::from(&s.px[..]).cast();
            unsafe { texture.replaceRegion_mipmapLevel_slice_withBytes_bytesPerRow_bytesPerImage(all, 0, i, px, side * 4, 0) };
        }
        if small {
            autoreleasepool(|_| {
                let c = made(self.queue.commandBuffer())?;
                let copy = made(c.blitCommandEncoder())?;
                copy.generateMipmapsForTexture(&texture);
                copy.endEncoding();
                c.commit();
                Result::Ok(())
            })?;
        }
        self.sprites = Some(texture);
        Ok(())
    }

    /// Takes the depth of every pile column one physics step ago and now, and the edges of pieces in the air.
    pub fn set_depths(&mut self, depths: &[[f32; 2]]) -> Result<()> {
        self.depths = self.buffer(depths)?;
        Ok(())
    }

    pub fn set_flakes(&self, o: &mut Overlay, flakes: &[Inst]) -> Result<()> {
        o.count = flakes.len() as u32;
        o.flakes = self.buffer(flakes)?;
        Ok(())
    }

    /// Shows a new picture for `wait` refreshes of the monitor.
    pub fn draw(&self, o: &mut Overlay, frame: &Frame, piles: u32, wait: u32) -> Result<()> {
        o.rest = wait - 1;
        autoreleasepool(|_| {
            // There is none while the last pictures are still waiting to be shown. The next refresh brings the next chance.
            let Some(to) = o.layer.nextDrawable() else { return Ok(()) };
            let c = made(self.queue.commandBuffer())?;
            self.render(&c, &to.texture(), o.flakes.as_deref(), o.count, frame, piles)?;
            c.presentDrawable(ProtocolObject::from_ref(&*to));
            c.commit();
            Ok(())
        })
    }

    /// Lets the last picture stay if its time is not over yet. Returns whether it was so.
    pub fn hold(&self, o: &mut Overlay) -> Result<bool> {
        let stays = o.rest > 0;
        o.rest = o.rest.saturating_sub(1);
        Ok(stays)
    }

    fn render(&self, c: &ProtocolObject<dyn MTLCommandBuffer>, to: &ProtocolObject<dyn MTLTexture>, flakes: Option<&ProtocolObject<dyn MTLBuffer>>, count: u32, frame: &Frame, piles: u32) -> Result<()> {
        let pass = MTLRenderPassDescriptor::new();
        let target = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
        target.setTexture(Some(to));
        target.setLoadAction(MTLLoadAction::Clear);
        target.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 0.0 });
        target.setStoreAction(MTLStoreAction::Store);
        let frame = self.buffer(std::slice::from_ref(frame))?;
        let e = made(c.renderCommandEncoderWithDescriptor(&pass))?;
        unsafe {
            e.setVertexBuffer_offset_atIndex(frame.as_deref(), 0, 0);
            e.setFragmentBuffer_offset_atIndex(frame.as_deref(), 0, 0);
            if piles > 0 {
                e.setRenderPipelineState(&self.pile);
                e.setFragmentBuffer_offset_atIndex(self.depths.as_deref(), 0, 1);
                e.drawPrimitives_vertexStart_vertexCount_instanceCount(MTLPrimitiveType::TriangleStrip, 0, 4, piles as usize);
            }
            if count > 0 {
                e.setRenderPipelineState(&self.flake);
                e.setVertexBuffer_offset_atIndex(flakes, 0, 1);
                e.setFragmentTexture_atIndex(self.sprites.as_deref(), 0);
                e.drawPrimitives_vertexStart_vertexCount_instanceCount(MTLPrimitiveType::TriangleStrip, 0, 4, count as usize);
            }
        }
        e.endEncoding();
        Ok(())
    }

    /// A new one every time, because the graphics chip may still be reading the last. None for no data.
    fn buffer<T: Copy>(&self, data: &[T]) -> Result<Option<Buffer>> {
        if data.is_empty() {
            return Ok(None);
        }
        let how = MTLResourceOptions::CPUCacheModeWriteCombined;
        made(unsafe { self.dev.newBufferWithBytes_length_options(NonNull::from(data).cast(), size_of_val(data), how) }).map(Some)
    }

    /// Draws one frame into memory instead of onto the screen. Returns premultiplied BGRA.
    #[cfg(test)]
    pub fn picture(&self, area: Rect, flakes: &[Inst], frame: &Frame, piles: u32) -> Vec<u8> {
        let (w, h) = (area.width() as usize, (area.b - area.t) as usize);
        let what = unsafe { MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(MTLPixelFormat::BGRA8Unorm, w, h, false) };
        what.setUsage(MTLTextureUsage::RenderTarget);
        what.setStorageMode(MTLStorageMode::Private);
        let target = self.dev.newTextureWithDescriptor(&what).unwrap();
        let copy = self.dev.newBufferWithLength_options(w * h * 4, MTLResourceOptions::StorageModeShared).unwrap();
        let c = self.queue.commandBuffer().unwrap();
        self.render(&c, &target, self.buffer(flakes).unwrap().as_deref(), flakes.len() as u32, frame, piles).unwrap();
        let blit = c.blitCommandEncoder().unwrap();
        let (from, size) = (MTLOrigin { x: 0, y: 0, z: 0 }, MTLSize { width: w, height: h, depth: 1 });
        unsafe {
            blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
                &target, 0, 0, from, size, &copy, 0, w * 4, w * h * 4,
            );
            blit.endEncoding();
            c.commit();
            c.waitUntilCompleted();
            std::slice::from_raw_parts(copy.contents().as_ptr().cast::<u8>(), w * h * 4).to_vec()
        }
    }
}
