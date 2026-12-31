//! A piece of the frame: what it is, where it belongs and how long it is.

use std::collections::BTreeMap;
use std::ops::Deref;
use std::sync::Arc;

use cadcraft_doc::arch::{ArchId, HeaderKind, LumberSize, dormer_label, opening_label, roof_label, room_label, wall_label};
use cadcraft_geom::Vec2;

use crate::boards::Board;

/// What part of the house a member is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Framed {
    Wall,
    /// The floor of a room.
    Floor,
    /// The floor of a level without rooms.
    Level,
    /// The flat ceiling of a room under a roof.
    Ceiling,
    Roof,
    /// The roof of a dormer.
    Dormer,
}

/// The object a member is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Host {
    pub framed: Framed,
    pub id: ArchId,
}

impl Host {
    pub fn new(framed: Framed, id: ArchId) -> Host {
        Host { framed, id }
    }

    /// `w0`, `r0` or `r0`: as the object is called elsewhere; `level1` for a level.
    pub fn label(self) -> String {
        match self.framed {
            Framed::Wall => wall_label(self.id),
            Framed::Floor | Framed::Ceiling => room_label(self.id),
            Framed::Level => format!("level{}", self.id.0),
            Framed::Roof => roof_label(self.id),
            Framed::Dormer => dormer_label(self.id),
        }
    }
}

/// What a member is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MemberRole {
    Stud,
    /// A stud of the corner where two walls meet.
    Corner,
    /// A stud another wall is fixed to that runs into the side of this one.
    Backing,
    /// A stud of full height beside an opening.
    King,
    /// Beside an opening, a hole in a floor, a skylight or a dormer: it carries the header.
    Trimmer,
    /// A short stud over or under an opening.
    Cripple,
    /// A short piece between two studs or two joists.
    Blocking,
    Plate,
    Sill,
    Header,
    /// What makes a header as deep as its wall, and what lies between it and the plates or under a low sill.
    Filler,
    Joist,
    Rim,
    /// A board on the face of a wall that runs on up: joists end at it.
    Ledger,
    /// A board lying on concrete or on a beam, under the joists.
    SillPlate,
    Rafter,
    /// A rafter out past the gable wall, held by lookouts.
    FlyRafter,
    /// A level piece over a gable wall that carries the fly rafter.
    Lookout,
    /// A board across the ends of the rafters, behind the fascia.
    SubFascia,
    /// A piece across the house that holds two rafters together at their feet.
    Tie,
    Ridge,
    Hip,
    Valley,
    Purlin,
}

/// Every role in its part of the house, with the word the names of its meshes end in.
const PARTS: [(Framed, MemberRole, &str); 50] = [
    (Framed::Wall, MemberRole::Stud, "stud"),
    (Framed::Wall, MemberRole::Corner, "corner"),
    (Framed::Wall, MemberRole::Backing, "backing"),
    (Framed::Wall, MemberRole::King, "king"),
    (Framed::Wall, MemberRole::Trimmer, "trimmer"),
    (Framed::Wall, MemberRole::Cripple, "cripple"),
    (Framed::Wall, MemberRole::Blocking, "blocking"),
    (Framed::Wall, MemberRole::Plate, "plate"),
    (Framed::Wall, MemberRole::Sill, "sill"),
    (Framed::Wall, MemberRole::Header, "header"),
    (Framed::Wall, MemberRole::Filler, "filler"),
    (Framed::Floor, MemberRole::Joist, "joist"),
    (Framed::Floor, MemberRole::Rim, "rim"),
    (Framed::Floor, MemberRole::Trimmer, "floor-trimmer"),
    (Framed::Floor, MemberRole::Header, "floor-header"),
    (Framed::Floor, MemberRole::Blocking, "floor-blocking"),
    (Framed::Floor, MemberRole::Ledger, "ledger"),
    (Framed::Floor, MemberRole::SillPlate, "sill-plate"),
    (Framed::Level, MemberRole::Joist, "level-joist"),
    (Framed::Level, MemberRole::Rim, "level-rim"),
    (Framed::Level, MemberRole::Trimmer, "level-trimmer"),
    (Framed::Level, MemberRole::Header, "level-header"),
    (Framed::Level, MemberRole::Blocking, "level-blocking"),
    (Framed::Level, MemberRole::Ledger, "level-ledger"),
    (Framed::Level, MemberRole::SillPlate, "level-sill-plate"),
    (Framed::Ceiling, MemberRole::Joist, "ceiling-joist"),
    (Framed::Ceiling, MemberRole::Rim, "ceiling-rim"),
    (Framed::Ceiling, MemberRole::Ledger, "ceiling-ledger"),
    (Framed::Ceiling, MemberRole::Trimmer, "ceiling-trimmer"),
    (Framed::Ceiling, MemberRole::Header, "ceiling-header"),
    (Framed::Ceiling, MemberRole::Blocking, "ceiling-blocking"),
    (Framed::Roof, MemberRole::Rafter, "rafter"),
    (Framed::Roof, MemberRole::FlyRafter, "fly-rafter"),
    (Framed::Roof, MemberRole::Lookout, "lookout"),
    (Framed::Roof, MemberRole::SubFascia, "sub-fascia"),
    (Framed::Roof, MemberRole::Tie, "tie"),
    (Framed::Roof, MemberRole::Ledger, "roof-ledger"),
    (Framed::Roof, MemberRole::Rim, "roof-rim"),
    (Framed::Roof, MemberRole::Stud, "roof-stud"),
    (Framed::Roof, MemberRole::Plate, "roof-plate"),
    (Framed::Roof, MemberRole::Trimmer, "roof-trimmer"),
    (Framed::Roof, MemberRole::Header, "roof-header"),
    (Framed::Roof, MemberRole::Ridge, "ridge"),
    (Framed::Roof, MemberRole::Hip, "hip"),
    (Framed::Roof, MemberRole::Valley, "valley"),
    (Framed::Roof, MemberRole::Purlin, "purlin"),
    (Framed::Dormer, MemberRole::Rafter, "dormer-rafter"),
    (Framed::Dormer, MemberRole::Ridge, "dormer-ridge"),
    (Framed::Dormer, MemberRole::Hip, "dormer-hip"),
    (Framed::Dormer, MemberRole::Valley, "dormer-valley"),
];

/// What the name of a mesh `frame-<part>` says: the part of the house and the role.
pub fn of_mesh(material: &str) -> Option<(Framed, MemberRole)> {
    let part = material.strip_prefix("frame-")?.split(':').next()?;
    PARTS.iter().find(|(.., name)| *name == part).map(|(framed, role, _)| (*framed, *role))
}

impl MemberRole {
    /// The part of its mesh's name after `frame-`.
    fn part(self, framed: Framed) -> &'static str {
        PARTS.iter().find(|(f, r, _)| (*f, *r) == (framed, self)).map_or("member", |(.., name)| name)
    }

    /// What it is called.
    pub fn word(self) -> &'static str {
        match self {
            MemberRole::Stud => "stud",
            MemberRole::Corner => "corner",
            MemberRole::Backing => "backing",
            MemberRole::King => "king",
            MemberRole::Trimmer => "trimmer",
            MemberRole::Cripple => "cripple",
            MemberRole::Blocking => "blocking",
            MemberRole::Plate => "plate",
            MemberRole::Sill => "sill",
            MemberRole::Header => "header",
            MemberRole::Filler => "filler",
            MemberRole::Joist => "joist",
            MemberRole::Rim => "rim",
            MemberRole::Ledger => "ledger",
            MemberRole::SillPlate => "sillPlate",
            MemberRole::Rafter => "rafter",
            MemberRole::FlyRafter => "flyRafter",
            MemberRole::Lookout => "lookout",
            MemberRole::SubFascia => "subFascia",
            MemberRole::Tie => "tie",
            MemberRole::Ridge => "ridge",
            MemberRole::Hip => "hip",
            MemberRole::Valley => "valley",
            MemberRole::Purlin => "purlin",
        }
    }

    /// Its predefined type as an `IfcMember`.
    pub fn ifc_type(self, framed: Framed) -> &'static str {
        match self {
            MemberRole::Stud | MemberRole::Corner | MemberRole::Backing | MemberRole::King | MemberRole::Cripple => "STUD",
            // Beside a skylight it is a doubled rafter.
            MemberRole::Trimmer if framed == Framed::Roof => "RAFTER",
            // And beside a hole in a floor a doubled joist.
            MemberRole::Trimmer if framed != Framed::Wall => "MEMBER",
            MemberRole::Trimmer => "STUD",
            MemberRole::Plate | MemberRole::SillPlate => "PLATE",
            MemberRole::Rafter | MemberRole::FlyRafter => "RAFTER",
            MemberRole::Purlin => "PURLIN",
            MemberRole::Blocking
            | MemberRole::Lookout
            | MemberRole::SubFascia
            | MemberRole::Tie
            | MemberRole::Sill
            | MemberRole::Header
            | MemberRole::Filler
            | MemberRole::Joist
            | MemberRole::Rim
            | MemberRole::Ledger
            | MemberRole::Ridge
            | MemberRole::Hip
            | MemberRole::Valley => "MEMBER",
        }
    }
}

/// The side of an opening a member is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Around {
    /// Towards the start of the wall.
    Left,
    Right,
    Over,
    Under,
}

/// Where in its object a member is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// How far its middle is from the start of its wall (m).
    Along(f64),
    /// Its middle in plan.
    At(Vec2),
    /// Round an opening.
    Opening(ArchId, Around),
}

/// What tells a member from every other one: its object, its role and its place, and which one it is of those that
/// share all three (a wall has two plates over one another).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MemberKey {
    pub host: Host,
    pub role: MemberRole,
    pub place: Place,
    pub nth: u32,
}

/// `w3/stud@1.625`, `w3/trimmer@o2.left`, `r0/roof-trimmer@1.200,3.000`; `#1` follows on the second one in a place.
/// A room and a roof can have the same label: the part of the mesh's name tells them apart.
impl std::fmt::Display for MemberKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Not "-0.000".
        let m = |v: f64| (v * 1000.0).round() / 1000.0 + 0.0;
        write!(f, "{}/{}@", self.host.label(), self.role.part(self.host.framed))?;
        match self.place {
            Place::Along(u) => write!(f, "{:.3}", m(u))?,
            Place::At(p) => write!(f, "{:.3},{:.3}", m(p.x), m(p.y))?,
            Place::Opening(id, side) => {
                let side = match side {
                    Around::Left => "left",
                    Around::Right => "right",
                    Around::Over => "over",
                    Around::Under => "under",
                };
                write!(f, "{}.{side}", opening_label(id))?;
            }
        }
        if self.nth > 0 { write!(f, "#{}", self.nth) } else { Ok(()) }
    }
}

/// One piece of lumber in the frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub key: MemberKey,
    pub size: LumberSize,
    /// Its longest edge, what one cuts from a board (m).
    pub length: f64,
    pub board: Board,
}

/// The longest edge of `b` along its grain.
fn length_of(b: &Board) -> f64 {
    let at = |plane: [f64; 3], p: &Vec2| plane[0] * p.x + plane[1] * p.y + plane[2];
    if b.along == Vec2::ZERO {
        return match b.tilt {
            Some([foot, top]) => b.ring.iter().map(|p| at(top, p) - at(foot, p)).fold(0.0, f64::max),
            None => b.z.1 - b.z.0,
        };
    }
    let (lo, hi) = crate::panelling::extent(&b.ring, b.along);
    let rise = b.tilt.map_or(0.0, |[_, top]| top[0] * b.along.x + top[1] * b.along.y);
    (hi - lo) * rise.hypot(1.0)
}

/// Something about the frame of a wall one should know: a size that did not fit, a place without room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub wall: ArchId,
    /// The opening it is about, when it is not the wall itself.
    pub opening: Option<ArchId>,
    pub text: String,
}

impl Note {
    pub(super) fn new(wall: ArchId, opening: Option<ArchId>, text: String) -> Note {
        Note { wall, opening, text }
    }
}

/// Something about the frame of a roof or of a ceiling under one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoofNote {
    pub of: Host,
    pub text: String,
}

impl RoofNote {
    pub(super) fn new(of: Host, text: String) -> RoofNote {
        RoofNote { of, text }
    }
}

/// What stands round an opening, however much was asked for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fitted {
    pub opening: ArchId,
    /// The boards of its header, as many as the size has plies, and how they lie; `None` when it has none.
    pub header: Option<(LumberSize, HeaderKind)>,
    /// On each side of it, the side with fewer counting.
    pub trimmers: u32,
    pub king_studs: u32,
}

/// The members of one object, shared by whoever draws them.
#[derive(Clone, Debug, Default)]
pub struct Members(Arc<Vec<Member>>);

impl PartialEq for Members {
    fn eq(&self, other: &Members) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

impl Deref for Members {
    type Target = [Member];

    fn deref(&self) -> &[Member] {
        &self.0
    }
}

impl FromIterator<Member> for Members {
    fn from_iter<I: IntoIterator<Item = Member>>(iter: I) -> Members {
        Members(Arc::new(iter.into_iter().collect()))
    }
}

/// The members of one object while they are laid out.
pub(super) struct Laid {
    host: Host,
    out: Vec<Member>,
    /// How many stand in each place already.
    seen: BTreeMap<(MemberRole, i64, i64), u32>,
}

impl Laid {
    pub(super) fn new(framed: Framed, id: ArchId) -> Laid {
        Laid { host: Host::new(framed, id), out: Vec::new(), seen: BTreeMap::new() }
    }

    pub(super) fn len(&self) -> usize {
        self.out.len()
    }

    pub(super) fn add(&mut self, role: MemberRole, place: Place, size: LumberSize, board: Board) {
        // Places a millimetre apart are told apart; the opening's id goes below every distance.
        let mm = |v: f64| (v * 1000.0).round() as i64;
        let (a, b) = match place {
            Place::Along(u) => (mm(u), i64::MAX),
            Place::At(p) => (mm(p.x), mm(p.y)),
            Place::Opening(id, side) => (i64::from(id.0), i64::MIN + side as i64),
        };
        let count = self.seen.entry((role, a, b)).or_insert(0);
        let key = MemberKey { host: self.host, role, place, nth: *count };
        *count += 1;
        let board = Board { part: role.part(self.host.framed), ..board };
        self.out.push(Member { key, size, length: length_of(&board), board });
    }

    /// What was laid from the member `from` on.
    pub(super) fn since(&mut self, from: usize) -> &mut [Member] {
        self.out.get_mut(from..).unwrap_or_default()
    }

    /// All of it, to leave some out.
    pub(super) fn all(&mut self) -> &mut Vec<Member> {
        &mut self.out
    }

    pub(super) fn done(self) -> Vec<Member> {
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_mesh_tells_the_part_of_the_house_and_the_role() {
        for (framed, role, name) in PARTS {
            assert_eq!(role.part(framed), name);
            for material in [format!("frame-{name}"), format!("frame-{name}:finish:wood")] {
                assert_eq!(of_mesh(&material), Some((framed, role)), "{material}");
            }
        }
        for other in ["frame-", "frame-oak", "window-frame-dormer", "stud"] {
            assert_eq!(of_mesh(other), None, "{other}");
        }
    }

    #[test]
    fn the_length_of_a_member_is_its_longest_edge() {
        let ring = [(0.0, 0.0), (0.04, 0.0), (0.04, 0.1), (0.0, 0.1)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        let stud = Board { ring, z: (0.0, 2.0), ..Default::default() };
        assert_eq!(length_of(&stud), 2.0);
        let cut = Board { tilt: Some([[0.0; 3], [0.5, 0.0, 2.0]]), ..stud };
        assert!((length_of(&cut) - 2.02).abs() < 1e-9, "the higher side of a stud cut to a slope");
        let ring = [(0.0, 0.0), (3.0, 0.0), (3.0, 0.04), (0.0, 0.04)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        let level = Board { ring, z: (0.0, 0.2), along: Vec2::X, ..Default::default() };
        assert!((length_of(&level) - 3.0).abs() < 1e-9);
        // 3 along and 4 up.
        let (foot, top) = ([4.0 / 3.0, 0.0, 0.0], [4.0 / 3.0, 0.0, 0.2]);
        assert!((length_of(&Board { tilt: Some([foot, top]), ..level }) - 5.0).abs() < 1e-9);
    }
}
