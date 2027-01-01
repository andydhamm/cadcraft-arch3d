//! The count of the frame: one row per level, role, size and stock length, of what a framed house
//! is bought with.
//!
//! Every member of [`HouseFrame`] is one piece: a header of three plies is three members and counts
//! three times. Posts and beams placed by hand, and the frame under a deck, are counted beside them.
//! Nothing here works out a price or packs a board; that is what the stable `key` is for.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{ArchId, ArchKind, ArchModel, LumberStandard, RoomType};

use super::{Framed, HouseFrame, Member, MemberKey, MemberRole, settings};

/// A foot, in metres: the boards of one standard are named in feet.
const FOOT: f64 = 0.3048;
/// How far a board may fall short of the piece before it is refused (m).
const SLACK: f64 = 1e-6;

/// The kind of truss, named by the webs that fill it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TrussKind {
    KingPost,
    Fink,
    Howe,
    Scissor,
    Mono,
}

/// What the count needs of one whole truss.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrussSize {
    pub kind: TrussKind,
    pub span: f64,
    pub pitch: f64,
    pub heel: f64,
}

/// The lengths a board is bought at, in metres, shortest first, for `standard`.
fn stocks(standard: LumberStandard) -> [f64; 7] {
    match standard {
        LumberStandard::NorthAmerican => [8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0].map(|ft| ft * FOOT),
        LumberStandard::Metric => [2.4, 3.0, 3.6, 4.2, 4.8, 5.4, 6.0],
    }
}

/// The shortest of `stocks` that is not shorter than `length`, or `None` when none is long enough.
fn board_for(length: f64, stocks: &[f64; 7]) -> Option<f64> {
    stocks.iter().copied().find(|board| *board + SLACK >= length)
}

/// One piece of lumber to count.
struct Piece {
    role: String,
    /// Where the role sits in the ordering (see [`RANKS`]).
    rank: usize,
    level: Option<u32>,
    size: String,
    /// Its deep side, for the ordering.
    depth: f64,
    length: f64,
    id: String,
}

/// One truss to count: the whole piece, not the lumber inside it.
struct TrussPiece {
    level: Option<u32>,
    truss: TrussSize,
    id: String,
}

/// What makes two trusses equal for one row: kind, span and heel to the millimetre, pitch to 0.01.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct TrussGroup {
    kind: String,
    span_mm: i64,
    pitch_hundredths: i64,
    heel_mm: i64,
}

/// What one row of the count adds up.
#[derive(Default)]
struct Made {
    count: u32,
    /// The longest piece in the row.
    longest: f64,
    /// The lengths of all its pieces added together.
    total: f64,
    level: Option<u32>,
    depth: f64,
    ids: Vec<String>,
    truss: Option<TrussSize>,
}

/// What groups the pieces of one row: a level, a role, a size and a board, and for a piece too long
/// for any board the millimetre of its length.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Group {
    /// `None` last.
    level: (u8, u32),
    rank: usize,
    role: String,
    size: String,
    /// `(None last, tenths of a metre)`.
    board: (u8, i64),
    length_mm: i64,
    truss: Option<TrussGroup>,
}

/// One row of the count: what to buy, how much of it, and which pieces make it up.
#[derive(Clone, Debug, PartialEq)]
pub struct CountRow {
    /// `lumber/<size>/<stock>`, or `timber/<size>/<stock>` for a post or a beam placed by hand.
    pub key: String,
    /// The role, as [`MemberRole::word`] and the deck's own words spell it.
    pub role: String,
    /// The size, as [`LumberSize`](cadcraft_doc::arch::LumberSize) writes it, or thickness and depth
    /// in millimetres.
    pub size: String,
    /// How many pieces are in the row.
    pub count: u32,
    /// The longest piece in the row (m).
    pub cut_length: f64,
    /// The lengths of all its pieces added together (m).
    pub total_length: f64,
    /// The board they are cut from (m); `None` when no board is long enough.
    pub stock_length: Option<f64>,
    /// Whether no board is long enough for these pieces.
    pub too_long: bool,
    /// The level they are on, when the drawing has one.
    pub level: Option<u32>,
    /// The member keys of the row.
    pub ids: Vec<String>,
    /// The truss this row counts, when the row is a truss.
    pub truss: Option<TrussSize>,
}

/// The count of the frame of `house` in `model`: one row per level, role, size and board.
///
/// Empty when the house has no frame. Posts, beams and the frame under every deck are counted beside
/// the members; a piece whose length is not finite, or is nothing, is left out.
pub fn count(model: &ArchModel, house: &HouseFrame) -> Vec<CountRow> {
    let Some(frame) = settings(model) else { return Vec::new() };
    let mut pieces = member_pieces(model, house);
    pieces.extend(timber_pieces(model));
    pieces.extend(deck_pieces(model));
    rows(pieces, member_trusses(model, house), frame.standard)
}

/// Group `pieces` as lumber and `trusses` as whole trusses into the count rows.
fn rows(pieces: Vec<Piece>, trusses: Vec<TrussPiece>, standard: LumberStandard) -> Vec<CountRow> {
    let boards = stocks(standard);
    let mut groups: BTreeMap<Group, Made> = BTreeMap::new();
    for p in pieces {
        let board = board_for(p.length, &boards);
        let group = Group {
            level: p.level.map_or((1u8, 0u32), |l| (0u8, l)),
            rank: p.rank,
            role: p.role.clone(),
            size: p.size.clone(),
            board: board.map_or((1u8, i64::MAX), |b| (0u8, (b * 10.0).round() as i64)),
            length_mm: board.map_or((p.length * 1000.0).round() as i64, |_| 0),
            truss: None,
        };
        let made = groups.entry(group).or_default();
        made.count = made.count.saturating_add(1);
        made.longest = made.longest.max(p.length);
        made.total = made.total + p.length;
        made.level = p.level;
        made.depth = p.depth;
        made.ids.push(p.id);
    }
    for TrussPiece { level, truss, id } in trusses {
        let group = Group {
            level: level.map_or((1u8, 0u32), |l| (0u8, l)),
            rank: member_rank_of("truss"),
            role: "truss".to_string(),
            size: truss_kind_label(truss.kind),
            board: (1u8, i64::MAX),
            length_mm: 0,
            truss: Some(truss_group(&truss)),
        };
        let made = groups.entry(group).or_default();
        made.count = made.count.saturating_add(1);
        made.longest = made.longest.max(truss.span);
        made.total = made.total + truss.span;
        made.level = level;
        made.depth = 0.0;
        made.ids.push(id);
        made.truss = Some(truss);
    }

    let mut rows: Vec<(Group, Made)> = groups.into_iter().collect();
    rows.sort_by(|(a, am), (b, bm)| {
        a.level
            .cmp(&b.level)
            .then(a.rank.cmp(&b.rank))
            .then(a.role.cmp(&b.role))
            .then(am.depth.total_cmp(&bm.depth))
            .then(a.size.cmp(&b.size))
            .then(a.board.cmp(&b.board))
            .then(a.length_mm.cmp(&b.length_mm))
            .then(a.truss.cmp(&b.truss))
    });
    rows.into_iter()
        .map(|(g, m)| {
            let board = m.truss.as_ref().map(|_| None).unwrap_or_else(|| board_for(m.longest, &boards));
            let too_long = m.truss.is_none() && board.is_none();
            let key = match &m.truss {
                Some(truss) => truss_key(truss),
                None => format!("{}/{}/{}", g.role_prefix(), size_key(&g.size), stock_label(standard, board, too_long)),
            };
            CountRow {
                key,
                role: g.role.clone(),
                size: g.size.clone(),
                count: m.count,
                cut_length: m.longest,
                total_length: m.total,
                stock_length: board,
                too_long,
                level: m.level,
                ids: m.ids,
                truss: m.truss,
            }
        })
        .collect()
}
impl Group {
    /// `lumber` for a member or a deck, `timber` for a post or a beam of the drawing.
    fn role_prefix(&self) -> &'static str {
        if self.role == "post" || self.role == "beam" { "timber" } else { "lumber" }
    }
}

/// The board part of a key: `<feet>ft` for the North American standard, the metres of the other one
/// with the trailing zeros dropped, and `long` where no board is long enough.
fn stock_label(standard: LumberStandard, board: Option<f64>, too_long: bool) -> String {
    if too_long {
        return "long".to_string();
    }
    let Some(board) = board else { return "long".to_string() };
    match standard {
        LumberStandard::NorthAmerican => format!("{}ft", (board / FOOT).round()),
        LumberStandard::Metric => {
            let tenths = (board * 10.0).round().max(0.0) as i64;
            let mut s = format!("{}m", tenths / 10);
            if tenths % 10 != 0 {
                s = format!("{}.{}m", tenths / 10, tenths % 10);
            }
            s
        }
    }
}

/// A size as a key holds it: small letters, `-` for a space and `_` for a slash.
fn size_key(size: &str) -> String {
    size.to_lowercase().replace(' ', "-").replace('/', "_")
}

/// Millimetres, rounded; a size is written whole.
fn mm(v: f64) -> i64 {
    (v.max(0.0) * 1000.0).round() as i64
}

/// The roles in the order they sit in the count, then everything else under its own name.
const RANKS: [&str; 25] = [
    "stud",
    "corner",
    "backing",
    "king",
    "trimmer",
    "cripple",
    "blocking",
    "plate",
    "sill",
    "header",
    "filler",
    "joist",
    "rim",
    "ledger",
    "sillPlate",
    "rafter",
    "truss",
    "flyRafter",
    "lookout",
    "subFascia",
    "tie",
    "ridge",
    "hip",
    "valley",
    "purlin",
];

/// Every role that is not one of these sits after them all.
const OTHER_RANK: usize = RANKS.len();

/// The level a member is on, from the object it is in.
fn level_of(model: &ArchModel, m: &Member) -> Option<u32> {
    match m.key.host.framed {
        Framed::Wall => model.wall(m.key.host.id).map(|w| w.base_level),
        Framed::Floor | Framed::Ceiling => model.room(m.key.host.id).map(|r| r.level),
        Framed::Level => Some(m.key.host.id.0),
        Framed::Roof => model.roof(m.key.host.id).map(|r| r.level),
        Framed::Dormer => model.dormer(m.key.host.id).map(|d| d.level),
    }
}

/// One piece, when its length can be used.
fn piece(role: &str, level: Option<u32>, size: &str, depth: f64, length: f64, id: String) -> Option<Piece> {
    if !length.is_finite() || length <= 0.0 {
        return None;
    }
    Some(Piece {
        role: role.to_string(),
        rank: if role.starts_with("deck") || role == "post" || role == "beam" { OTHER_RANK } else { member_rank_of(role) },
        level,
        size: size.to_string(),
        depth,
        length,
        id,
    })
}

/// The rank of a role by its word; a word the table does not know is an other.
fn member_rank_of(word: &str) -> usize {
    RANKS.iter().position(|w| *w == word).map_or(OTHER_RANK, |k| k)
}

/// The kind's key, as a count-row key holds it.
fn truss_kind_key(kind: TrussKind) -> String {
    match kind {
        TrussKind::KingPost => "kingPost",
        TrussKind::Fink => "fink",
        TrussKind::Howe => "howe",
        TrussKind::Scissor => "scissor",
        TrussKind::Mono => "mono",
    }
    .to_string()
}

/// The kind's label, as a count-row size holds it.
fn truss_kind_label(kind: TrussKind) -> String {
    match kind {
        TrussKind::KingPost => "king post",
        TrussKind::Fink => "fink",
        TrussKind::Howe => "howe",
        TrussKind::Scissor => "scissor",
        TrussKind::Mono => "mono",
    }
    .to_string()
}

/// Pitch without trailing zeros: 6.0 is `6`, 4.50 is `4.5`, 4.25 is `4.25`.
fn pitch_key(pitch: f64) -> String {
    let hundredths = (pitch.max(0.0) * 100.0).round() as i64;
    let whole = hundredths / 100;
    let frac = hundredths % 100;
    if frac == 0 {
        format!("{whole}")
    } else if frac % 10 == 0 {
        format!("{whole}.{}", frac / 10)
    } else {
        format!("{whole}.{frac:02}")
    }
}

/// The equal-truss key held by a row.
fn truss_group(truss: &TrussSize) -> TrussGroup {
    TrussGroup {
        kind: truss_kind_key(truss.kind),
        span_mm: (truss.span.max(0.0) * 1000.0).round() as i64,
        pitch_hundredths: (truss.pitch.max(0.0) * 100.0).round() as i64,
        heel_mm: (truss.heel.max(0.0) * 1000.0).round() as i64,
    }
}

/// `truss/<kind key>/<span in mm>/<pitch>/<heel in mm>`.
fn truss_key(truss: &TrussSize) -> String {
    format!(
        "truss/{}/{}/{}/{}",
        truss_kind_key(truss.kind),
        (truss.span.max(0.0) * 1000.0).round(),
        pitch_key(truss.pitch),
        (truss.heel.max(0.0) * 1000.0).round()
    )
}

/// One truss piece from the data the builder stored on the member.
fn truss_piece(level: Option<u32>, truss: TrussSize, id: String) -> TrussPiece {
    TrussPiece { level, truss, id }
}

/// A member piece, unless the member is one whole truss; then the lumber inside it is not counted.
fn member_piece(role: &str, level: Option<u32>, size: &str, depth: f64, length: f64, id: String, truss: Option<TrussSize>) -> Option<Piece> {
    if truss.is_some() {
        return None;
    }
    piece(role, level, size, depth, length, id)
}

/// Every member of `house` that is not one whole truss, one lumber piece each.
fn member_pieces(model: &ArchModel, house: &HouseFrame) -> Vec<Piece> {
    house
        .members()
        .filter(|m| m.truss.is_none())
        .filter_map(|m| {
            let role = m.key.role.word();
            piece(role, level_of(model, m), &m.size.to_string(), m.size.depth, m.length, m.key.to_string())
        })
        .collect()
}

/// Every member of `house` that is one whole truss, one truss piece each.
fn member_trusses(model: &ArchModel, house: &HouseFrame) -> Vec<TrussPiece> {
    let mut out = Vec::new();
    let mut seen: Vec<MemberKey> = Vec::new();
    for m in house.members().filter(|m| m.truss.is_some()) {
        let Some(key) = m.truss.as_ref() else { continue };
        if seen.contains(key) {
            continue;
        }
        seen.push(*key);
        let pieces: Vec<&Member> = house.members().filter(|x| x.truss.as_ref() == Some(key)).collect();
        if let Some(truss) = truss_size_of(&pieces) {
            out.push(truss_piece(level_of(model, m), truss, key.to_string()));
        }
    }
    out
}

/// The sizes of one whole truss, read from the pieces that carry its key.
fn truss_size_of(pieces: &[&Member]) -> Option<TrussSize> {
    let pitch = truss_pitch(pieces)?;
    let span = truss_span(pieces)?;
    Some(TrussSize { kind: truss_kind_of(pieces)?, span, pitch, heel: truss_heel(pieces) })
}

/// The kind from the webs that fill it.
fn truss_kind_of(pieces: &[&Member]) -> Option<TrussKind> {
    let webs = pieces.iter().filter(|m| m.key.role == MemberRole::Web).count();
    match webs {
        1 => Some(TrussKind::KingPost),
        2 => Some(TrussKind::Mono),
        3 => Some(TrussKind::Scissor),
        4 => Some(TrussKind::Fink),
        5 => Some(TrussKind::Howe),
        _ => None,
    }
}

/// The roof pitch as rise per 12, from the top chord's own plane.
fn truss_pitch(pieces: &[&Member]) -> Option<f64> {
    pieces
        .iter()
        .filter(|m| matches!(m.key.role, MemberRole::TopChord | MemberRole::Rafter))
        .filter_map(|m| truss_top_pitch(m))
        .reduce(f64::max)
        .filter(|pitch| pitch.is_finite() && *pitch > 0.0)
}

fn truss_top_pitch(m: &Member) -> Option<f64> {
    let plane = m.board.tilt.map(|t| t[1])?;
    let gradient = (plane[0] * plane[0] + plane[1] * plane[1]).sqrt();
    (gradient.is_finite() && gradient > 1e-9).then(|| gradient * 12.0)
}

/// The horizontal distance between the farthest corners of the truss pieces.
fn truss_span(pieces: &[&Member]) -> Option<f64> {
    let bottom: Vec<&Member> = pieces.iter().copied().filter(|m| m.key.role == MemberRole::BottomChord).collect();
    let chosen = if bottom.is_empty() { pieces.to_vec() } else { bottom };
    farthest_plan_distance(&chosen)
}

fn farthest_plan_distance(pieces: &[&Member]) -> Option<f64> {
    let mut best: f64 = 0.0;
    for a in pieces {
        for p in &a.board.ring {
            if !p.is_finite() {
                continue;
            }
            for b in pieces {
                for q in &b.board.ring {
                    if q.is_finite() {
                        best = best.max(f64::from((*p - *q).len()));
                    }
                }
            }
        }
    }
    (best.is_finite() && best > 0.0).then_some(best)
}

/// The upright at a heel, when a piece gives one; zero where the geometry says none.
fn truss_heel(pieces: &[&Member]) -> f64 {
    pieces
        .iter()
        .filter(|m| m.key.role == MemberRole::Heel)
        .filter_map(|m| (m.board.z.1 - m.board.z.0).is_finite().then(|| (m.board.z.1 - m.board.z.0).max(0.0)))
        .fold(0.0, f64::max)
        .max(0.0)
}

/// The posts and beams placed by hand.
fn timber_pieces(model: &ArchModel) -> Vec<Piece> {
    let mut out = Vec::new();
    for post in &model.posts {
        let size = mm(post.size);
        let side = format!("{size}x{size}");
        out.extend(piece("post", Some(post.level), &side, post.size, post.height, ArchKind::Post.label(post.id)));
    }
    for beam in &model.beams {
        let side = format!("{}x{}", mm(beam.width), mm(beam.depth));
        out.extend(piece("beam", Some(beam.level), &side, beam.depth, beam.length(), ArchKind::Beam.label(beam.id)));
    }
    out
}

/// The frame under every deck of the model.
fn deck_pieces(model: &ArchModel) -> Vec<Piece> {
    let mut out = Vec::new();
    let rooms: Vec<(ArchId, u32)> = model.rooms.iter().filter(|r| r.room_type == RoomType::Deck).map(|r| (r.id, r.level)).collect();
    for (id, level) in rooms {
        let Some(room) = model.room(id) else { continue };
        let grade = crate::deck::site_grade(model);
        let Some(frame) = crate::deck::frame(model, room, &grade) else { continue };
        let at = ArchKind::Room.label(id);
        let mut one = |role: &str, a: cadcraft_geom::Vec2, b: cadcraft_geom::Vec2, width: f64, depth: f64| {
            out.extend(piece(role, Some(level), &format!("{}x{}", mm(width), mm(depth)), depth, (b - a).len(), at.clone()));
        };
        if let Some(ledger) = &frame.ledger {
            one("deckLedger", ledger.a, ledger.b, ledger.width, ledger.top - ledger.bottom);
        }
        for joist in &frame.joists {
            one("deckJoist", joist.a, joist.b, joist.width, joist.top - joist.bottom);
        }
        for rim in &frame.rims {
            one("deckRim", rim.a, rim.b, rim.width, rim.top - rim.bottom);
        }
        for beam in &frame.beams {
            one("deckBeam", beam.a, beam.b, beam.width, beam.top - beam.bottom);
        }
        for post in &frame.posts {
            out.extend(piece("deckPost", Some(level), &format!("{}x{}", mm(post.size), mm(post.size)), post.size, post.top - post.grade, at.clone()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use cadcraft_doc::arch::{Beam, FrameSettings, Post, Room, Wall};
    use cadcraft_geom::Vec2;

    /// An 8 x 6 m house with a room, a roof and a frame.
    fn model() -> ArchModel {
        let mut m = ArchModel::default();
        let c = [(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)].map(|(x, y)| Vec2::new(x, y));
        for i in 0..4 {
            m.push_wall(Wall::new(c[i], c[(i + 1) % 4], 0.2));
        }
        let inside = [(0.1, 0.1), (7.9, 0.1), (7.9, 5.9), (0.1, 5.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.push_room(Room { polygon: inside, ..Room::default() });
        let roof = crate::roof::build_roof(&m, 0, &Default::default()).expect("a roof");
        m.push_roof(roof);
        m.frame = Some(FrameSettings { enabled: true, ..Default::default() });
        m
    }

    fn frame_of(m: &ArchModel) -> HouseFrame {
        HouseFrame::make(m, None)
    }

    #[test]
    fn the_count_adds_up_to_the_members() {
        let m = model();
        let house = frame_of(&m);
        let rows = count(&m, &house);
        assert!(!rows.is_empty(), "a framed house has no count");
        let total: usize = rows.iter().map(|r| r.count as usize).sum();
        assert_eq!(total, house.members().count());
        let boards = stocks(LumberStandard::NorthAmerican);
        for row in &rows {
            assert!(row.count > 0, "{}", row.key);
            assert!(row.total_length + 1e-9 >= row.cut_length, "{}", row.key);
            assert!(row.ids.len() == row.count as usize, "{}", row.key);
            if let Some(board) = row.stock_length {
                assert!(board + SLACK >= row.cut_length, "{}", row.key);
                assert!(boards.contains(&board), "{}", row.key);
            }
        }
        // The rows are in their order: a level, then a role, then a size, then a board.
        let levels: Vec<Option<u32>> = rows.iter().map(|r| r.level).collect();
        assert!(levels.windows(2).all(|w| w[0].is_none() || w[1].is_none() || w[0] <= w[1]), "{levels:?}");
    }

    #[test]
    fn a_piece_takes_the_shortest_board_that_is_long_enough() {
        let m = model();
        let rows = count(&m, &frame_of(&m));
        let boards = stocks(LumberStandard::NorthAmerican);
        let on_a_board = rows.iter().filter(|r| r.stock_length.is_some()).count();
        assert!(on_a_board > 0, "no piece was put on a board");
        for row in rows.iter().filter(|r| r.stock_length.is_some()) {
            let want = boards.iter().copied().find(|b| *b + SLACK >= row.cut_length);
            assert_eq!(want, row.stock_length, "{} takes {:?} for {}", row.key, row.stock_length, row.cut_length);
        }
        // The metric standard's boards are its own.
        let mut metric = model();
        metric.frame = Some(FrameSettings { enabled: true, standard: LumberStandard::Metric, ..Default::default() });
        let metric_boards = stocks(LumberStandard::Metric);
        let rows = count(&metric, &frame_of(&metric));
        assert!(!rows.is_empty(), "the metric standard counts nothing");
        for row in rows.iter().filter(|r| r.stock_length.is_some()) {
            let board = row.stock_length.expect("a board");
            assert!(metric_boards.iter().any(|b| (*b - board).abs() < 1e-9), "{} takes {}", row.key, board);
            assert!(row.key.ends_with('m'), "{}", row.key);
        }
    }

    #[test]
    fn a_piece_longer_than_any_board_is_marked_and_counted() {
        let m = model();
        let boards = stocks(LumberStandard::NorthAmerican);
        let rows = count(&m, &frame_of(&m));
        // The plates run along an 8 m wall, so they are past the longest 20 ft board.
        let long = rows.iter().filter(|r| r.too_long).collect::<Vec<_>>();
        assert!(!long.is_empty(), "no over-long piece is marked: {:?}", rows.iter().map(|r| &r.key).collect::<Vec<_>>());
        for row in &long {
            assert!(row.stock_length.is_none(), "{}", row.key);
            assert!(row.key.ends_with("/long"), "{}", row.key);
            assert!(row.cut_length > boards[6], "{} is {} long", row.key, row.cut_length);
            assert!(row.total_length + 1e-9 >= row.cut_length);
        }
        assert!(long.iter().any(|r| r.role == "plate"), "the plates are the over-long pieces");
    }

    #[test]
    fn posts_beams_and_decks_are_counted() {
        let mut m = model();
        let members = frame_of(&m).members().count();
        m.push_post(Post { ..Default::default() });
        m.push_beam(Beam { ..Default::default() });
        let deck = Room {
            polygon: [(20.0, 20.0), (24.0, 20.0), (24.0, 23.0), (20.0, 23.0)].map(|(x, y)| Vec2::new(x, y)).to_vec(),
            room_type: RoomType::Deck,
            deck_height: Some(0.9),
            ..Room::default()
        };
        m.push_room(deck);

        let rows = count(&m, &frame_of(&m));
        let roles: Vec<&str> = rows.iter().map(|r| r.role.as_str()).collect();
        for role in ["post", "beam", "deckJoist", "deckRim", "deckBeam", "deckPost"] {
            assert!(roles.iter().any(|r| *r == role), "{role} is missing from {roles:?}");
        }
        let post = rows.iter().find(|r| r.role == "post").expect("the post");
        assert!(post.key.starts_with("timber/"), "{}", post.key);
        assert_eq!(post.level, Some(0));
        assert!(post.cut_length > 0.0);
        // The deck's frame is counted beside the members' own.
        let deck_rows: Vec<&CountRow> = rows.iter().filter(|r| r.role.starts_with("deck")).collect();
        assert!(!deck_rows.is_empty());
        assert!(deck_rows.iter().all(|r| r.level == Some(0)));
        assert!(rows.iter().map(|r| r.count as usize).sum::<usize>() >= members);
        // A house without a frame has no count at all.
        let mut off = model();
        off.frame = None;
        assert!(count(&off, &frame_of(&off)).is_empty());
    }

    #[test]
    fn equal_trusses_are_one_row() {
        let one = || TrussSize { kind: TrussKind::Fink, span: 7.106, pitch: 6.0, heel: 0.529 };
        let rows = rows(
            Vec::new(),
            vec![truss_piece(Some(0), one(), "w0/truss@0".to_string()), truss_piece(Some(0), one(), "w0/truss@1".to_string())],
            LumberStandard::NorthAmerican,
        );
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.key, "truss/fink/7106/6/529");
        assert_eq!(row.role, "truss");
        assert_eq!(row.size, "fink");
        assert_eq!(row.count, 2);
        assert!((row.cut_length - 7.106).abs() < 1e-9);
        assert!((row.total_length - 14.212).abs() < 1e-9);
        assert_eq!(row.stock_length, None);
        assert!(!row.too_long);
        assert_eq!(row.ids, vec!["w0/truss@0".to_string(), "w0/truss@1".to_string()]);
        assert!(row.truss.is_some());
    }

    #[test]
    fn the_lumber_in_a_truss_is_not_counted_beside_it() {
        let skipped = member_piece(
            "rafter",
            Some(0),
            "2x6",
            0.038,
            7.106,
            "w0/rafter@0".to_string(),
            Some(TrussSize { kind: TrussKind::Fink, span: 7.106, pitch: 6.0, heel: 0.529 }),
        );
        assert!(skipped.is_none());

        let rows = rows(
            vec![
                piece("stud", Some(0), "2x4", 0.038, 2.4, "w0/stud@0".to_string()).expect("a stud"),
                piece("plate", Some(0), "2x4", 0.038, 8.0, "w0/plate@0".to_string()).expect("a plate"),
            ],
            vec![truss_piece(Some(0), TrussSize { kind: TrussKind::Fink, span: 7.106, pitch: 4.5, heel: 0.529 }, "w0/truss@0".to_string())],
            LumberStandard::NorthAmerican,
        );
        assert!(!rows.iter().any(|r| r.role == "rafter"));
        assert_eq!(rows.iter().filter(|r| r.role == "truss").count(), 1);
        assert_eq!(rows.iter().map(|r| r.count as usize).sum::<usize>(), 3);
    }
}
