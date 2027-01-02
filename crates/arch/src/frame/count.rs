//! The count of the frame: one row per level, role, size and stock length, of what a framed house
//! is bought with.
//!
//! Every member of [`HouseFrame`] is one piece: a header of three plies is three members and counts
//! three times. Posts and beams placed by hand, and the frame under a deck, are counted beside them.
//! Nothing here works out a price or packs a board; that is what the stable `key` is for.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{ArchId, ArchKind, ArchModel, LumberStandard, RoomType, TrussKind};

use super::{Framed, HouseFrame, Member, settings};

/// A foot, in metres: the boards of one standard are named in feet.
const FOOT: f64 = 0.3048;
/// How far a board may fall short of the piece before it is refused (m).
const SLACK: f64 = 1e-6;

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
        // A truss is one piece, so every number of its row must be one that can be written.
        if !usable(&truss) {
            continue;
        }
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

/// A truss is counted only when its span is a length and every number of its key is finite.
fn usable(truss: &TrussSize) -> bool {
    truss.span.is_finite() && truss.span > 0.0 && [truss.pitch, truss.heel].iter().all(|v| v.is_finite())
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

/// Every truss of `house`, as it was laid out.
fn member_trusses(model: &ArchModel, house: &HouseFrame) -> Vec<TrussPiece> {
    let level = |id: ArchId| model.roof(id).map(|r| r.level);
    let of = |t: &super::Truss| {
        truss_piece(level(t.key.host.id), TrussSize { kind: t.kind, span: t.span, pitch: t.pitch, heel: t.heel }, t.key.to_string())
    };
    house.trusses().map(of).collect()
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

    /// The order the table gives the roles, not the order the pieces arrived in.
    #[test]
    fn a_truss_row_stands_after_the_rafters_of_its_level() {
        let rows = rows(
            vec![
                piece("rafter", Some(0), "2x6", 0.038, 7.106, "w0/rafter@0".to_string()).expect("a rafter"),
                piece("stud", Some(0), "2x4", 0.038, 2.4, "w0/stud@0".to_string()).expect("a stud"),
            ],
            vec![truss_piece(Some(0), TrussSize { kind: TrussKind::Fink, span: 7.106, pitch: 6.0, heel: 0.529 }, "w0/truss@0".to_string())],
            LumberStandard::NorthAmerican,
        );
        let roles: Vec<&str> = rows.iter().map(|r| r.role.as_str()).collect();
        assert_eq!(roles, vec!["stud", "rafter", "truss"], "{roles:?}");

        let truss = rows.iter().find(|r| r.role == "truss").expect("the truss");
        assert_eq!(truss.key, "truss/fink/7106/6/529");
        assert_eq!(truss.size, "fink");
        assert_eq!(truss.count, 1);
        assert_eq!(truss.ids, vec!["w0/truss@0".to_string()]);
        assert_eq!(truss.level, Some(0));
        assert_eq!(truss.stock_length, None, "a truss is not cut from a board");
        assert!(!truss.too_long);
        assert_eq!(truss.truss, Some(TrussSize { kind: TrussKind::Fink, span: 7.106, pitch: 6.0, heel: 0.529 }));
    }

    /// What makes two trusses equal: a millimetre of span or of heel, a tenth of a degree of pitch, and
    /// the kind, each tell them apart.
    #[test]
    fn trusses_that_differ_by_a_millimetre_are_not_one_row() {
        let size = |span: f64, pitch: f64, kind: TrussKind| TrussSize { kind, span, pitch, heel: 0.529 };
        let rows = rows(
            Vec::new(),
            vec![
                truss_piece(Some(0), size(7.106, 6.0, TrussKind::Fink), "w0/truss@0".to_string()),
                truss_piece(Some(0), size(7.107, 6.0, TrussKind::Fink), "w0/truss@1".to_string()),
                truss_piece(Some(0), size(7.106, 6.004, TrussKind::Fink), "w0/truss@2".to_string()),
                truss_piece(Some(0), size(7.106, 6.0, TrussKind::KingPost), "w0/truss@3".to_string()),
            ],
            LumberStandard::NorthAmerican,
        );
        let keys: Vec<&str> = rows.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, vec!["truss/fink/7106/6/529", "truss/fink/7107/6/529", "truss/kingPost/7106/6/529"], "{keys:?}");

        // The row that took two trusses adds both spans and holds both ids.
        let first = &rows[0];
        assert_eq!(first.count, 2);
        assert!((first.total_length - 14.212).abs() < 1e-9);
        assert_eq!(first.ids, vec!["w0/truss@0".to_string(), "w0/truss@2".to_string()]);
        assert_eq!(rows[2].count, 1);
    }

    /// A truss of no usable length, or a pitch or a heel that is not finite, is left out and never puts
    /// `NaN` or `inf` in a key.
    #[test]
    fn a_truss_with_an_unusable_number_is_not_counted() {
        let bad = [
            TrussSize { kind: TrussKind::Fink, span: f64::NAN, pitch: 6.0, heel: 0.529 },
            TrussSize { kind: TrussKind::Fink, span: 0.0, pitch: 6.0, heel: 0.529 },
            TrussSize { kind: TrussKind::Fink, span: -1.0, pitch: 6.0, heel: 0.529 },
            TrussSize { kind: TrussKind::Fink, span: f64::INFINITY, pitch: 6.0, heel: 0.529 },
            TrussSize { kind: TrussKind::Fink, span: 7.106, pitch: f64::NAN, heel: 0.529 },
            TrussSize { kind: TrussKind::Fink, span: 7.106, pitch: 6.0, heel: f64::NAN },
        ];
        let trusses: Vec<TrussPiece> = bad.iter().enumerate().map(|(i, size)| truss_piece(Some(0), *size, format!("w0/truss@{i}"))).collect();
        assert!(rows(Vec::new(), trusses, LumberStandard::NorthAmerican).is_empty(), "a unusable truss was counted");

        // A usable one beside lumber counts, and its key is all digits.
        let rows = rows(
            vec![piece("stud", Some(0), "2x4", 0.038, 2.4, "w0/stud@0".to_string()).expect("a stud")],
            vec![truss_piece(Some(0), TrussSize { kind: TrussKind::Howe, span: 12.0, pitch: 4.25, heel: 0.5 }, "w0/truss@9".to_string())],
            LumberStandard::NorthAmerican,
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].key, "truss/howe/12000/4.25/500");
        assert!(rows.iter().all(|r| !r.key.contains("NaN") && !r.key.contains("inf")), "{rows:?}");
    }

    /// The pitch in a key carries no trailing zeros, and is written to two digits where it needs them.
    #[test]
    fn the_pitch_of_a_truss_key_has_no_trailing_zeros() {
        assert_eq!(pitch_key(6.0), "6");
        assert_eq!(pitch_key(4.5), "4.5");
        assert_eq!(pitch_key(4.50), "4.5");
        assert_eq!(pitch_key(4.25), "4.25");
        assert_eq!(pitch_key(0.0), "0");
        assert_eq!(pitch_key(0.004), "0");
        assert_eq!(pitch_key(0.006), "0.01");
        // A pitch that is nothing at all is floored, not written as a minus sign.
        assert_eq!(pitch_key(-2.0), "0");
    }

    /// The level is part of what makes a truss row, and a truss with no level stands last.
    #[test]
    fn equal_trusses_on_two_levels_are_two_rows() {
        let one = || TrussSize { kind: TrussKind::Fink, span: 7.106, pitch: 6.0, heel: 0.529 };
        let rows = rows(
            Vec::new(),
            vec![
                truss_piece(Some(0), one(), "w0/truss@0".to_string()),
                truss_piece(None, one(), "r/truss@0".to_string()),
                truss_piece(Some(1), one(), "w4/truss@0".to_string()),
            ],
            LumberStandard::NorthAmerican,
        );
        let levels: Vec<Option<u32>> = rows.iter().map(|r| r.level).collect();
        assert_eq!(levels, vec![Some(0), Some(1), None], "{levels:?}");
        assert!(rows.iter().all(|r| r.count == 1), "{rows:?}");
        assert!(rows.iter().all(|r| (r.cut_length - 7.106).abs() < 1e-9), "{rows:?}");
        assert!(rows.iter().all(|r| r.key == "truss/fink/7106/6/529"), "{rows:?}");
    }
}
