//! What a graphics card says when it cannot: errors caught while work runs ([`Watch`]), devices that
//! were lost ([`lost`]), and the words for a scene that does not fit ([`too_big`]).

use crate::types::{Mesh, Scene3d};

/// An error a device raised.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// It had no memory left.
    Memory,
    /// Anything else, in its own words.
    Other(String),
}

impl Fault {
    /// The fault in words; for want of memory, with what takes the most of it in `scene`.
    pub fn explain(&self, scene: Option<&Scene3d>) -> String {
        match self {
            Fault::Memory => {
                let most = scene.map_or_else(|| ASK_LESS.into(), |s| most_of(s, |_, m| m.triangle_count()));
                format!("the graphics card has no memory left for this picture. {most}")
            }
            Fault::Other(e) => format!("the graphics card reported an error: {}", e.trim()),
        }
    }
}

/// Catches the errors the current thread raises on a device from [`Watch::on`] to [`Watch::end`],
/// which would otherwise end the program. A lost device raises none: ask [`lost`].
pub struct Watch(Vec<wgpu::ErrorScopeGuard>);

impl Watch {
    pub fn on(device: &wgpu::Device) -> Self {
        // A browser answers after the work is done: there an error stays one of the page's.
        let kinds = [wgpu::ErrorFilter::Internal, wgpu::ErrorFilter::Validation, wgpu::ErrorFilter::OutOfMemory];
        Watch(kinds.into_iter().filter(|_| !cfg!(target_arch = "wasm32")).map(|f| device.push_error_scope(f)).collect())
    }

    /// The first kind of error raised since, memory before the rest; `None` in a browser.
    pub fn end(mut self) -> Option<Fault> {
        use futures::FutureExt;
        let mut found = None;
        while let Some(scope) = self.0.pop() {
            let Some(Some(e)) = scope.pop().now_or_never() else { continue };
            found = found.or(Some(match e {
                wgpu::Error::OutOfMemory { .. } => Fault::Memory,
                e => Fault::Other(e.to_string()),
            }));
        }
        found
    }
}

impl Drop for Watch {
    /// Scopes close in the reverse of their order.
    fn drop(&mut self) {
        while let Some(scope) = self.0.pop() {
            drop(scope);
        }
    }
}

/// Buffers made with their contents.
pub(crate) trait Filled {
    /// A buffer of `desc`'s contents. wgpu's own `create_buffer_init` panics where the device has no
    /// memory left or was lost; here the device's error is all that happens, for a [`Watch`] to catch.
    fn filled(&self, desc: &wgpu::util::BufferInitDescriptor<'_>) -> wgpu::Buffer;
}

impl Filled for wgpu::Device {
    fn filled(&self, desc: &wgpu::util::BufferInitDescriptor<'_>) -> wgpu::Buffer {
        let len = desc.contents.len();
        let size = (len as u64).next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT);
        let buffer = self.create_buffer(&wgpu::BufferDescriptor { label: desc.label, size, usage: desc.usage, mapped_at_creation: size > 0 });
        if size > 0
            && let Ok(mut mapped) = buffer.get_mapped_range_mut(..)
        {
            mapped.slice(..len).copy_from_slice(desc.contents);
            drop(mapped);
            buffer.unmap();
        }
        buffer
    }
}

#[cfg(not(target_arch = "wasm32"))]
static LOST: std::sync::Mutex<Vec<(wgpu::Device, String)>> = std::sync::Mutex::new(Vec::new());

#[cfg(not(target_arch = "wasm32"))]
fn lost_devices() -> std::sync::MutexGuard<'static, Vec<(wgpu::Device, String)>> {
    LOST.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Remember when `device` is lost. For devices the program makes for itself; a window's has a
/// callback of its own.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn watch_loss(device: &wgpu::Device) {
    let own = device.clone();
    device.set_device_lost_callback(move |reason, message| {
        lost_devices().push((own.clone(), format!("{reason:?}: {message}")));
    });
}

/// Why `device` can do no more work, when it was lost.
#[cfg(not(target_arch = "wasm32"))]
pub fn lost(device: &wgpu::Device) -> Option<String> {
    // The news of a loss waits for a poll.
    let _ = device.poll(wgpu::PollType::Poll);
    let why = lost_devices().iter().find(|(d, _)| d == device).map(|(_, why)| why.clone())?;
    Some(format!("the graphics card stopped working during the render ({}); the next render starts it again", why.trim_end_matches([' ', ':'])))
}

/// A browser's devices are its own: it reports their loss.
#[cfg(target_arch = "wasm32")]
pub fn lost(_: &wgpu::Device) -> Option<String> {
    None
}

/// `bytes` as megabytes, or gigabytes from a thousand of them.
pub(crate) fn size(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    if mb < 1000.0 { format!("{mb:.0} MB") } else { format!("{:.1} GB", mb / 1000.0) }
}

/// `n` with a comma between the thousands.
pub(crate) fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// What to do when no thing of a scene is to blame.
const ASK_LESS: &str = "Draw a smaller picture or a simpler scene.";

/// The three things of `scene` that take the most `triangles`, as a sentence, and what to do.
fn most_of(scene: &Scene3d, triangles: impl Fn(usize, &Mesh) -> usize) -> String {
    let list: Vec<String> = scene
        .largest(3, triangles)
        .iter()
        .filter(|c| c.triangles > 0)
        .map(|c| format!("{} x {} ({} triangles)", c.count, c.name, thousands(c.triangles)))
        .collect();
    if list.is_empty() {
        return ASK_LESS.into();
    }
    format!("The most of it: {}. Take some of them out or use simpler models.", list.join(", "))
}

/// The error of a scene that does not fit: `why` (what it needs and what there is) and what in it is
/// large, by the `triangles` each mesh takes.
pub(crate) fn too_big(scene: &Scene3d, why: &str, triangles: impl Fn(usize, &Mesh) -> usize) -> String {
    format!("the scene is too big for this graphics card: {why}. {}", most_of(scene, triangles))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ArchId;

    #[test]
    fn sizes_and_counts_read_well() {
        assert_eq!([size(268_435_456), size(438_681_600), size(2_147_483_648)], ["268 MB", "439 MB", "2.1 GB"]);
        assert_eq!([thousands(0), thousands(999), thousands(1000), thousands(8_030_656)], ["0", "999", "1,000", "8,030,656"]);
    }

    #[test]
    fn a_scene_that_does_not_fit_names_its_largest_things() {
        let mut wall = Mesh::new("wall", ArchId(1));
        wall.indices = vec![0; 3000];
        let scene = Scene3d { meshes: vec![wall], ..Default::default() };
        let said = too_big(&scene, "it needs 2 MB and has 1 MB", |_, m| m.triangle_count());
        assert!(said.contains("needs 2 MB and has 1 MB") && said.contains("1 x wall (1,000 triangles)"), "{said}");
        assert!(Fault::Memory.explain(Some(&scene)).contains("1 x wall"));
        assert!(Fault::Memory.explain(None).contains("no memory left"));
    }

    #[test]
    fn a_watch_catches_an_error_and_lets_go_of_the_device() {
        let Some((device, _)) = crate::gputest::shared_device() else { return };
        let bad = |size| {
            let usage = wgpu::BufferUsages::VERTEX;
            device.create_buffer(&wgpu::BufferDescriptor { label: Some("too long"), size, usage, mapped_at_creation: false })
        };
        let watch = Watch::on(&device);
        bad(device.limits().max_buffer_size + 4);
        let fault = watch.end();
        assert!(matches!(&fault, Some(Fault::Other(e)) if e.contains("too long")), "{fault:?}");
        // One that is dropped closes its scopes too.
        drop(Watch::on(&device));
        let watch = Watch::on(&device);
        bad(16);
        assert_eq!(watch.end(), None);
        assert_eq!(lost(&device), None);
    }
}
