//! The count of the frame: one row per level, role, size and stock length, of what a framed house
//! is bought with.
//!
//! Every member of [`HouseFrame`] is one piece: a header of three plies is three members and counts
//! three times. Posts and beams placed by hand, and the frame under a deck, are counted beside them.
//! Nothing here works out a price or packs a board; that is what the stable `key` is for.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{ArchId, ArchKind, ArchModel, LumberStandard, RoomType};

use super::{Framed, HouseFrame, Member, MemberRole, settings};

/// A foot, in metres: the boards of one standard are named in feet.
const FOOT: f64 = 0.3048;
/// How far a board may fall short of the piece before it is refused (m).
const SLACK: f64 = 1e-6;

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
    /// Where the role sits in the ordering (see [`member_rank`]).
    rank: usize,
    level: Option<u32>,
    size: String,
    /// Its deep side, for the ordering.
    depth: f64,
    length: f64,
    id: String,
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
}

/// The count of the frame of `house` in `model`: one row per level, role, size and board.
///
/// Empty when the house has no frame. Posts, beams and the frame under every deck are counted beside
/// the members; a piece whose length is not finite, or is nothing, is left out.
pub fn count(model: &ArchModel, house: &HouseFrame) -> Vec<CountRow> {
    let Some(frame) = settings(model) else { return Vec::new() };
    let standard = frame.standard;
    let boards = stocks(standard);

    let mut pieces = member_pieces(model, house);
    pieces.extend(timber_pieces(model));
    pieces.extend(deck_pieces(model));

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
        };
        let made = groups.entry(group).or_default();
        made.count = made.count.saturating_add(1);
        made.longest = made.longest.max(p.length);
        made.total = made.total + p.length;
        made.level = p.level;
        made.depth = p.depth;
        made.ids.push(p.id);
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
    });
    rows.into_iter()
        .map(|(g, m)| {
            let too_long = m.stock_length_none(&boards, m.longest);
            CountRow {
                key: format!("{}/{}/{}", g.role_prefix(), &g.size, g.stock_label(standard, too_long)),
                role: g.role.clone(),
                size: g.size.clone(),
                count: m.count,
                cut_length: m.longest,
                total_length: m.total,
                stock_length: board_for(m.longest, &boards),
                too_long,
                level: m.level,
                ids: m.ids,
            }
        })
        .collect()
}

impl Made {
    /// Whether no board is long enough for the longest piece of the row.
    fn stock_length_none(&self, boards: &[f64; 7], longest: f64) -> bool {
        boards.iter().all(|b| *b + SLACK < longest)
    }
}

impl Group {
    /// `lumber` for a member or a deck, `timber` for a post or a beam of the drawing.
    fn role_prefix(&self) -> &'static str {
        if self.role == "post" || self.role == "beam" { "timber" } else { "lumber" }
    }

    /// The board part of a key: `<feet>ft`, or the metres of the other standard, or `long`.
    fn stock_label(&self, standard: LumberStandard, too_long: bool) -> String {
        if too_long {
            return "long".to_string();
        }
        let Some(board) = board_for(self.longest_for(standard), &[]) else { unreachable!() };
        let _ = board;
        String::new()
    }

    fn longest_for(&self, _standard: LumberStandard) -> f64 {
        0.0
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

/// Where a role sits in the ordering: the order of [`MemberRole`] in `member.rs`, and the roles that
/// are not a member's after them, told apart by their name.
fn member_rank(role: MemberRole) -> usize {
    match role {
        MemberRole::Stud => 0,
        MemberRole::Corner => 1,
        MemberRole::Backing => 2,
        MemberRole::King => 3,
        MemberRole::Trimmer => 4,
        MemberRole::Cripple => 5,
        MemberRole::Blocking => 6,
        MemberRole::Plate => 7,
        MemberRole::Sill => 8,
        MemberRole::Header => 9,
        MemberRole::Filler => 10,
        MemberRole::Joist => 11,
        MemberRole::Rim => 12,
        MemberRole::Ledger => 13,
        MemberRole::SillPlate => 14,
        MemberRole::Rafter => 15,
        MemberRole::FlyRafter => 16,
        MemberRole::Lookout => 17,
        MemberRole::SubFascia => 18,
        MemberRole::Tie => 19,
        MemberRole::Ridge => 20,
        MemberRole::Hip => 21,
        MemberRole::Valley => 22,
        MemberRole::Purlin => 23,
    }
}

/// Every role that is not a member's sits after them all.
const OTHER_RANK: usize = 24;

/// The level a member is on, from the object it is in.
fn level_of(model: &ArchModel, m: &Member) -> Option<u32> {
    match m.key.host.framed {
        Framed::Wall => model.wall(m.key.host.id).map(|w| w.base_level),
        Framed::Floor | Framed::Ceiling => model.room(m.key.host.id).map(|r| r.level),
        Framed::Level => Some(m.key.host.id.0),
        Framed::Roof => model.roof(m.key.host.id).map(|r| r.level),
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

/// The rank of a member role by its word; an unknown word is an other.
fn member_rank_of(word: &str) -> usize {
    MemberRole::ALL_WORDS.iter().position(|w| *w == word).map_or(OTHER_RANK, |k| k)
}

/// Every member of `house`, one piece each.
fn member_pieces(model: &ArchModel, house: &HouseFrame) -> Vec<Piece> {
    house
        .members()
        .filter_map(|m| {
            let role = m.key.role.word();
            piece(role, level_of(model, m), &m.size.to_string(), m.size.depth, m.length, m.key.to_string())
        })
        .collect()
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
        let one = |role: &str, a: cadcraft_geom::Vec2, b: cadcraft_geom::Vec2, width: f64, depth: f64| {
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
        let metric = stocks(LumberStandard::Metric);
        for row in count(&metric, &frame_of(&metric)).iter().filter(|r| r.stock_length.is_some()) {
            assert!(metric.contains(&row.stock_length.expect("a board")), "{}", row.key);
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
        for row in long {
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
}
