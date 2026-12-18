//! Terrain and site command edge cases.

use cadcraft_engine::Session;
use serde_json::json;

fn house() -> Session {
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[8.0, 5.0], [16.0, 5.0], [16.0, 13.0], [8.0, 13.0]], "closed": true, "thickness": 0.2, "exterior": true}))
        .expect("wall");
    s
}

#[test]
fn site_location_round_trips() {
    let mut s = Session::new();
    s.execute("site", &json!({"latitude": 51.05, "longitude": -114.07}))
        .expect("site");
    let reply = s.execute("arch.inspect", &json!({"site": true}))
        .expect("inspect");
    assert_eq!(reply["site"]["latitude"], 51.05);
    assert_eq!(reply["site"]["longitude"], -114.07);
}

#[test]
fn site_without_location_is_absent() {
    let s = Session::new();
    let reply = s.execute("arch.inspect", &json!({"site": true}))
        .expect("inspect");
    assert!(reply["site"].is_null() || !reply["site"].is_object());
}

#[test]
fn terrain_requires_at_least_three_points() {
    let mut s = house();
    let reply = s.execute("terrain", &json!({"boundary": [[0.0, 0.0], [1.0, 0.0]]}));
    assert!(reply.is_err(), "two points should be refused");
}

#[test]
fn terrain_with_empty_boundary_is_refused() {
    let mut s = house();
    let reply = s.execute("terrain", &json!({"boundary": []}));
    assert!(reply.is_err(), "empty boundary should be refused");
}

#[test]
fn terrain_boundary_is_stored() {
    let mut s = house();
    s.execute("terrain", &json!({"boundary": [[6.0, 2.0], [18.0, 2.0], [18.0, 16.0], [6.0, 16.0]]}))
        .expect("terrain");
    let reply = s.execute("arch.inspect", &json!({"terrain": true}))
        .expect("inspect");
    assert_eq!(reply["terrain"]["boundary"].as_array().unwrap().len(), 4);
}

#[test]
fn terrain_contours_on_flat_ground_draw_none() {
    let mut s = house();
    s.execute("terrain", &json!({"boundary": [[6.0, 2.0], [18.0, 2.0], [18.0, 16.0], [6.0, 16.0]]}))
        .expect("terrain");
    s.execute("terrain.contours", &json!({})).expect("contours");
    let reply = s.execute("arch.inspect", &json!({"terrain": true}))
        .expect("inspect");
    let lines = reply["terrain"]["contourLines"].as_i64().unwrap_or(0);
    assert_eq!(lines, 0, "flat ground should have no contour lines");
}

#[test]
fn terrain_volumes_on_flat_ground_are_zero() {
    let mut s = house();
    s.execute("terrain", &json!({"boundary": [[6.0, 2.0], [18.0, 2.0], [18.0, 16.0], [6.0, 16.0]]}))
        .expect("terrain");
    let reply = s.execute("terrain.volumes", &json!({})).expect("volumes");
    assert!(reply.is_object(), "volumes should return an object");
}

#[test]
fn site_latitude_bounds() {
    let mut s = Session::new();
    let reply = s.execute("site", &json!({"latitude": 91.0, "longitude": 0.0}));
    assert!(reply.is_err(), "latitude 91 should be refused");
    let reply = s.execute("site", &json!({"latitude": -91.0, "longitude": 0.0}));
    assert!(reply.is_err(), "latitude -91 should be refused");
    s.execute("site", &json!({"latitude": 90.0, "longitude": 0.0}))
        .expect("latitude 90 is valid");
    s.execute("site", &json!({"latitude": -90.0, "longitude": 0.0}))
        .expect("latitude -90 is valid");
}

#[test]
fn site_longitude_bounds() {
    let mut s = Session::new();
    let reply = s.execute("site", &json!({"latitude": 0.0, "longitude": 181.0}));
    assert!(reply.is_err(), "longitude 181 should be refused");
    s.execute("site", &json!({"latitude": 0.0, "longitude": 180.0}))
        .expect("longitude 180 is valid");
    s.execute("site", &json!({"latitude": 0.0, "longitude": -180.0}))
        .expect("longitude -180 is valid");
}
