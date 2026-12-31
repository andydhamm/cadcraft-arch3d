//! Openings, doors and windows (phase 12).

use super::Ctx;
use super::guid::global_id;
use crate::step::P;
use cadcraft_arch3d::Mesh;
use cadcraft_doc::arch::{ArchId, DoorOperation, DoorType, Hinge, OpeningKind, OpeningType, WindowOperation, WindowType};

/// The IFC4 `IfcDoorTypeOperationEnum` name for a door type and its hinge side.
fn door_operation(d: DoorType, hinge: Hinge) -> &'static str {
    let left = hinge == Hinge::Left;
    let many = d.leaves >= 2;
    match d.operation {
        DoorOperation::None => "NOTDEFINED",
        DoorOperation::DualSwing => match (many, left) {
            (true, _) => "DOUBLE_DOOR_DOUBLE_SWING",
            (false, true) => "DOUBLE_SWING_LEFT",
            (false, false) => "DOUBLE_SWING_RIGHT",
        },
        DoorOperation::Swing => match (many, left) {
            (true, _) => "DOUBLE_DOOR_SINGLE_SWING",
            (false, true) => "SINGLE_SWING_LEFT",
            (false, false) => "SINGLE_SWING_RIGHT",
        },
        DoorOperation::Shower => {
            if left {
                "SINGLE_SWING_LEFT"
            } else {
                "SINGLE_SWING_RIGHT"
            }
        }
        DoorOperation::Sliding | DoorOperation::Pocket => match (many, left) {
            (true, _) => "DOUBLE_DOOR_SLIDING",
            (false, true) => "SLIDING_TO_LEFT",
            (false, false) => "SLIDING_TO_RIGHT",
        },
        DoorOperation::Bifold => match (d.leaves >= 3, left) {
            (true, _) => "DOUBLE_DOOR_FOLDING",
            (false, true) => "FOLDING_TO_LEFT",
            (false, false) => "FOLDING_TO_RIGHT",
        },
        DoorOperation::Overhead => "ROLLINGUP",
        DoorOperation::Fixed => "USERDEFINED",
    }
}

/// The IFC4 `IfcWindowTypePartitioningEnum` name for a window type's sashes.
fn window_partitioning(w: WindowType) -> &'static str {
    let hung = matches!(w.operation, WindowOperation::SingleHung | WindowOperation::DoubleHung);
    match w.sashes {
        0 => "NOTDEFINED",
        1 => "SINGLE_PANEL",
        2 if hung => "DOUBLE_PANEL_HORIZONTAL",
        2 => "DOUBLE_PANEL_VERTICAL",
        3 => "TRIPLE_PANEL_VERTICAL",
        _ => "USERDEFINED",
    }
}

/// How far (m) the void box overshoots each face of its wall.
const OVERSHOOT: f64 = 0.002;

/// Corner indices of the box's six faces (corner = along + 2·across + 4·up), outward-wound quads.
const FACES: [[u32; 4]; 6] = [[1, 3, 7, 5], [0, 4, 6, 2], [2, 6, 7, 3], [0, 1, 5, 4], [4, 5, 7, 6], [0, 2, 3, 1]];

/// A closed box with 8 corners and 12 triangles: `origin` plus `0..1` of `u`, `v`, `w` (a
/// right-handed frame).
fn box_mesh(object: ArchId, origin: [f64; 3], u: [f64; 3], v: [f64; 3], w: [f64; 3]) -> Mesh {
    let mut mesh = Mesh::new("opening", object);
    for i in 0..8u32 {
        let (a, b, c) = ((i & 1) as f64, ((i >> 1) & 1) as f64, ((i >> 2) & 1) as f64);
        let p = |k: usize| {
            let at = |axis: &[f64; 3]| axis.get(k).copied().unwrap_or(0.0);
            (origin.get(k).copied().unwrap_or(0.0) + a * at(&u) + b * at(&v) + c * at(&w)) as f32
        };
        mesh.positions.push([p(0), p(1), p(2)]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.uvs.push([0.0, 0.0]);
    }
    for q in FACES {
        mesh.indices.extend([q[0], q[1], q[2], q[0], q[2], q[3]]);
    }
    mesh
}

/// For each opening whose host wall is in `ctx.walls`: an `IfcOpeningElement` (`.OPENING.`,
/// key `opening/<n>`) whose body is the void it cuts through its wall, an `IfcRelVoidsElement`
/// (`rel/voids/<n>`, the wall → the opening element), the `IfcDoor` or `IfcWindow` (key `door/<n>`
/// or `window/<n>`, body from `ctx.pieces.get("opening", id)`, `OverallHeight` and `OverallWidth`
/// from the opening) and an `IfcRelFillsElement` (`rel/fills/<n>`, the opening element → the door or
/// window), all in the host wall's storey.
pub(super) fn emit(ctx: &mut Ctx) {
    let model = ctx.model;
    for o in &model.openings {
        let Some(&wall_ref) = ctx.walls.get(&o.host.0) else { continue };
        let Some(wall) = model.walls.iter().find(|w| w.id == o.host) else { continue };
        let finite = o.width.is_finite() && o.height.is_finite() && o.sill.is_finite() && o.offset.is_finite();
        if !finite || o.width <= 0.0 || o.height <= 0.0 {
            continue;
        }
        let wall = &*wall.straight_at(o.offset);
        let (dx, dy) = (wall.end.x - wall.start.x, wall.end.y - wall.start.y);
        let len = dx.hypot(dy);
        if !len.is_finite() || len <= 0.0 || !wall.thickness.is_finite() {
            continue;
        }
        let n = o.id.0;
        let slot = ctx.storey_for(wall.base_level);
        let (ux, uy) = (dx / len, dy / len);
        let (nx, ny) = (-uy, ux);
        let half = wall.thickness.abs() / 2.0 + OVERSHOOT;
        let mut a = o.offset - o.width / 2.0;
        let mut run = o.width;
        // A corner window's void runs to the mitre, not just to the wall's end.
        if let Some(geo) = cadcraft_arch::corner::corner_geometry(model, o) {
            let reach = |tau: f64| cadcraft_arch::corner::corner_u_end(&geo, tau);
            match geo.end {
                cadcraft_doc::arch::WallEnd::End => {
                    let end = reach(-half).max(reach(half));
                    run = (end - a).max(run);
                }
                cadcraft_doc::arch::WallEnd::Start => {
                    let start = reach(-half).min(reach(half));
                    run = (a + o.width - start).max(run);
                    a = start;
                }
            }
        }
        let origin = [wall.start.x + ux * a - nx * half, wall.start.y + uy * a - ny * half, o.sill];
        let mesh = box_mesh(o.id, origin, [ux * run, uy * run, 0.0], [nx * 2.0 * half, ny * 2.0 * half, 0.0], [0.0, 0.0, o.height]);

        let placement = ctx.placement_in_storey(slot);
        let body = ctx.body(&[&mesh], 0.0).map_or(P::Null, P::Ref);
        let (opening_name, predefined) =
            if o.kind == OpeningKind::Niche { (format!("niche-o{n}"), "RECESS") } else { (format!("opening-o{n}"), "OPENING") };
        let void = ctx.w.add(
            "IfcOpeningElement",
            vec![
                P::str(global_id(&format!("opening/{n}"))),
                P::Null,
                P::str(&opening_name),
                P::Null,
                P::Null,
                P::Ref(placement),
                body,
                P::Null,
                P::Enum(predefined),
            ],
        );
        ctx.rel("IfcRelVoidsElement", &format!("rel/voids/{n}"), vec![P::Ref(wall_ref), P::Ref(void)]);

        if o.kind == OpeningKind::Niche {
            continue;
        }

        let meshes = ctx.pieces.get("opening", o.id).to_vec();
        let (entity, key, name, kind) = if o.kind == OpeningKind::Window {
            ("IfcWindow", format!("window/{n}"), format!("window-o{n}"), "WINDOW")
        } else {
            ("IfcDoor", format!("door/{n}"), format!("door-o{n}"), "DOOR")
        };
        let operation = match o.opening_type() {
            OpeningType::Door(d) => door_operation(d, o.hinge),
            OpeningType::Window(w) => window_partitioning(w),
            OpeningType::None => "NOTDEFINED",
        };
        let tail = vec![P::Null, P::Real(o.height), P::Real(o.width), P::Enum(kind), P::Enum(operation), P::Null];
        let filling = ctx.element(entity, &key, &name, slot, &meshes, tail);
        ctx.rel("IfcRelFillsElement", &format!("rel/fills/{n}"), vec![P::Ref(void), P::Ref(filling)]);
        // Doors and windows have their own Common sets; an unmarked opening in a new wall
        // reads NEW here, as it does in the drawing.
        let pset = if o.kind == OpeningKind::Window { "Pset_WindowCommon" } else { "Pset_DoorCommon" };
        ctx.status_pset(pset, "opening", o.id, &key, &[filling]);
        if let Some(corner) = &o.corner {
            ctx.pset(
                "CADCraft_CornerWindow",
                &format!("corner/{n}"),
                vec![
                    ("Partner", P::typed("IFCIDENTIFIER", P::str(format!("o{}", corner.other.0)))),
                    (
                        "End",
                        P::typed(
                            "IFCLABEL",
                            P::str(match corner.end {
                                cadcraft_doc::arch::WallEnd::Start => "start",
                                cadcraft_doc::arch::WallEnd::End => "end",
                            }),
                        ),
                    ),
                    ("Post", P::typed("IFCLENGTHMEASURE", P::Real(corner.post))),
                ],
                &[filling],
            );
        }
        // One IfcShadingDevice per shutter leaf (PredefinedType .SHUTTER.) with
        // Pset_ShadingDeviceCommon (Status when the drawing is marked, IsExternal);
        // kind, material, opening and hardware go in our own set, the standard having
        // no property for them. A shutter without a material of its own is the dark
        // painted default the 3D view shows, so the IFC names what is drawn.
        if let Some(s) = &o.shutters {
            let prefix = if o.kind == OpeningKind::Window { "window" } else { "door" };
            for side in ["left", "right"] {
                let leaf: Vec<&Mesh> = ctx
                    .pieces
                    .get("opening", o.id)
                    .iter()
                    .copied()
                    .filter(|m| {
                        let part = m.material.split(':').next().unwrap_or("");
                        part.starts_with(&format!("{prefix}-shutter-"))
                            && part.ends_with(&format!("-{side}"))
                            && !part.contains("-hinge-")
                            && !part.contains("-holdback-")
                    })
                    .collect();
                if leaf.is_empty() {
                    continue;
                }
                let name = format!("{prefix}-shutter-{}-{side}-o{n}", s.kind.key());
                let element = ctx.element("IfcShadingDevice", &format!("shutter/{n}/{side}"), &name, slot, &leaf, vec![P::Null, P::Enum("SHUTTER")]);
                let enums = ctx.status_word("opening", o.id).map_or_else(Vec::new, |word| vec![("Status", word)]);
                ctx.pset_mixed(
                    "Pset_ShadingDeviceCommon",
                    &format!("shutter/{n}/{side}"),
                    vec![("IsExternal", P::typed("IFCBOOLEAN", P::Bool(true)))],
                    enums,
                    &[element],
                );
                ctx.pset(
                    "CADCraft_Shutter",
                    &format!("shutter/{n}/{side}"),
                    vec![
                        ("Kind", P::typed("IFCLABEL", P::str(s.kind.key()))),
                        ("Material", P::typed("IFCLABEL", P::str(s.material.as_deref().unwrap_or(cadcraft_arch::shutters::DEFAULT_MATERIAL)))),
                        ("Opening", P::typed("IFCIDENTIFIER", P::str(format!("o{n}")))),
                        ("Width", P::typed("IFCLENGTHMEASURE", P::Real(s.effective_width(o.width)))),
                        ("Hardware", P::typed("IFCBOOLEAN", P::Bool(s.hardware))),
                    ],
                    &[element],
                );
            }
        }
        // One element for a window box: IFC4 has no class for a planter under a
        // sill, so a proxy carries it, with our own set for its sizes and plants.
        if let Some(b) = &o.window_box {
            let parts: Vec<&Mesh> = ctx
                .pieces
                .get("opening", o.id)
                .iter()
                .copied()
                .filter(|m| m.material.split(':').next().unwrap_or("").starts_with("window-box"))
                .collect();
            if !parts.is_empty() {
                let element =
                    ctx.element("IfcBuildingElementProxy", &format!("window-box/{n}"), &format!("window-box-o{n}"), slot, &parts, vec![P::Null]);
                let mut props = vec![
                    ("Width", P::typed("IFCLENGTHMEASURE", P::Real(b.effective_width(o.width, o.frame_width)))),
                    ("Depth", P::typed("IFCLENGTHMEASURE", P::Real(b.effective_depth()))),
                    ("Height", P::typed("IFCLENGTHMEASURE", P::Real(b.effective_height()))),
                    ("Opening", P::typed("IFCIDENTIFIER", P::str(format!("o{n}")))),
                    ("Material", P::typed("IFCLABEL", P::str(b.material.as_deref().unwrap_or(cadcraft_arch::window_box::DEFAULT_MATERIAL)))),
                ];
                if let Some(p) = &b.plants {
                    props.push(("Plants", P::typed("IFCLABEL", P::str(p.item.clone()))));
                    props.push(("PlantCount", P::typed("IFCCOUNTMEASURE", P::Int(i64::try_from(p.count).unwrap_or(0)))));
                }
                ctx.pset("CADCraft_WindowBox", &format!("window-box/{n}"), props, &[element]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{IfcOptions, write_model};
    use cadcraft_arch3d::Scene3d;
    use cadcraft_doc::arch::{
        ArchId, ArchModel, DoorOperation, DoorType, Hinge, LeafKind, Opening, OpeningKind, OpeningType, Wall, WindowOperation, WindowType,
    };
    use cadcraft_geom::Vec2;

    fn model(kinds: &[OpeningKind]) -> ArchModel {
        let mut m = ArchModel::default();
        let host = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(8.0, 0.0), thickness: 0.2, height: 2.4, ..Wall::default() });
        for (i, kind) in kinds.iter().enumerate() {
            let window = *kind == OpeningKind::Window;
            m.push_opening(Opening {
                host,
                offset: 1.5 + 2.0 * i as f64,
                width: if window { 1.2 } else { 0.9 },
                height: if window { 1.1 } else { 2.1 },
                sill: if window { 0.9 } else { 0.0 },
                kind: *kind,
                ..Opening::default()
            });
        }
        m
    }

    fn export(m: &ArchModel) -> String {
        write_model(m, &Scene3d::build(m), &IfcOptions::default())
    }

    #[test]
    fn openings_void_and_fill_their_walls() {
        let text = export(&model(&[OpeningKind::Door, OpeningKind::Window]));
        assert_eq!(text.matches("=IFCOPENINGELEMENT(").count(), 2, "{text}");
        assert_eq!(text.matches("=IFCRELVOIDSELEMENT(").count(), 2);
        assert_eq!(text.matches("=IFCRELFILLSELEMENT(").count(), 2);
        assert!(text.contains(",'opening-o0',$,$,#") && text.contains(",$,.OPENING.);"), "{text}");
        assert_eq!(text.matches("=IFCDOOR(").count(), 1);
        assert_eq!(text.matches("=IFCWINDOW(").count(), 1);
    }

    #[test]
    fn doors_and_windows_carry_their_status_in_their_own_common_sets() {
        use cadcraft_doc::arch::ObjectStatus;
        let mut m = model(&[OpeningKind::Door, OpeningKind::Window]);
        m.set_status("opening", ArchId(0), Some(ObjectStatus::Demolish));
        m.set_status("opening", ArchId(1), Some(ObjectStatus::New));
        // The demolished door is out of the default export; with the choice it is there.
        let mut opts = IfcOptions::default();
        opts.include_demolished = true;
        let text = write_model(&m, &Scene3d::build(&m), &opts);
        assert!(text.contains("'Pset_DoorCommon'") && text.contains("'Pset_WindowCommon'"), "{text}");
        assert!(text.contains("IFCPROPERTYENUMERATEDVALUE('Status',$,(IFCLABEL('DEMOLISH')),#"), "{text}");
        assert!(text.contains("IFCPROPERTYENUMERATEDVALUE('Status',$,(IFCLABEL('NEW')),#"), "{text}");
        // An unmarked window in a new wall reads NEW, without a mark of its own.
        let mut m = model(&[OpeningKind::Window]);
        m.set_status("wall", ArchId(0), Some(ObjectStatus::New));
        let text = export(&m);
        assert!(text.contains("IFCPROPERTYENUMERATEDVALUE('Status',$,(IFCLABEL('NEW')),#"), "the window follows its wall: {text}");
    }

    #[test]
    fn doors_and_windows_carry_their_size() {
        let text = export(&model(&[OpeningKind::Door, OpeningKind::Window, OpeningKind::GarageDoor]));
        assert!(text.contains("'door-o0'") && text.contains("'window-o1'") && text.contains("'door-o2'"), "{text}");
        assert!(text.contains(",$,2.1,0.9,.DOOR.,.SINGLE_SWING_LEFT.,$);"), "{text}");
        assert!(text.contains(",$,1.1,1.2,.WINDOW.,.SINGLE_PANEL.,$);"), "{text}");
        assert!(!text.contains(".GATE."));
    }

    #[test]
    fn niche_is_a_recess_not_a_door() {
        let m = model(&[OpeningKind::Niche]);
        let text = export(&m);
        assert_eq!(text.matches("=IFCOPENINGELEMENT(").count(), 1, "{text}");
        assert_eq!(text.matches("=IFCRELVOIDSELEMENT(").count(), 1, "{text}");
        assert_eq!(text.matches("=IFCDOOR(").count(), 0, "niche is not a door");
        assert_eq!(text.matches("=IFCWINDOW(").count(), 0, "niche is not a window");
        assert_eq!(text.matches("=IFCRELFILLSELEMENT(").count(), 0, "niche does not fill an opening");
        assert!(text.contains(".RECESS."), "recess predefined type");
    }

    #[test]
    fn an_opening_on_a_missing_wall_is_skipped() {
        let mut m = model(&[OpeningKind::Door]);
        m.push_opening(Opening { host: ArchId(999), ..Opening::default() });
        m.push_opening(Opening { host: ArchId(0), width: f64::NAN, ..Opening::default() });
        m.push_opening(Opening { host: ArchId(0), height: 0.0, ..Opening::default() });
        let text = export(&m);
        assert_eq!(text.matches("=IFCOPENINGELEMENT(").count(), 1, "{text}");
        assert_eq!(text.matches("=IFCRELFILLSELEMENT(").count(), 1);
    }

    #[test]
    fn a_wall_along_y_axis_gets_a_correct_void() {
        let mut m = ArchModel::default();
        let host = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(0.0, 8.0), thickness: 0.2, height: 2.4, ..Wall::default() });
        m.push_opening(Opening { host, offset: 3.0, width: 1.0, height: 2.1, sill: 0.0, kind: OpeningKind::Door, ..Opening::default() });
        let text = export(&m);
        assert_eq!(text.matches("=IFCOPENINGELEMENT(").count(), 1, "{text}");
        assert_eq!(text.matches("=IFCRELVOIDSELEMENT(").count(), 1, "{text}");
        assert_eq!(text.matches("=IFCRELFILLSELEMENT(").count(), 1, "{text}");
    }

    #[test]
    fn a_garage_door_is_an_ifc_door() {
        let text = export(&model(&[OpeningKind::GarageDoor]));
        assert_eq!(text.matches("=IFCDOOR(").count(), 1, "{text}");
        assert_eq!(text.matches("=IFCWINDOW(").count(), 0, "{text}");
        assert!(text.contains(",$,2.1,0.9,.DOOR.,.ROLLINGUP.,$);"), "{text}");
    }

    #[test]
    fn a_garage_door_rolls_up() {
        let text = export(&model(&[OpeningKind::GarageDoor]));
        assert!(text.contains(".DOOR.,.ROLLINGUP.,$);"), "{text}");
        assert!(!text.contains(".NOTDEFINED.,$);"), "{text}");
    }

    fn door_with(op: DoorOperation, leaves: u8, hinge: Hinge) -> String {
        let mut m = ArchModel::default();
        let host = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(8.0, 0.0), thickness: 0.2, height: 2.4, ..Wall::default() });
        let mut o = Opening { host, offset: 4.0, width: 0.9, height: 2.1, kind: OpeningKind::Door, hinge, ..Opening::default() };
        o.set_type(OpeningType::Door(DoorType { operation: op, leaves, leaf: LeafKind::Slab, style_no: 1, leaves_set: true }));
        m.push_opening(o);
        export(&m)
    }

    #[test]
    fn door_operation_types_follow_the_type() {
        use DoorOperation::*;
        let cases = [
            (Swing, 1, Hinge::Left, "SINGLE_SWING_LEFT"),
            (Swing, 1, Hinge::Right, "SINGLE_SWING_RIGHT"),
            (Swing, 2, Hinge::Left, "DOUBLE_DOOR_SINGLE_SWING"),
            (DualSwing, 1, Hinge::Left, "DOUBLE_SWING_LEFT"),
            (DualSwing, 1, Hinge::Right, "DOUBLE_SWING_RIGHT"),
            (DualSwing, 2, Hinge::Right, "DOUBLE_DOOR_DOUBLE_SWING"),
            (Sliding, 1, Hinge::Left, "SLIDING_TO_LEFT"),
            (Pocket, 1, Hinge::Right, "SLIDING_TO_RIGHT"),
            (Pocket, 2, Hinge::Left, "DOUBLE_DOOR_SLIDING"),
            (Bifold, 2, Hinge::Left, "FOLDING_TO_LEFT"),
            (Bifold, 2, Hinge::Right, "FOLDING_TO_RIGHT"),
            (Bifold, 3, Hinge::Left, "DOUBLE_DOOR_FOLDING"),
            (Overhead, 1, Hinge::Left, "ROLLINGUP"),
            (Shower, 1, Hinge::Left, "SINGLE_SWING_LEFT"),
            (Shower, 1, Hinge::Right, "SINGLE_SWING_RIGHT"),
            (Fixed, 1, Hinge::Left, "USERDEFINED"),
        ];
        for (op, leaves, hinge, want) in cases {
            let text = door_with(op, leaves, hinge);
            assert!(text.contains(&format!(".DOOR.,.{want}.,$);")), "{op:?} {leaves} {hinge:?}: {text}");
        }
        let text = door_with(DoorOperation::None, 0, Hinge::Left);
        assert!(text.contains(".DOOR.,.NOTDEFINED.,$);"), "{text}");
    }

    #[test]
    fn window_partitioning_follows_the_sashes() {
        use WindowOperation::*;
        let cases = [
            (Fixed, 1, "SINGLE_PANEL"),
            (SingleHung, 2, "DOUBLE_PANEL_HORIZONTAL"),
            (DoubleHung, 2, "DOUBLE_PANEL_HORIZONTAL"),
            (Slider, 2, "DOUBLE_PANEL_VERTICAL"),
            (Slider, 3, "TRIPLE_PANEL_VERTICAL"),
            (Fixed, 5, "USERDEFINED"),
        ];
        for (op, sashes, want) in cases {
            let mut m = ArchModel::default();
            let host = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(8.0, 0.0), thickness: 0.2, height: 2.4, ..Wall::default() });
            let mut o = Opening { host, offset: 4.0, width: 1.2, height: 1.1, sill: 0.9, kind: OpeningKind::Window, ..Opening::default() };
            o.set_type(OpeningType::Window(WindowType { operation: op, sashes, ..WindowType::default() }));
            m.push_opening(o);
            let text = export(&m);
            assert!(text.contains(&format!(".WINDOW.,.{want}.,$);")), "{op:?} {sashes}: {text}");
        }
    }

    #[test]
    fn an_opening_wider_than_its_wall_still_voids() {
        let mut m = ArchModel::default();
        let host = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(8.0, 0.0), thickness: 0.2, height: 2.4, ..Wall::default() });
        m.push_opening(Opening { host, offset: 4.0, width: 10.0, height: 2.1, sill: 0.0, kind: OpeningKind::Door, ..Opening::default() });
        let text = export(&m);
        assert_eq!(text.matches("=IFCOPENINGELEMENT(").count(), 1, "{text}");
        assert_eq!(text.matches("=IFCRELVOIDSELEMENT(").count(), 1, "{text}");
    }

    #[test]
    fn a_negative_sill_is_allowed() {
        let mut m = ArchModel::default();
        let host = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(8.0, 0.0), thickness: 0.2, height: 2.4, ..Wall::default() });
        m.push_opening(Opening { host, offset: 4.0, width: 1.0, height: 1.0, sill: -0.5, kind: OpeningKind::Window, ..Opening::default() });
        let text = export(&m);
        assert_eq!(text.matches("=IFCOPENINGELEMENT(").count(), 1, "{text}");
        assert!(text.contains(",$,1.,1.,.WINDOW.,.SINGLE_PANEL.,$);"), "{text}");
    }

    #[test]
    fn a_zero_width_opening_is_skipped() {
        let mut m = model(&[OpeningKind::Door]);
        m.push_opening(Opening { host: ArchId(0), width: 0.0, ..Opening::default() });
        let text = export(&m);
        assert_eq!(text.matches("=IFCOPENINGELEMENT(").count(), 1, "{text}");
    }

    #[test]
    fn a_nan_offset_is_skipped() {
        let mut m = model(&[OpeningKind::Door]);
        m.push_opening(Opening { host: ArchId(0), offset: f64::NAN, ..Opening::default() });
        let text = export(&m);
        assert_eq!(text.matches("=IFCOPENINGELEMENT(").count(), 1, "{text}");
    }

    #[test]
    fn door_operation_does_not_read_style_words() {
        let mut m = ArchModel::default();
        let host = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(8.0, 0.0), thickness: 0.2, height: 2.4, ..Wall::default() });
        let mut o =
            Opening { host, offset: 4.0, width: 0.9, height: 2.1, kind: OpeningKind::Door, style: "double swing".to_string(), ..Opening::default() };
        o.set_type(OpeningType::Door(DoorType { operation: DoorOperation::Fixed, leaves: 1, leaf: LeafKind::Slab, style_no: 1, leaves_set: true }));
        m.push_opening(o);
        let text = export(&m);
        assert!(text.contains(".DOOR.,.USERDEFINED.,$);"), "{text}");
        assert!(!text.contains(".SINGLE_SWING_LEFT."), "{text}");
    }

    #[test]
    fn window_partitioning_does_not_read_style_words() {
        let mut m = ArchModel::default();
        let host = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(8.0, 0.0), thickness: 0.2, height: 2.4, ..Wall::default() });
        let mut o = Opening {
            host,
            offset: 4.0,
            width: 1.2,
            height: 1.1,
            sill: 0.9,
            kind: OpeningKind::Window,
            style: "single hung".to_string(),
            ..Opening::default()
        };
        o.set_type(OpeningType::Window(WindowType { operation: WindowOperation::Slider, sashes: 2, ..WindowType::default() }));
        m.push_opening(o);
        let text = export(&m);
        assert!(text.contains(".WINDOW.,.DOUBLE_PANEL_VERTICAL.,$);"), "{text}");
        assert!(!text.contains(".DOUBLE_PANEL_HORIZONTAL."), "{text}");
    }

    /// An explicitly untyped operation is `NOTDEFINED` whatever the leaf count. An opening with no
    /// stored type is resolved through the style table and then the kind default by the model, so
    /// only an explicit `DoorOperation::None` reaches this slot.
    #[test]
    fn door_operation_none_is_not_defined_for_any_leaf_count() {
        for leaves in [0, 1, 2, 3] {
            let mut m = ArchModel::default();
            let host = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(8.0, 0.0), thickness: 0.2, height: 2.4, ..Wall::default() });
            let mut o = Opening { host, offset: 4.0, width: 0.9, height: 2.1, kind: OpeningKind::Door, hinge: Hinge::Right, ..Opening::default() };
            o.set_type(OpeningType::Door(DoorType { operation: DoorOperation::None, leaves, leaf: LeafKind::Slab, style_no: 1, leaves_set: true }));
            m.push_opening(o);
            let text = export(&m);
            assert!(text.contains(".DOOR.,.NOTDEFINED.,$);"), "leaves {leaves}: {text}");
        }
    }

    #[test]
    fn large_leaf_counts_use_double_door_operation_values() {
        use DoorOperation::*;
        let cases = [
            (Swing, "DOUBLE_DOOR_SINGLE_SWING"),
            (DualSwing, "DOUBLE_DOOR_DOUBLE_SWING"),
            (Sliding, "DOUBLE_DOOR_SLIDING"),
            (Bifold, "DOUBLE_DOOR_FOLDING"),
        ];
        for (op, want) in cases {
            let text = door_with(op, 255, Hinge::Right);
            assert!(text.contains(&format!(".DOOR.,.{want}.,$);")), "{op:?}: {text}");
        }
    }

    #[test]
    fn special_door_operations_ignore_leaf_count_and_hinge() {
        let text = door_with(DoorOperation::Shower, 3, Hinge::Right);
        assert!(text.contains(".DOOR.,.SINGLE_SWING_RIGHT.,$);"), "{text}");
        let text = door_with(DoorOperation::Overhead, 255, Hinge::Right);
        assert!(text.contains(".DOOR.,.ROLLINGUP.,$);"), "{text}");
        let text = door_with(DoorOperation::Fixed, 2, Hinge::Left);
        assert!(text.contains(".DOOR.,.USERDEFINED.,$);"), "{text}");
    }

    #[test]
    fn window_partitioning_more_than_three_sashes_is_user_defined() {
        for sashes in [4, 255] {
            let mut m = ArchModel::default();
            let host = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(8.0, 0.0), thickness: 0.2, height: 2.4, ..Wall::default() });
            let mut o = Opening { host, offset: 4.0, width: 1.2, height: 1.1, sill: 0.9, kind: OpeningKind::Window, ..Opening::default() };
            o.set_type(OpeningType::Window(WindowType { operation: WindowOperation::Slider, sashes, ..WindowType::default() }));
            m.push_opening(o);
            let text = export(&m);
            assert!(text.contains(".WINDOW.,.USERDEFINED.,$);"), "sashes {sashes}: {text}");
        }
    }

    #[test]
    fn window_partitioning_single_sash_is_single_panel_for_hung_operations() {
        for operation in [WindowOperation::SingleHung, WindowOperation::DoubleHung] {
            let mut m = ArchModel::default();
            let host = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(8.0, 0.0), thickness: 0.2, height: 2.4, ..Wall::default() });
            let mut o = Opening { host, offset: 4.0, width: 1.2, height: 1.1, sill: 0.9, kind: OpeningKind::Window, ..Opening::default() };
            o.set_type(OpeningType::Window(WindowType { operation, sashes: 1, ..WindowType::default() }));
            m.push_opening(o);
            let text = export(&m);
            assert!(text.contains(".WINDOW.,.SINGLE_PANEL.,$);"), "{operation:?}: {text}");
        }
    }

    #[test]
    fn a_zero_length_wall_is_skipped_with_its_openings() {
        let mut m = ArchModel::default();
        let host = m.push_wall(Wall { start: Vec2::new(1.0, 1.0), end: Vec2::new(1.0, 1.0), thickness: 0.2, height: 2.4, ..Wall::default() });
        m.push_opening(Opening { host, offset: 4.0, width: 1.0, height: 2.1, sill: 0.0, kind: OpeningKind::Door, ..Opening::default() });
        let text = export(&m);
        assert_eq!(text.matches("=IFCOPENINGELEMENT(").count(), 0, "{text}");
        assert_eq!(text.matches("=IFCDOOR(").count(), 0, "{text}");
        assert_eq!(text.matches("=IFCRELFILLSELEMENT(").count(), 0, "{text}");
    }

    /// Hostile dimensions: every non-finite input is refused by the writer, never written as a
    /// geometry that no reader can parse.
    #[test]
    fn an_infinite_width_opening_is_skipped() {
        let mut m = ArchModel::default();
        let host = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(8.0, 0.0), thickness: 0.2, height: 2.4, ..Wall::default() });
        m.push_opening(Opening { host, offset: 4.0, width: f64::INFINITY, height: 2.1, sill: 0.0, kind: OpeningKind::Door, ..Opening::default() });
        let text = export(&m);
        assert_eq!(text.matches("=IFCOPENINGELEMENT(").count(), 0, "{text}");
        assert_eq!(text.matches("=IFCDOOR(").count(), 0, "{text}");
    }

    /// A non-finite offset or sill leaves the void box with no finite corner, so the whole opening
    /// (void, voids relation and fill) is skipped.
    #[test]
    fn an_infinite_offset_or_sill_opening_is_skipped() {
        let mut m = ArchModel::default();
        let host = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(8.0, 0.0), thickness: 0.2, height: 2.4, ..Wall::default() });
        m.push_opening(Opening { host, offset: f64::INFINITY, width: 1.0, height: 2.1, sill: 0.0, kind: OpeningKind::Door, ..Opening::default() });
        m.push_opening(Opening {
            host,
            offset: 4.0,
            width: 1.2,
            height: 1.1,
            sill: f64::NEG_INFINITY,
            kind: OpeningKind::Window,
            ..Opening::default()
        });
        let text = export(&m);
        assert_eq!(text.matches("=IFCOPENINGELEMENT(").count(), 0, "{text}");
        assert_eq!(text.matches("=IFCRELVOIDSELEMENT(").count(), 0, "{text}");
        assert_eq!(text.matches("=IFCRELFILLSELEMENT(").count(), 0, "{text}");
    }

    /// A wall thinner than the void's overshoot still carries its opening: the overshoot is added to
    /// half the thickness, never subtracted from it.
    #[test]
    fn a_microscopic_wall_thickness_still_voids() {
        let mut m = ArchModel::default();
        let host = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(8.0, 0.0), thickness: 1e-9, height: 2.4, ..Wall::default() });
        m.push_opening(Opening { host, offset: 4.0, width: 0.9, height: 2.1, sill: 0.0, kind: OpeningKind::Door, ..Opening::default() });
        let text = export(&m);
        assert_eq!(text.matches("=IFCOPENINGELEMENT(").count(), 1, "{text}");
        assert_eq!(text.matches("=IFCRELVOIDSELEMENT(").count(), 1, "{text}");
        assert_eq!(text.matches("=IFCRELFILLSELEMENT(").count(), 1, "{text}");
    }

    /// Two openings on one wall are two voids, two fills and two elements, each keyed by its own id.
    #[test]
    fn two_doors_on_one_wall_each_get_their_own_entities() {
        let mut m = ArchModel::default();
        let host = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(8.0, 0.0), thickness: 0.2, height: 2.4, ..Wall::default() });
        m.push_opening(Opening { host, offset: 2.0, width: 0.9, height: 2.1, sill: 0.0, kind: OpeningKind::Door, ..Opening::default() });
        m.push_opening(Opening { host, offset: 5.0, width: 0.9, height: 2.1, sill: 0.0, kind: OpeningKind::Door, ..Opening::default() });
        let text = export(&m);
        assert_eq!(text.matches("=IFCOPENINGELEMENT(").count(), 2, "{text}");
        assert_eq!(text.matches("=IFCRELVOIDSELEMENT(").count(), 2, "{text}");
        assert_eq!(text.matches("=IFCDOOR(").count(), 2, "{text}");
        assert_eq!(text.matches("=IFCRELFILLSELEMENT(").count(), 2, "{text}");
        assert!(text.contains("'door-o0'") && text.contains("'door-o1'"), "{text}");
    }

    /// A window with no sashes has no partitioning to report, which IFC4 spells `NOTDEFINED`.
    #[test]
    fn shutters_write_one_shading_device_each_with_their_material() {
        let mut m = model(&[OpeningKind::Window]);
        m.openings[0].shutters = Some(cadcraft_doc::arch::Shutters {
            kind: cadcraft_doc::arch::ShutterKind::Panelled,
            material: Some("oak".into()),
            hardware: true,
            ..Default::default()
        });
        let text = export(&m);
        assert_eq!(text.matches("=IFCSHADINGDEVICE(").count(), 2, "{text}");
        assert_eq!(text.matches(".SHUTTER.").count(), 2, "{text}");
        assert!(text.contains("'window-shutter-panelled-left-o0'") && text.contains("'window-shutter-panelled-right-o0'"), "{text}");
        assert!(text.contains("'Pset_ShadingDeviceCommon'") && text.contains("IFCPROPERTYSINGLEVALUE('IsExternal',$,IFCBOOLEAN(.T.),$)"), "{text}");
        assert!(text.contains("'CADCraft_Shutter'") && text.contains("IFCLABEL('oak')"), "{text}");
        assert!(text.contains("IFCLABEL('panelled')"), "{text}");
        assert!(text.contains("IFCPROPERTYSINGLEVALUE('Hardware',$,IFCBOOLEAN(.T.),$)"), "{text}");
        // A pair without a material of its own names the dark painted default.
        let mut plain = model(&[OpeningKind::Window]);
        plain.openings[0].shutters = Some(cadcraft_doc::arch::Shutters::default());
        let text = export(&plain);
        assert!(text.contains("IFCLABEL('colour:#2e4f42')"), "{text}");
        // Without shutters the export has no shading devices and no proxies at all.
        let plain = export(&model(&[OpeningKind::Window]));
        assert!(!plain.contains("IFCSHADINGDEVICE(") && !plain.contains("IFCBUILDINGELEMENTPROXY("));
    }

    #[test]
    fn a_window_box_writes_one_proxy_element_with_its_plants() {
        let mut m = model(&[OpeningKind::Window]);
        m.openings[0].window_box = Some(cadcraft_doc::arch::WindowBox {
            plants: Some(cadcraft_doc::arch::BoxPlants { item: "local:Plants/herb".into(), symbol: "k".into(), count: 5 }),
            ..Default::default()
        });
        let text = export(&m);
        assert_eq!(text.matches("=IFCBUILDINGELEMENTPROXY(").count(), 1, "{text}");
        assert!(text.contains("'window-box-o0'"), "{text}");
        assert!(text.contains("'CADCraft_WindowBox'") && text.contains("IFCLABEL('local:Plants/herb')"), "{text}");
        assert!(text.contains("IFCLABEL('finish:wood')"), "a box without a material names the wood default: {text}");
        assert!(text.contains("IFCCOUNTMEASURE(5)"), "{text}");
        let plain = export(&model(&[OpeningKind::Window]));
        assert!(!plain.contains("IFCBUILDINGELEMENTPROXY("));
    }

    #[test]
    fn a_window_with_no_sashes_is_not_defined() {
        let mut m = ArchModel::default();
        let host = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(8.0, 0.0), thickness: 0.2, height: 2.4, ..Wall::default() });
        let mut o = Opening { host, offset: 4.0, width: 1.2, height: 1.1, sill: 0.9, kind: OpeningKind::Window, ..Opening::default() };
        o.set_type(OpeningType::Window(WindowType { operation: WindowOperation::Fixed, sashes: 0, ..WindowType::default() }));
        m.push_opening(o);
        let text = export(&m);
        assert!(text.contains(".WINDOW.,.NOTDEFINED.,$);"), "{text}");
    }
}
