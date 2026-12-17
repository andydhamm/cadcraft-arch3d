//! Trade codes for cabinets (phase 31): `B24`, `DB18`, `SB36`, `W3030`, `T2484`, `BBC36` and so on,
//! sizes in whole inches. Pure.

use crate::casework_corner::{CornerStyle, corner_info};
use crate::casework_layout::{FrontKind, fronts};
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{Cabinet, CabinetKind, Fronts};

/// Metres to the nearest whole inch; a size that is not finite (or negative) is 0.
fn inches(m: f64) -> u32 {
    if !m.is_finite() || m <= 0.0 {
        return 0;
    }
    // `as` saturates, so a huge size cannot overflow.
    (m / 0.0254).round() as u32
}

/// Whether every front of `c` is a drawer (and there is at least one).
fn only_drawers(model: &ArchModel, c: &Cabinet) -> bool {
    if c.fronts == Fronts::Drawers {
        return true;
    }
    let list = fronts(model, c);
    !list.is_empty() && list.iter().all(|f| f.kind == FrontKind::Drawer)
}

/// The trade code of a cabinet, sizes in whole inches.
///
/// A corner cabinet takes its corner code (`BBC`/`WBC` blind, `BDC`/`WDC` diagonal, `LS` base lazy
/// susan). Otherwise a base cabinet is `SB` (sink base), `DB` (drawers only) or `B` followed by the
/// width; a wall cabinet `W` and a tall cabinet `T` carry the width then the height.
pub fn cabinet_mark(model: &ArchModel, c: &Cabinet) -> String {
    let (w, h) = (inches(c.width), inches(c.height));
    if let Some(info) = corner_info(model, c) {
        match (c.kind, info.style) {
            (CabinetKind::Base, CornerStyle::Blind) => return format!("BBC{w}"),
            (CabinetKind::Wall, CornerStyle::Blind) => return format!("WBC{w}"),
            (CabinetKind::Base, CornerStyle::Diagonal) => return format!("BDC{w}"),
            (CabinetKind::Wall, CornerStyle::Diagonal) => return format!("WDC{w}"),
            (CabinetKind::Base, CornerStyle::LazySusan) => return format!("LS{w}"),
            _ => {}
        }
    }
    match c.kind {
        CabinetKind::Base if c.sink_base => format!("SB{w}"),
        CabinetKind::Base if only_drawers(model, c) => format!("DB{w}"),
        CabinetKind::Base => format!("B{w}"),
        CabinetKind::Wall => format!("W{w}{h}"),
        CabinetKind::Tall => format!("T{w}{h}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{ArchId, CornerPref};
    use cadcraft_geom::Vec2;

    fn cab(kind: CabinetKind, w: f64, h: f64) -> Cabinet {
        Cabinet { id: ArchId(1), kind, width: w, height: h, depth: 0.6, doors: 1, ..Cabinet::default() }
    }

    /// A cabinet at the origin with a partner of the same kind turning the corner at its end.
    fn corner_model(kind: CabinetKind, pref: CornerPref, leg: f64) -> (ArchModel, Cabinet) {
        let c = Cabinet { corner: pref, ..cab(kind, 0.9, 0.9) };
        let partner = Cabinet { id: ArchId(2), position: Vec2::new(0.45, c.depth + leg + 0.3), rotation: 90.0, ..cab(kind, 0.6, 0.9) };
        let mut m = ArchModel::default();
        m.cabinets.push(c.clone());
        m.cabinets.push(partner);
        (m, c)
    }

    #[test]
    fn base_cabinets_take_b_db_and_sb_codes() {
        let m = ArchModel::default();
        let b = cab(CabinetKind::Base, 0.9144, 0.876);
        assert_eq!(cabinet_mark(&m, &b), "B36");
        let sb = Cabinet { sink_base: true, ..b.clone() };
        assert_eq!(cabinet_mark(&m, &sb), "SB36");
        let db = Cabinet { fronts: Fronts::Drawers, drawers: 3, ..cab(CabinetKind::Base, 0.4572, 0.876) };
        assert_eq!(cabinet_mark(&m, &db), "DB18");
        let mixed = Cabinet { fronts: Fronts::DrawerOverDoor, drawers: 1, ..b };
        assert_eq!(cabinet_mark(&m, &mixed), "B36");
    }

    #[test]
    fn wall_and_tall_codes_carry_width_then_height() {
        let m = ArchModel::default();
        assert_eq!(cabinet_mark(&m, &cab(CabinetKind::Wall, 0.762, 0.762)), "W3030");
        assert_eq!(cabinet_mark(&m, &cab(CabinetKind::Tall, 0.6096, 2.1336)), "T2484");
    }

    #[test]
    fn corner_cabinets_take_corner_codes() {
        let (m, c) = corner_model(CabinetKind::Base, CornerPref::Auto, 0.0);
        assert_eq!(cabinet_mark(&m, &c), "BBC35");
        let (m, c) = corner_model(CabinetKind::Wall, CornerPref::Blind, 0.0);
        assert_eq!(cabinet_mark(&m, &c), "WBC35");
        let (m, c) = corner_model(CabinetKind::Base, CornerPref::Diagonal, 0.3);
        assert_eq!(cabinet_mark(&m, &c), "BDC35");
        let (m, c) = corner_model(CabinetKind::Wall, CornerPref::Diagonal, 0.3);
        assert_eq!(cabinet_mark(&m, &c), "WDC35");
        let (m, c) = corner_model(CabinetKind::Base, CornerPref::LazySusan, 0.3);
        assert_eq!(cabinet_mark(&m, &c), "LS35");
    }

    #[test]
    fn inches_round_to_the_nearest() {
        let m = ArchModel::default();
        assert_eq!(cabinet_mark(&m, &cab(CabinetKind::Base, 0.9, 0.876)), "B35");
        assert_eq!(cabinet_mark(&m, &cab(CabinetKind::Base, f64::NAN, 0.876)), "B0");
        assert_eq!(cabinet_mark(&m, &cab(CabinetKind::Tall, 0.6096, f64::INFINITY)), "T240");
    }

    #[test]
    fn an_uncovered_corner_takes_its_kind_code() {
        let (m, c) = corner_model(CabinetKind::Wall, CornerPref::LazySusan, 0.3);
        assert!(corner_info(&m, &c).is_some_and(|i| i.style == CornerStyle::LazySusan));
        assert_eq!(cabinet_mark(&m, &c), "W3535");
    }
}
