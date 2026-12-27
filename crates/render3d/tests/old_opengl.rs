//! Every style on OpenGL 3.3, which lacks what WebGL2 lacks: render targets that blend each in its own way.
//! The other tests hold a device to WebGL2's limits, but a native device still has the rest.

use std::sync::Arc;

use cadcraft_arch3d::copies::{CopyOf, Place, Placed};
use cadcraft_geom::Vec2;
use cadcraft_render3d::faults::Watch;
use cadcraft_render3d::lens::LensOptions;
use cadcraft_render3d::{ArchId, Bounds3, Camera, Light, Lighting, Mesh, Offscreen, Orbit, RenderOptions, Scene3d, Style};

const STYLES: [Style; 10] = [
    Style::Shaded,
    Style::ShadedEdges,
    Style::HiddenLine,
    Style::GlassHouse,
    Style::Clay,
    Style::Technical,
    Style::LineDrawing,
    Style::Vector,
    Style::Watercolor,
    Style::Duotone,
];
/// Set in the process that draws.
const CHILD: &str = "CADCRAFT_TEST_OLD_OPENGL";

fn block(material: &str, id: u32, lo: [f64; 3], hi: [f64; 3]) -> Mesh {
    let mut m = Mesh::new(material, ArchId(id));
    m.push_prism(&[Vec2::new(lo[0], lo[1]), Vec2::new(hi[0], lo[1]), Vec2::new(hi[0], hi[1]), Vec2::new(lo[0], hi[1])], lo[2], hi[2]);
    m
}

/// A lawn of 3 m by 2 m before the wall: blades of 6 cm in rows, 2 cm apart.
fn lawn() -> Mesh {
    let mut m = Mesh::new("plant-crown", ArchId(4));
    for k in 0..15_000u32 {
        let (x, y) = (-1.5 + 0.02 * (k % 150) as f32, -3.0 + 0.02 * (k / 150) as f32);
        m.positions.extend([[x, y, 0.0], [x + 0.008, y, 0.0], [x + 0.004, y + 0.02, 0.06]]);
        m.normals.extend([[0.0, -1.0, 0.0]; 3]);
        m.indices.extend([3 * k, 3 * k + 1, 3 * k + 2]);
    }
    m.copy_of = Some(CopyOf::new(Arc::new(Placed::new("lawn", Place::IDENTITY).in_category("Plants")), 0));
    m
}

/// A device on OpenGL without independent blending, with WebGL2's limits; `None` where there is none.
fn old_device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::GL;
    let instance = wgpu::Instance::new(desc);
    let adapter = futures::executor::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
    if adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::INDEPENDENT_BLEND) {
        return None;
    }
    let required_limits = wgpu::Limits::downlevel_webgl2_defaults().or_worse_values_from(&adapter.limits());
    futures::executor::block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_limits, ..Default::default() })).ok()
}

fn draw_every_style() {
    let Some((device, queue)) = old_device() else {
        eprintln!("SKIP: no OpenGL adapter without independent blending");
        return;
    };
    let meshes = vec![
        block("floor-wood", 1, [-4.0, -4.0, -0.1], [4.0, 4.0, 0.0]),
        block("wall", 2, [-2.0, 1.0, 0.0], [2.0, 1.2, 2.4]),
        block("window-glass", 3, [-1.0, -1.0, 0.0], [1.0, -0.95, 2.0]),
        lawn(),
    ];
    let scene = Scene3d { meshes, bounds: Bounds3::new([-4.0, -4.0, -0.1], [4.0, 4.0, 2.4]), ..Default::default() };
    let camera = Camera::Orbit(Orbit::at_origin(-70.0, 20.0, 9.0, 45.0));
    let mut off = Offscreen::try_with_device(device.clone(), queue, (120, 80)).unwrap();
    let mut last = Vec::new();
    for (style, shift) in STYLES.into_iter().flat_map(|s| [(s, 0.0), (s, 0.1)]) {
        let watch = Watch::on(&device);
        let lighting = Lighting { sun: Some(Light::DEFAULT), lens: LensOptions { shift, ..Default::default() }, ..Default::default() };
        let eye = camera.eye();
        let lit = off.lit_frame(&scene, 1, [eye.x, eye.y, eye.z], &lighting, false);
        off.render_with(&scene, 1, &camera, &Light::DEFAULT, &RenderOptions { lit: lit.as_ref(), style, ..Default::default() });
        let px = off.read_rgba();
        assert_eq!(watch.end(), None, "{style:?}, shift {shift}");
        let px = px.unwrap();
        assert!(px != last, "{style:?}, shift {shift}: the last picture still stands");
        last = px;
    }
    eprintln!("DREW every style");
}

/// Mesa's software driver plays an old version for the process that asks, so the drawing is done in one of
/// its own.
#[test]
fn every_style_is_drawn_without_independent_blending() {
    if std::env::var_os(CHILD).is_some() {
        return draw_every_style();
    }
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child.args(["--exact", "every_style_is_drawn_without_independent_blending", "--nocapture"]);
    child.env(CHILD, "1").env("LIBGL_ALWAYS_SOFTWARE", "1").env("MESA_GL_VERSION_OVERRIDE", "3.3").env("MESA_GLES_VERSION_OVERRIDE", "3.0");
    let mesa = "/usr/share/glvnd/egl_vendor.d/50_mesa.json";
    if std::path::Path::new(mesa).exists() {
        child.env("__EGL_VENDOR_LIBRARY_FILENAMES", mesa);
    }
    let out = child.output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    eprintln!("{said}");
    assert!(out.status.success(), "{said}");
}
