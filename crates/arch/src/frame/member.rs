//! A piece of the frame: what it is, where it belongs and how long it is.

use std::collections::BTreeMap;
use std::ops::Deref;
use std::sync::Arc;

use cadcraft_doc::arch::{
    ArchId, EditPlace, EditSide, HeaderKind, LumberSize, PieceRef, dormer_label, opening_label, roof_label, room_label, wall_label,
};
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
    /// The upper sloping chord of a roof truss.
    TopChord,
    /// The lower chord of a roof truss.
    BottomChord,
    /// A web member inside a roof truss.
    Web,
    /// The upright over a truss heel.
    Heel,
    /// A whole truss. No member itself has this role; it is the key of the truss as one piece.
    Truss,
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
const PARTS: [(Framed, MemberRole, &str); 55] = [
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
    (Framed::Roof, MemberRole::TopChord, "top-chord"),
    (Framed::Roof, MemberRole::BottomChord, "bottom-chord"),
    (Framed::Roof, MemberRole::Web, "web"),
    (Framed::Roof, MemberRole::Heel, "heel"),
    (Framed::Roof, MemberRole::Truss, "truss"),
    (Framed::Dormer, MemberRole::Rafter, "dormer-rafter"),
    (Framed::Dormer, MemberRole::Ridge, "dormer-ridge"),
    (Framed::Dormer, MemberRole::Hip, "dormer-hip"),
    (Framed::Dormer, MemberRole::Valley, "dormer-valley"),
];

/// What the name of a mesh `frame-<part>` says: the part of the house and the role.
pub fn of_mesh(material: &str) -> Option<(Framed, MemberRole)> {
    let part = material.strip_prefix("frame-")?.split(':').next()?;
    part_of(part)
}

/// The word a piece of `framed` in the role `role` is called in the name of its mesh.
pub fn part_word(framed: Framed, role: MemberRole) -> &'static str {
    role.part(framed)
}

/// What one of those words says: the part of the house and the role it belongs to.
pub fn part_of(word: &str) -> Option<(Framed, MemberRole)> {
    PARTS.iter().find(|(.., name)| *name == word).map(|(framed, role, _)| (*framed, *role))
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
            MemberRole::TopChord => "topChord",
            MemberRole::BottomChord => "bottomChord",
            MemberRole::Web => "web",
            MemberRole::Heel => "heel",
            MemberRole::Truss => "truss",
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
            MemberRole::TopChord | MemberRole::BottomChord => "CHORD",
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
            | MemberRole::Valley
            | MemberRole::Truss => "MEMBER",
            MemberRole::Web => "STRUT",
            MemberRole::Heel => "POST",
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

impl Around {
    /// The word its side of an opening is called in the name of a piece.
    pub fn word(self) -> &'static str {
        match self {
            Around::Left => "left",
            Around::Right => "right",
            Around::Over => "over",
            Around::Under => "under",
        }
    }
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
    /// A piece laid by hand, named by the count it was added as; nothing is laid there by a layout.
    Added(u32),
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
            Place::Opening(id, side) => write!(f, "{}.{}", opening_label(id), side.word())?,
            Place::Added(n) => write!(f, "added{n}")?,
        }
        if self.nth > 0 { write!(f, "#{}", self.nth) } else { Ok(()) }
    }
}

/// Reads back what [`std::fmt::Display`] writes: `w3/stud@1.625`, `w3/trimmer@o2.left`,
/// `r0/roof-trimmer@1.200,3.000`, `level0/level-joist@2.000,3.000`, `w0/stud@added3`, with `#n` on the
/// second and later pieces of one place. The word after the `/` says what part of the house and what role
/// the piece is of, and the letter of the object's label must fit it.
impl std::str::FromStr for MemberKey {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (host, rest) = s.split_once('/').ok_or_else(|| format!("`{s}` is no piece name: it has no `/`"))?;
        let (part, place) = rest.split_once('@').ok_or_else(|| format!("`{s}` is no piece name: it has no `@`"))?;
        let (framed, role) = part_of(part).ok_or_else(|| format!("`{s}` : `{part}` is no kind of piece"))?;
        let host = host_of(host, part, framed)?;
        let (place, nth) = match place.rsplit_once('#') {
            Some((place, n)) => (place, n.parse().map_err(|_| format!("`{s}` : `{n}` is no count of pieces in a place"))?),
            None => (place, 0),
        };
        Ok(MemberKey { host, role, place: place_of_text(place, host.framed, s)?, nth })
    }
}

/// The letters at the front of an object's label, and the number at the end of it.
fn split_label(label: &str) -> Option<(&str, u32)> {
    let letters = label.chars().take_while(|c| c.is_ascii_alphabetic()).count();
    let (letters, digits) = label.split_at(letters);
    if letters.is_empty() || digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((letters, digits.parse().ok()?))
}

/// The object a label names, when the word of the piece and the label agree on the kind of it.
fn host_of(label: &str, part: &str, framed: Framed) -> Result<Host, String> {
    let (letters, id) = split_label(label).ok_or_else(|| format!("`{label}` is no object: it names no number"))?;
    let word = match framed {
        Framed::Wall => "w",
        Framed::Floor | Framed::Ceiling | Framed::Roof => "r",
        Framed::Level => "level",
        Framed::Dormer => "dm",
    };
    if letters != word {
        return Err(format!("`{label}` is no object of the kind `{part}`: one of those is `{word}<n>`"));
    }
    Ok(Host::new(framed, ArchId(id)))
}

/// The place a piece is in, as its name writes it.
fn place_of_text(text: &str, _framed: Framed, whole: &str) -> Result<Place, String> {
    let number = |v: &str| v.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("`{whole}` : `{v}` is no number"));
    if let Some(n) = text.strip_prefix("added") {
        let n: u32 = n.parse().map_err(|_| format!("`{whole}` : `{text}` is no place"))?;
        return Ok(Place::Added(n));
    }
    // A coordinate pair is `x,y`. If it has a comma, it is not an opening reference.
    if let Some((x, y)) = text.split_once(',') {
        return Ok(Place::At(Vec2::new(number(x)?, number(y)?)));
    }
    // A side of an opening is named by an object's label and a side; `1.625` is a distance, not one.
    if let Some((id, side)) = text.split_once('.') {
        if let Some((_, id)) = split_label(id) {
            let side = match side {
                "left" => Around::Left,
                "right" => Around::Right,
                "over" => Around::Over,
                "under" => Around::Under,
                _ => return Err(format!("`{whole}` : `{side}` is no side of an opening")),
            };
            return Ok(Place::Opening(ArchId(id), side));
        }
        // If it has a dot but the part before it is not a valid label, it's not an opening reference.
        // If it's not a valid label, and not a coordinate (handled above), check if it looks like a number.
        // If it's not a number either, it's likely a malformed opening reference or garbage.
        if !id.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-') {
            // Not a number, not a valid label.
            return Err(format!("`{whole}` : `{id}` is no object"));
        }
    }
    Ok(Place::Along(number(text)?))
}

impl Place {
    /// Where it is, as it is written after the `@` of a piece's name.
    pub fn word(self) -> String {
        match self {
            Place::Along(u) => format!("{:.3}", u + 0.0),
            Place::At(p) => format!("{:.3},{:.3}", p.x + 0.0, p.y + 0.0),
            Place::Opening(id, side) => format!("{}.{}", opening_label(id), side.word()),
            Place::Added(n) => format!("added{n}"),
        }
    }
}

impl MemberKey {
    /// A new piece key.
    pub fn new(host: Host, role: MemberRole, place: Place, nth: u32) -> MemberKey {
        MemberKey { host, role, place, nth }
    }

    /// This piece as the object it belongs to stores it: the word its role has, where it is put and which of those that
    /// share a place it is. `None` for a piece laid by hand, which no layout has a place for.
    pub fn piece(&self) -> Option<PieceRef> {
        match self.place {
            Place::Added(_) => None,
            _ => Some(PieceRef { role: self.role.part(self.host.framed).to_string(), place: edit_place(self.place)?, nth: self.nth }),
        }
    }
}

/// Where a piece is in the frame, as the object it belongs to stores it.
pub fn place_of(p: &EditPlace) -> Place {
    match p {
        EditPlace::Along(u) => Place::Along(*u),
        EditPlace::At(v) => Place::At(Vec2::new(v[0], v[1])),
        EditPlace::Opening { opening, side } => Place::Opening(
            *opening,
            match side {
                EditSide::Left => Around::Left,
                EditSide::Right => Around::Right,
                EditSide::Over => Around::Over,
                EditSide::Under => Around::Under,
            },
        ),
    }
}

/// Where a place in the frame is in the object that stores it, `None` for a piece laid by hand.
pub fn edit_place(p: Place) -> Option<EditPlace> {
    match p {
        Place::Along(u) => Some(EditPlace::Along(u)),
        Place::At(v) => Some(EditPlace::At([v.x, v.y])),
        Place::Opening(id, side) => Some(EditPlace::Opening {
            opening: id,
            side: match side {
                Around::Left => EditSide::Left,
                Around::Right => EditSide::Right,
                Around::Over => EditSide::Over,
                Around::Under => EditSide::Under,
            },
        }),
        Place::Added(_) => None,
    }
}

/// What became of a piece that a change by hand landed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edited {
    /// Moved, resized or cut again: its key is the laid-out place it came from.
    Changed,
    /// Made where the layout makes none.
    Added,
}

/// One piece of lumber in the frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub key: MemberKey,
    pub size: LumberSize,
    /// Its longest edge, what one cuts from a board (m).
    pub length: f64,
    pub board: Board,
    /// The whole truss this piece is part of; `None` for a member that is not one piece of a truss.
    pub truss: Option<MemberKey>,
    /// What a change by hand did to it; `None` as the layout laid it.
    pub edited: Option<Edited>,
}

/// The longest edge of `b` along its grain.
pub(super) fn length_of(b: &Board) -> f64 {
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
        self.add_with(None, role, place, size, board);
    }

    /// Add one piece of a whole truss, keeping the truss key beside the piece.
    pub(super) fn add_to(&mut self, truss: MemberKey, role: MemberRole, place: Place, size: LumberSize, board: Board) {
        self.add_with(Some(truss), role, place, size, board);
    }

    fn add_with(&mut self, truss: Option<MemberKey>, role: MemberRole, place: Place, size: LumberSize, board: Board) {
        // Places a millimetre apart are told apart; the opening's id goes below every distance.
        let mm = |v: f64| (v * 1000.0).round() as i64;
        let (a, b) = match place {
            Place::Along(u) => (mm(u), i64::MAX),
            Place::At(p) => (mm(p.x), mm(p.y)),
            Place::Opening(id, side) => (i64::from(id.0), i64::MIN + side as i64),
            // Nothing is laid here, so no two can share a place.
            Place::Added(n) => (i64::from(n), i64::MIN + 9),
        };
        let count = self.seen.entry((role, a, b)).or_insert(0);
        let key = MemberKey { host: self.host, role, place, nth: *count };
        *count += 1;
        let board = Board { part: role.part(self.host.framed), ..board };
        self.out.push(Member { key, size, length: length_of(&board), board, truss, edited: None });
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

    /// A two-storey house with a gable roof, a window and a stair: what the frame of it is laid out from.
    fn two_storey() -> cadcraft_doc::arch::ArchModel {
        use cadcraft_doc::arch::{
            ArchModel, FrameSettings, Level, LevelKind, Opening, OpeningKind, Roof, RoofDirective, Room, RoomType, Stair, Wall,
        };
        let mut m = ArchModel::default();
        let corners = [(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)].map(|(x, y)| Vec2::new(x, y));
        let mut upper = Level { index: 1, ..Default::default() };
        upper.name = "Level 2".into();
        upper.elevation = 2.7;
        upper.ceiling_height = 2.4;
        upper.structure = 0.3;
        upper.kind = LevelKind::Floor;
        m.levels.push(upper);
        for level in [0, 1] {
            for i in 0..4 {
                let mut w = Wall::new(corners[i], corners[(i + 1) % 4], 0.2);
                w.base_level = level;
                // The end walls carry the gable.
                if i == 1 || i == 3 {
                    w.roof_directive = RoofDirective::Gable;
                }
                m.push_wall(w);
            }
        }
        let floor = [(0.1, 0.1), (7.9, 0.1), (7.9, 5.9), (0.1, 5.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        for level in [0, 1] {
            m.rooms.push(Room { polygon: floor.clone(), room_type: RoomType::Living, level, ..Default::default() });
        }
        let window =
            Opening { host: m.walls[0].id, offset: 2.0, width: 1.2, height: 1.2, sill: 0.9, kind: OpeningKind::Window, ..Opening::default() };
        m.push_opening(window);
        m.push_stair(Stair { from_level: 0, to_level: 1, ..Stair::default() });
        if let Ok(roof) = crate::roof::build_roof(&m, 1, &Roof::default()) {
            m.push_roof(roof);
        }
        m.push_dormer(cadcraft_doc::arch::Dormer {
            level: 1,
            at: Vec2::new(4.0, 0.5),
            width: 1.6,
            wall_height: 0.6,
            pitch: 4.0,
            window_height: 0.48,
            ..cadcraft_doc::arch::Dormer::of(cadcraft_doc::arch::DormerKind::Gable)
        });
        m.frame = Some(FrameSettings { enabled: true, whole: true, ..FrameSettings::default() });
        m
    }

    /// Two places are one place when their numbers agree as far as the name writes them: to the millimetre, which is
    /// the measure its words carry, so a value half a millimetre off one of those reads back to it.
    fn same_place(a: &Place, b: &Place) -> bool {
        let near = |a: f64, b: f64| (a * 1000.0).round() == (b * 1000.0).round();
        match (a, b) {
            (Place::Along(u), Place::Along(v)) => near(*u, *v),
            (Place::At(p), Place::At(q)) => near(p.x, q.x) && near(p.y, q.y),
            (Place::Opening(i, s), Place::Opening(j, t)) => i == j && s == t,
            (Place::Added(m), Place::Added(n)) => m == n,
            _ => false,
        }
    }

    /// Every piece of a two-storey house is called by a name that reads back to the very piece it names.
    #[test]
    fn the_names_of_the_pieces_of_a_truss_read_back() {
        let truss = MemberKey::new(Host::new(Framed::Roof, ArchId(2)), MemberRole::Truss, Place::At(Vec2::new(4.0, 3.0)), 0);
        assert_eq!(truss.to_string(), "r2/truss@4.000,3.000");
        let read_truss = truss.to_string().parse::<MemberKey>().expect("truss key reads back");
        assert_eq!(read_truss, truss);
        assert_eq!(read_truss.role.word(), "truss");
        assert_eq!(read_truss.piece().map(|piece| piece.role).as_deref(), Some("truss"));

        for (role, part, word) in [
            (MemberRole::TopChord, "top-chord", "topChord"),
            (MemberRole::BottomChord, "bottom-chord", "bottomChord"),
            (MemberRole::Web, "web", "web"),
            (MemberRole::Heel, "heel", "heel"),
        ] {
            let key = MemberKey::new(Host::new(Framed::Roof, ArchId(2)), role, Place::Along(1.25), 0);
            assert!(key.to_string().starts_with(&format!("r2/{part}@1.250")), "{key}");
            let read = key.to_string().parse::<MemberKey>().expect("piece key reads back");
            assert_eq!(read, key);
            assert_eq!(read.role.word(), word);
            assert_eq!(read.to_string(), key.to_string());
            assert!(read.piece().is_some());
        }
    }

    #[test]
    fn every_piece_reads_back_from_its_name() {
        let m = two_storey();
        let frame = crate::frame::HouseFrame::make(&m, None);
        let keys: Vec<MemberKey> = frame.members().map(|x| x.key).collect();
        assert!(keys.len() > 10, "the house framed too little: {}", keys.len());
        let kinds: std::collections::BTreeSet<Framed> = keys.iter().map(|k| k.host.framed).collect();
        for want in [Framed::Wall, Framed::Floor, Framed::Roof, Framed::Dormer] {
            assert!(kinds.contains(&want), "{want:?} framed nothing");
        }
        assert!(keys.iter().any(|k| k.host.framed == Framed::Dormer && k.role == MemberRole::Rafter), "no dormer rafter named");
        assert!(keys.iter().any(|k| matches!(k.place, Place::Opening(..))), "no piece named by an opening");
        for key in &keys {
            let text = key.to_string();
            let back: MemberKey = text.parse().unwrap_or_else(|e| panic!("{text}: {e}"));
            // The name writes a distance to the millimetre, so the place is compared at that measure.
            assert_eq!(back.host, key.host, "{text}");
            assert_eq!(back.role, key.role, "{text}");
            assert_eq!(back.nth, key.nth, "{text}");
            assert!(same_place(&back.place, &key.place), "{text}: {} != {}", back.place.word(), key.place.word());
            assert_eq!(back.to_string(), text);
            assert!(back.piece().is_some(), "{text}");
        }
        // A piece laid by hand is called by its own count, reads back to itself, and is stored by nothing.
        let added = MemberKey { host: Host::new(Framed::Wall, ArchId(0)), role: MemberRole::Stud, place: Place::Added(3), nth: 0 };
        assert_eq!(added.to_string(), "w0/stud@added3");
        assert_eq!(added.to_string().parse::<MemberKey>().unwrap_or_else(|e| panic!("{e}")), added);
        assert!(added.piece().is_none());
    }

    /// A name that names nothing says what is wrong with it.
    #[test]
    fn a_name_that_is_none_says_what_is_wrong() {
        for (name, wrong) in [
            ("w0/banana@1", "`banana` is no kind of piece"),
            ("w0 stud@1", "it has no `/`"),
            ("w0/stud 1", "it has no `@`"),
            ("x0/stud@1", "is no object of the kind `stud`"),
            ("w0/joist@1.0", "is no object of the kind `joist`"),
            ("w0/stud@1,x", "`x` is no number"),
            ("w0/stud@o2.beside", "`beside` is no side of an opening"),
            ("w0/stud@added", "`added` is no place"),
            ("w0/stud@1#x", "`x` is no count"),
        ] {
            let err = name.parse::<MemberKey>().expect_err(name);
            assert!(err.contains(wrong), "{name}: {err}");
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

    /// Every part word in PARTS round-trips through Display and FromStr.
    #[test]
    fn every_part_word_round_trips() {
        for (framed, role, word) in PARTS {
            let host = match framed {
                Framed::Wall => Host::new(Framed::Wall, ArchId(1)),
                Framed::Floor | Framed::Ceiling | Framed::Roof => Host::new(framed, ArchId(2)),
                Framed::Level => Host::new(Framed::Level, ArchId(3)),
                Framed::Dormer => Host::new(Framed::Dormer, ArchId(4)),
            };
            let key = MemberKey::new(host, role, Place::Along(1.5), 0);
            let text = key.to_string();
            let parsed: MemberKey = text.parse().unwrap_or_else(|e| panic!("failed to parse {text}: {e}"));
            assert_eq!(parsed.host, key.host, "host mismatch for {text}");
            assert_eq!(parsed.role, key.role, "role mismatch for {text}");
            assert_eq!(parsed.place, key.place, "place mismatch for {text}");
            assert_eq!(parsed.nth, key.nth, "nth mismatch for {text}");
            assert_eq!(parsed.to_string(), text, "re-display mismatch for {text}");

            // Verify part_of and part_word consistency
            let (f, r) = part_of(word).expect("part_of failed");
            assert_eq!(f, framed);
            assert_eq!(r, role);
            assert_eq!(part_word(f, r), word);
        }
    }

    /// Hostile inputs like NaN, Infinity, or malformed coordinates are rejected.
    #[test]
    fn hostile_inputs_are_rejected() {
        let cases = [
            ("w0/stud@nan", "no number"),
            ("w0/stud@inf", "no number"),
            ("w0/stud@-inf", "no number"),
            ("w0/stud@1.0,inf", "no number"),
            ("w0/stud@inf,1.0", "no number"),
            ("w0/stud@1.0,nan", "no number"),
            ("w0/stud@1.0,", "no number"),
            ("w0/stud@,1.0", "no number"),
            ("w0/stud@", "no number"),
            ("w0/stud@1.0.0", "no number"), // Double dot in number
            ("w0/stud@1.0.0,2.0", "no number"),
            ("w0/stud@x.left", "no object"), // x is not w/r/level/dm
            ("w0/stud@o1.beside", "no side"),
            ("w0/stud@added-1", "no place"),
            ("w0/stud@added999999999999999999999", "no place"), // Overflow
            ("w0/stud@", "no number"),
            ("w0/stud@ ", "no number"),
            ("w0/stud@1.0, ", "no number"),
            ("w0/stud@ ,1.0", "no number"),
        ];
        for (input, expected_err_part) in cases {
            let err = input.parse::<MemberKey>().expect_err(&format!("expected error for {input}"));
            assert!(err.contains(expected_err_part), "error for {input} was `{err}`, expected to contain `{expected_err_part}`");
        }
    }

    /// Empty or whitespace-only places are rejected.
    #[test]
    fn empty_places_are_rejected() {
        let cases = [
            ("w0/stud@", "no number"),
            ("w0/stud@ ", "no number"),
            ("w0/stud@  ", "no number"),
            ("w0/stud@,", "no number"),
            ("w0/stud@ , ", "no number"),
        ];
        for (input, expected_err_part) in cases {
            let err = input.parse::<MemberKey>().expect_err(&format!("expected error for {input}"));
            assert!(err.contains(expected_err_part), "error for {input} was `{err}`, expected to contain `{expected_err_part}`");
        }
    }

    /// Coordinates with invalid parts are rejected with specific errors.
    #[test]
    fn invalid_coordinates_are_rejected() {
        let cases = [
            ("w0/stud@1.0,abc", "no number"),
            ("w0/stud@abc,1.0", "no number"),
            ("w0/stud@1.0,1.0.0", "no number"),
            ("w0/stud@1.0.0,1.0", "no number"),
            ("w0/stud@1.0,1.0,1.0", "no number"), // Too many commas
        ];
        for (input, expected_err_part) in cases {
            let err = input.parse::<MemberKey>().expect_err(&format!("expected error for {input}"));
            assert!(err.contains(expected_err_part), "error for {input} was `{err}`, expected to contain `{expected_err_part}`");
        }
    }

    /// Place::Added handles large numbers and distinct counts.
    #[test]
    fn added_places_handle_large_numbers() {
        let key = MemberKey::new(Host::new(Framed::Wall, ArchId(0)), MemberRole::Stud, Place::Added(u32::MAX), 0);
        let text = key.to_string();
        assert!(text.ends_with("added4294967295"), "unexpected text: {text}");
        let parsed: MemberKey = text.parse().unwrap_or_else(|e| panic!("failed to parse {text}: {e}"));
        assert_eq!(parsed.place, Place::Added(u32::MAX));
        assert_eq!(parsed.to_string(), text);

        // Ensure distinct added places are distinct keys
        let k1 = MemberKey::new(Host::new(Framed::Wall, ArchId(0)), MemberRole::Stud, Place::Added(1), 0);
        let k2 = MemberKey::new(Host::new(Framed::Wall, ArchId(0)), MemberRole::Stud, Place::Added(2), 0);
        assert_ne!(k1, k2);
        assert_ne!(k1.to_string(), k2.to_string());
    }

    /// Negative zero reads back as zero, and round-trips.
    #[test]
    fn negative_zero_reads_back_as_zero() {
        let key = MemberKey::new(Host::new(Framed::Wall, ArchId(0)), MemberRole::Stud, Place::Along(-0.0), 0);
        let text = key.to_string();
        assert!(text.contains("0.000"), "expected 0.000 in {text}");
        let parsed: MemberKey = text.parse().unwrap_or_else(|e| panic!("failed to parse {text}: {e}"));
        assert_eq!(parsed.place, Place::Along(0.0));
        assert_eq!(parsed.to_string(), text);

        let key_at = MemberKey::new(Host::new(Framed::Wall, ArchId(0)), MemberRole::Stud, Place::At(Vec2::new(-0.0, -0.0)), 0);
        let text_at = key_at.to_string();
        assert!(text_at.contains("0.000,0.000"), "expected 0.000,0.000 in {text_at}");
        let parsed_at: MemberKey = text_at.parse().unwrap_or_else(|e| panic!("failed to parse {text_at}: {e}"));
        assert_eq!(parsed_at.place, Place::At(Vec2::new(0.0, 0.0)));
        assert_eq!(parsed_at.to_string(), text_at);
    }

    /// Large coordinates round-trip correctly.
    #[test]
    fn large_coordinates_round_trip() {
        let large = 1_000_000.0;
        let key = MemberKey::new(Host::new(Framed::Wall, ArchId(0)), MemberRole::Stud, Place::Along(large), 0);
        let text = key.to_string();
        let parsed: MemberKey = text.parse().unwrap_or_else(|e| panic!("failed to parse {text}: {e}"));
        assert_eq!(parsed.place, Place::Along(large));
        assert_eq!(parsed.to_string(), text);

        let key_at = MemberKey::new(Host::new(Framed::Wall, ArchId(0)), MemberRole::Stud, Place::At(Vec2::new(large, large)), 0);
        let text_at = key_at.to_string();
        let parsed_at: MemberKey = text_at.parse().unwrap_or_else(|e| panic!("failed to parse {text_at}: {e}"));
        assert_eq!(parsed_at.place, Place::At(Vec2::new(large, large)));
        assert_eq!(parsed_at.to_string(), text_at);
    }

    /// Place::Added(0) is valid and round-trips.
    #[test]
    fn added_place_zero_is_valid() {
        let key = MemberKey::new(Host::new(Framed::Wall, ArchId(0)), MemberRole::Stud, Place::Added(0), 0);
        let text = key.to_string();
        assert!(text.ends_with("added0"), "unexpected text: {text}");
        let parsed: MemberKey = text.parse().unwrap_or_else(|e| panic!("failed to parse {text}: {e}"));
        assert_eq!(parsed.place, Place::Added(0));
        assert_eq!(parsed.to_string(), text);
    }

    /// Negative distances round-trip correctly.
    #[test]
    fn negative_distances_round_trip() {
        let key = MemberKey::new(Host::new(Framed::Wall, ArchId(1)), MemberRole::Stud, Place::Along(-1.5), 0);
        let text = key.to_string();
        assert!(text.contains("-1.500"), "expected -1.500 in {text}");
        let parsed: MemberKey = text.parse().unwrap_or_else(|e| panic!("failed to parse {text}: {e}"));
        assert_eq!(parsed.place, Place::Along(-1.5));
        assert_eq!(parsed.to_string(), text);
    }

    /// Member keys with nth indices round-trip correctly.
    #[test]
    fn nth_indices_round_trip() {
        let key = MemberKey::new(Host::new(Framed::Wall, ArchId(1)), MemberRole::Stud, Place::Along(1.0), 5);
        let text = key.to_string();
        assert!(text.ends_with("#5"), "expected #5 in {text}");
        let parsed: MemberKey = text.parse().unwrap_or_else(|e| panic!("failed to parse {text}: {e}"));
        assert_eq!(parsed.nth, 5);
        assert_eq!(parsed.place, Place::Along(1.0));
        assert_eq!(parsed.to_string(), text);
    }

    /// Opening places with all sides round-trip correctly.
    #[test]
    fn opening_sides_round_trip() {
        let host = Host::new(Framed::Wall, ArchId(1));
        let role = MemberRole::Trimmer;
        let opening = ArchId(2);

        for (side, word) in [(Around::Left, "left"), (Around::Right, "right"), (Around::Over, "over"), (Around::Under, "under")] {
            let key = MemberKey::new(host, role, Place::Opening(opening, side), 0);
            let text = key.to_string();
            assert!(text.contains(&format!("o2.{word}")), "expected o2.{word} in {text}");
            let parsed: MemberKey = text.parse().unwrap_or_else(|e| panic!("failed to parse {text}: {e}"));
            assert_eq!(parsed.place, Place::Opening(opening, side));
            assert_eq!(parsed.to_string(), text);
        }
    }
}
