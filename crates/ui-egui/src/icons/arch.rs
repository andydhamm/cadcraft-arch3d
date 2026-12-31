//! Architecture icons for the Tool Sets, drawn in the same style as the rest of the set.

use egui::Color32;

use super::{Icon, Pen};

/// Plan side: walls, openings, rooms and levels.
pub(super) fn paint_arch_plan(pen: &Pen<'_>, icon: Icon, b: Color32, a: Color32) {
    use Icon::*;
    match icon {
        ArchWall | ArchSplit | ArchDetect => {
            pen.rect(3.0, 9.0, 18.0, 6.0, a);
            pen.l(8.0, 9.0, 8.0, 15.0);
            pen.l(16.0, 9.0, 16.0, 15.0);
            match icon {
                ArchSplit => pen.l(12.0, 4.0, 12.0, 20.0),
                ArchDetect => pen.c(12.0, 12.0, 10.0, b),
                _ => {}
            }
        }
        ArchNiche => {
            pen.l(3.0, 14.0, 21.0, 14.0);
            pen.poly(&[(3.0, 8.0), (9.0, 8.0), (9.0, 14.0)], false, b);
            pen.poly(&[(9.0, 8.0), (15.0, 8.0), (15.0, 14.0)], false, a);
            pen.l(15.0, 8.0, 21.0, 8.0);
        }
        ArchDoor | ArchGarage | ArchOpening | ArchMove => {
            pen.l(3.0, 18.0, 8.0, 18.0);
            pen.l(17.0, 18.0, 21.0, 18.0);
            pen.l(8.0, 18.0, 8.0, 6.0);
            pen.arc(8.0, 18.0, 9.0, -90.0, 0.0, a);
            if icon == ArchGarage {
                pen.rect(4.0, 4.0, 16.0, 14.0, b);
            }
            if icon == ArchMove {
                pen.la(10.0, 21.0, 18.0, 21.0);
            }
            if icon == ArchOpening {
                pen.c(18.0, 6.0, 2.5, a);
            }
        }
        ArchCased => {
            pen.l(3.0, 18.0, 7.0, 18.0);
            pen.l(17.0, 18.0, 21.0, 18.0);
            pen.poly(&[(7.0, 18.0), (7.0, 6.0), (17.0, 6.0), (17.0, 18.0)], false, a);
        }
        ArchWindow => {
            pen.l(3.0, 12.0, 6.0, 12.0);
            pen.l(18.0, 12.0, 21.0, 12.0);
            pen.rect(6.0, 8.0, 12.0, 8.0, a);
            pen.l(12.0, 8.0, 12.0, 16.0);
        }
        ArchShutter => {
            pen.rect(5.0, 7.0, 10.0, 10.0, a);
            pen.l(5.0, 9.7, 15.0, 9.7);
            pen.l(5.0, 12.4, 15.0, 12.4);
            pen.l(15.0, 7.0, 15.0, 17.0);
            pen.rect(17.0, 8.0, 3.0, 8.0, b);
        }
        ArchWindowBox => {
            pen.rect(6.0, 8.0, 12.0, 8.0, a);
            pen.l(3.0, 20.0, 21.0, 20.0);
            pen.rect(5.0, 17.0, 14.0, 3.0, b);
            pen.l(8.0, 20.0, 8.0, 22.0);
            pen.l(16.0, 20.0, 16.0, 22.0);
        }
        ArchCorner => {
            pen.l(3.0, 21.0, 21.0, 21.0);
            pen.l(3.0, 21.0, 3.0, 3.0);
            pen.l(3.0, 3.0, 21.0, 3.0);
            pen.l(8.0, 21.0, 8.0, 8.0);
            pen.l(8.0, 8.0, 21.0, 8.0);
        }
        ArchRoom | ArchLabel | ArchMolding => {
            pen.rect(3.0, 4.0, 18.0, 16.0, b);
            match icon {
                ArchLabel => pen.text(12.0, 12.0, "A", 9.0, a),
                ArchMolding => pen.rect(6.0, 7.0, 12.0, 10.0, a),
                _ => pen.fill_rect(8.0, 9.0, 8.0, 6.0, a.gamma_multiply(0.5)),
            }
        }
        ArchLevel | ArchLevels => {
            pen.poly(&[(3.0, 17.0), (12.0, 21.0), (21.0, 17.0), (12.0, 13.0)], true, b);
            pen.poly(&[(3.0, 11.0), (12.0, 15.0), (21.0, 11.0), (12.0, 7.0)], true, a);
            if icon == ArchLevels {
                pen.poly(&[(3.0, 5.0), (12.0, 9.0), (21.0, 5.0), (12.0, 1.5)], true, b);
            }
        }
        _ => {}
    }
}

/// Building elements: stairs, roofs, foundations, casework and electrical.
pub(super) fn paint_arch_build(pen: &Pen<'_>, icon: Icon, b: Color32, a: Color32) {
    use Icon::*;
    match icon {
        ArchStair => pen.poly(
            &[(3.0, 20.0), (3.0, 16.0), (8.0, 16.0), (8.0, 12.0), (13.0, 12.0), (13.0, 8.0), (18.0, 8.0), (18.0, 4.0), (21.0, 4.0)],
            false,
            a,
        ),
        ArchRailing => {
            pen.l(3.0, 8.0, 21.0, 8.0);
            pen.l(3.0, 20.0, 21.0, 20.0);
            for x in [5.0, 10.0, 14.0, 19.0] {
                pen.l(x, 8.0, x, 20.0);
            }
            pen.la(3.0, 8.0, 21.0, 8.0);
        }
        ArchRoof => {
            pen.poly(&[(2.0, 14.0), (12.0, 5.0), (22.0, 14.0)], false, a);
            pen.poly(&[(5.0, 14.0), (5.0, 20.0), (19.0, 20.0), (19.0, 14.0)], false, b);
        }
        ArchDormer => {
            pen.poly(&[(2.0, 20.0), (12.0, 4.0), (22.0, 20.0)], false, b);
            pen.poly(&[(7.0, 14.0), (12.0, 9.0), (17.0, 14.0)], false, a);
            pen.rect(9.0, 14.0, 6.0, 6.0, a);
        }
        ArchSkylight => {
            pen.poly(&[(2.0, 18.0), (7.0, 5.0), (22.0, 5.0), (17.0, 18.0)], true, b);
            pen.poly(&[(8.0, 15.0), (10.5, 8.0), (16.5, 8.0), (14.0, 15.0)], true, a);
        }
        ArchGutter => {
            pen.l(2.0, 8.0, 22.0, 8.0);
            pen.l(2.0, 12.0, 22.0, 12.0);
            pen.l(2.0, 8.0, 2.0, 12.0);
            pen.l(22.0, 8.0, 22.0, 12.0);
            pen.l(6.0, 12.0, 6.0, 21.0);
            pen.l(18.0, 12.0, 18.0, 21.0);
        }
        ArchCeiling | ArchSoffit => {
            pen.rect(3.0, 4.0, 18.0, 4.0, b);
            pen.rect(7.0, 8.0, 10.0, if icon == ArchSoffit { 6.0 } else { 3.0 }, a);
            pen.l(3.0, 20.0, 21.0, 20.0);
        }
        ArchPost => {
            pen.rect(9.0, 3.0, 6.0, 17.0, a);
            pen.l(3.0, 20.0, 21.0, 20.0);
        }
        ArchBeam => {
            pen.rect(3.0, 6.0, 18.0, 4.0, a);
            pen.rect(5.0, 10.0, 3.0, 10.0, b);
            pen.rect(16.0, 10.0, 3.0, 10.0, b);
        }
        ArchFoundation => {
            pen.l(2.0, 11.0, 22.0, 11.0);
            pen.rect(5.0, 11.0, 14.0, 5.0, a);
            pen.rect(3.0, 16.0, 18.0, 4.0, b);
        }
        ArchDeck => {
            for y in [8.0, 12.0, 16.0] {
                pen.l(3.0, y, 21.0, y);
            }
            pen.l(6.0, 6.0, 6.0, 21.0);
            pen.l(18.0, 6.0, 18.0, 21.0);
            pen.l(3.0, 6.0, 21.0, 6.0);
        }
        ArchCabinet | ArchFill => {
            pen.rect(4.0, 4.0, 16.0, 16.0, b);
            pen.l(12.0, 4.0, 12.0, 20.0);
            pen.la(10.0, 11.0, 10.0, 13.0);
            pen.la(14.0, 11.0, 14.0, 13.0);
            if icon == ArchFill {
                pen.la(2.0, 22.0, 22.0, 22.0);
            }
        }
        ArchCountertop | ArchBacksplash => {
            pen.rect(3.0, 11.0, 18.0, 3.0, a);
            pen.rect(5.0, 14.0, 14.0, 7.0, b);
            if icon == ArchBacksplash {
                pen.rect(3.0, 4.0, 18.0, 7.0, a);
            }
        }
        ArchFixture => {
            pen.arc(12.0, 11.0, 7.0, 0.0, 180.0, a);
            pen.l(5.0, 11.0, 19.0, 11.0);
            pen.l(12.0, 4.0, 12.0, 8.0);
            pen.rect(9.0, 18.0, 6.0, 3.0, b);
        }
        ArchLight | ArchLightSet => {
            pen.c(12.0, 12.0, 4.0, a);
            for (dx, dy) in [(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)] {
                pen.l(12.0 + dx * 6.0, 12.0 + dy * 6.0, 12.0 + dx * 9.0, 12.0 + dy * 9.0);
            }
            if icon == ArchLightSet {
                pen.c(12.0, 12.0, 10.0, b);
            }
        }
        ArchOutlet | ArchSwitch => {
            pen.rect(6.0, 4.0, 12.0, 16.0, b);
            if icon == ArchOutlet {
                pen.la(10.0, 9.0, 10.0, 12.0);
                pen.la(14.0, 9.0, 14.0, 12.0);
            } else {
                pen.rect(10.0, 7.0, 4.0, 10.0, a);
            }
        }
        ArchWire => {
            pen.fill_c(5.0, 17.0, 2.0, a);
            pen.fill_c(19.0, 7.0, 2.0, a);
            pen.poly(&[(5.0, 17.0), (12.0, 17.0), (12.0, 7.0), (19.0, 7.0)], false, b);
        }
        _ => {}
    }
}

/// Site, dimensions, views, sheets and rendering.
pub(super) fn paint_arch_site_view(pen: &Pen<'_>, icon: Icon, b: Color32, a: Color32) {
    use Icon::*;
    match icon {
        ArchSite => {
            pen.poly(&[(4.0, 5.0), (20.0, 4.0), (21.0, 19.0), (3.0, 20.0)], true, b);
            pen.fill_c(12.0, 12.0, 2.5, a);
        }
        ArchTerrain | ArchContour | ArchCutFill => {
            pen.poly(&[(2.0, 18.0), (8.0, 8.0), (13.0, 14.0), (16.0, 10.0), (22.0, 18.0)], icon != ArchTerrain, b);
            if icon == ArchContour {
                pen.arc(8.0, 17.0, 3.0, 180.0, 360.0, a);
            }
            if icon == ArchCutFill {
                pen.la(8.0, 12.0, 8.0, 18.0);
                pen.la(16.0, 14.0, 16.0, 18.0);
            }
        }
        ArchPlant => {
            pen.c(12.0, 9.0, 6.0, a);
            pen.l(12.0, 15.0, 12.0, 21.0);
            pen.l(8.0, 21.0, 16.0, 21.0);
        }
        ArchDimension | ArchDrive => {
            pen.l(3.0, 7.0, 3.0, 17.0);
            pen.l(21.0, 7.0, 21.0, 17.0);
            pen.la(3.0, 12.0, 21.0, 12.0);
            pen.arrow_tip(3.0, 12.0, -1.0, 0.0, a);
            pen.arrow_tip(21.0, 12.0, 1.0, 0.0, a);
            if icon == ArchDrive {
                pen.c(12.0, 12.0, 3.0, b);
            }
        }
        ArchSchedule => {
            pen.rect(3.0, 4.0, 18.0, 16.0, b);
            pen.l(3.0, 9.0, 21.0, 9.0);
            pen.l(3.0, 14.0, 21.0, 14.0);
            pen.la(10.0, 4.0, 10.0, 20.0);
        }
        ArchPlanView => {
            pen.rect(3.0, 4.0, 18.0, 16.0, b);
            pen.rect(7.0, 8.0, 10.0, 8.0, a);
        }
        ArchElevation | ArchSection => {
            pen.poly(&[(3.0, 20.0), (3.0, 11.0), (12.0, 4.0), (21.0, 11.0), (21.0, 20.0)], true, b);
            if icon == ArchSection {
                pen.la(12.0, 2.0, 12.0, 22.0);
            } else {
                pen.rect(8.0, 13.0, 3.0, 7.0, a);
            }
        }
        ArchCamera | ArchView3d | ArchWalk => {
            pen.rect(3.0, 8.0, 14.0, 10.0, b);
            pen.poly(&[(17.0, 11.0), (21.0, 8.0), (21.0, 18.0), (17.0, 15.0)], true, a);
            if icon == ArchWalk {
                pen.la(4.0, 21.0, 20.0, 21.0);
            }
            if icon == ArchView3d {
                pen.la(3.0, 8.0, 7.0, 4.0);
            }
        }
        ArchSheet => {
            pen.rect(4.0, 3.0, 16.0, 18.0, b);
            pen.rect(7.0, 6.0, 10.0, 8.0, a);
            pen.l(7.0, 17.0, 17.0, 17.0);
        }
        ArchRender | ArchLook | ArchLadder => {
            pen.rect(3.0, 5.0, 18.0, 14.0, b);
            pen.tri([(7.0, 16.0), (12.0, 8.0), (17.0, 16.0)], a);
            if icon == ArchLadder {
                pen.l(3.0, 22.0, 21.0, 22.0);
            }
        }
        ArchSun | ArchSunStudy => {
            pen.c(12.0, 12.0, 4.5, a);
            for i in 0..8 {
                let t = (i as f32) * std::f32::consts::FRAC_PI_4;
                pen.l(12.0 + 7.0 * t.cos(), 12.0 + 7.0 * t.sin(), 12.0 + 10.0 * t.cos(), 12.0 + 10.0 * t.sin());
            }
            if icon == ArchSunStudy {
                pen.arc(12.0, 12.0, 11.0, 200.0, 340.0, b);
            }
        }
        _ => {}
    }
}
