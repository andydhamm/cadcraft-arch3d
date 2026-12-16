//! The GPU tests' render states, on one device that is never destroyed.
//!
//! The Vulkan loader (1.4.341) walks every open device on each `vkGetDeviceProcAddr`, and wgpu makes
//! hundreds of those calls while it opens a device, under one lock, while `vkDestroyDevice` frees its
//! entry under another. A test that dropped its device while another test thread opened one therefore
//! crashed the whole test binary inside the loader (SIGSEGV in `loader_get_icd_and_device`, libvulkan
//! +0x236fe): 18 times on cgyws1, cgyws5 and cgynb4 from 2026-12-14 to 12-16, read as test runs that did
//! not complete, which failed gates and a merge batch. render3d keeps its headless devices for the same
//! reason (2026-11-03), but egui_kittest's `create_render_state` made a new instance and a new device for
//! every harness. Here every render state comes from render3d's one headless instance (no DEBUG flag,
//! primary backends) and one device, made the first time it is asked for on the adapter egui_kittest
//! picks (software first) and never dropped. kittest still gets a fresh render state, with its own
//! renderer, for every harness.
//!
//! Test modules include this file with `#[path]`, and each inclusion keeps its own device: one per
//! inclusion, made once, never destroyed.
use egui_wgpu::{RenderState, RendererOptions, WgpuConfiguration, WgpuSetup, WgpuSetupExisting, wgpu};
use std::sync::OnceLock;

/// A fresh render state on the kept device.
pub fn render_state(options: RendererOptions) -> RenderState {
    static KEPT: OnceLock<WgpuSetupExisting> = OnceLock::new();
    let instance = cadcraft_render3d::offscreen::headless_instance();
    let mut first = None;
    let kept = KEPT.get_or_init(|| {
        let mut setup = egui_kittest::wgpu::default_wgpu_setup();
        if let WgpuSetup::CreateNew(create) = &mut setup {
            create.instance_descriptor.backends = wgpu::Backends::PRIMARY;
        }
        let rs = create(setup, &instance, options);
        let kept =
            WgpuSetupExisting { instance: rs.instance.clone(), adapter: rs.adapter.clone(), device: rs.device.clone(), queue: rs.queue.clone() };
        first = Some(rs);
        kept
    });
    first.unwrap_or_else(|| create(WgpuSetup::Existing(kept.clone()), &instance, options))
}

fn create(setup: WgpuSetup, instance: &wgpu::Instance, options: RendererOptions) -> RenderState {
    let config = WgpuConfiguration { wgpu_setup: setup, ..Default::default() };
    block_on(RenderState::create(&config, instance, None, options)).expect("Failed to create render state")
}

/// wgpu's native futures are ready when first polled; this only waits if one is not.
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
}
