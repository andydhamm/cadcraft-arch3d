//! What a graphics card says when it cannot: errors caught while work runs ([`Watch`]), devices that
//! were lost ([`lost`]), and the words for a scene that does not fit ([`too_big`]).

use crate::types::{Mesh, Scene3d};
use cadcraft_arch3d::copies::{Copies, WORTH_SHARING};
use cadcraft_arch3d::tally::Contributor;

/// An error a device raised.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// It had no memory left.
    Memory,
    /// Anything else, in its own words.
    Other(String),
}

impl Fault {
    /// The fault in a few words, for a step that is left out.
    pub(crate) fn brief(&self) -> String {
        match self {
            Fault::Memory => "the graphics card has not enough memory left".into(),
            Fault::Other(e) => e.trim().to_string(),
        }
    }

    /// The fault in words; for want of memory, with what takes the most of it in `scene`.
    pub fn explain(&self, scene: Option<&Scene3d>) -> String {
        match self {
            Fault::Memory => {
                let most = scene.map_or_else(
                    || ASK_LESS.into(),
                    |s| {
                        let copies = Copies::of(s, WORTH_SHARING);
                        most_of(s, |i, m| copies.kept_triangles(i, m))
                    },
                );
                format!("the graphics card has no memory left for this picture. {most}")
            }
            Fault::Other(e) => format!("the graphics card reported an error: {}", e.trim()),
        }
    }
}

/// Run `work` on `device`: its result, or what `work` or the device says went wrong. For work that can do with less
/// memory: without enough the caller tries again, or does without it.
pub(crate) fn attempt<T>(device: &wgpu::Device, work: impl FnOnce() -> Result<T, String>) -> Result<T, Fault> {
    let watch = Watch::on(device);
    let done = work();
    let fault = watch.end().or_else(|| done.as_ref().err().map(|e| Fault::Other(e.clone())));
    match fault {
        Some(fault) => {
            drop(done);
            // What the work held is free once the device has seen that nothing uses it.
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            Err(fault)
        }
        None => done.map_err(Fault::Other),
    }
}

/// The most that [`room`] counts.
pub(crate) const MUCH_ROOM: usize = 64;

/// How many pieces of 64 MB the card has memory for at this moment, up to [`MUCH_ROOM`]. That takes no time worth a word:
/// nothing is written to them.
pub(crate) fn room(device: &wgpu::Device) -> usize {
    let mut held = Vec::new();
    while held.len() < MUCH_ROOM {
        let watch = Watch::on(device);
        let usage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST;
        let piece = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 64 << 20, usage, mapped_at_creation: false });
        if watch.end().is_some() {
            break;
        }
        held.push(piece);
    }
    held.len()
}

/// The first of `pieces`, largest first, that `work` has the memory for.
pub(crate) fn as_large_as_fits<P, T>(pieces: impl IntoIterator<Item = P>, mut work: impl FnMut(P) -> Result<T, Fault>) -> Result<T, Fault> {
    let mut why = Fault::Memory;
    for piece in pieces {
        match work(piece) {
            Err(Fault::Memory) => why = Fault::Memory,
            done => return done,
        }
    }
    Err(why)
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

/// Two sizes in words that tell them apart.
fn sizes(more: u64, less: u64) -> [String; 2] {
    let plain = [size(more), size(less)];
    if plain[0] != plain[1] {
        return plain;
    }
    let exact = |bytes: u64| usize::try_from(bytes).map_or_else(|_| size(bytes), |n| format!("{} bytes", thousands(n)));
    [exact(more), exact(less)]
}

/// That `what` of a scene takes `need` bytes, more than the `most` of one buffer.
pub(crate) fn no_piece(what: &str, need: u64, most: u64) -> String {
    let [need, most] = sizes(need, most);
    format!("its {what} take {need} and one piece of the card's memory holds at most {most}")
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
    let found: Vec<Contributor> = scene.largest(3, triangles).into_iter().filter(|c| c.triangles > 0).collect();
    if found.is_empty() {
        return ASK_LESS.into();
    }
    let words = |c: &Contributor| {
        let held = if c.shared { ", held once for their copies" } else { "" };
        format!("{} x {} ({} triangles{held})", c.count, c.name, thousands(c.triangles))
    };
    // Taking out one of many copies frees next to nothing.
    let what_to_do = if found.iter().any(|c| c.shared) {
        "Use simpler models, or fewer different ones: a copy more or less makes no difference"
    } else {
        "Take some of them out or use simpler models"
    };
    format!("The most of it: {}. {what_to_do}.", found.iter().map(words).collect::<Vec<_>>().join(", "))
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
        assert_eq!(sizes(438_681_600, 268_435_456), ["439 MB", "268 MB"]);
        assert_eq!(sizes(268_435_488, 268_435_456), ["268,435,488 bytes", "268,435,456 bytes"], "sizes that round alike are told apart");
    }

    #[test]
    fn work_is_done_in_smaller_pieces_when_memory_is_short() {
        let run = |most: u32, broken: bool| {
            let mut tried = Vec::new();
            let done = as_large_as_fits([800, 400, 200], |piece| {
                tried.push(piece);
                match piece {
                    400 if broken => Err(Fault::Other("broken".into())),
                    p if p > most => Err(Fault::Memory),
                    p => Ok(p),
                }
            });
            (done, tried)
        };
        assert_eq!(run(900, false), (Ok(800), vec![800]));
        assert_eq!(run(250, false), (Ok(200), vec![800, 400, 200]));
        assert_eq!(run(100, false), (Err(Fault::Memory), vec![800, 400, 200]));
        assert_eq!(run(100, true), (Err(Fault::Other("broken".into())), vec![800, 400]), "smaller pieces do not mend another fault");
    }

    #[test]
    fn an_attempt_reports_what_the_device_and_the_work_say() {
        let Some(gpu) = crate::gputest::shared_compute() else { return };
        assert_eq!(attempt(&gpu.device, || Ok(3)), Ok(3));
        assert_eq!(attempt::<()>(&gpu.device, || Err("no".into())), Err(Fault::Other("no".into())));
        let too_large = gpu.device.limits().max_buffer_size + 4;
        let desc = wgpu::BufferDescriptor { label: None, size: too_large, usage: wgpu::BufferUsages::STORAGE, mapped_at_creation: false };
        assert!(attempt(&gpu.device, || Ok(gpu.device.create_buffer(&desc))).is_err());
        assert_eq!(attempt(&gpu.device, || Ok(4)), Ok(4), "the device goes on");
    }

    #[test]
    fn copies_held_once_are_not_to_be_thinned_out() {
        let scene = crate::copies_tests::garden(60);
        let copies = Copies::of(&scene, 1);
        let said = too_big(&scene, "why", |i, m| copies.kept_triangles(i, m));
        assert!(said.contains("10 x Bush (136 triangles, held once for their copies)"), "{said}");
        assert!(said.contains("simpler models") && !said.contains("some of them out"), "{said}");
        let said = too_big(&scene, "why", |_, m| m.triangle_count());
        assert!(said.contains("10 x Bush (1,360 triangles)") && said.contains("some of them out"), "{said}");
    }

    #[test]
    fn a_scene_that_does_not_fit_names_its_largest_things() {
        let mut wall = Mesh::new("wall", ArchId(1));
        wall.indices = vec![0; 3000].into();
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
