//! A scene brought onto the card while the window goes on. The house itself, and what an edit changed, are small and go
//! at once. Models by the hundred and the pictures of materials take seconds: they are made beside the window, on a
//! thread where there are threads, else a little in every frame. Until they are there a frame draws the scene without
//! them ([`Settled::scene`]), so a picture never shows anything but the scene as it is now.
//!
//! Whoever needs the whole scene at once (a render, an export, a test) draws it as ever: only [`Offscreen::settle`]
//! leaves anything out, and only for a renderer that was told to work beside the window ([`Offscreen::work_beside`]).

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use cadcraft_arch3d::ArchId;
use cadcraft_arch3d::pick::field::Field;
use web_time::Instant as Clock;

use crate::backdrop::BackdropPass;
use crate::edges::{EdgeLines, EdgePass, ToFind};
use crate::environment::Environment;
use crate::faults::{Fault, Watch};
use crate::frame_look::MeterView;
use crate::lit::SkyMirror;
use crate::lit_frame::Lighting;
use crate::offscreen::{NoRoom, Offscreen, Style, extra_meshes};
use crate::pipeline::Plan;
use crate::probes::{GridJob, GridKey, GridParcel, ProbeOptions, RoomGrid};
use crate::sky_map::{self, SkyTexture};
use crate::slabs::{self, Key, Lists, Spot};
use crate::textures::{Making, MaterialLayers, MaterialTextures};
use crate::types::{Mesh, Scene3d};

/// What a frame does itself before it leaves the rest for later.
#[derive(Clone, Copy, Debug)]
pub struct FrameShare {
    /// Bytes of geometry that go onto the card while the frame waits.
    pub geometry: u64,
    /// Bytes of the house itself that do: it comes first, whatever it takes.
    pub house: u64,
    /// Bytes of pictures that are made while the frame waits.
    pub pictures: u64,
    /// Corners under the light meter's rays that are looked at while the frame waits.
    pub corners: usize,
    /// Seconds between two frames that show more than the one before: every one of them lights the scene anew.
    pub pause: f64,
    /// Seconds of a frame that go into the work where there are no threads.
    pub seconds: f64,
}

impl Default for FrameShare {
    /// Each takes some hundredths of a second at most.
    fn default() -> Self {
        FrameShare { geometry: 24 << 20, house: 96 << 20, pictures: 12 << 20, corners: 200_000, pause: 0.4, seconds: 0.012 }
    }
}

impl FrameShare {
    /// Everything but the house itself is left for later, for tests.
    pub fn none() -> Self {
        FrameShare { geometry: 0, pictures: 0, corners: 0, pause: 0.0, seconds: 0.0, ..Default::default() }
    }
}

/// The program ends: no thread starts anything on the card any more.
static ENDING: AtomicBool = AtomicBool::new(false);
/// The threads that are using the card.
static USING: AtomicUsize = AtomicUsize::new(0);

/// Have every thread stop using the card, and wait for them for `most` at most: a driver does not like to be unloaded
/// under a thread's feet. For the program's last step.
#[cfg(not(target_arch = "wasm32"))]
pub fn end_threads(most: std::time::Duration) {
    ENDING.store(true, Ordering::SeqCst);
    let start = Clock::now();
    while USING.load(Ordering::SeqCst) > 0 && start.elapsed() < most {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// Bytes of a sky's picture that is made within a frame: a generated sky, which is another one for every step of the sun.
const SMALL_SKY: u64 = 1 << 20;

/// Seconds between two frames that show more, as a multiple of what such a frame takes.
pub const PAUSES: f64 = 3.0;

/// Seconds of a frame on a card that is slow.
const SLOW: f64 = 0.6;

/// Corners whose trees are made between two looks at whether anybody waits for them.
const GROWN_AT_A_TIME: usize = 100_000;

/// Told from any thread that there is something new to draw.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Something to be made for the card.
enum Job {
    Slabs(VecDeque<Vec<Lists>>),
    Pictures(Box<Making>, MaterialLayers, Arc<Scene3d>, wgpu::BindGroupLayout),
    /// The trees under the light meter's rays, a row of them at a time, then the others, from this one on.
    Field(Arc<Field>, Option<(MeterView, u32)>, usize),
    Sky(Arc<Environment>),
    /// Portions of meshes, and those among them whose edges are still wanted.
    Edges(Vec<ToFind>, Wanted),
    /// The probe grids of one whole scene, a probe at a time.
    Grids(Box<GridJob>),
}

type Wanted = Arc<Mutex<HashSet<u64>>>;

/// What a grids job was begun for, before the scene is hashed: (scene key, revision,
/// number of meshes, light key). A camera renamed or a note moved changes the scene
/// key but not the content the job's first step hashes, so the done grids stay.
pub(crate) type PendingKey = (u64, u64, usize, u64);

/// What a job makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Slabs,
    Pictures,
    Field,
    Sky,
    Edges,
    Grids,
}

/// What came of it.
enum Parcel {
    Slab(Vec<Key>, Result<Vec<Spot>, Fault>),
    Pictures(MaterialLayers, MaterialTextures),
    Field(Arc<Field>),
    /// The pictures of the environment of this key: what metal mirrors, and what is seen behind the model.
    Sky(u64, Option<SkyMirror>, Option<SkyTexture>),
    Edges(Vec<(u64, EdgeLines)>),
    /// One room's probe grid after one pass, for the grids of `key` (job `gen`).
    GridPass(GridKey, usize, u32, RoomGrid, usize),
    /// The rooms of `key`, joined by what their probes see of one another (job `gen`).
    GridsShape(GridKey, Vec<Vec<usize>>, usize),
    /// The grids of `key` are all there (job `gen`).
    GridsDone(GridKey, usize),
    /// Traces of the grids of `key` are in: news, not a new picture (job `gen`).
    GridsProgress(GridKey, usize),
    /// The content key the running grids job hashed for itself (job `gen`).
    GridsKey(GridKey, usize),
    /// The job that made it failed: why, when that is known.
    Lost(Kind, Option<Fault>),
}

impl Job {
    fn kind(&self) -> Kind {
        match self {
            Job::Slabs(_) => Kind::Slabs,
            Job::Pictures(..) => Kind::Pictures,
            Job::Field(..) => Kind::Field,
            Job::Sky(_) => Kind::Sky,
            Job::Edges(..) => Kind::Edges,
            Job::Grids(_) => Kind::Grids,
        }
    }

    /// Do some of it: what is finished, and whether there is more to do.
    fn step(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> (Option<Parcel>, bool) {
        match self {
            Job::Slabs(left) => {
                let Some(lists) = left.pop_front() else { return (None, false) };
                let keys = lists.iter().map(Lists::key).collect();
                let made = slabs::make(device, lists);
                // Not waited for: another piece follows when the card has had time for this one.
                queue.submit([]);
                (Some(Parcel::Slab(keys, made)), !left.is_empty())
            }
            Job::Pictures(making, layers, scene, layout) => {
                if !making.step(device, queue, scene) {
                    return (None, true);
                }
                let layers = std::mem::take(layers);
                let empty = Box::new(Making::new(device, MaterialLayers::default()));
                let made = std::mem::replace(making, empty).finish(device, layout, scene);
                (Some(Parcel::Pictures(layers, made)), false)
            }
            Job::Sky(env) => {
                let mirror = SkyMirror::of(device, queue, env);
                let (behind, _) = SkyTexture::renewed(None, device, queue, env);
                (Some(Parcel::Sky(env.key, mirror, behind)), false)
            }
            Job::Edges(left, wanted) => {
                let some = left.pop().unwrap_or_default();
                let wanted = |key: &u64| wanted.lock().unwrap_or_else(PoisonError::into_inner).contains(key);
                let some = some.into_iter().filter(|(key, _)| wanted(key));
                let found = some.map(|(key, meshes)| (key, EdgeLines::of(device, &meshes))).collect();
                (Some(Parcel::Edges(found)), !left.is_empty())
            }
            Job::Grids(job) => {
                let (parcel, more) = job.step();
                let generation = job.own();
                let parcel = parcel.map(|parcel| match parcel {
                    GridParcel::Room(key, room, pass, grid) => Parcel::GridPass(key, room, pass, grid, generation),
                    GridParcel::Shape(key, shape) => Parcel::GridsShape(key, shape, generation),
                    GridParcel::Done(key) => Parcel::GridsDone(key, generation),
                    GridParcel::Progress(key) => Parcel::GridsProgress(key, generation),
                    GridParcel::Key(key) => Parcel::GridsKey(key, generation),
                });
                (parcel, more)
            }
            Job::Field(field, rows, next) => match rows.take() {
                Some((view, row)) if row < crate::frame_look::METER_ROWS => {
                    view.warm(field, row);
                    *rows = Some((view, row + 1));
                    (None, true)
                }
                Some(_) => (Some(Parcel::Field(field.clone())), true),
                None => {
                    *next = field.grow(*next, GROWN_AT_A_TIME);
                    (None, *next < field.len())
                }
            },
        }
    }
}

/// [`Job::step`], whatever goes wrong in it.
fn step(job: &mut Job, device: &wgpu::Device, queue: &wgpu::Queue) -> (Option<Parcel>, bool) {
    let watch = Watch::on(device);
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job.step(device, queue)));
    match (done, watch.end()) {
        (Ok(done), None) => done,
        (_, why) => (Some(Parcel::Lost(job.kind(), why)), false),
    }
}

/// The work beside the window, and all that is still to come of it. Nothing else says that something is on its way: with
/// a new one in its place ([`Beside::anew`]) nobody waits for anything any more.
pub(crate) struct Beside {
    wake: Wake,
    share: FrameShare,
    /// Work on threads; else in [`Offscreen::settle`], a little in every frame.
    threads: bool,
    jobs: VecDeque<Job>,
    sender: Sender<Parcel>,
    /// Locked by nobody else: a renderer may be looked at from several threads.
    parcels: Mutex<Receiver<Parcel>>,
    /// Tells the threads that nobody waits for them any more.
    given_up: Arc<AtomicBool>,
    /// The geometry that is being made, held so that its addresses stay its own.
    on_the_way: HashMap<Key, Lists>,
    /// The meshes whose edges are being found: those the last scene with lines lacks.
    edges: Wanted,
    /// The sky whose pictures are being made, and the one the frame does without until they are there.
    sky: Option<u64>,
    without_sky: Option<Arc<Environment>>,
    /// What has failed for this drawing: that is no longer done beside the window.
    refused: Vec<Kind>,
    /// Pictures are being made, or trees.
    pictures: bool,
    field: bool,
    /// Pictures that are made. What is on the card names its pictures by their places in the old ones, so these are taken
    /// when the scene is put together again, not before.
    pictures_here: Option<(MaterialLayers, MaterialTextures)>,
    /// Counts what arrived, so that a frame that shows more has a key of its own.
    arrived: u64,
    /// Something arrived that no frame shows yet, and when the last one took in anything.
    news: bool,
    last: Option<Clock>,
    /// Seconds a frame takes that draws the scene anew ([`Offscreen::redraw_takes`]).
    redraw: f64,
    /// Something arrived that changes how what is shown looks.
    visible: bool,
    /// The drawing (`drawing` of [`Offscreen::settle`]), the ground, the meshes and the key of the last scene that lacked something.
    partial: Option<(u64, bool, usize, u64)>,
    /// The next scene that is asked for is drawn at once.
    at_once: bool,
    /// Something went wrong for this scene: it is drawn as it would be without this, which says what.
    failed: Option<(u64, bool)>,
    /// The drawing and the ground of the last frame, and those the card was too full for.
    drawing: (u64, bool),
    too_full: Option<(u64, bool)>,
    settled: Option<((u64, bool), Settled)>,
    /// The probe grids being solved, and what of them has been shown.
    grids: Option<GridsState>,
    /// The done grids of the scene before, kept while a newer solve runs: rooms that
    /// still exist by their id keep their light until the new grids are there.
    grids_before: Option<GridsState>,
    /// What the grids job was begun for, before its first step hashes the scene:
    /// (scene key, revision, number of meshes, light key). The content key follows
    /// in [`Beside::grids_key`], worked out beside the window, once.
    pending: Option<PendingKey>,
    /// The content key of the grids job that is running or has finished.
    grids_key: Option<GridKey>,
    /// Bumped when a new key takes the grids job's place; the job checks it each step.
    grids_gen: Arc<AtomicUsize>,
    /// The generation of the grids job now running: parcels of any other are dropped.
    grids_own: Option<usize>,
    /// Counts what has been shown of the grids, so a frame that shows more has a key of its own.
    grids_version: u64,
}

/// The probe grids of one scene and light, as far as they have been shown.
struct GridsState {
    key: GridKey,
    /// The rooms, joined by what their probes see of one another: a pass shows for a group only
    /// when every room of it has that pass. `None` until the traces are in.
    components: Option<Vec<Vec<usize>>>,
    /// What has arrived for each room, the last two passes only.
    pending: Vec<Vec<(u32, RoomGrid)>>,
    /// What the frame shows for each room, when it has a pass.
    shown: Vec<Option<RoomGrid>>,
    /// The pass `shown` holds for each room.
    shown_pass: Vec<u32>,
    done: bool,
}

impl GridsState {
    fn new(key: GridKey, rooms: usize) -> Self {
        GridsState { key, components: None, pending: vec![Vec::new(); rooms], shown: vec![None; rooms], shown_pass: vec![0; rooms], done: false }
    }

    /// Put away one room's pass; whether a whole joined group now shows it.
    fn arrive(&mut self, room: usize, pass: u32, grid: RoomGrid) -> bool {
        let Some(slot) = self.pending.get_mut(room) else { return false };
        slot.push((pass, grid));
        if slot.len() > 2 {
            slot.remove(0);
        }
        let Some(components) = &self.components else { return false };
        let mut shown_any = false;
        for group in components.iter().filter(|g| g.contains(&room)) {
            let pass = group.iter().filter_map(|r| self.pending.get(*r)?.last().map(|(p, _)| *p)).min();
            let Some(pass) = pass.filter(|p| group.iter().all(|r| self.pending.get(*r).is_some_and(|s| s.iter().any(|(q, _)| *q == *p)))) else {
                continue;
            };
            if group.iter().any(|r| self.shown_pass[*r] >= pass) {
                continue;
            }
            for r in group {
                if let Some((_, grid)) = self.pending[*r].iter().find(|(q, _)| *q == pass) {
                    self.shown[*r] = Some(grid.clone());
                    self.shown_pass[*r] = pass;
                    shown_any = true;
                }
            }
        }
        shown_any
    }
}

/// A scene as far as it can be drawn.
#[derive(Clone)]
pub struct Settled {
    /// The scene, or what of it is on the card.
    pub scene: Arc<Scene3d>,
    /// The key to draw it with.
    pub key: u64,
    /// How many furnishings it lacks; pictures of the house may be missing with none.
    pub lacks: usize,
    /// Nothing is missing.
    pub whole: bool,
}

impl Settled {
    /// All of `scene` under its `key`: whoever draws it waits for all of it.
    pub fn whole(scene: &Arc<Scene3d>, key: u64) -> Self {
        Settled { scene: scene.clone(), key, lacks: 0, whole: true }
    }
}

impl Drop for Beside {
    fn drop(&mut self) {
        self.given_up.store(true, Ordering::Relaxed);
    }
}

impl Beside {
    /// What a frame shows of the grids is another than before: it is drawn again, with its own texture.
    fn show_grids(&mut self) {
        self.grids_version += 1;
        self.news = true;
        self.visible = true;
    }

    fn new(wake: Wake, threads: bool, share: FrameShare) -> Self {
        let (sender, parcels) = channel();
        Beside {
            wake,
            share,
            threads,
            jobs: VecDeque::new(),
            sender,
            parcels: Mutex::new(parcels),
            given_up: Arc::new(AtomicBool::new(false)),
            on_the_way: HashMap::new(),
            edges: Wanted::default(),
            sky: None,
            without_sky: None,
            refused: Vec::new(),
            pictures: false,
            field: false,
            pictures_here: None,
            arrived: 0,
            news: false,
            last: None,
            redraw: 0.0,
            visible: false,
            partial: None,
            at_once: false,
            failed: None,
            drawing: Default::default(),
            too_full: None,
            settled: None,
            grids: None,
            grids_before: None,
            pending: None,
            grids_key: None,
            grids_gen: Arc::new(AtomicUsize::new(0)),
            grids_own: None,
            grids_version: 0,
        }
    }

    /// One like this that waits for nothing. Dropped, this one gives up what is being made.
    fn anew(&self) -> Self {
        // A grids job that is still going stops at its next step.
        self.grids_gen.fetch_add(1, Ordering::Relaxed);
        let mut anew = Beside::new(self.wake.clone(), self.threads, self.share);
        (anew.redraw, anew.drawing) = (self.redraw, self.drawing);
        anew.refused.clone_from(&self.refused);
        anew
    }

    /// Whether anything of the scene is on its way. The edges are not counted: they are a detail of some styles.
    fn waits(&self) -> bool {
        !self.on_the_way.is_empty() || self.pictures || self.pictures_here.is_some() || self.field || self.without_sky.is_some()
    }

    /// Corners of new meshes whose edges a frame finds itself.
    pub(crate) fn edges_at_once(&self) -> usize {
        if self.failed.is_some() || self.refused.contains(&Kind::Edges) { usize::MAX } else { self.share.corners }
    }

    /// Find the edges of `meshes`, on several threads, but for those that are on their way. Others are no longer looked for.
    pub(crate) fn find_edges(&mut self, mut meshes: ToFind, device: &wgpu::Device, queue: &wgpu::Queue) {
        let now: HashSet<u64> = meshes.iter().map(|(key, _)| *key).collect();
        let before = std::mem::replace(&mut *self.edges.lock().unwrap_or_else(PoisonError::into_inner), now);
        meshes.retain(|(key, _)| !before.contains(key));
        // The large ones first, each to the thread with the least to do, in portions that show some progress.
        let corners = |m: &(u64, Vec<Mesh>)| m.1.iter().map(|m| m.indices.len()).sum::<usize>();
        meshes.sort_by_key(|m| std::cmp::Reverse(corners(m)));
        let mut shares: Vec<(usize, Vec<ToFind>)> = (0..cadcraft_arch3d::at_once::threads()).map(|_| (0, Vec::new())).collect();
        for mesh in meshes {
            let n = corners(&mesh);
            let Some((sum, share)) = shares.iter_mut().min_by_key(|(sum, _)| *sum) else { return };
            match share.last_mut().filter(|p| p.iter().map(corners).sum::<usize>() + n <= self.share.corners) {
                Some(portion) => portion.push(mesh),
                None => share.push(vec![mesh]),
            }
            *sum += n;
        }
        for (_, share) in shares.into_iter().filter(|(_, s)| !s.is_empty()) {
            self.begin(Job::Edges(share, self.edges.clone()), device, queue);
        }
    }

    /// Begin `job`. Without a thread for it, it is done in the frames.
    fn begin(&mut self, job: Job, device: &wgpu::Device, queue: &wgpu::Queue) {
        if !self.threads {
            self.jobs.push_back(job);
            return (self.wake)();
        }
        self.on_a_thread(job, device, queue);
    }

    /// A browser has no threads, and what stands for the card there cannot leave its own.
    #[cfg(target_arch = "wasm32")]
    fn on_a_thread(&mut self, job: Job, _: &wgpu::Device, _: &wgpu::Queue) {
        self.jobs.push_back(job);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn on_a_thread(&mut self, job: Job, device: &wgpu::Device, queue: &wgpu::Queue) {
        let (device, queue, sender, wake, given_up) = (device.clone(), queue.clone(), self.sender.clone(), self.wake.clone(), self.given_up.clone());
        let job = Arc::new(Mutex::new(Some(job)));
        let handed = job.clone();
        let work = move || {
            let Some(mut job) = handed.lock().ok().and_then(|mut j| j.take()) else { return };
            let mut more = true;
            while more && !given_up.load(Ordering::Relaxed) {
                let on_the_card = !matches!(job, Job::Field(..));
                USING.fetch_add(usize::from(on_the_card), Ordering::SeqCst);
                if ENDING.load(Ordering::SeqCst) {
                    USING.fetch_sub(usize::from(on_the_card), Ordering::SeqCst);
                    return;
                }
                let (parcel, left) = step(&mut job, &device, &queue);
                USING.fetch_sub(usize::from(on_the_card), Ordering::SeqCst);
                more = left;
                if let Some(parcel) = parcel {
                    if sender.send(parcel).is_err() {
                        return;
                    }
                    wake();
                }
            }
        };
        if std::thread::Builder::new().name("cadcraft-view3d".into()).spawn(work).is_err() {
            self.threads = false;
            self.jobs.extend(job.lock().ok().and_then(|mut j| j.take()));
            (self.wake)();
        }
    }

    /// Without threads: work for a little while.
    fn work(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let start = Clock::now();
        while let Some(job) = self.jobs.front_mut() {
            let (parcel, more) = step(job, device, queue);
            if !more {
                self.jobs.pop_front();
            }
            if let Some(parcel) = parcel {
                let _ = self.sender.send(parcel);
            }
            if start.elapsed().as_secs_f64() > self.share.seconds {
                break;
            }
        }
        if !self.jobs.is_empty() {
            (self.wake)();
        }
    }
}

impl Offscreen {
    /// Make what takes long beside the window from now on ([`Offscreen::settle`]); `wake` is told when there is more to
    /// draw. With `threads` false the frames do the work, as in a browser. `share` is what a frame does itself.
    pub fn work_beside(&mut self, wake: Wake, threads: bool, share: FrameShare) {
        self.beside = Some(Beside::new(wake, threads && !cfg!(target_arch = "wasm32"), share));
    }

    /// Whether [`Offscreen::work_beside`] was called.
    pub fn works_beside(&self) -> bool {
        self.beside.is_some()
    }

    /// Whether the last frame in `style` drew a scene without some of its edges, or lamps without some shadows: the next
    /// frames bring them. A card that draws no scene lacks nothing.
    pub fn lacks_details(&self, style: Style) -> bool {
        let edges = || style.has_lines() && self.edges.as_ref().is_some_and(EdgePass::lacks);
        (self.shadows_behind() > 0 || edges() || (style.takes_grids() && self.grids_pending())) && self.problem().is_none()
    }

    /// Whether probe grids are on their way for a style that takes them, and not yet done.
    pub fn grids_pending(&self) -> bool {
        self.beside.as_ref().is_some_and(|b| {
            b.pending.is_some() && !b.refused.contains(&Kind::Grids) && !b.grids.as_ref().is_some_and(|g| g.done && b.grids_key == Some(g.key))
        })
    }

    /// The probe grids shown so far for the job begun under `pending`, with whether the
    /// new grids are done and what has been shown. While a newer solve runs, rooms that
    /// have no pass yet show the previous done grids of the same room id. The content
    /// key is looked up, not hashed here.
    pub(crate) fn beside_grids(&self, pending: PendingKey) -> Option<(Arc<Vec<RoomGrid>>, bool, u64)> {
        let b = self.beside.as_ref()?;
        let g = b.grids.as_ref().filter(|g| b.pending == Some(pending) || b.grids_key == Some(g.key))?;
        let shown = if g.done {
            g.shown.iter().flatten().cloned().collect()
        } else {
            let mut merged: Vec<RoomGrid> =
                b.grids_before.as_ref().and_then(|prev| prev.done.then(|| prev.shown.iter().flatten().cloned().collect())).unwrap_or_default();
            for grid in g.shown.iter().flatten() {
                match merged.iter_mut().find(|m| m.room == grid.room) {
                    Some(slot) => *slot = grid.clone(),
                    None => merged.push(grid.clone()),
                }
            }
            merged
        };
        Some((Arc::new(shown), g.done, b.grids_version))
    }

    /// The done grids of the scene before, for a metered frame whose newer grids are
    /// not done yet: the old exposure stays until the new grids are done.
    pub(crate) fn beside_previous_grids(&self) -> Option<Arc<Vec<RoomGrid>>> {
        let b = self.beside.as_ref()?;
        let shown = b
            .grids_before
            .as_ref()
            .filter(|g| g.done)
            .or_else(|| b.grids.as_ref().filter(|g| g.done))
            .map(|g| g.shown.iter().flatten().cloned().collect::<Vec<_>>())?;
        Some(Arc::new(shown))
    }

    /// Changes when a frame of the same scene in the same `style` would show more details than the last one.
    pub fn details(&self, style: Style) -> u64 {
        let edges = self.edges.as_ref().filter(|_| style.has_lines()).map_or(0, EdgePass::version);
        let grids = self.beside.as_ref().map_or(0, |b| b.grids_version.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        self.shadows_behind() as u64 ^ edges << 16 ^ self.failures << 40 ^ grids
    }

    /// Counts what arrived: while it changes, the view gets further.
    pub fn arrived(&self) -> u64 {
        self.parcels
    }

    /// Wait for nothing any more: the next scene is drawn at once, as without [`Offscreen::work_beside`]. That
    /// does all that is missing, or says what is wrong and when it is tried again. When the grids were what was
    /// waited for, they are refused for this drawing: the flat light stays, and the word is said once.
    pub fn draw_at_once(&mut self) {
        let Some(mut beside) = self.beside.take() else { return };
        let waiting_for_grids = beside.pending.is_some()
            && !beside.grids.as_ref().is_some_and(|g| g.done && beside.grids_key == Some(g.key))
            && !beside.refused.contains(&Kind::Grids);
        self.give_up(&mut beside);
        if waiting_for_grids {
            beside.refused.push(Kind::Grids);
            if self.notice.is_none() {
                self.notice = Some(String::new());
            }
        }
        self.beside = Some(beside);
    }

    /// Give up what is being made beside the window, without refusing the grids: a whole scene
    /// drawn at once starts them again under its own key.
    fn draw_at_once_quiet(&mut self) {
        if let Some(mut beside) = self.beside.take() {
            self.give_up(&mut beside);
            self.beside = Some(beside);
        }
    }

    /// The card was too full for the scene: it is brought whole from now on, when it is tried again, and not in steps, of
    /// which the first ones would succeed every time.
    pub(crate) fn draw_whole_or_not(&mut self, ground: bool) {
        if let Some(mut beside) = self.beside.take() {
            if beside.too_full.is_none() {
                self.give_up(&mut beside);
                beside.at_once = false;
            }
            beside.too_full = Some((beside.drawing.0, ground));
            self.beside = Some(beside);
        }
    }

    /// What a refused scene of `key` has its pauses for: the drawing, whatever is added to it.
    pub(crate) fn turn(&self, key: (u64, bool)) -> (u64, bool) {
        self.beside.as_ref().map_or(key, |b| (b.drawing.0, key.1))
    }

    /// The scene that was asked for cannot be brought in steps.
    fn whole_at_once(&mut self, beside: &mut Beside, scene: &Arc<Scene3d>, asked: (u64, bool)) -> Settled {
        self.give_up(beside);
        (beside.at_once, beside.failed) = (false, Some(asked));
        Settled::whole(scene, asked.0)
    }

    fn give_up(&mut self, beside: &mut Beside) {
        *beside = beside.anew();
        beside.at_once = true;
        self.edges = None;
        self.meter.give_up();
        self.failures += 1;
    }

    /// Tell how many seconds a frame takes that draws the scene anew. On a slow card new things show less often, so that
    /// most of the time goes into bringing them.
    pub fn redraw_takes(&mut self, seconds: f64) {
        if let Some(b) = &mut self.beside {
            b.redraw = seconds;
        }
    }

    /// Whether drawing the scene again for every few lamps would take longer than their shadows do.
    pub(crate) fn redraws_slowly(&self) -> bool {
        self.beside.as_ref().is_some_and(|b| b.redraw > SLOW)
    }

    /// Give up what is being made and what is on the card: another drawing is shown.
    pub fn forget_scene(&mut self) {
        if let Some(b) = &mut self.beside {
            // Another drawing may do better.
            b.refused.clear();
            self.beside = Some(b.anew());
        }
        self.meshes = None;
        self.edges = None;
        self.stock.clear();
        self.finder = Default::default();
        self.meter = Default::default();
    }

    /// `scene` as far as it can be drawn now, for a frame with the ground quad when `ground`. What is missing is on its
    /// way. `metered` when the frame sets its exposure by what it sees ([`MeterView::of`]): the scene is not whole before the
    /// meter has looked at it. `drawing` is `key` without what tells apart scenes to which only things were added.
    pub fn settle(
        &mut self,
        scene: &Arc<Scene3d>,
        (key, drawing): (u64, u64),
        ground: bool,
        lighting: &Lighting,
        metered: Option<MeterView>,
    ) -> Settled {
        self.settle_with_probes(scene, (key, drawing), ground, lighting, metered, None)
    }

    /// [`settle`], but the probe grids are solved on `probe_scene` when given (the unfiltered
    /// scene a cutaway hides walls from): light does not come in through hidden walls.
    pub fn settle_with_probes(
        &mut self,
        scene: &Arc<Scene3d>,
        (key, drawing): (u64, u64),
        ground: bool,
        lighting: &Lighting,
        metered: Option<MeterView>,
        probe_scene: Option<&Arc<Scene3d>>,
    ) -> Settled {
        let (asked, whole) = ((key, ground), Settled::whole(scene, key));
        self.take_in();
        let Some(mut beside) = self.beside.take() else { return whole };
        if std::mem::take(&mut beside.at_once) {
            beside.failed = Some(asked);
        }
        beside.drawing = (drawing, ground);
        // Until the card has room, the scene comes whole or not at all, also when models were added to it.
        match &mut self.refused {
            Some(refused) if beside.too_full == Some(beside.drawing) => (refused.key, beside.failed) = (asked, Some(asked)),
            _ => beside.too_full = None,
        }
        // Every whole scene starts its grids, drawn at once or in steps: the meter's field has
        // landed with it either way. A lost card starts nothing.
        let settled = if beside.failed == Some(asked) {
            if lighting.look.bounce_light {
                self.start_grids(&mut beside, probe_scene.unwrap_or(scene), key, lighting);
            }
            whole
        } else if crate::faults::lost(&self.device).is_some() {
            beside = beside.anew();
            whole
        } else {
            self.settle_sky(&mut beside, lighting.environment.as_ref());
            let settled = self.settle_with(&mut beside, scene, (key, drawing), ground, metered);
            if settled.whole && lighting.look.bounce_light {
                self.start_grids(&mut beside, probe_scene.unwrap_or(scene), key, lighting);
            }
            settled
        };
        // Until the whole scene is there, the exposure is that of what the meter knows.
        self.meter.hold = !settled.whole;
        self.beside = Some(beside);
        settled
    }

    /// Without threads do some of the work, and put away what is finished.
    fn take_in(&mut self) {
        let Some(beside) = &mut self.beside else { return };
        beside.work(&self.device, &self.queue);
        let arrived: Vec<Parcel> = beside.parcels.get_mut().unwrap_or_else(PoisonError::into_inner).try_iter().collect();
        for parcel in arrived {
            self.parcels += 1;
            if let Err((kind, why)) = self.put_away(parcel) {
                self.refuse_beside(kind, why);
                // What else arrived was for a scene that is now drawn at once.
                return self.draw_at_once_quiet();
            }
        }
    }

    /// Work of `kind` failed: for this drawing it is done in the frames from now on. The first time that is worth a word.
    fn refuse_beside(&mut self, kind: Kind, why: Option<Fault>) {
        let Some(beside) = &mut self.beside else { return };
        if beside.refused.is_empty() {
            self.notice = Some(why.map_or_else(String::new, |f| f.brief()));
        }
        if !beside.refused.contains(&kind) {
            beside.refused.push(kind);
        }
    }

    /// Why something could not be made beside the window, the first time that happens to a drawing; empty when nobody knows.
    pub fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    /// Put away what arrived; the work that failed and why when that arrived.
    fn put_away(&mut self, parcel: Parcel) -> Result<(), (Kind, Option<Fault>)> {
        let Some(beside) = &mut self.beside else { return Ok(()) };
        // Grid parcels of a scene that is no longer asked for are dropped; a published pass
        // is news, the rest is not.
        if let Parcel::GridPass(key, room, pass, grid, generation) = &parcel {
            if beside.grids_own != Some(*generation) {
                return Ok(());
            }
            if beside.grids_key != Some(*key) {
                return Ok(());
            }
            if let Some(state) = &mut beside.grids {
                if state.arrive(*room, *pass, grid.clone()) {
                    beside.show_grids();
                }
            }
            return Ok(());
        }
        if let Parcel::GridsShape(key, shape, generation) = &parcel {
            if beside.grids_own != Some(*generation) {
                return Ok(());
            }
            if beside.grids_key == Some(*key) && beside.grids.as_ref().is_none_or(|g| g.key != *key) {
                if let Some(old) = beside.grids.take() {
                    if old.done {
                        beside.grids_before = Some(old);
                    }
                }
                let mut state = GridsState::new(*key, shape.iter().map(Vec::len).sum());
                state.components = Some(shape.clone());
                beside.grids = Some(state);
            }
            return Ok(());
        }
        if let Parcel::GridsDone(key, generation) = &parcel {
            if beside.grids_own != Some(*generation) {
                return Ok(());
            }
            if beside.grids_before.as_ref().is_some_and(|g| g.done && g.key == *key) {
                // The content is the grids of the scene before: bring them back.
                beside.grids = beside.grids_before.take();
                beside.grids_key = Some(*key);
                beside.show_grids();
                return Ok(());
            }
            if beside.grids.as_ref().is_some_and(|g| g.done && g.key == *key) {
                // The content is the grids already there: the job ended without solving.
                // Keep `pending`: the done check is what makes this not pending, and
                // `start_grids` must not begin the job again on the next frame.
                beside.grids_key = Some(*key);
                return Ok(());
            }
            if beside.grids_key == Some(*key) {
                match &mut beside.grids {
                    // A state of another content (the job ended without a shape,
                    // or the shape never came) must not keep its key: the grids
                    // shown are the ones of `key`, done.
                    Some(state) if state.key == *key => state.done = true,
                    _ => {
                        let mut state = GridsState::new(*key, 0);
                        state.done = true;
                        beside.grids = Some(state);
                    }
                }
                beside.grids_before = None;
                // A metered frame showed none of the passes: this is when it changes.
                beside.show_grids();
                // Keep `pending`, as above: `grids_pending` is false once done.
            }
            return Ok(());
        }
        if let Parcel::GridsKey(key, generation) = &parcel {
            if beside.grids_own != Some(*generation) {
                return Ok(());
            }
            beside.grids_key = Some(*key);
            return Ok(());
        }
        if let Parcel::GridsProgress(_key, generation) = &parcel {
            if beside.grids_own != Some(*generation) {
                return Ok(());
            }
            // News that a long trace is not silence: it counts as arrived in `take_in`,
            // but shows nothing and redraws nothing.
            return Ok(());
        }
        // Edges are no part of what is settled here.
        beside.news |= !matches!(parcel, Parcel::Edges(_));
        beside.visible |= !matches!(parcel, Parcel::Slab(..) | Parcel::Edges(_));
        match parcel {
            Parcel::Slab(keys, made) => {
                keys.iter().for_each(|k| drop(beside.on_the_way.remove(k)));
                self.stock.add(made.map_err(|why| (Kind::Slabs, Some(why)))?);
            }
            Parcel::Edges(found) => {
                let mut wanted = beside.edges.lock().unwrap_or_else(PoisonError::into_inner);
                found.iter().for_each(|(key, _)| drop(wanted.remove(key)));
                if let Some(edges) = &mut self.edges {
                    edges.add(found);
                }
            }
            Parcel::Sky(key, mirror, behind) => {
                beside.sky = None;
                if beside.without_sky.take_if(|sky| sky.key == key).is_some() {
                    self.lit_state.sky = mirror;
                    if self.backdrop.is_none() {
                        self.backdrop = BackdropPass::new(&self.device, &self.queue);
                    }
                    if let Some(b) = &mut self.backdrop {
                        b.take_sky(key, behind);
                    }
                }
            }
            Parcel::Lost(kind, why) => return Err((kind, why)),
            Parcel::Pictures(layers, made) => {
                beside.pictures = false;
                beside.pictures_here = Some((layers, made));
            }
            Parcel::Field(field) => {
                beside.field = false;
                self.meter.take_field(&field);
            }
            // Handled above, before the match.
            Parcel::GridPass(..) | Parcel::GridsShape(..) | Parcel::GridsDone(..) | Parcel::GridsProgress(..) | Parcel::GridsKey(..) => {}
        }
        Ok(())
    }

    fn settle_with(
        &mut self,
        beside: &mut Beside,
        scene: &Arc<Scene3d>,
        (key, drawing): (u64, u64),
        ground: bool,
        metered: Option<MeterView>,
    ) -> Settled {
        let asked = (key, ground);
        let since = beside.last.map_or(f64::INFINITY, |t| t.elapsed().as_secs_f64());
        if let Some((_, settled)) = beside.settled.as_ref().filter(|(a, _)| *a == asked) {
            let done = settled.whole && beside.without_sky.is_none();
            let pause = beside.share.pause.max(PAUSES * beside.redraw);
            // Pictures that are made wait for this: they are no longer on their way.
            let comes = !beside.on_the_way.is_empty() || beside.pictures || beside.field || beside.without_sky.is_some();
            if done {
                // Pictures for an earlier scene hold memory for nobody.
                beside.pictures_here = None;
            }
            if done || (!settled.whole && comes && (!beside.news || since < pause)) {
                return settled.clone();
            }
        }
        beside.failed = None;
        beside.news = false;
        beside.arrived += 1;
        let extra = extra_meshes(scene, ground);
        let copies = self.finder.find(scene, self.worth_sharing);
        if crate::pipeline::fits(scene, &extra, &copies, self.device.limits().max_buffer_size).is_err() {
            return self.whole_at_once(beside, scene, asked);
        }
        let plan = Plan::of(scene, &extra, &copies);
        self.stock.keep(plan.wanted());
        let pictures = self.settle_pictures(beside, scene);
        if self.settle_geometry(beside, &plan, scene).is_err() {
            return self.whole_at_once(beside, scene, asked);
        }

        // What can be drawn: a copy of a model with its geometry and its pictures, and all of the house, which shows
        // plain colours until its pictures are there.
        let shown = |i: usize, m: &crate::types::Mesh| {
            let pictured = m.copy_of.is_none() || pictures.as_ref().is_none_or(|all| self.gpu.layers().show(all, scene, &m.material));
            pictured && plan.needs(i).is_none_or(|k| self.stock.get(k).is_some())
        };
        // A model comes with all its parts.
        let mut lacking: BTreeSet<ArchId> = BTreeSet::new();
        let mut all_drawn = true;
        for (_, m) in scene.meshes.iter().enumerate().filter(|(i, m)| !shown(*i, m)) {
            all_drawn = false;
            if m.copy_of.is_some() {
                lacking.insert(m.object);
            }
        }
        let ready = metered.is_none_or(|view| all_drawn && self.settle_meter(beside, scene, asked, &view));
        let whole = all_drawn && pictures.is_none() && ready && beside.without_sky.is_none();
        if !whole && !beside.waits() {
            // Nothing would ever end this.
            return self.whole_at_once(beside, scene, asked);
        }
        let (shown, copies, plan) = if lacking.is_empty() {
            (scene.clone(), copies, plan)
        } else {
            let keep = |m: &crate::types::Mesh| m.copy_of.is_none() || !lacking.contains(&m.object);
            let kept: Vec<bool> = scene.meshes.iter().map(keep).collect();
            let (shown, copies) = (scene.with_meshes_of(|_, m| keep(m)), copies.among(&kept));
            let plan = Plan::of(&shown, &extra, &copies);
            (Arc::new(shown), copies, plan)
        };
        // A model whose geometry is on its way changes nothing yet: that is no other picture.
        let same = |(d, g, n, _): &(u64, bool, usize, u64)| !beside.visible && (*d, *g, *n) == (drawing, ground, shown.meshes.len());
        let shown_key = match beside.partial.filter(same) {
            _ if whole => key,
            Some((.., last)) => last,
            None => part_key(key, beside.arrived),
        };
        beside.visible = false;
        beside.partial = (!whole).then_some((drawing, ground, shown.meshes.len(), shown_key));
        match self.assemble(&shown, &extra, &plan) {
            Ok(meshes) => self.now_resident((shown_key, ground), meshes, copies),
            Err(_) => {
                return self.whole_at_once(beside, scene, asked);
            }
        }
        beside.last = Some(Clock::now());
        let settled = Settled { scene: shown, key: shown_key, lacks: lacking.len(), whole };
        beside.settled = Some((asked, settled.clone()));
        settled
    }

    /// Send the geometry of `plan` that is not on the card: at once what is little, or belongs to the house.
    fn settle_geometry(&mut self, beside: &mut Beside, plan: &Plan, scene: &Scene3d) -> Result<(), NoRoom> {
        let mut missing = plan.missing(&self.stock);
        missing.retain(|l| !beside.on_the_way.contains_key(&l.key()));
        let bytes = |of: &[Lists]| of.iter().map(Lists::bytes).sum::<u64>();
        let mut later = Vec::new();
        if bytes(&missing) > beside.share.geometry && !beside.refused.contains(&Kind::Slabs) {
            let own = |(i, m): (usize, &crate::types::Mesh)| m.copy_of.is_none().then(|| plan.needs(i)).flatten().copied();
            let mut house: HashSet<Key> = scene.meshes.iter().enumerate().filter_map(own).collect();
            house.extend((scene.meshes.len()..).map_while(|i| plan.needs(i).copied()));
            (missing, later) = missing.into_iter().partition(|l| house.contains(&l.key()));
            if bytes(&missing) > beside.share.house {
                later.append(&mut missing);
            }
        }
        for lists in slabs::in_slabs(missing) {
            self.stock.add(slabs::make(&self.device, lists).map_err(NoRoom::Now)?);
        }
        if !later.is_empty() {
            beside.on_the_way.extend(later.iter().map(|l| (l.key(), l.clone())));
            beside.begin(Job::Slabs(slabs::in_slabs(later).into()), &self.device, &self.queue);
        }
        Ok(())
    }

    /// Have the pictures of `scene` made. What they will be, while some are missing.
    fn settle_pictures(&mut self, beside: &mut Beside, scene: &Arc<Scene3d>) -> Option<MaterialLayers> {
        let all = MaterialLayers::of(scene);
        // Pictures made for an earlier scene take no place of better ones, and none that became another one is shown.
        let here = beside.pictures_here.take().filter(|(layers, _)| all != *self.gpu.layers() && !all.differ_in(layers));
        if let Some((layers, made)) = here {
            self.gpu.take_textures(layers, made);
        }
        if all == *self.gpu.layers() {
            return None;
        }
        // A picture that became another one under the same name must not show as it was.
        let at_once = all.bytes() <= beside.share.pictures || beside.refused.contains(&Kind::Pictures);
        if at_once || all.differ_in(self.gpu.layers()) {
            self.gpu.prepare_textures(&self.device, &self.queue, scene);
            return None;
        }
        if !beside.pictures {
            beside.pictures = true;
            let making = Box::new(Making::new(&self.device, all.clone()));
            let without = Arc::new(scene.without_meshes());
            beside.begin(Job::Pictures(making, all.clone(), without, self.gpu.tex_bgl.clone()), &self.device, &self.queue);
        }
        Some(all)
    }

    /// Have the pictures of the environment `sky` made when they are not there. One at a time: a sky that changes with every
    /// frame would begin one in each.
    fn settle_sky(&mut self, beside: &mut Beside, sky: Option<&Arc<Environment>>) {
        let last = beside.without_sky.take();
        let Some(sky) = sky.filter(|e| e.is_valid()) else { return };
        let here = self.lit_state.sky.as_ref().is_some_and(|s| s.key == sky.key) && self.backdrop.as_ref().is_some_and(|b| b.has_sky(sky));
        if here || sky_map::bytes(sky) <= SMALL_SKY.min(beside.share.pictures) || beside.refused.contains(&Kind::Sky) {
            return;
        }
        beside.without_sky = Some(sky.clone());
        if last.is_none_or(|l| l.key != sky.key) {
            self.coarse_sky = Some((sky.key, Arc::new(sky.coarse())));
        }
        if beside.sky.is_none() {
            beside.sky = Some(sky.key);
            beside.begin(Job::Sky(sky.clone()), &self.device, &self.queue);
        }
    }

    /// What a frame shows and mirrors of the environment `sky`: a coarse copy of it while its pictures are still to come.
    pub(crate) fn sky_now(&self, sky: &Arc<Environment>) -> Arc<Environment> {
        let coarse = || self.coarse_sky.as_ref().filter(|(key, _)| *key == sky.key).map(|(_, coarse)| coarse.clone());
        if self.lacks_sky(sky.key) { coarse().unwrap_or_else(|| sky.clone()) } else { sky.clone() }
    }

    pub(crate) fn lacks_sky(&self, key: u64) -> bool {
        self.beside.as_ref().is_some_and(|b| b.without_sky.as_ref().is_some_and(|sky| sky.key == key))
    }

    /// Begin solving the probe grids of a whole `scene` beside the window, when they are wanted
    /// and not already begun for this scene and light. The job is begun under a provisional
    /// key (scene key, revision, mesh count, light key) and hashes the scene itself in its
    /// first step, beside the window; if that content is the grids already there, it ends.
    /// A new provisional key stops the old job at once. What is shown stays until the new
    /// solve's own shape arrives.
    fn start_grids(&mut self, beside: &mut Beside, scene: &Arc<Scene3d>, key: u64, lighting: &Lighting) {
        if beside.refused.contains(&Kind::Grids) {
            return;
        }
        let pending = (key, scene.revision, scene.meshes.len(), crate::probes::light_key(lighting));
        // A job for this content is already running: the scene key alone
        // changes as models arrive, and restarting on every arrival would
        // keep superseding it before it finishes. Once it is done, a new
        // pending key starts a job, whose first step ends at once when the
        // content is the grids already there.
        let running = beside.pending.is_some_and(|p| (p.1, p.2, p.3) == (pending.1, pending.2, pending.3))
            && !beside.grids.as_ref().is_some_and(|g| g.done && beside.grids_key == Some(g.key));
        if running || beside.pending == Some(pending) {
            return;
        }
        let already_done = beside.grids.as_ref().filter(|g| g.done).or_else(|| beside.grids_before.as_ref().filter(|g| g.done)).map(|g| g.key);
        let own = beside.grids_gen.fetch_add(1, Ordering::Relaxed) + 1;
        beside.pending = Some(pending);
        beside.grids_own = Some(own);
        beside.grids_key = None;
        let job = GridJob::new(scene.clone(), Arc::new(lighting.clone()), ProbeOptions::default(), beside.grids_gen.clone(), own, already_done);
        beside.begin(Job::Grids(Box::new(job)), &self.device, &self.queue);
    }

    /// Whether the scene is drawn at once, because something went wrong beside the window.
    pub(crate) fn draws_at_once(&self) -> bool {
        self.beside.as_ref().is_some_and(|b| b.failed.is_some())
    }

    /// Whether the light meter knows the whole `scene`; else it is on its way.
    fn settle_meter(&mut self, beside: &mut Beside, scene: &Scene3d, (key, ground): (u64, bool), view: &MeterView) -> bool {
        if beside.field {
            return false;
        }
        let at_once = if beside.refused.contains(&Kind::Field) { usize::MAX } else { beside.share.corners };
        let Some(field) = self.meter.look_at(scene, key, ground, at_once) else { return true };
        beside.field = true;
        beside.begin(Job::Field(field, Some((*view, 0)), 0), &self.device, &self.queue);
        false
    }
}

/// The key of the part of scene `key` that is there after `arrived` arrivals.
fn part_key(key: u64, arrived: u64) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    ("a part", key, arrived).hash(&mut h);
    h.finish()
}

/// What a test does to the work beside the window.
#[cfg(test)]
impl Offscreen {
    /// A thread fails.
    pub(crate) fn lose_a_thread(&mut self, kind: Kind) {
        let _ = self.beside.as_ref().map(|b| b.sender.send(Parcel::Lost(kind, Some(Fault::Memory))));
    }

    /// The jobs of `kind` that are begun and not done fail.
    pub(crate) fn fail_all(&mut self, kind: Kind) -> usize {
        let Some(b) = &mut self.beside else { return 0 };
        let before = b.jobs.len();
        b.jobs.retain(|j| j.kind() != kind);
        let failed = before - b.jobs.len();
        (0..failed).for_each(|_| drop(b.sender.send(Parcel::Lost(kind, None))));
        failed
    }

    /// A thread ends without a word.
    pub(crate) fn lose_all_jobs(&mut self) {
        self.beside.iter_mut().for_each(|b| b.jobs.clear());
    }

    /// The jobs that are begun and not done.
    pub(crate) fn jobs(&self) -> usize {
        self.beside.as_ref().map_or(0, |b| b.jobs.len())
    }

    pub(crate) fn waits(&self) -> bool {
        self.beside.as_ref().is_some_and(Beside::waits)
    }

    /// The grids of the last whole scene are done.
    pub(crate) fn grids_done(&self) -> bool {
        self.beside.as_ref().is_some_and(|b| b.grids.as_ref().is_some_and(|g| g.done))
    }

    /// The grids that are done are for `scene` under `lighting`.
    pub(crate) fn grids_done_for(&self, scene: &Scene3d, lighting: &Lighting) -> bool {
        let key = (crate::probes::scene_key(scene), crate::probes::light_key(lighting));
        self.beside.as_ref().is_some_and(|b| b.grids.as_ref().is_some_and(|g| g.done && g.key == key))
    }

    /// The kinds of the jobs still queued.
    pub(crate) fn job_kinds(&self) -> Vec<Kind> {
        self.beside.as_ref().map_or(Vec::new(), |b| b.jobs.iter().map(Job::kind).collect())
    }

    /// The next grids job that is begun in the frames panics on its first step.
    pub(crate) fn panic_grids(&mut self) {
        if let Some(b) = &mut self.beside {
            for job in &mut b.jobs {
                if let Job::Grids(g) = job {
                    g.panic_next = true;
                }
            }
        }
    }
}
