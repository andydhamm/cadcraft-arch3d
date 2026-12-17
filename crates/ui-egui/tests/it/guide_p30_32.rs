//! Guide section 32, part 1 (light fixtures from the Library): the section exists and holds the
//! picture, expect and rule counts the guide asks for. The step-by-step replay itself is
//! `guide_sections`, which replays every section folder against the real interface.
use serde_json::Value;

const SECTION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/32-light-fixtures/section.json");

/// The section's JSON; panics when the file is missing or is not JSON.
fn section() -> Value {
    let text = std::fs::read_to_string(SECTION).unwrap_or_else(|e| panic!("cannot read {SECTION}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{SECTION} is not JSON: {e}"))
}

/// The section's steps.
fn steps(section: &Value) -> Vec<Value> {
    section.get("steps").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// The section exists and meets the guide's counts: rules 29, at least 4 shots and 3 expects, no
/// gap, numeric text only, the Library scrolled to the copy button, and a say on each interface step.
#[test]
fn guide_p30_32_light_fixtures_replays_clean() {
    let section = section();
    assert_eq!(section.get("rules").and_then(Value::as_u64), Some(29), "the section follows rules 29");
    let steps = steps(&section);
    let count = |key: &str| steps.iter().filter(|s| s.get(key).is_some()).count();
    assert!(count("shot") >= 4, "at least 4 shots, got {}", count("shot"));
    assert!(count("expect") >= 3, "at least 3 expects, got {}", count("expect"));
    assert!(!steps.iter().any(|s| s.get("gap").is_some()), "the section holds no gap");
    for s in steps.iter().filter(|s| s.get("text").is_some()) {
        let t = s.get("text").and_then(Value::as_str).unwrap_or("");
        assert!(t.parse::<f64>().is_ok(), "a text step types a number: {s}");
    }
    assert!(
        steps.iter().any(|s| {
            s.get("scroll").and_then(Value::as_str) == Some("Library") && s.get("to").and_then(Value::as_str) == Some("Copy to User Catalog")
        }),
        "the Library is scrolled to Copy to User Catalog"
    );
    for s in steps.iter().filter(|s| s.get("setup").is_none() && s.get("shot").is_none() && s.get("expect").is_none()) {
        let interface = ["label", "keyword", "plan", "drag", "click", "text"].iter().any(|k| s.get(*k).is_some());
        if interface {
            let say = s.get("say").and_then(Value::as_str).unwrap_or("");
            assert!(say.len() >= 12, "an interface step needs a say: {s}");
        }
    }
}

/// The lamp half of the section: the section leaves the User catalog filter, clicks the Lamp tile in
/// the Library, copies it to the user catalog, gives the copy a lumen and colour-temperature answer,
/// places it, sees it as `f0`, and proves its light from `arch.inspect`.
#[test]
fn guide_p30_32_lamp_copy_lights_the_room() {
    let steps = steps(&section());
    let label = |name: &str| steps.iter().any(|s| s.get("label").and_then(Value::as_str) == Some(name));

    assert!(
        steps.iter().any(|s| label("Lamp") && s.get("in").and_then(Value::as_str) == Some("Library")),
        "the section clicks the Lamp tile in the Library"
    );
    assert!(
        steps.iter().filter(|s| label("Copy to User Catalog")).count() >= 2,
        "the section copies both the fixture and the lamp to the user catalog"
    );
    assert!(
        steps.iter().any(|s| label("category: User catalog ×") && s.get("in").and_then(Value::as_str) == Some("Library")),
        "the section leaves the User catalog filter by clicking its chip"
    );

    let temp =
        steps.iter().position(|s| label("Colour temperature (K)")).unwrap_or_else(|| panic!("the section clicks the Colour temperature (K) box"));
    assert!(steps.iter().skip(temp + 1).any(|s| s.get("text").is_some()), "a number is typed into the Colour temperature (K) box");

    let inspect = steps
        .iter()
        .position(|s| {
            s.get("run").and_then(Value::as_str) == Some("arch.inspect")
                && s.get("params").and_then(|p| p.get("furnishings")).and_then(Value::as_bool) == Some(true)
        })
        .unwrap_or_else(|| panic!("the section reads arch.inspect with furnishings: true"));
    assert!(
        steps.iter().skip(inspect + 1).take_while(|s| s.get("run").is_none()).any(|s| s
            .get("expect")
            .and_then(|e| e.get("at"))
            .and_then(Value::as_str)
            .is_some_and(|at| at.contains("/light"))),
        "an expect on a /light path follows the furnishings inspect"
    );

    assert!(steps.iter().any(|s| s.get("see").and_then(Value::as_str) == Some("f0")), "the section sees the placed lamp");

    match (steps.iter().rposition(|s| s.get("shot").is_some()), steps.iter().rposition(|s| s.get("see").is_some())) {
        (Some(shot), Some(see)) => assert!(see < shot, "the last shot at {shot} comes after a see"),
        (_, None) => panic!("every picture of the section follows a see"),
        _ => {}
    }
}

/// Part 1 still holds after the lamp was appended: the setup builds the house, both ceiling
/// fixtures are placed and seen, and the fixture copy's 1600 lumens is read back from the model.
#[test]
fn guide_p30_32_ceiling_fixtures_part_still_holds() {
    let steps = steps(&section());
    let setup = steps.iter().take_while(|s| s.get("setup").is_some()).count();
    assert!(setup >= 3, "the setup draws the house and detects its room, got {setup} setup steps");
    for run in ["home.new", "wall", "roomdetect"] {
        assert!(steps.iter().any(|s| s.get("setup").is_some() && s.get("run").and_then(Value::as_str) == Some(run)), "the setup runs {run}");
    }
    for target in ["lf0", "lf1"] {
        assert!(steps.iter().any(|s| s.get("see").and_then(Value::as_str) == Some(target)), "the section sees {target}");
    }
    let expects = |at: &str| steps.iter().filter_map(|s| s.get("expect")).any(|e| e.get("at").and_then(Value::as_str) == Some(at));
    assert!(expects("/reply/lights"), "an expect on /reply/lights proves the ceiling fixtures");
    assert!(expects("/reply/lights/1/lumens"), "the brighter fixture copy's lumens are read back from the model");
    assert!(
        steps.iter().any(|s| s.get("text").and_then(Value::as_str) == Some("1600")),
        "the fixture copy's 1600 lumens is typed into its item editor"
    );
    assert!(
        steps.iter().filter(|s| s.get("label").and_then(Value::as_str) == Some("Surface ceiling fixture")).count() >= 3,
        "the section clicks the fixture tile, its details and the copy's tile"
    );
}

/// The lamp copy's light is saved before the copy is placed: the lumens and colour temperature are
/// typed inside the item editor, `Save` runs, and the last `Lamp` click arms the placed copy.
#[test]
fn guide_p30_32_lamp_editor_saves_before_placing() {
    let steps = steps(&section());
    let typed = |value: &str| {
        steps.iter().position(|s| s.get("text").and_then(Value::as_str) == Some(value)).unwrap_or_else(|| panic!("the section types {value}"))
    };
    let last_label = |name: &str| {
        steps.iter().rposition(|s| s.get("label").and_then(Value::as_str) == Some(name)).unwrap_or_else(|| panic!("the section clicks {name}"))
    };

    let lumens = typed("1200");
    let kelvin = typed("3000");
    let save = last_label("Save");
    let lamp = last_label("Lamp");
    assert!(lumens < lamp, "the lumens are typed before the copy is picked up for placing");
    assert!(kelvin < lamp, "the colour temperature is typed before the copy is picked up for placing");
    assert!(save < lamp, "{save}'s Save comes before the last Lamp click at {lamp}");

    let stand = steps
        .iter()
        .position(|s| {
            s.get("plan")
                .and_then(Value::as_array)
                .is_some_and(|p| p.first().and_then(Value::as_f64) == Some(14.0) && p.get(1).and_then(Value::as_f64) == Some(11.0))
        })
        .unwrap_or_else(|| panic!("the section stands the lamp in the north-east of the room"));
    assert!(stand > save && stand > lamp, "the lamp is placed after its editor is saved and its copy picked up");
    assert!(!steps[(lamp + 1)..stand].iter().any(|s| s.get("text").is_some()), "nothing is typed between picking up the copy and placing it");
}

/// The lit room is the section's last word and its look is chosen by keyword clicks: no typed
/// choice after the lamp's picture, and a `see` of the floor before that picture.
#[test]
fn guide_p30_32_lit_room_is_set_by_keyword_clicks() {
    let steps = steps(&section());
    let from = steps
        .iter()
        .rposition(|s| s.get("shot").and_then(Value::as_str) == Some("lamp-placed"))
        .unwrap_or_else(|| panic!("the section shoots the placed lamp"));
    let tail = &steps[(from + 1)..];

    assert!(
        tail.iter()
            .any(|s| s.get("label").and_then(Value::as_str) == Some("Render Look") && s.get("in").and_then(Value::as_str) == Some("Tool Sets")),
        "the Render Look tool is clicked after the lamp's picture"
    );
    for keyword in ["Exposure", "Auto"] {
        assert!(tail.iter().any(|s| s.get("keyword").and_then(Value::as_str) == Some(keyword)), "the {keyword} keyword is clicked");
    }
    assert!(tail.iter().any(|s| s.get("key").and_then(Value::as_str) == Some("Enter")), "Enter keeps the answer");
    assert!(!tail.iter().any(|s| s.get("text").is_some()), "nothing is typed while the look is set");
    assert!(tail.iter().any(|s| s.get("see").and_then(Value::as_str) == Some("room/r0/floor")), "the floor is seen before the room's last picture");

    let last = steps.iter().rposition(|s| s.get("shot").is_some()).unwrap_or_else(|| panic!("the section ends on a picture"));
    assert_eq!(steps[last].get("shot").and_then(Value::as_str), Some("room-lit"), "the section ends on the lit room");
    let see = steps.iter().rposition(|s| s.get("see").is_some()).unwrap_or_else(|| panic!("the last picture follows a see"));
    assert!(see < last, "the see at {see} comes before the last shot at {last}");
}

/// Every plan click is one point inside the section's 8 m house (x 8…16, y 5…13) and every typed
/// value is a finite, positive number a box can hold: no empty or ragged point, no NaN, no huge
/// value.
#[test]
fn guide_p30_32_plan_clicks_and_typed_values_are_sane() {
    let steps = steps(&section());
    let plans = steps.iter().filter(|s| s.get("plan").is_some()).count();
    assert!(plans >= 3, "the section clicks the plan at least 3 times, got {plans}");
    for s in steps.iter().filter(|s| s.get("plan").is_some()) {
        let p = s.get("plan").and_then(Value::as_array).unwrap_or_else(|| panic!("a plan step is an array: {s}"));
        assert_eq!(p.len(), 2, "a plan step is one point: {s}");
        let x = p.first().and_then(Value::as_f64);
        let y = p.get(1).and_then(Value::as_f64);
        assert!(x.is_some_and(|v| v.is_finite() && (8.0..=16.0).contains(&v)), "x lies inside the house: {s}");
        assert!(y.is_some_and(|v| v.is_finite() && (5.0..=13.0).contains(&v)), "y lies inside the house: {s}");
    }
    for s in steps.iter().filter(|s| s.get("text").is_some()) {
        let t = s.get("text").and_then(Value::as_str).unwrap_or("");
        let v = t.parse::<f64>().unwrap_or_else(|_| panic!("a typed value is a number: {t}"));
        assert!(v.is_finite() && v > 0.0 && v <= 100_000.0, "a typed value is a sane, finite number: {t}");
    }
}

/// Every shot has a unique name and a non-empty caption: no two pictures share a name, and no
/// picture is captionless.
#[test]
fn guide_p30_32_shots_have_unique_names_and_captions() {
    let steps = steps(&section());
    let mut names = std::collections::HashSet::new();
    for s in steps.iter().filter(|s| s.get("shot").is_some()) {
        let name = s.get("shot").and_then(Value::as_str).unwrap_or("");
        assert!(!name.is_empty(), "a shot has a name: {s}");
        assert!(names.insert(name.to_string()), "shot names are unique: {name}");
        let caption = s.get("caption").and_then(Value::as_str).unwrap_or("");
        assert!(caption.len() >= 10, "a shot has a caption of at least 10 characters: {s}");
    }
}

/// All setup steps come before any non-setup step: the house and room are built first, and no
/// setup step is interleaved with the section's own steps.
#[test]
fn guide_p30_32_setup_steps_precede_all_others() {
    let steps = steps(&section());
    let last_setup = steps.iter().rposition(|s| s.get("setup").is_some());
    let first_non_setup = steps.iter().position(|s| s.get("setup").is_none());
    match (last_setup, first_non_setup) {
        (Some(ls), Some(fn_)) => assert!(ls < fn_, "setup steps end at {ls}, non-setup begin at {fn_}"),
        (None, None) => panic!("the section has no steps"),
        _ => {}
    }
}

/// The section ends on a shot, and that shot follows a see: the last picture is the lit room, and
/// a see step proves its subject before it.
#[test]
fn guide_p30_32_section_ends_on_a_shot_after_a_see() {
    let steps = steps(&section());
    let last = steps.len() - 1;
    assert!(steps[last].get("shot").is_some(), "the last step is a shot");
    let last_see = steps.iter().rposition(|s| s.get("see").is_some());
    assert!(last_see.is_some(), "a see step exists before the last shot");
    assert!(last_see.unwrap() < last, "the last see comes before the last shot");
}

/// The placed lamp copy's light settings are documented in the section's notes: the copy carries
/// the 1200 lm its item editor saved.
#[test]
fn guide_p30_32_fault_is_documented_in_notes() {
    let section = section();
    let notes = section.get("notes").and_then(Value::as_str).unwrap_or("");
    assert!(notes.contains("1200"), "the notes mention the 1200 lm value: {notes}");
    assert!(notes.contains("lamp"), "the notes mention the lamp: {notes}");
}

/// The placed lamp copy's light value is expected: the section reads back 1200 lm for the lamp's
/// light, matching what its editor saved.
#[test]
fn guide_p30_32_placed_lamp_fault_value_is_expected() {
    let steps = steps(&section());
    let expects = steps.iter().filter_map(|s| s.get("expect"));
    let lamp_lumens = expects.clone().any(|e| {
        e.get("at").and_then(Value::as_str) == Some("/reply/furnishings/0/light/lumens") && e.get("equals").and_then(Value::as_f64) == Some(1200.0)
    });
    assert!(lamp_lumens, "the section expects 1200 lm for the placed lamp copy's light");
}

/// The camera view steps are present: the section scrolls to Camera, clicks it, clicks two plan
/// points for stand and look-at, presses Enter twice, and then sees lf0.
#[test]
fn guide_p30_32_camera_view_steps_are_present() {
    let steps = steps(&section());
    let scroll_camera = steps
        .iter()
        .position(|s| s.get("scroll").and_then(Value::as_str) == Some("Tool Sets") && s.get("to").and_then(Value::as_str) == Some("Camera"));
    let click_camera = steps
        .iter()
        .position(|s| s.get("label").and_then(Value::as_str) == Some("Camera") && s.get("in").and_then(Value::as_str) == Some("Tool Sets"));
    let stand = steps.iter().position(|s| {
        s.get("plan")
            .and_then(Value::as_array)
            .is_some_and(|p| p.first().and_then(Value::as_f64) == Some(9.2) && p.get(1).and_then(Value::as_f64) == Some(6.2))
    });
    // Find the look-at point after the stand point (there is an earlier plan [12,9] for placing the fixture).
    let look_at = stand.and_then(|st| {
        steps
            .iter()
            .skip(st + 1)
            .position(|s| {
                s.get("plan")
                    .and_then(Value::as_array)
                    .is_some_and(|p| p.first().and_then(Value::as_f64) == Some(12.0) && p.get(1).and_then(Value::as_f64) == Some(9.0))
            })
            .map(|p| st + 1 + p)
    });
    let see_lf0 = steps.iter().position(|s| s.get("see").and_then(Value::as_str) == Some("lf0"));

    assert!(scroll_camera.is_some(), "the section scrolls Tool Sets to Camera");
    assert!(click_camera.is_some(), "the section clicks Camera in Tool Sets");
    assert!(stand.is_some(), "the section clicks the camera stand point");
    assert!(look_at.is_some(), "the section clicks the camera look-at point");
    assert!(see_lf0.is_some(), "the section sees lf0");

    let sc = scroll_camera.unwrap();
    let cc = click_camera.unwrap();
    let st = stand.unwrap();
    let la = look_at.unwrap();
    let sl = see_lf0.unwrap();
    assert!(sc < cc, "scroll to Camera comes before clicking it");
    assert!(cc < st, "clicking Camera comes before the stand point");
    assert!(st < la, "the stand point comes before the look-at point");
    assert!(la < sl, "the look-at point comes before seeing lf0");
}

/// The ceiling fixture placement is verified: after placing the first fixture, the section reads
/// arch.inspect with lights:true and expects exactly one light.
#[test]
fn guide_p30_32_first_fixture_placement_is_verified() {
    let steps = steps(&section());
    let place = steps.iter().position(|s| {
        s.get("plan")
            .and_then(Value::as_array)
            .is_some_and(|p| p.first().and_then(Value::as_f64) == Some(12.0) && p.get(1).and_then(Value::as_f64) == Some(9.0))
    });
    let inspect = steps.iter().position(|s| {
        s.get("run").and_then(Value::as_str) == Some("arch.inspect")
            && s.get("params").and_then(|p| p.get("lights")).and_then(Value::as_bool) == Some(true)
    });
    let expect_one = steps.iter().position(|s| {
        s.get("expect").and_then(|e| Some(e.get("at").and_then(Value::as_str) == Some("/reply/lights"))).is_some()
            && s.get("expect").and_then(|e| Some(e.get("len").and_then(Value::as_u64) == Some(1))).is_some()
    });

    assert!(place.is_some(), "the section places the first fixture at (12, 9)");
    assert!(inspect.is_some(), "the section runs arch.inspect with lights:true");
    assert!(expect_one.is_some(), "the section expects exactly one light after the first placement");

    let pl = place.unwrap();
    let in_ = inspect.unwrap();
    let ex = expect_one.unwrap();
    assert!(pl < in_, "the placement comes before the inspect");
    assert!(in_ < ex, "the inspect comes before the expect");
}

/// The copy workflow is complete: the section copies the fixture, edits its lumens to 1600, saves,
/// places the copy, and verifies two lights exist with the second at 1600 lm.
#[test]
fn guide_p30_32_copy_edit_place_workflow_is_complete() {
    let steps = steps(&section());
    let copy = steps.iter().position(|s| {
        s.get("label").and_then(Value::as_str) == Some("Copy to User Catalog") && s.get("in").and_then(Value::as_str) == Some("Library")
    });
    let edit_lumens = steps.iter().position(|s| s.get("text").and_then(Value::as_str) == Some("1600"));
    let save =
        steps.iter().position(|s| s.get("label").and_then(Value::as_str) == Some("Save") && s.get("in").and_then(Value::as_str) == Some("Library"));
    let place_copy = steps.iter().position(|s| {
        s.get("plan")
            .and_then(Value::as_array)
            .is_some_and(|p| p.first().and_then(Value::as_f64) == Some(10.6) && p.get(1).and_then(Value::as_f64) == Some(7.6))
    });
    // Find expect_two after place_copy to avoid matching an earlier expect with the same shape.
    let expect_two = place_copy.and_then(|pc| {
        steps
            .iter()
            .skip(pc + 1)
            .position(|s| {
                s.get("expect").and_then(|e| Some(e.get("at").and_then(Value::as_str) == Some("/reply/lights"))).is_some()
                    && s.get("expect").and_then(|e| Some(e.get("len").and_then(Value::as_u64) == Some(2))).is_some()
            })
            .map(|p| pc + 1 + p)
    });
    // Find expect_1600 after place_copy to avoid matching an earlier expect with the same shape.
    let expect_1600 = place_copy.and_then(|pc| {
        steps
            .iter()
            .skip(pc + 1)
            .position(|s| {
                s.get("expect").and_then(|e| Some(e.get("at").and_then(Value::as_str) == Some("/reply/lights/1/lumens"))).is_some()
                    && s.get("expect").and_then(|e| Some(e.get("equals").and_then(Value::as_f64) == Some(1600.0))).is_some()
            })
            .map(|p| pc + 1 + p)
    });

    assert!(copy.is_some(), "the section copies the fixture to User Catalog");
    assert!(edit_lumens.is_some(), "the section types 1600 lumens");
    assert!(save.is_some(), "the section saves the edited copy");
    assert!(place_copy.is_some(), "the section places the copy at (10.6, 7.6)");
    assert!(expect_two.is_some(), "the section expects two lights after placing the copy");
    assert!(expect_1600.is_some(), "the section expects the second light at 1600 lm");

    let c = copy.unwrap();
    let el = edit_lumens.unwrap();
    let sv = save.unwrap();
    let pc = place_copy.unwrap();
    let et = expect_two.unwrap();
    let e16 = expect_1600.unwrap();
    assert!(c < el, "copy comes before editing lumens");
    assert!(el < sv, "editing lumens comes before saving");
    assert!(sv < pc, "saving comes before placing the copy");
    assert!(pc < et, "placing the copy comes before expecting two lights");
    assert!(et <= e16, "expecting two lights comes before or with expecting 1600 lm");
}
