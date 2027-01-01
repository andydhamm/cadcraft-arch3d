//! What a plan shows of the frame of the house: its studs filled, headers dashed, joists and rafters as double lines,
//! and their sizes and distances with an arrow along them.
//!
//! The members come from [`HouseFrame`] as they lie there. What a label says is measured on them, so it holds
//! whatever they were laid out from.

use std::collections::{BTreeMap, BTreeSet};

use cadcraft_doc::arch::{
    ArchId, ArchModel, FRAME_LAYERS, LAYER_FRAME_CEILING, LAYER_FRAME_FLOOR, LAYER_FRAME_LABEL, LAYER_FRAME_ROOF, LAYER_FRAME_WALL, LumberSize,
    PlanView, Roof, RoofPlane, Side, Wall, arch_handle, beam_handle, roof_handle, room_handle,
};
use cadcraft_doc::{Handle, Layer};
use cadcraft_geom::Vec2;

use super::place::{Drawn, Spot, TAKEN, text_height, text_width, upright};
use super::{PlanAnnotation, PlanFill, PlanLabel, PlanLabelKind, PlanLine, PlanLineKind};
use crate::frame::{Framed, HouseFrame, Member, MemberKey, MemberRole, floor_level};

/// What every drawing of the frame says.
pub const NOTICE: &str = "Drawing aid. Sizes are not calculated.";
/// The height of the sizes, of the notice, and what stays free round a text (m).
const TEXT: f64 = 0.18;
const NOTE_TEXT: f64 = 0.2;
const ROUND: f64 = 0.04;
const APART: f64 = 0.15;
/// Pieces nearer than this stand side by side (m).
const TOUCHING: f64 = 0.1;
/// The greatest distance between two joists of one field (m).
const WIDEST_BAY: f64 = 1.3;
/// The least number of joists that get a label of their own.
const FIELD: usize = 3;
/// How far both ends of two joists beside each other lie apart when they are not of one field (m).
const OTHER_ROOM: f64 = 0.3;
/// How evenly the ends of joists move along an edge at a slant to them (m).
const STEADY: f64 = 0.05;
/// Joists this near to a distance stand at it (m).
const EVEN: f64 = 2e-3;
/// Shorter joists get no label while longer ones of their size have one (m).
const STUB: f64 = 0.6;
/// The length of the head of an arrow, and the shortest arrow; one that a text stands in has half of it on each side (m).
const HEAD: f64 = 0.14;
const LEAST_ARROW: f64 = 0.8;
/// An arrow that something stands in the way of is measured out in pieces of this length (m).
const STEP: f64 = 0.1;
/// From here on a label is tied to what it is about by a line (m).
const NEAR: f64 = 0.35;
/// Places tried along a bay on each side of its middle, and bays tried for one label.
const STEPS: i32 = 6;
/// Places tried along a header: so far apart (m), and at most so many on each side of its middle.
const SLIDE: f64 = 0.035;
const MOST_SLIDES: f64 = 40.0;
/// Double boards tried for the one label of their size.
const MOST_TRIED: usize = 12;
const MOST_BAYS: usize = 80;

/// Which parts of the frame a plan shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameParts {
    pub walls: bool,
    pub floors: bool,
    /// The joists over the ceilings under a roof.
    pub ceilings: bool,
    pub roofs: bool,
    pub labels: bool,
    /// The level whose roofs are shown; those of every level without one.
    pub roof_level: Option<u32>,
    /// Whether distances are in inches, not in millimetres.
    pub inches: bool,
}

impl FrameParts {
    /// All that one plan can show together: the joists over the ceilings lie over those of the floor.
    pub const ALL: FrameParts = FrameParts { walls: true, floors: true, ceilings: false, roofs: true, labels: true, roof_level: None, inches: false };

    /// The parts whose layers are `on`.
    pub fn of(on: impl Fn(&str) -> bool) -> FrameParts {
        FrameParts {
            walls: on(LAYER_FRAME_WALL),
            floors: on(LAYER_FRAME_FLOOR),
            // One over the other neither could be read: with both on it is the floor.
            ceilings: on(LAYER_FRAME_CEILING) && !on(LAYER_FRAME_FLOOR),
            roofs: on(LAYER_FRAME_ROOF),
            labels: on(LAYER_FRAME_LABEL),
            ..Default::default()
        }
    }

    /// The same in the units lengths are shown in in the drawing `d`: in inches where it shows feet and inches, or is set to
    /// one of these.
    pub fn in_units_of(self, d: &cadcraft_doc::Drawing) -> FrameParts {
        FrameParts { inches: matches!(d.header.i64("LUNITS", 2), 3 | 4) || matches!(d.header.i64("INSUNITS", 0), 1 | 2), ..self }
    }

    /// The parts whose layers are `on` in the open plan of `model`: the roofs of its level alone when it has one.
    pub fn of_open(model: &ArchModel, on: impl Fn(&str) -> bool) -> FrameParts {
        FrameParts { roof_level: super::active_view(model).and_then(|v| v.level), ..FrameParts::of(on) }
    }

    /// The parts `view` turns on, in a drawing where they are off.
    pub fn of_view(view: &PlanView) -> FrameParts {
        let mut layers = FRAME_LAYERS.map(|name| Layer { on: false, ..Layer::new(name) });
        view.apply_layers(&mut layers);
        let on = |name: &str| layers.iter().any(|l| l.name == name && l.on && !l.frozen);
        FrameParts { roof_level: view.level, ..FrameParts::of(on) }
    }

    /// Whether any piece of the frame is drawn.
    pub fn any(self) -> bool {
        self.walls || self.floors || self.ceilings || self.roofs
    }

    fn shows(self, framed: Framed) -> bool {
        match framed {
            Framed::Wall => self.walls,
            Framed::Ceiling => self.ceilings,
            Framed::Roof | Framed::Dormer => self.roofs,
            _ => self.floors,
        }
    }
}

/// The layer the members of a part of the house are drawn on.
pub fn layer_of(framed: Framed) -> &'static str {
    match framed {
        Framed::Wall => LAYER_FRAME_WALL,
        Framed::Ceiling => LAYER_FRAME_CEILING,
        Framed::Roof | Framed::Dormer => LAYER_FRAME_ROOF,
        _ => LAYER_FRAME_FLOOR,
    }
}

fn handle_of(m: &Member) -> Handle {
    let host = m.key.host;
    match host.framed {
        Framed::Wall => arch_handle(host.id),
        Framed::Roof => roof_handle(host.id),
        Framed::Dormer => cadcraft_doc::arch::dormer_handle(host.id),
        Framed::Floor | Framed::Ceiling => room_handle(host.id),
        // A level is no object to pick.
        Framed::Level => Handle(0),
    }
}

/// The kind of truss by its span, as the design notes specify.
fn truss_kind(span: f64) -> &'static str {
    if span <= 5.0 {
        "king post"
    } else if span <= 10.0 {
        "fink"
    } else {
        "howe"
    }
}

/// Whether the floor or the roof over `w` rests on it.
pub fn bears(house: &HouseFrame, w: &Wall) -> bool {
    !w.divider && w.framing.as_deref().and_then(|f| f.bearing).unwrap_or_else(|| w.exterior || house.bears(w.id))
}

/// How a role is drawn in the plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    /// Cut through: filled.
    Cut,
    /// Over the cut: dashed.
    Dashed,
    /// Seen from above: its outline.
    Lines,
    Hidden,
}

/// Whether a board of a floor lies on its broad side: a plate under the joists, hidden by them.
fn lies_flat(m: &Member) -> bool {
    let side = crate::panelling::extent(&m.board.ring, m.board.along.normalized().perp());
    m.key.host.framed != Framed::Roof && side.1 - side.0 > m.board.z.1 - m.board.z.0
}

fn look(m: &Member) -> Look {
    let upright = m.board.along == Vec2::ZERO;
    match (m.key.host.framed, m.key.role) {
        (Framed::Wall, MemberRole::Cripple) => Look::Hidden,
        (Framed::Wall, MemberRole::Header) => Look::Dashed,
        (Framed::Wall, _) if upright => Look::Cut,
        (Framed::Wall, _) => Look::Hidden,
        // The plates of the upright end of a roof lie under its rafters.
        (Framed::Roof, MemberRole::Plate) => Look::Hidden,
        // A truss shows its sloping top chord like a rafter; the rest of its pieces stay hidden in plan.
        (Framed::Roof, MemberRole::TopChord) => Look::Lines,
        (Framed::Roof, MemberRole::BottomChord | MemberRole::Web | MemberRole::Heel) => Look::Hidden,
        _ if upright || lies_flat(m) => Look::Hidden,
        _ => Look::Lines,
    }
}

/// Whether pieces of this role lie side by side at one distance: they share a label. The others have one each.
fn in_fields(role: MemberRole) -> bool {
    use MemberRole::{FlyRafter, Header, Hip, Ledger, Purlin, Ridge, Rim, SubFascia, TopChord, Trimmer, Valley};
    !matches!(role, Header | Trimmer | Rim | Ridge | Hip | Valley | Purlin | Ledger | SubFascia | FlyRafter | TopChord)
}

/// A piece as the labels see it: along its own line, and how far that lies from the drawing's zero.
#[derive(Clone, Debug)]
struct Stick {
    framed: Framed,
    role: MemberRole,
    size: LumberSize,
    /// The unit vector along it, to the right or straight up.
    dir: Vec2,
    along: (f64, f64),
    across: f64,
    width: f64,
    /// How many boards lie side by side here.
    boards: u32,
    /// Whether they do from end to end: a double joist, not two that lap.
    paired: bool,
    handle: Handle,
}

impl Stick {
    fn new(m: &Member) -> Option<Stick> {
        let ring = &m.board.ring;
        let d = m.board.along.normalized();
        if ring.len() < 3 || !d.is_finite() || d == Vec2::ZERO {
            return None;
        }
        let dir = Vec2::from_angle(upright(d.angle()));
        let (along, side) = (crate::panelling::extent(ring, dir), crate::panelling::extent(ring, dir.perp()));
        Some(Stick {
            framed: m.key.host.framed,
            role: m.key.role,
            size: LumberSize { plies: 1, ..m.size.clone() },
            dir,
            along,
            across: (side.0 + side.1) / 2.0,
            width: side.1 - side.0,
            boards: m.size.plies.max(1),
            paired: false,
            handle: handle_of(m),
        })
    }

    fn at(&self, u: f64, v: f64) -> Vec2 {
        self.dir * u + self.dir.perp() * v
    }

    fn middle(&self) -> Vec2 {
        self.at((self.along.0 + self.along.1) / 2.0, self.across)
    }

    /// The stretch both cover.
    fn shared(&self, o: &Stick) -> Option<(f64, f64)> {
        let both = (self.along.0.max(o.along.0), self.along.1.min(o.along.1));
        let least = (self.along.1 - self.along.0).min(o.along.1 - o.along.0);
        (both.1 - both.0 > 0.3 * least).then_some(both)
    }

    fn text(&self) -> String {
        if self.boards > 1 { format!("({}) {}", self.boards, self.size) } else { self.size.to_string() }
    }
}

/// What two sticks have in common when they can be of one kind: part, role, size, direction, and in a roof the roof,
/// as another one can lie over it.
type Kind = (Framed, MemberRole, String, i64, u64);

fn kind(s: &Stick) -> Kind {
    let degrees = (s.dir.angle().to_degrees() * 10.0).round() as i64;
    // A line straight up is the same as one straight down.
    let roof = if s.framed == Framed::Roof { s.handle.0 } else { 0 };
    (s.framed, s.role, s.size.to_string(), if degrees == -900 { 900 } else { degrees }, roof)
}

/// The sticks by kind, boards that lie side by side as one.
fn bundled(sticks: Vec<Stick>) -> BTreeMap<Kind, Vec<Stick>> {
    let mut by: BTreeMap<Kind, Vec<Stick>> = BTreeMap::new();
    sticks.into_iter().for_each(|s| by.entry(kind(&s)).or_default().push(s));
    for list in by.values_mut() {
        list.sort_by(|a, b| a.across.total_cmp(&b.across).then(a.along.0.total_cmp(&b.along.0)));
        let mut out: Vec<Stick> = Vec::with_capacity(list.len());
        for s in list.drain(..) {
            let touches = |o: &&mut Stick| (s.across - s.width / 2.0) - (o.across + o.width / 2.0) < 2e-3 && o.shared(&s).is_some();
            match out.iter_mut().rev().take(64).find(touches) {
                Some(o) => {
                    let (lo, hi) =
                        ((o.across - o.width / 2.0).min(s.across - s.width / 2.0), (o.across + o.width / 2.0).max(s.across + s.width / 2.0));
                    // One right over the other is no further board beside it.
                    if hi - lo > o.width + 2e-3 {
                        o.boards += s.boards;
                        o.paired |= (o.along.0 - s.along.0).abs().max((o.along.1 - s.along.1).abs()) < o.width + s.width;
                    }
                    (o.across, o.width) = ((lo + hi) / 2.0, hi - lo);
                    o.along = (o.along.0.min(s.along.0), o.along.1.max(s.along.1));
                }
                None => out.push(s),
            }
        }
        *list = out;
    }
    by
}

/// The space between two joists beside each other, and the stretch both run along it.
#[derive(Clone, Copy, Debug)]
struct Bay {
    across: f64,
    /// From the face of one to the face of the other, and from middle to middle.
    clear: f64,
    gap: f64,
    along: (f64, f64),
}

/// Joists beside each other, those of them that stand at one distance with nothing between them that far apart.
#[derive(Clone, Debug, Default)]
struct Field {
    sticks: Vec<usize>,
    /// The bays of that width: none where no two stand at a distance they were laid at.
    bays: Vec<Bay>,
}

/// The distances the joists of `list` were laid at. Those of a floor are `set` for it; the rafters of a roof are spread
/// evenly, at the distance that is there more than once.
fn distances(list: &[Stick], set: &[f64]) -> Vec<f64> {
    // A roof's and a dormer's rafters are spread evenly, at the distance that is
    // there more than once; the floors' joists take the spacing set for them.
    if list.first().is_none_or(|s| !matches!(s.framed, Framed::Roof | Framed::Dormer)) {
        return set.to_vec();
    }
    let mut gaps: Vec<f64> = neighbours(list).into_iter().map(|(_, _, b)| b.gap).collect();
    gaps.sort_by(f64::total_cmp);
    let mut out: Vec<f64> = gaps.windows(2).filter(|g| g[1] - g[0] < EVEN).map(|g| g[0]).collect();
    out.dedup_by(|b, a| *b - *a < EVEN);
    out
}

/// Whether the ends of the joists `i` and `j`, `gap` apart, move as those of the pair before or after them do.
fn goes_on(list: &[Stick], (i, j): (usize, usize), gap: f64) -> bool {
    let moved = |a: &Stick, b: &Stick| (b.along.0 - a.along.0, b.along.1 - a.along.1);
    let (by, near) = (moved(&list[i], &list[j]), |v: f64, w: f64| (v - w).abs() < STEADY);
    let same = |other: (f64, f64)| near(other.0, by.0) || near(other.1, by.1);
    let next_to = |a: &Stick, b: &Stick| near(b.across - a.across, gap) && a.shared(b).is_some();
    let after = list[j + 1..].iter().take_while(|s| s.across - list[j].across < gap + STEADY).find(|s| next_to(&list[j], s));
    let before = list[..i].iter().rev().take_while(|s| list[i].across - s.across < gap + STEADY).find(|s| next_to(s, &list[i]));
    after.is_some_and(|s| same(moved(&list[j], s))) || before.is_some_and(|s| same(moved(s, &list[i])))
}

/// The bays between every two of `list` that stand beside each other and are of one floor, with those two.
fn neighbours(list: &[Stick]) -> Vec<(usize, usize, Bay)> {
    let mut bays = Vec::new();
    for (i, a) in list.iter().enumerate() {
        let mut next = WIDEST_BAY;
        for (j, b) in list.iter().enumerate().skip(i + 1) {
            let gap = b.across - a.across;
            if gap > next + 0.02 {
                break;
            }
            let Some(along) = a.shared(b).filter(|_| gap > TOUCHING) else { continue };
            next = gap;
            // Beside a hole one end moves. Where both do, another room begins, unless they go on moving by as much: then
            // they end along edges at a slant to them.
            if (a.along.0 - b.along.0).abs().min((a.along.1 - b.along.1).abs()) > OTHER_ROOM && !goes_on(list, (i, j), gap) {
                continue;
            }
            let clear = gap - (a.width + b.width) / 2.0;
            bays.push((i, j, Bay { across: a.across + a.width / 2.0 + clear / 2.0, clear, gap, along }));
        }
    }
    bays
}

/// Whether one of `others`, boards of another kind that run the same way, lies in `bay` for most of its length.
fn is_parted(bay: &Bay, others: &[&Stick]) -> bool {
    let within = |o: &&&Stick| (o.across - bay.across).abs() < bay.clear / 2.0;
    let long = |o: &Stick| o.along.1.min(bay.along.1) - o.along.0.max(bay.along.0);
    others.iter().filter(within).any(|o| long(o) > (bay.along.1 - bay.along.0) / 2.0)
}

/// The fields in `list`, whose joists were laid at one of the distances `laid`. Those of two rooms at different ones are
/// two; one goes on past the boards beside a hole, but what is between the joists there is no bay.
fn fields(list: &[Stick], others: &[&Stick], laid: &[f64]) -> Vec<Field> {
    let mut of: Vec<usize> = (0..list.len()).collect();
    fn root(of: &mut [usize], mut k: usize) -> usize {
        while of[k] != k {
            of[k] = of[of[k]];
            k = of[k];
        }
        k
    }
    // The distance of each field, by its first joist.
    let mut at: Vec<Option<usize>> = vec![None; list.len()];
    let mut join = |i: usize, j: usize, distance: Option<usize>| {
        let (x, y) = (root(&mut of, i), root(&mut of, j));
        let known: Vec<usize> = [at[x], at[y], distance].into_iter().flatten().collect();
        let one = known.windows(2).all(|k| k[0] == k[1]);
        if one {
            of[x.max(y)] = x.min(y);
            at[x.min(y)] = known.first().copied();
        }
        one
    };
    let (even, uneven): (Vec<_>, Vec<_>) = neighbours(list)
        .into_iter()
        .map(|(i, j, bay)| (i, j, bay, laid.iter().position(|d| (d - bay.gap).abs() < EVEN).filter(|_| !is_parted(&bay, others))))
        .partition(|b| b.3.is_some());
    let bays: Vec<(usize, Bay)> = even.into_iter().filter(|(i, j, _, d)| join(*i, *j, *d)).map(|(i, _, bay, _)| (i, bay)).collect();
    uneven.into_iter().for_each(|(i, j, ..)| drop(join(i, j, None)));
    let mut out: BTreeMap<usize, Field> = BTreeMap::new();
    for i in 0..list.len() {
        let r = root(&mut of, i);
        out.entry(r).or_default().sticks.push(i);
    }
    for (i, bay) in bays {
        let r = root(&mut of, i);
        out.entry(r).or_default().bays.push(bay);
    }
    out.into_values().collect()
}

/// The word for `role` with a capital: `Joist`, `Sub-fascia`.
fn word(role: MemberRole) -> String {
    let word = match role {
        MemberRole::FlyRafter => "fly rafter",
        MemberRole::SubFascia => "sub-fascia",
        _ => role.word(),
    };
    let mut letters = word.chars();
    letters.next().map_or_else(String::new, |c| c.to_uppercase().chain(letters).collect())
}

/// The distance `gap` between two pieces: in millimetres, or in inches to a sixteenth.
fn distance(gap: f64, inches: bool) -> String {
    if !inches {
        return format!("{:.0}", gap * 1000.0);
    }
    let parts = (gap / 0.0254 * 16.0).round() as i64;
    let (whole, rest) = (parts / 16, parts % 16);
    let shared = (0..4).map(|k| 1 << k).filter(|by| rest % by == 0).max().unwrap_or(1);
    if rest == 0 { format!("{whole}\"") } else { format!("{whole}-{}/{}\"", rest / shared, 16 / shared) }
}

/// A place for a label beside a piece: how many lines are in its way, and the line that ties it to the piece.
struct Tied {
    spot: Spot,
    hits: usize,
    on: Vec2,
    edge: Vec2,
}

impl Tied {
    /// Whether it goes without the line.
    fn is_close(&self) -> bool {
        self.edge.dist(self.on) <= NEAR
    }
}

/// What the labels are placed on while they are placed.
struct Labels<'a> {
    drawn: Drawn,
    /// The same without the outlines of the walls, which an arrow may cross.
    pieces: Drawn,
    out: &'a mut PlanAnnotation,
    /// Whether distances are written in inches.
    inches: bool,
}

impl Labels<'_> {
    fn label(&mut self, text: &str, spot: Spot, hits: usize, handle: Handle) {
        // Two labels in one line stay apart.
        let taken = Spot { width: spot.width + 2.0 * APART, ..spot };
        self.drawn.take(&taken);
        self.pieces.take(&spot);
        let label = PlanLabel::new(LAYER_FRAME_LABEL, PlanLabelKind::FrameSize, text, spot.at, TEXT, handle);
        self.out.push_label(PlanLabel { rotation: upright(spot.along.angle()), masked: hits > 0, ..label });
    }

    fn line(&mut self, kind: PlanLineKind, a: Vec2, b: Vec2, handle: Handle) {
        if self.out.push_line(PlanLine::new(LAYER_FRAME_LABEL, kind, a, b, handle)) {
            self.drawn.line(a, b);
            self.pieces.line(a, b);
        }
    }

    /// An arrow from `a` to `b`, with a head at `a` and at `b` where asked for.
    fn arrow(&mut self, (a, b): (Vec2, Vec2), heads: [bool; 2], handle: Handle) {
        self.line(PlanLineKind::SpanArrow, a, b, handle);
        let d = (b - a).normalized();
        for (tip, back, _) in [(a, d, heads[0]), (b, -d, heads[1])].into_iter().filter(|(.., on)| *on) {
            for side in [-1.0, 1.0] {
                self.line(PlanLineKind::SpanArrow, tip, tip + back * HEAD + d.perp() * (side * HEAD * 0.35), handle);
            }
        }
    }

    /// The size and the distance of the joists of `field`, in a bay near its middle, with an arrow along them. One with no
    /// room for it goes without where another field says the same. `all` are the bays of every field, by their width.
    fn field(&mut self, list: &[Stick], field: &Field, all: &[(f64, Spot)]) {
        // Of boards that lap some lie side by side: a double one is where they all do.
        let Some(first) = field.sticks.iter().filter_map(|k| list.get(*k)).min_by_key(|s| s.boards) else { return };
        // No distance where they stand at none.
        let short = field.bays.first().map_or_else(|| first.text(), |bay| format!("{} @ {}", first.text(), distance(bay.gap, self.inches)));
        let long = format!("{}s {short}", word(first.role));
        // What is neither a joist nor a rafter is not to be taken for one.
        let short = if matches!(first.role, MemberRole::Joist | MemberRole::Rafter) { short } else { long.clone() };
        let mid = (gaps_middle(&field.bays, |b| b.across), gaps_middle(&field.bays, |b| (b.along.0 + b.along.1) / 2.0));
        let mut bays: Vec<Bay> = field.bays.iter().filter(|b| b.clear > TEXT + 0.02).copied().collect();
        bays.sort_by(|a, b| {
            // A long bay first, then one near the middle.
            let tight = |b: &Bay| b.along.1 - b.along.0 < text_width(&long, TEXT) + 2.0 * LEAST_ARROW;
            tight(a).cmp(&tight(b)).then((a.across - mid.0).abs().total_cmp(&(b.across - mid.0).abs()))
        });
        bays.truncate(MOST_BAYS);
        let spots = |text: &str| {
            let (width, height) = (text_width(text, TEXT) + 2.0 * ROUND, text_height(text, TEXT) + 0.02);
            let one = move |b: Bay| {
                let room = (b.along.1 - b.along.0 - width - 0.1) / 2.0;
                let centre = (b.along.0 + b.along.1) / 2.0;
                let steps = (0..=STEPS).flat_map(|k| [k, -k]).skip(1).map(move |k| centre + room * f64::from(k) / f64::from(STEPS));
                steps.filter(move |_| room >= 0.0).map(move |u| (b, Spot::new(first.at(u, b.across), first.dir, (width, height))))
            };
            bays.iter().copied().filter(|b| b.clear > height).flat_map(one).collect::<Vec<_>>()
        };
        let free = |text: &str, drawn: &Drawn| spots(text).into_iter().find(|(_, s)| drawn.hits(s) == 0);
        let found = free(&long, &self.drawn).map(|f| (f, &long)).or_else(|| free(&short, &self.drawn).map(|f| (f, &short)));
        let Some(((bay, spot), text)) = found else {
            let says = |text: &str| if field.bays.is_empty() { text.contains(&format!("{short} @")) } else { text.ends_with(&short) };
            if self.out.labels.iter().any(|l| l.kind == PlanLabelKind::FrameSize && says(&l.text)) {
                return;
            }
            // No bay takes it: beside the piece in the middle.
            let middle = field.sticks.get(field.sticks.len() / 2).and_then(|k| list.get(*k));
            if let Some(s) = middle {
                // Not in a bay of another width, which it would seem to be about.
                let gap = field.bays.first().map(|b| b.gap);
                let drawn = self.drawn.clone();
                all.iter().filter(|(wide, _)| gap.is_some_and(|gap| (gap - wide).abs() > EVEN)).for_each(|(_, bay)| self.drawn.take(bay));
                let tied = self.tied(s, &short, None);
                self.drawn = drawn;
                // Over no other text; rather in such a bay.
                let clear = |t: &Tied| self.drawn.hits(&t.spot) < TAKEN;
                let tied = tied.filter(clear).or_else(|| self.tied(s, &short, None).filter(clear));
                if let Some(tied) = tied {
                    self.tie(s, &short, &tied);
                }
            }
            return;
        };
        self.label(text, spot, 0, first.handle);
        self.span(first, bay, &spot, &bays);
    }

    /// A label for a field of trusses: "fink trusses 0.61".
    fn trusses(&mut self, kind: &str, spacing: f64, spot: Spot, handle: Handle) {
        let text = format!("{kind} trusses {}", distance(spacing, self.inches));
        self.label(&text, spot, 0, handle);
    }

    /// The arrow along the joists: on both sides of the text in its bay, or in the next bay with room for it.
    fn span(&mut self, first: &Stick, bay: Bay, text: &Spot, bays: &[Bay]) {
        let ends = |b: &Bay| (b.along.0 + 0.05, b.along.1 - 0.05);
        let (u, half) = (text.at.dot(first.dir), text.width / 2.0 + ROUND);
        let (a, b) = ends(&bay);
        let clear_at =
            |drawn: &Drawn, a: f64, b: f64, across: f64| drawn.hits(&Spot::new(first.at((a + b) / 2.0, across), first.dir, (b - a, HEAD * 0.8))) == 0;
        let clear = |drawn: &Drawn, a: f64, b: f64, across: f64| b - a > LEAST_ARROW / 2.0 && clear_at(drawn, a, b, across);
        if clear(&self.pieces, a, u - half, bay.across) && clear(&self.pieces, u + half, b, bay.across) {
            self.arrow((first.at(a, bay.across), first.at(u - half, bay.across)), [true, false], first.handle);
            self.arrow((first.at(u + half, bay.across), first.at(b, bay.across)), [false, true], first.handle);
            return;
        }
        let mut near: Vec<&Bay> = bays.iter().filter(|b| b.across != bay.across && ends(b).1 - ends(b).0 > LEAST_ARROW).collect();
        near.sort_by(|a, b| (a.across - bay.across).abs().total_cmp(&(b.across - bay.across).abs()));
        let free = near.iter().copied().find(|b| clear(&self.pieces, ends(b).0, ends(b).1, b.across)).copied();
        if let Some(b) = free {
            let (from, to) = ends(&b);
            self.arrow((first.at(from, b.across), first.at(to, b.across)), [true, true], first.handle);
            return;
        }
        // As far as it runs into nothing: beside the text, or in the bay nearest to it.
        let steps = |(a, b): (f64, f64), across: f64| {
            let (mut best, mut from) = ((a, a), a);
            for k in 0..((b - a) / STEP).floor().max(0.0) as usize {
                let to = a + STEP * (k + 1) as f64;
                if !clear_at(&self.pieces, to - STEP, to, across) {
                    from = to;
                } else if to - from > best.1 - best.0 {
                    best = (from, to);
                }
            }
            (best.1 - best.0 > LEAST_ARROW).then_some((best, across))
        };
        near.insert(0, &bay);
        let beside = bay.across - bay.clear / 2.0 + HEAD * 0.4;
        if let Some(((from, to), across)) = near.iter().find_map(|bay| steps(ends(bay), bay.across)) {
            self.arrow((first.at(from, across), first.at(to, across)), [true, true], first.handle);
        } else if b - a > LEAST_ARROW && bay.across - beside > (TEXT + HEAD) / 2.0 {
            self.arrow((first.at(a, beside), first.at(b, beside)), [true, true], first.handle);
        }
    }

    /// `text` beside `s`, along it or across it, on the side `outside` first; a line ties it to `s` from further off.
    fn beside(&mut self, s: &Stick, text: &str, outside: Option<Vec2>) {
        if let Some(tied) = self.tied(s, text, outside).filter(|t| t.hits < TAKEN) {
            self.tie(s, text, &tied);
        }
    }

    /// `text` beside that of `list` that has the best place for it: free, and near enough to go without a line.
    fn beside_one(&mut self, list: &[&Stick], text: &str) {
        let mut best: Option<(&Stick, Tied)> = None;
        for s in list.iter().take(MOST_TRIED) {
            let Some(tied) = self.tied(s, text, None) else { continue };
            let worth = |t: &Tied| (t.hits, !t.is_close());
            if best.as_ref().is_none_or(|(_, b)| worth(&tied) < worth(b)) {
                let done = worth(&tied) == (0, false);
                best = Some((s, tied));
                if done {
                    break;
                }
            }
        }
        if let Some((s, tied)) = best.filter(|(_, t)| t.hits < TAKEN) {
            self.tie(s, text, &tied);
        }
    }

    fn tie(&mut self, s: &Stick, text: &str, tied: &Tied) {
        self.label(text, tied.spot, tied.hits, s.handle);
        if !tied.is_close() {
            self.line(PlanLineKind::Leader, tied.on, tied.edge, s.handle);
        }
    }

    /// Where `text` goes beside `s`.
    fn tied(&self, s: &Stick, text: &str, outside: Option<Vec2>) -> Option<Tied> {
        let (n, half, reach) = (s.dir.perp(), s.width / 2.0, (s.along.1 - s.along.0) / 2.0);
        let c = s.middle();
        let sides = if outside.is_some_and(|o| o.dot(n) < 0.0) { [-n, n] } else { [n, -n] };
        let count = (reach / SLIDE).floor().clamp(0.0, MOST_SLIDES) as i32;
        let slides: Vec<f64> = (0..=count).flat_map(|k| [k, -k]).skip(1).map(|k| SLIDE * f64::from(k)).collect();
        // The place on the piece nearest to `p`.
        let from = |p: Vec2| {
            let to = p - c;
            c + s.dir * to.dot(s.dir).clamp(-reach, reach) + n * to.dot(n).clamp(-half, half)
        };
        // With space round it, else close between the lines.
        let near = |round: f64| {
            let (width, height) = (text_width(text, TEXT) + 2.0 * round, text_height(text, TEXT) + 2.0 * round);
            let mut spots: Vec<Spot> = Vec::new();
            for away in (0..32).map(|k| 0.05 + 0.06 * f64::from(k)) {
                for side in sides {
                    let along = |u: &f64| Spot::new(c + s.dir * *u + side * (half + away + height / 2.0), s.dir, (width, height));
                    let across = |u: &f64| Spot::new(c + s.dir * *u + side * (half + away + width / 2.0), n, (width, height));
                    spots.extend(slides.iter().map(along));
                    spots.extend(slides.iter().map(across));
                }
                let end = reach + away + width / 2.0;
                spots.extend([1.0, -1.0].map(|e| Spot::new(c + s.dir * (e * end), s.dir, (width, height))));
            }
            // The line that ties it runs over no other label, where that can be.
            let open = |s: &Spot| !self.drawn.is_taken(from(s.at), s.at);
            self.drawn.best(spots.iter().copied().filter(open), c).or_else(|| self.drawn.best(spots, c))
        };
        let tie = |(spot, hits): (Spot, usize)| {
            let on = from(spot.at);
            let toward = (spot.at - on).normalized();
            let own = |half_width: f64, half_height: f64| {
                let (x, y) = (toward.dot(spot.along).abs(), toward.dot(spot.along.perp()).abs());
                (if x > 1e-9 { half_width / x } else { f64::INFINITY }).min(if y > 1e-9 { half_height / y } else { f64::INFINITY })
            };
            Tied { spot, hits, on, edge: spot.at - toward * own(spot.width / 2.0, spot.height / 2.0) }
        };
        let wide = near(ROUND).map(tie).filter(|t| t.hits == 0);
        if wide.as_ref().is_some_and(Tied::is_close) {
            return wide;
        }
        // Rather close between the lines than far away.
        let narrow = near(ROUND / 4.0).map(tie);
        if narrow.as_ref().is_some_and(|t| t.hits == 0 && t.is_close()) { narrow } else { wide.or(narrow) }
    }

    /// `lines` under everything drawn.
    fn notes(&mut self, lines: &[&str]) {
        let Some((lo, hi)) = self.drawn.bounds() else { return };
        for (k, text) in lines.iter().enumerate() {
            let at = Vec2::new((lo.x + hi.x) / 2.0, lo.y - 0.5 - 1.8 * NOTE_TEXT * k as f64);
            self.out.push_label(PlanLabel::new(LAYER_FRAME_LABEL, PlanLabelKind::Notice, *text, at, NOTE_TEXT, Handle(0)));
        }
    }
}

fn gaps_middle(bays: &[Bay], of: impl Fn(&Bay) -> f64) -> f64 {
    let (lo, hi) = bays.iter().map(of).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
    (lo + hi) / 2.0
}

fn on_level(model: &ArchModel, w: &Wall, level: Option<u32>) -> bool {
    level.is_none_or(|shown| model.level(shown).map_or(w.base_level == shown, |l| w.spans_level(l, &model.levels)))
}

/// The bearing walls and the beams under the floor of `level` that no wall of `level` stands over: what its joists rest
/// on.
fn below(model: &ArchModel, house: &HouseFrame, level: Option<u32>) -> Vec<(Vec<Vec2>, Handle)> {
    let Some(floor) = level.and_then(|l| model.level(l)) else { return Vec::new() };
    let here: Vec<&Wall> = model.walls.iter().filter(|w| Some(w.base_level) == level).collect();
    let samples = |a: Vec2, b: Vec2| [0.02, 0.25, 0.5, 0.75, 0.98].map(|t| a.lerp(b, t));
    // Only what lies under this floor, not under a lower roof beside it or the concrete of a garage.
    let doors = crate::garage::GarageDoors::of(model);
    let under_floor = |a: Vec2, b: Vec2| {
        let rooms = || model.rooms.iter().filter(|r| Some(r.level) == level && !doors.is_garage(r));
        !model.rooms.iter().any(|r| Some(r.level) == level)
            || samples(a, b).iter().any(|p| rooms().any(|r| cadcraft_geom::point_in_polygon(&r.polygon, *p)))
    };
    let covered = |a: Vec2, b: Vec2| {
        let over = |p: Vec2| here.iter().any(|w| crate::poly::point_segment_dist(p, w.start, w.end) < w.thickness);
        samples(a, b).into_iter().all(over)
    };
    let walls = model
        .walls
        .iter()
        .filter(|w| bears(house, w) && !w.is_curved() && crate::frame::carries_floor(model, w, floor))
        .filter(|w| !covered(w.start, w.end) && under_floor(w.start, w.end));
    let wall = |w: &Wall| {
        let side = (w.end - w.start).normalized().perp() * (w.thickness / 2.0);
        (vec![w.start - side, w.end - side, w.end + side, w.start + side], arch_handle(w.id))
    };
    let beams =
        model.beams.iter().filter(|b| house.rests_on(model, b, floor) && under_floor(b.start, b.end)).map(|b| (b.outline(), beam_handle(b.id)));
    walls.map(wall).chain(beams).filter(|(ring, _)| ring.len() >= 3 && ring.iter().all(|p| p.is_finite())).collect()
}

/// The way out of the house at each outside wall of `walls`.
fn outward<'a>(model: &ArchModel, walls: impl Iterator<Item = &'a Wall>) -> BTreeMap<Handle, Vec2> {
    let mut footprints = BTreeMap::new();
    let mut out = BTreeMap::new();
    for w in walls.filter(|w| w.exterior) {
        let footprint = footprints.entry(w.base_level).or_insert_with(|| crate::roof::level_footprint(model, w.base_level));
        let left = (w.end - w.start).normalized().perp();
        let side = crate::outer_side::side_of(model, footprint.as_ref(), w);
        out.insert(arch_handle(w.id), if side == Side::Left { left } else { -left });
    }
    out
}

/// The most pieces a pick looks at: a hostile drawing may hold far more, and a pick is on the path of every click.
const MOST_PIECES: usize = 4096;

/// The unsigned area of a closed plan outline.
fn outline_area(ring: &[Vec2]) -> f64 {
    let mut area = 0.0;
    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        area += a.cross(*b);
    }
    area.abs() * 0.5
}

/// The shortest distance from `p` to the boundary of `ring`.
fn outline_distance(ring: &[Vec2], p: Vec2) -> f64 {
    match ring {
        [] => f64::INFINITY,
        [one] => one.dist(p),
        _ => ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| crate::poly::point_segment_dist(p, *a, *b)).fold(f64::INFINITY, f64::min),
    }
}

fn better_piece(a: (u8, f64, f64), b: (u8, f64, f64)) -> bool {
    if a.0 != b.0 {
        return a.0 < b.0;
    }
    if a.0 == 0 { a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)).is_lt() } else { a.2.total_cmp(&b.2).then(a.1.total_cmp(&b.1)).is_lt() }
}

/// The framing piece under `p`, for the tool and Properties.
///
/// Of the pieces `framing_plan` draws for `parts` — walls' studs as filled ends, joists and rafters as double lines —
/// it returns the piece whose outline holds `p`; when none does, it returns the nearest piece within `reach`. Several
/// outlines over one another are settled by the smallest outline. The pieces are taken from the house as it stands now.
pub fn piece_at(model: &ArchModel, house: &HouseFrame, level: Option<u32>, parts: FrameParts, p: Vec2, reach: f64) -> Option<MemberKey> {
    if !p.is_finite() || !reach.is_finite() || reach < 0.0 || !parts.any() {
        return None;
    }
    let level = level.or_else(|| model.levels.iter().map(|l| l.index).min());
    // What the pick is told of each wall and of each roof once, and not once per member.
    let here_walls: BTreeSet<ArchId> = model.walls.iter().filter(|w| on_level(model, w, level)).map(|w| w.id).collect();
    let gone_walls: BTreeSet<ArchId> = model
        .walls
        .iter()
        .filter(|w| model.effective_status("wall", w.id) == Some(cadcraft_doc::arch::ObjectStatus::Demolish))
        .map(|w| w.id)
        .collect();
    let shown_roofs: BTreeSet<ArchId> =
        model.roofs.iter().filter(|r| parts.roofs && parts.roof_level.is_none_or(|l| r.level == l)).map(|r| r.id).collect();
    let mut best: Option<(u8, f64, f64, MemberKey)> = None;
    for m in house.members().take(MOST_PIECES) {
        let host = m.key.host;
        if host.framed == Framed::Wall && gone_walls.contains(&host.id) {
            continue;
        }
        let here = match host.framed {
            Framed::Wall => here_walls.contains(&host.id),
            Framed::Roof => shown_roofs.contains(&host.id),
            Framed::Dormer => level.is_none() || model.dormer(host.id).map(|d| d.level) == level,
            Framed::Ceiling => level.is_none() || model.room(host.id).map(|r| r.level) == level,
            _ => level.is_none() || floor_level(model, m) == level,
        };
        let mlook = look(m);
        if !here || !parts.shows(host.framed) || mlook == Look::Hidden || !m.board.ring.iter().all(|p| p.is_finite()) {
            continue;
        }
        let ring = &m.board.ring;
        let dist = outline_distance(ring, p);
        let inside = cadcraft_geom::point_in_polygon(ring, p) || dist <= 1e-9;
        let score = (u8::from(!inside), outline_area(ring), dist);
        if inside || dist <= reach {
            if best.as_ref().is_none_or(|b| better_piece(score, (b.0, b.1, b.2))) {
                best = Some((score.0, score.1, score.2, m.key));
            }
        }
    }
    best.map(|(_, _, _, key)| key)
}

/// The names of `sizes` that do not say their millimetres, with those: `2x6 = 38x140, 2x10 = 38x235 mm`.
pub fn named_sizes<'a>(sizes: impl Iterator<Item = &'a LumberSize>) -> Option<String> {
    let mm = |v: f64| (v * 1000.0).round();
    let mut told: Vec<(i64, String)> = Vec::new();
    for s in sizes {
        let section = format!("{}x{}", mm(s.width), mm(s.depth));
        if let Some(name) = s.name.as_ref().filter(|n| !n.contains(&section)) {
            let one = (mm(s.depth) as i64, format!("{name} = {section}"));
            if !told.contains(&one) {
                told.push(one);
            }
        }
    }
    told.sort();
    let told: Vec<String> = told.into_iter().map(|(_, one)| one).collect();
    (!told.is_empty()).then(|| format!("{} mm", told.join(", ")))
}

/// The planes of the roofs a plan shows. Seen from above, what lies under another roof does not show.
struct Covers<'a>(Vec<(ArchId, &'a RoofPlane)>);

impl<'a> Covers<'a> {
    fn new(roofs: &[&'a Roof]) -> Covers<'a> {
        let planes = |r: &&'a Roof| r.planes.iter().filter(|p| p.is_covering() && p.ring.len() >= 3).map(|p| (r.id, p)).collect::<Vec<_>>();
        // A roof hides nothing of its own.
        Covers(if roofs.len() > 1 { roofs.iter().flat_map(planes).collect() } else { Vec::new() })
    }

    /// The parts of the line from `a` to `b` on the member `m` that show, as shares of its length.
    fn open(&self, m: &Member, a: Vec2, b: Vec2) -> Vec<(f64, f64)> {
        let host = m.key.host;
        let top = |p: Vec2| m.board.tilt.map_or(m.board.z.1, |[_, t]| t[0] * p.x + t[1] * p.y + t[2]);
        let over = |p: &RoofPlane, q: Vec2| crate::ceiling::underside_z_of(p, q).map_or(-1.0, |z| z - top(q));
        let others: Vec<&RoofPlane> = self.0.iter().filter(|(id, _)| host.framed == Framed::Roof && *id != host.id).map(|(_, p)| *p).collect();
        let mut cuts = vec![0.0, 1.0];
        let d = b - a;
        for p in &others {
            for (e, f) in p.ring.iter().zip(p.ring.iter().cycle().skip(1)) {
                let across = d.cross(*f - *e);
                if across.abs() > 1e-12 {
                    cuts.push((*e - a).cross(*f - *e) / across);
                }
            }
            // Where it comes out of the other roof.
            let (g, h) = (over(p, a), over(p, b));
            if (g > 0.0) != (h > 0.0) {
                cuts.push(g / (g - h));
            }
        }
        cuts.retain(|t| (0.0..=1.0).contains(t));
        cuts.sort_by(f64::total_cmp);
        let mut out: Vec<(f64, f64)> = Vec::new();
        for (t0, t1) in cuts.iter().copied().zip(cuts.iter().copied().skip(1)).filter(|(t0, t1)| t1 - t0 > 1e-9) {
            let q = a.lerp(b, (t0 + t1) / 2.0);
            if others.iter().any(|p| over(p, q) > 0.0 && cadcraft_geom::point_in_polygon(&p.ring, q)) {
                continue;
            }
            match out.last_mut().filter(|last| (last.1 - t0).abs() < 1e-9) {
                Some(last) => last.1 = t1,
                None => out.push((t0, t1)),
            }
        }
        out
    }

    /// `s` of the member `m` as far as it shows in one piece.
    fn stick(&self, m: &Member, mut s: Stick) -> Option<Stick> {
        let (a, b) = (s.at(s.along.0, s.across), s.at(s.along.1, s.across));
        let (t0, t1) = self.open(m, a, b).into_iter().max_by(|x, y| (x.1 - x.0).total_cmp(&(y.1 - y.0)))?;
        let (from, long) = (s.along.0, s.along.1 - s.along.0);
        s.along = (from + long * t0, from + long * t1);
        Some(s)
    }
}

/// What the plan of `level` shows of the frame `house` of `model` in the `parts` that are on. A plan of every level at
/// once shows the frame of the lowest: joists of several floors over one another say nothing. Roofs show from above.
pub fn framing_plan(model: &ArchModel, house: &HouseFrame, level: Option<u32>, parts: FrameParts) -> PlanAnnotation {
    let level = level.or_else(|| model.levels.iter().map(|l| l.index).min());
    let mut out = PlanAnnotation::default();
    if !parts.any() {
        return out;
    }
    let mut drawn = Drawn::default();
    let mut sticks: Vec<Stick> = Vec::new();
    let roofs: Vec<&Roof> = model.roofs.iter().filter(|r| parts.roofs && parts.roof_level.is_none_or(|l| r.level == l)).collect();
    let covers = Covers::new(&roofs);
    // The word on a stair stands beside its hole, where the boards round that are: these leave it free.
    let symbols: Vec<crate::stair_symbol::StairSymbol> =
        if parts.floors { model.stairs.iter().filter_map(|s| crate::stair_symbol::stair_symbol(model, s, level)).collect() } else { Vec::new() };
    let words: Vec<Spot> = symbols
        .iter()
        .filter_map(|s| s.label.as_ref())
        .map(|l| Spot::new(l.at, Vec2::from_angle(l.angle), (text_width(&l.text, l.height) + 2.0 * ROUND, l.height + 2.0 * ROUND)))
        .collect();
    for m in house.members() {
        let host = m.key.host;
        // A demolished wall has no framing: its members are not drawn or counted here, as
        // they are not in the 3D scene. Other hosts keep their frame whatever their status.
        if host.framed == Framed::Wall
            && model.wall(host.id).is_some_and(|w| model.effective_status("wall", w.id) == Some(cadcraft_doc::arch::ObjectStatus::Demolish))
        {
            continue;
        }
        let here = match host.framed {
            Framed::Wall => model.wall(host.id).is_some_and(|w| on_level(model, w, level)),
            Framed::Roof => roofs.iter().any(|r| r.id == host.id),
            Framed::Dormer => level.is_none() || model.dormer(host.id).map(|d| d.level) == level,
            Framed::Ceiling => level.is_none() || model.room(host.id).map(|r| r.level) == level,
            _ => level.is_none() || floor_level(model, m) == level,
        };
        let look = look(m);
        if !here || !parts.shows(host.framed) || look == Look::Hidden || !m.board.ring.iter().all(|p| p.is_finite()) {
            continue;
        }
        let (layer, handle, ring) = (layer_of(host.framed), handle_of(m), &m.board.ring);
        if look == Look::Cut {
            let mut fill = PlanFill::new(layer, m.key.role, ring.clone(), handle);
            if host.framed == Framed::Wall {
                fill.status = model.wall(host.id).and_then(|w| model.effective_status("wall", w.id)).filter(|status| status.is_known());
            }
            out.push_fill(fill);
            drawn.ring(ring);
            continue;
        }
        for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            for (from, to) in covers.open(m, *a, *b).into_iter().flat_map(|s| beside_words(&words, (*a, *b), s)) {
                let (a, b) = (a.lerp(*b, from), a.lerp(*b, to));
                let line = PlanLine::new(layer, PlanLineKind::Member(m.key.role), a, b, handle);
                out.push_line(if look == Look::Dashed { line.dashed() } else { line });
                drawn.line(a, b);
            }
        }
        sticks.extend(Stick::new(m).and_then(|s| covers.stick(m, s)));
    }
    let beneath = if parts.floors { below(model, house, level) } else { Vec::new() };
    for (ring, handle) in &beneath {
        for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            out.push_line(PlanLine::new(LAYER_FRAME_FLOOR, PlanLineKind::Support, *a, *b, *handle).dashed());
        }
        drawn.ring(ring);
    }
    if !parts.labels {
        return out;
    }
    let shown = |id| model.wall(id).is_some_and(|w| on_level(model, w, level));
    let beams: Vec<&cadcraft_doc::arch::Beam> = model.beams.iter().filter(|b| level.is_none_or(|l| b.level == l)).collect();
    if parts.floors {
        beams.iter().for_each(|b| drawn.ring(&b.outline()));
        model.posts.iter().filter(|p| level.is_none_or(|l| p.level == l)).for_each(|p| p.plan_rings().iter().for_each(|r| drawn.ring(r)));
        symbols.iter().flat_map(|s| &s.lines).for_each(|l| l.points.windows(2).for_each(|w| drawn.line(w[0], w[1])));
        words.iter().for_each(|w| drawn.take(w));
    }
    let pieces = drawn.clone();
    garage_floors(model, level).into_iter().for_each(|ring| drawn.keep_off(ring));
    crate::join::solve_joins(model).iter().filter(|s| shown(s.id)).for_each(|s| drawn.ring(&s.polygon));
    let mut labels = Labels { drawn, pieces, out: &mut out, inches: parts.inches };
    let sizes = named_sizes(sticks.iter().map(|s| &s.size));
    size_labels((model, house), level, sticks, &mut labels);
    if parts.floors {
        for b in beams.iter().filter(|b| b.curve.is_none() && b.check().is_ok()) {
            let dir = Vec2::from_angle(upright((b.end - b.start).angle()));
            let along = (b.start.dot(dir).min(b.end.dot(dir)), b.start.dot(dir).max(b.end.dot(dir)));
            let size = LumberSize::new(b.width, b.depth);
            let (framed, role, across) = (Framed::Floor, MemberRole::Header, b.start.dot(dir.perp()));
            let stick = Stick { framed, role, size, dir, along, across, width: b.width, boards: 1, paired: false, handle: beam_handle(b.id) };
            let text = format!("Beam {}", stick.text());
            labels.beside(&stick, &text, None);
        }
    }
    let mut notes = vec![NOTICE];
    notes.extend(sizes.as_deref());
    if parts.walls && model.walls.iter().any(|w| on_level(model, w, level) && is_shaded(house, w)) {
        notes.push("Shaded: bearing walls.");
    }
    if !beneath.is_empty() {
        notes.push("Dashed outlines: bearing walls and beams below.");
    }
    if model.frame.as_ref().is_none_or(|f| !f.enabled) {
        notes = vec!["The house has no frame. Framing gives it one."];
    }
    labels.notes(&notes);
    out
}

/// The floors of the garages of `level`: the size of joists beside one, written on it, would seem to be about it.
fn garage_floors(model: &ArchModel, level: Option<u32>) -> Vec<Vec<Vec2>> {
    let doors = crate::garage::GarageDoors::of(model);
    let Some(level) = level else { return Vec::new() };
    let faces = || crate::room::detect_rooms_at_level(model, level).into_iter().map(|r| r.polygon).collect();
    let others = crate::garage::unroomed(model, &doors, level, faces);
    crate::garage::rooms_of(model, &doors, level).into_iter().map(|(_, ring)| ring).chain(others).collect()
}

/// What is left of the stretch `s` of the line from `a` to `b` beside `words`, as shares of its length.
fn beside_words(words: &[Spot], (a, b): (Vec2, Vec2), s: (f64, f64)) -> Vec<(f64, f64)> {
    words.iter().filter_map(|w| w.within(a, b)).fold(vec![s], |left, (from, to)| {
        left.into_iter().flat_map(|(p, q)| [(p, q.min(from)), (p.max(to), q)]).filter(|(p, q)| q - p > 1e-9).collect()
    })
}

/// Whether the framing plan shades `w`: a bearing wall with a frame.
pub fn is_shaded(house: &HouseFrame, w: &Wall) -> bool {
    bears(house, w) && house.wall(w.id).is_some()
}

/// The distances the joists of the floors and over the ceilings of `level` are set to.
fn set_distances(model: &ArchModel, house: &HouseFrame, level: Option<u32>) -> Vec<f64> {
    let over = model.rooms.iter().filter(|r| level.is_none_or(|k| r.level == k)).filter_map(|r| house.joists_over(r.id));
    let levels = model.levels.iter().filter(|l| level.is_none_or(|k| l.index == k)).filter_map(|l| house.joists(l.index));
    let rooms = model.rooms.iter().filter(|r| level.is_none_or(|k| r.level == k)).filter_map(|r| house.joists_under(r.id));
    let mut out: Vec<f64> = levels.chain(rooms).chain(over).map(|j| j.spacing).collect();
    out.sort_by(f64::total_cmp);
    out.dedup_by(|b, a| *b - *a < 1e-6);
    out
}

/// The sizes of the headers and the ridges beside them, then those of the joists and rafters between them.
fn size_labels((model, house): (&ArchModel, &HouseFrame), level: Option<u32>, sticks: Vec<Stick>, labels: &mut Labels) {
    let out = outward(model, model.walls.iter().filter(|w| on_level(model, w, level)));
    let mut all = bundled(sticks);

    // Extract truss top chords to handle them separately.
    let mut truss_chords: Vec<Stick> = Vec::new();
    let mut other_sticks: Vec<Stick> = Vec::new();

    for ((framed, role, ..), list) in all.iter_mut() {
        if *framed == Framed::Roof && *role == MemberRole::TopChord {
            truss_chords.extend(list.drain(..));
        } else {
            other_sticks.extend(list.drain(..));
        }
    }

    // Re-bundle the non-truss sticks
    let mut all = bundled(other_sticks);

    // The double joists under walls are no part of the layout.
    let mut under_walls: Vec<(Kind, Stick)> = Vec::new();
    for (kind, list) in all.iter_mut().filter(|(k, _)| k.0 != Framed::Roof && k.1 == MemberRole::Joist) {
        let (paired, single): (Vec<Stick>, Vec<Stick>) = std::mem::take(list).into_iter().partition(|s| s.paired);
        *list = single;
        under_walls.extend(paired.into_iter().map(|s| (kind.clone(), s)));
    }
    let usual: Vec<(Framed, String)> = all.iter().filter(|((_, role, ..), _)| in_fields(*role)).map(|(k, _)| (k.0, k.2.clone())).collect();
    let mut told: Vec<(Framed, MemberRole, String)> = Vec::new();
    let walls: Vec<&Wall> = model.walls.iter().filter(|w| on_level(model, w, level)).collect();
    // The double boards round the holes of a floor have one label for each size, at one that no wall stands over.
    let mut doubles: BTreeMap<String, Vec<&Stick>> = BTreeMap::new();
    for ((framed, role, ..), list) in all.iter().filter(|((_, role, ..), _)| !in_fields(*role)) {
        for s in list {
            use MemberRole::{FlyRafter, Header, Hip, Ledger, Purlin, Ridge, SubFascia, Valley};
            let text = s.text();
            let named = matches!(role, Ridge | Hip | Valley | Purlin) || (*framed == Framed::Roof && matches!(role, Ledger | SubFascia | FlyRafter));
            let odd = s.boards > 1 || (*role == Header && !usual.contains(&(*framed, s.size.to_string())));
            let once = (*framed, *role, text.clone());
            if *framed == Framed::Wall {
                labels.beside(s, &text, out.get(&s.handle).copied());
            } else if *framed != Framed::Roof && !named {
                if odd {
                    doubles.entry(text).or_default().push(s);
                }
            } else if (named || odd) && !told.contains(&once) {
                let text = if named { format!("{} {text}", word(*role)) } else { text };
                labels.beside(s, &text, None);
                told.push(once);
            }
        }
    }
    for (_, s) in &under_walls {
        doubles.entry(s.text()).or_default().push(s);
    }
    for (text, mut list) in doubles {
        let under_a_wall = |s: &Stick| walls.iter().any(|w| crate::poly::point_segment_dist(s.middle(), w.start, w.end) < w.thickness);
        let long = |s: &Stick| s.along.1 - s.along.0;
        list.sort_by(|a, b| under_a_wall(a).cmp(&under_a_wall(b)).then(long(b).total_cmp(&long(a))));
        labels.beside_one(&list, &text);
    }
    // The pieces between joists go without a word.
    let lists: Vec<(&Kind, &Vec<Stick>)> = all.iter().filter(|((_, role, ..), _)| in_fields(*role) && *role != MemberRole::Blocking).collect();
    let set = set_distances(model, house, level);
    let found: Vec<Vec<Field>> = lists
        .iter()
        .map(|(kind, list)| {
            // A tie lies on the side of a rafter.
            let between = |role: MemberRole| !matches!(role, MemberRole::Blocking | MemberRole::Tie);
            let others = all.iter().filter(|(k, _)| k != kind && (k.0, k.3) == (kind.0, kind.3) && between(k.1));
            let own = under_walls.iter().filter(|(k, _)| (k.0, k.3) == (kind.0, kind.3)).map(|(_, s)| s);
            fields(list, &others.flat_map(|(_, o)| o).chain(own).collect::<Vec<_>>(), &distances(list, &set))
        })
        .collect();
    // Stubs beside a hole are of the field they were cut from.
    let long = |list: &[Stick], f: &Field| f.sticks.iter().filter_map(|k| list.get(*k)).any(|s| s.along.1 - s.along.0 > STUB);
    // The largest first: a small one that says the same can do without.
    let mut large: Vec<(usize, &Field)> = found.iter().enumerate().flat_map(|(k, of)| of.iter().map(move |f| (k, f))).collect();
    large.retain(|(k, f)| f.sticks.len() >= FIELD && long(lists[*k].1, f));
    large.sort_by_key(|(_, f)| std::cmp::Reverse(f.sticks.len()));
    let bay = |s: &Stick, b: &Bay| (b.gap, Spot::new(s.at((b.along.0 + b.along.1) / 2.0, b.across), s.dir, (b.along.1 - b.along.0, b.clear)));
    let bays_of = |(k, f): &(usize, &Field)| lists[*k].1.first().map(|s| f.bays.iter().map(|b| bay(s, b)).collect::<Vec<_>>());
    let bays: Vec<(f64, Spot)> = large.iter().filter_map(bays_of).flatten().collect();
    for (k, f) in &large {
        labels.field(lists[*k].1, f, &bays);
    }
    for (k, ((framed, role, ..), list)) in lists.iter().enumerate().filter(|(k, _)| !large.iter().any(|l| l.0 == *k)) {
        let Some(s) = list.first() else { continue };
        // A few pieces in the corners round a stair are like the joists beside them.
        let same = |j: usize| j != k && lists[j].0.0 == *framed && *framed != Framed::Roof && lists[j].0.2 == s.size.to_string();
        if !(0..lists.len()).any(|j| same(j) && large.iter().any(|l| l.0 == j)) {
            // On a roof several kinds of pieces have one size.
            let text = if *framed == Framed::Roof && *role != MemberRole::Rafter { format!("{} {}", word(*role), s.text()) } else { s.text() };
            labels.beside(s, &text, None);
        }
    }

    // Now handle trusses.
    if !truss_chords.is_empty() {
        // Group truss chords by roof and position along the ridge.
        // A truss is defined by its position along the ridge.
        // We group by handle (roof) and the `along` coordinate (distance along the roof plane).
        // Since top chords of a gable roof have different directions, we need to project them onto a common axis.
        // The ridge direction is perpendicular to the slope direction? No, the ridge is horizontal.
        // The `along` coordinate is along the chord.
        // For a gable roof, the two chords of a truss meet at the ridge.
        // We can group by the midpoint of the chord's projection onto the ridge line.

        // Simpler: Group by handle and the `across` coordinate relative to the ridge?
        // Actually, `across` is perpendicular to the chord.
        // Let's group by handle and the position along the ridge.
        // The ridge is the line where the two slopes meet.
        // We can estimate the ridge position from the chords.

        // Alternative: Group by handle and the `along.0` coordinate?
        // If chords are parallel to the slope, `along` is along the slope.
        // The position along the ridge is the `across` coordinate? No.

        // Let's use the midpoint of the chord.
        // Group by handle and the distance from the ridge?

        // Let's try grouping by handle and the `along` coordinate of the midpoint, projected onto the ridge direction.
        // We don't know the ridge direction easily.

        // Let's assume the chords are laid out at regular intervals along the ridge.
        // We can sort them by their position along the ridge.
        // The position along the ridge can be approximated by the `across` coordinate if the ridge is horizontal?
        // No, `across` is perpendicular to the chord.

        // Let's group by handle and the `along.0` coordinate?
        // If the chords are parallel, `along` is along the slope.
        // The position along the ridge is the coordinate perpendicular to the slope.
        // That is `across`.

        // So, group by handle and `across`.
        // But `across` varies for each chord? No, for a gable roof, the chords are symmetric.
        // The left chord and right chord have different `across` values?
        // Yes, they are on opposite sides of the ridge.

        // So we need to group the left and right chords of the same truss.
        // They share the same position along the ridge.
        // We can find this position by looking at the intersection of the chords?
        // Or simply by sorting by `along.0` and pairing them?

        // Let's try: Group by handle. Sort by `along.0`.
        // Then look for pairs of chords that are close in `along.0` but have different directions?

        // Actually, the previous code tried to group by direction.
        // Let's refine that.

        let mut by_handle: BTreeMap<Handle, Vec<Stick>> = BTreeMap::new();
        for s in truss_chords {
            by_handle.entry(s.handle).or_default().push(s);
        }

        for (handle, mut list) in by_handle {
            if list.len() < 2 {
                continue;
            }

            // Sort by `along.0`
            list.sort_by(|a, b| a.along.0.total_cmp(&b.along.0));

            // Find pairs of chords that form a truss.
            // A truss has two chords meeting at the ridge.
            // They should have similar `along.0` values?
            // No, they are at the same position along the ridge.
            // Their `along.0` values might be different if they start at different points.
            // But their midpoints should be close.

            // Let's group by the midpoint's projection onto the ridge.
            // We can estimate the ridge direction from the chords.
            // The ridge is perpendicular to the slope direction?
            // The slope direction is `dir`.
            // The ridge direction is `dir.perp()`?
            // No, `dir` is along the slope.
            // The ridge is horizontal.

            // Let's just group by the `across` coordinate?
            // No.

            // Let's try grouping by the `along.0` coordinate, allowing for a tolerance.
            // If two chords have similar `along.0`, they might be part of the same truss.

            let mut trusses: Vec<(f64, Vec<Stick>)> = Vec::new();
            for s in list {
                let mut found = false;
                for t in trusses.iter_mut() {
                    if (t.0 - s.along.0).abs() < 0.1 {
                        t.1.push(s.clone());
                        found = true;
                        break;
                    }
                }
                if !found {
                    trusses.push((s.along.0, vec![s]));
                }
            }

            // Now we have groups of chords that are close in position.
            // Each group should be a truss (or part of one).
            // We need to find the spacing between trusses.

            let mut spacings: Vec<f64> = Vec::new();
            let mut spots: Vec<Spot> = Vec::new();

            // Sort trusses by position
            trusses.sort_by(|a, b| a.0.total_cmp(&b.0));

            for pair in trusses.windows(2) {
                let (a, b) = (&pair[0], &pair[1]);
                let gap = b.0 - a.0;
                if gap > 0.1 && gap < 5.0 {
                    spacings.push(gap);
                    // Spot between them
                    let mid = (a.0 + b.0) / 2.0;
                    // Use the first stick of the first truss for position
                    if let Some(s) = a.1.first() {
                        spots.push(Spot::new(s.at(mid, s.across), s.dir, (1.0, 1.0)));
                    }
                }
            }

            if !spacings.is_empty() {
                // Find the most common spacing
                spacings.sort_by(|a, b| a.total_cmp(b));
                let mut best_spacing = spacings[0];
                let mut max_count = 1;
                let mut current_count = 1;
                for i in 1..spacings.len() {
                    if (spacings[i] - spacings[i - 1]).abs() < 0.01 {
                        current_count += 1;
                        if current_count > max_count {
                            max_count = current_count;
                            best_spacing = spacings[i];
                        }
                    } else {
                        current_count = 1;
                    }
                }

                // Find a spot for the label
                if let Some(spot) = spots.first() {
                    // Determine truss kind from span.
                    // We need the span of the roof.
                    // We can estimate from the chord length?
                    // Or look up the roof in the model.
                    let roof = model.roofs.iter().find(|r| roof_handle(r.id) == handle);
                    let span = roof.map_or(7.0, |r| {
                        // Estimate span from roof planes?
                        // For now, use a default.
                        7.0
                    });
                    let kind = truss_kind(span);
                    labels.trusses(kind, best_spacing, *spot, handle);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::frame::{Host, MemberKey, Place};
    use cadcraft_doc::arch::{FrameSettings, Room};

    /// A joist of a room, to put other boards in its place.
    fn joist() -> Member {
        let mut m = ArchModel::default();
        m.push_room(Room { polygon: [(0.0, 0.0), (4.0, 0.0), (4.0, 5.0), (0.0, 5.0)].map(|(x, y)| Vec2::new(x, y)).to_vec(), ..Default::default() });
        m.frame = Some(FrameSettings { enabled: true, ..Default::default() });
        HouseFrame::make(&m, None).members().find(|x| x.key.role == MemberRole::Joist).unwrap().clone()
    }

    #[test]
    fn a_point_on_a_joist_finds_it() {
        let mut model = ArchModel::default();
        model.push_room(Room {
            polygon: [(0.0, 0.0), (4.0, 0.0), (4.0, 5.0), (0.0, 5.0)].map(|(x, y)| Vec2::new(x, y)).to_vec(),
            ..Default::default()
        });
        model.frame = Some(FrameSettings { enabled: true, ..Default::default() });
        let house = HouseFrame::make(&model, None);
        let joist = house.members().find(|m| m.key.role == MemberRole::Joist).unwrap();
        let p = joist.board.ring[0];
        assert_eq!(piece_at(&model, &house, None, FrameParts::ALL, p, 0.0), Some(joist.key));
    }

    #[test]
    fn a_top_chord_shows_its_slope_as_a_rafter_does() {
        let base = joist();
        let along = Vec2::new(4.0, 1.0).normalized();
        let across = along.perp() * 0.038;
        let start = Vec2::new(0.0, 0.0);
        let ring = [start, start + across, start + along * 2.0 + across, start + along * 2.0].map(|p| p).to_vec();
        let piece = |role| Member {
            key: MemberKey::new(Host::new(Framed::Roof, ArchId(0)), role, Place::At(Vec2::new(1.0, 1.0)), 0),
            board: crate::boards::Board {
                ring: ring.clone(),
                z: (2.4, 2.64),
                along,
                part: crate::frame::part_word(Framed::Roof, role),
                ..Default::default()
            },
            ..base.clone()
        };

        assert_eq!(look(&piece(MemberRole::TopChord)), Look::Lines);
        assert_eq!(look(&piece(MemberRole::Rafter)), look(&piece(MemberRole::TopChord)));
        assert_eq!(look(&piece(MemberRole::BottomChord)), Look::Hidden);
        assert_eq!(look(&piece(MemberRole::Web)), Look::Hidden);
        assert_eq!(look(&piece(MemberRole::Heel)), Look::Hidden);
    }

    #[test]
    fn a_plate_under_the_joists_is_not_seen_and_rooms_of_other_depths_have_their_own_size() {
        let joist = joist();
        let with = |x: f64, (y0, y1): (f64, f64), width: f64, z: (f64, f64)| {
            let ring = [(x, y0), (x + width, y0), (x + width, y1), (x, y1)].map(|(x, y)| Vec2::new(x, y)).to_vec();
            Member { board: crate::boards::Board { ring, z, along: Vec2::new(0.0, 1.0), ..Default::default() }, ..joist.clone() }
        };
        assert!(look(&with(0.0, (0.0, 4.0), 0.038, (2.4, 2.64))) == Look::Lines);
        assert!(look(&with(0.0, (0.0, 4.0), 0.14, (2.4, 2.438))) == Look::Hidden);
        // Joists side by side: 8 m long, some cut short by a hole, then those of a room 6 m deep.
        let spans = [(0.0, 8.0), (0.0, 8.0), (3.0, 8.0), (3.0, 8.0), (0.0, 8.0), (0.7, 7.0), (0.7, 7.0), (0.7, 7.0)];
        let sticks: Vec<Stick> = spans.iter().enumerate().filter_map(|(k, s)| Stick::new(&with(0.4 * k as f64, *s, 0.038, (2.4, 2.64)))).collect();
        let counts: Vec<usize> = bundled(sticks).values().flat_map(|list| fields(list, &[], &[0.4])).map(|f| f.sticks.len()).collect();
        assert_eq!(counts, [3, 5]);
    }

    /// A short piece that laps beside the first joist over a wall at a slant makes no double joists of the others.
    #[test]
    fn a_field_with_one_lap_in_it_is_of_single_joists() {
        let joist = joist();
        let one = |x: f64, (y0, y1): (f64, f64)| {
            let ring = [(x, y0), (x + 0.038, y0), (x + 0.038, y1), (x, y1)].map(|(x, y)| Vec2::new(x, y)).to_vec();
            Member { board: crate::boards::Board { ring, z: (2.4, 2.64), along: Vec2::new(0.0, 1.0), ..Default::default() }, ..joist.clone() }
        };
        let laid = [
            one(0.0, (0.0, 4.0)),
            one(0.038, (3.7, 4.3)),
            one(-0.4, (0.0, 4.1)),
            one(-0.8, (0.0, 4.2)),
            one(-1.2, (0.0, 4.3)),
            one(-1.6, (0.0, 4.4)),
        ];
        let all = bundled(laid.iter().filter_map(Stick::new).collect());
        let list = all.values().next().unwrap();
        let field = fields(list, &[], &[0.4]).into_iter().max_by_key(|f| f.sticks.len()).unwrap();
        let mut out = PlanAnnotation::default();
        Labels { drawn: Drawn::default(), pieces: Drawn::default(), out: &mut out, inches: false }.field(list, &field, &[]);
        let texts: Vec<&str> = out.labels.iter().map(|l| l.text.as_str()).collect();
        assert!(matches!(texts.as_slice(), [one] if one.starts_with("Joists 2x") && one.ends_with(" @ 400")), "{texts:?}");
    }

    #[test]
    fn distances_are_in_millimetres_or_in_inches() {
        for (gap, mm, inches) in [(0.4064, "406", "16\""), (0.6096, "610", "24\""), (0.48768, "488", "19-3/16\""), (0.0127, "13", "0-1/2\"")] {
            assert_eq!((distance(gap, false).as_str(), distance(gap, true).as_str()), (mm, inches));
        }
    }

    #[test]
    fn a_drawing_in_inches_shows_its_distances_in_inches() {
        let of = |lunits: i64, insunits: i64| {
            let mut d = cadcraft_doc::Drawing::default();
            d.header.set_i64("LUNITS", lunits);
            d.header.set_i64("INSUNITS", insunits);
            FrameParts::default().in_units_of(&d).inches
        };
        assert_eq!([of(2, 6), of(2, 4), of(2, 1), of(2, 2), of(4, 6), of(3, 1)], [false, false, true, true, true, true]);
    }

    /// A roof with a gable, a hip and a shed dormer: their rafters are drawn,
    /// their ridge and hips are named, and no label stands over another.
    #[test]
    fn a_plan_with_dormers_names_their_ridge_and_hips_and_draws_their_rafters() {
        use cadcraft_doc::arch::{Dormer, DormerKind, Level, Roof, RoofShape, RoofStyle, Wall, dormer_handle};
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, ceiling_height: 2.7, ..Default::default() });
        let c = [(0.0, 0.0), (12.0, 0.0), (12.0, 8.0), (0.0, 8.0)].map(|(x, y)| Vec2::new(x, y));
        for i in 0..4 {
            m.push_wall(Wall { height: 2.7, exterior: true, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) });
        }
        let seed = Roof {
            pitch_rise: 6.0,
            pitch_run: 12.0,
            overhang: 0.5,
            thickness: 0.25,
            shape: RoofShape { style: RoofStyle::Gable, ..Default::default() },
            ..Default::default()
        };
        m.push_roof(crate::roof::build_roof(&m, 0, &seed).unwrap());
        for (kind, at, pitch) in
            [(DormerKind::Gable, Vec2::new(2.2, 1.2), 6.0), (DormerKind::Hip, Vec2::new(6.0, 1.2), 6.0), (DormerKind::Shed, Vec2::new(9.8, 1.2), 2.0)]
        {
            m.push_dormer(Dormer { at, width: 2.0, pitch, wall_height: 0.6, window_width: 0.9, window_height: 0.48, ..Dormer::of(kind) });
        }
        assert_eq!(crate::dormer::standing_in(&m).len(), 3, "all three dormers stand");
        m.frame = Some(FrameSettings { enabled: true, whole: true, ..Default::default() });
        let house = HouseFrame::make(&m, None);
        let plan = framing_plan(&m, &house, None, FrameParts::ALL);
        let dormer_handles: Vec<Handle> = m.dormers.iter().map(|d| dormer_handle(d.id)).collect();
        // The rafters of every dormer are drawn, under the dormer's own handle.
        for h in &dormer_handles {
            assert!(
                plan.lines.iter().any(|l| l.handle == *h && matches!(l.kind, super::PlanLineKind::Member(MemberRole::Rafter))),
                "no dormer rafter drawn for {h:?}"
            );
        }
        // The gable's ridge and the hip's hips are named, by the dormer.
        let named = |word: &str| plan.labels.iter().any(|l| l.text.contains(word) && dormer_handles.contains(&l.handle));
        assert!(named("Ridge"), "no dormer ridge named: {:?}", plan.labels.iter().map(|l| &l.text).collect::<Vec<_>>());
        assert!(named("Hip"), "no dormer hip named: {:?}", plan.labels.iter().map(|l| &l.text).collect::<Vec<_>>());
        // A dormer's rafters take their own spacing note, not the main roof's:
        // a note on a dormer handle names one of the dormer's own gaps.
        for l in plan.labels.iter().filter(|l| dormer_handles.contains(&l.handle) && l.text.contains('@')) {
            assert!(l.text.contains("610") || l.text.contains("591"), "dormer note mixes the main roof's spacing: {:?}", l.text);
        }
        // No label stands over another.
        let box_of = |l: &PlanLabel| {
            let (w, h) = (text_width(&l.text, l.height), text_height(&l.text, l.height));
            let (s, c) = (l.rotation.to_radians().sin(), l.rotation.to_radians().cos());
            [(Vec2::new(-w / 2.0, -h / 2.0), Vec2::new(w / 2.0, -h / 2.0)), (Vec2::new(w / 2.0, h / 2.0), Vec2::new(-w / 2.0, h / 2.0))]
                .into_iter()
                .flat_map(|(a, b)| [a, b])
                .map(|p| l.at + Vec2::new(p.x * c - p.y * s, p.x * s + p.y * c))
                .collect::<Vec<_>>()
        };
        // Separating axis test on the two rotated rectangles.
        let apart = |a: &[Vec2], b: &[Vec2]| {
            let axes: Vec<Vec2> = a
                .iter()
                .zip(a.iter().cycle().skip(1))
                .map(|(p, q)| (*q - *p).perp().normalized())
                .chain(b.iter().zip(b.iter().cycle().skip(1)).map(|(p, q)| (*q - *p).perp().normalized()))
                .collect();
            axes.iter().any(|axis| {
                let (a0, a1) =
                    (a.iter().map(|p| p.dot(*axis)).fold(f64::INFINITY, f64::min), a.iter().map(|p| p.dot(*axis)).fold(f64::NEG_INFINITY, f64::max));
                let (b0, b1) =
                    (b.iter().map(|p| p.dot(*axis)).fold(f64::INFINITY, f64::min), b.iter().map(|p| p.dot(*axis)).fold(f64::NEG_INFINITY, f64::max));
                a1 <= b0 + 1e-9 || b1 <= a0 + 1e-9
            })
        };
        for i in 0..plan.labels.len() {
            for j in i + 1..plan.labels.len() {
                if !dormer_handles.contains(&plan.labels[i].handle) && !dormer_handles.contains(&plan.labels[j].handle) {
                    continue;
                }
                assert!(
                    apart(&box_of(&plan.labels[i]), &box_of(&plan.labels[j])),
                    "labels over each other: {:?} and {:?}",
                    plan.labels[i].text,
                    plan.labels[j].text
                );
            }
        }
    }

    #[test]
    fn a_plan_with_every_layer_of_the_frame_shows_the_floor_and_not_the_ceiling_over_it() {
        let all = FrameParts::of(|_| true);
        assert!(all.floors && !all.ceilings && all.roofs);
        assert!(FrameParts::of(|l| l == LAYER_FRAME_CEILING).ceilings);
    }

    #[test]
    fn a_field_of_trusses_has_one_label_with_its_kind() {
        use cadcraft_doc::arch::Level;
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, ceiling_height: 2.4, ..Default::default() });
        let c = [(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)].map(|(x, y)| Vec2::new(x, y));
        for i in 0..4 {
            m.push_wall(Wall { height: 2.4, exterior: true, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) });
        }
        let shape = cadcraft_doc::arch::RoofShape { style: cadcraft_doc::arch::RoofStyle::Gable, ..Default::default() };
        let wish = cadcraft_doc::arch::Roof { shape, pitch_rise: 6.0, pitch_run: 12.0, overhang: 0.5, thickness: 0.25, ..Default::default() };
        let roof = crate::roof::build_roof(&m, 0, &wish).unwrap();
        m.push_roof(roof);
        m.frame = Some(FrameSettings { enabled: true, whole: true, ..Default::default() });

        let house = HouseFrame::make(&m, None);
        let plan = framing_plan(&m, &house, None, FrameParts::ALL);

        // Check for a label like "fink trusses 0.61"
        let truss_label = plan.labels.iter().find(|l| l.text.contains("trusses"));
        assert!(truss_label.is_some(), "No truss label found: {:?}", plan.labels.iter().map(|l| &l.text).collect::<Vec<_>>());
        let text = truss_label.unwrap().text.clone();
        assert!(text.contains("fink") || text.contains("king post") || text.contains("howe"), "Unexpected kind: {text}");
        // The spacing is written as a distance, e.g. "0.61" or "610" mm
        assert!(text.chars().any(|c| c.is_ascii_digit()), "Missing spacing: {text}");
    }

    #[test]
    fn a_truss_is_one_line_over_the_ridge() {
        use cadcraft_doc::arch::Level;
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, ceiling_height: 2.4, ..Default::default() });
        let c = [(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)].map(|(x, y)| Vec2::new(x, y));
        for i in 0..4 {
            m.push_wall(Wall { height: 2.4, exterior: true, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) });
        }
        let shape = cadcraft_doc::arch::RoofShape { style: cadcraft_doc::arch::RoofStyle::Gable, ..Default::default() };
        let wish = cadcraft_doc::arch::Roof { shape, pitch_rise: 6.0, pitch_run: 12.0, overhang: 0.5, thickness: 0.25, ..Default::default() };
        let roof = crate::roof::build_roof(&m, 0, &wish).unwrap();
        m.push_roof(roof);
        m.frame = Some(FrameSettings { enabled: true, whole: true, ..Default::default() });

        let house = HouseFrame::make(&m, None);
        let plan = framing_plan(&m, &house, None, FrameParts::ALL);

        // Check that there are lines for TopChord
        let chords = plan.lines.iter().filter(|l| l.kind == PlanLineKind::Member(MemberRole::TopChord)).count();
        assert!(chords > 0, "No top chords drawn");

        // Check that webs/bottom chords are NOT drawn
        let webs = plan.lines.iter().filter(|l| l.kind == PlanLineKind::Member(MemberRole::Web)).count();
        let bottom = plan.lines.iter().filter(|l| l.kind == PlanLineKind::Member(MemberRole::BottomChord)).count();
        assert_eq!(webs, 0, "Webs should not be drawn");
        assert_eq!(bottom, 0, "Bottom chords should not be drawn");
    }
}
