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
/// width; a wall cabinet `W` and a tall cabinet `T` carry the width then the height, each at least
/// two digits (`W0930`, not `W930`, which would also read as 93 by 0), as the trade writes them.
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
        CabinetKind::Wall => format!("W{w:02}{h:02}"),
        CabinetKind::Tall => format!("T{w:02}{h:02}"),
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

    /// A wall or tall cabinet under 10 inches in either size keeps two digits per size, so its
    /// code has one reading: a 9 x 36 wall cabinet is `W0936`, never `W936`, which also reads as
    /// 93 x 6, and two different cabinets never share a code.
    #[test]
    fn narrow_wall_and_tall_codes_pad_each_size_to_two_digits() {
        let m = ArchModel::default();
        let inch = 0.0254;
        assert_eq!(cabinet_mark(&m, &cab(CabinetKind::Wall, 9.0 * inch, 36.0 * inch)), "W0936");
        assert_eq!(cabinet_mark(&m, &cab(CabinetKind::Tall, 9.0 * inch, 84.0 * inch)), "T0984");
        let a = cabinet_mark(&m, &cab(CabinetKind::Wall, 9.0 * inch, 36.0 * inch));
        let b = cabinet_mark(&m, &cab(CabinetKind::Wall, 93.0 * inch, 6.0 * inch));
        assert_ne!(a, b, "a 9 x 36 and a 93 x 6 wall cabinet share the code {a}");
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
        assert_eq!(cabinet_mark(&m, &cab(CabinetKind::Tall, 0.6096, f64::INFINITY)), "T2400");
    }

    #[test]
    fn an_uncovered_corner_takes_its_kind_code() {
        let (m, c) = corner_model(CabinetKind::Wall, CornerPref::LazySusan, 0.3);
        assert!(corner_info(&m, &c).is_some_and(|i| i.style == CornerStyle::LazySusan));
        assert_eq!(cabinet_mark(&m, &c), "W3535");
    }

    #[test]
    fn zero_dimensions_give_zero_in_codes() {
        let m = ArchModel::default();
        let b = cab(CabinetKind::Base, 0.0, 0.876);
        assert_eq!(cabinet_mark(&m, &b), "B0");
        let w = cab(CabinetKind::Wall, 0.0, 0.0);
        assert_eq!(cabinet_mark(&m, &w), "W0000");
        let t = cab(CabinetKind::Tall, 0.0, 0.0);
        assert_eq!(cabinet_mark(&m, &t), "T0000");
    }

    #[test]
    fn tiny_dimensions_round_to_zero() {
        let m = ArchModel::default();
        // 0.01 m = 0.39 inches, rounds to 0
        let b = cab(CabinetKind::Base, 0.01, 0.876);
        assert_eq!(cabinet_mark(&m, &b), "B0");
        // 0.0127 m = exactly 0.5 inches, rounds to 1
        let b2 = cab(CabinetKind::Base, 0.0127, 0.876);
        assert_eq!(cabinet_mark(&m, &b2), "B1");
    }

    #[test]
    fn large_dimensions_do_not_overflow() {
        let m = ArchModel::default();
        // 10 m = 393.7 inches, rounds to 394
        let b = cab(CabinetKind::Base, 10.0, 0.876);
        assert_eq!(cabinet_mark(&m, &b), "B394");
        // Huge but finite
        let t = cab(CabinetKind::Tall, 100.0, 100.0);
        assert_eq!(cabinet_mark(&m, &t), "T39373937");
    }

    #[test]
    fn negative_dimensions_give_zero() {
        let m = ArchModel::default();
        let b = cab(CabinetKind::Base, -0.5, 0.876);
        assert_eq!(cabinet_mark(&m, &b), "B0");
        let w = cab(CabinetKind::Wall, 0.762, -1.0);
        assert_eq!(cabinet_mark(&m, &w), "W3000");
    }

    #[test]
    fn sink_base_takes_priority_over_drawers() {
        let m = ArchModel::default();
        let c = Cabinet { sink_base: true, fronts: Fronts::Drawers, drawers: 3, ..cab(CabinetKind::Base, 0.9144, 0.876) };
        assert_eq!(cabinet_mark(&m, &c), "SB36");
    }

    #[test]
    fn wall_cabinet_with_drawers_is_not_db() {
        let m = ArchModel::default();
        let c = Cabinet { fronts: Fronts::Drawers, drawers: 2, ..cab(CabinetKind::Wall, 0.762, 0.762) };
        assert_eq!(cabinet_mark(&m, &c), "W3030");
    }

    #[test]
    fn tall_cabinet_with_sink_base_is_not_sb() {
        let m = ArchModel::default();
        let c = Cabinet { sink_base: true, ..cab(CabinetKind::Tall, 0.6096, 2.1336) };
        assert_eq!(cabinet_mark(&m, &c), "T2484");
    }

    #[test]
    fn nan_width_with_finite_height_for_wall() {
        let m = ArchModel::default();
        let w = cab(CabinetKind::Wall, f64::NAN, 0.762);
        assert_eq!(cabinet_mark(&m, &w), "W0030");
        let t = cab(CabinetKind::Tall, f64::NAN, 2.1336);
        assert_eq!(cabinet_mark(&m, &t), "T0084");
    }
}
