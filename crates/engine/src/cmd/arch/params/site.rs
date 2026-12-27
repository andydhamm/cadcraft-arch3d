//! Parameters of the commands for the site, the ground and plants.

use super::{Table, may, must, table};

pub(super) const TABLES: &[Table] = &[
    table(
        "site",
        &[&[
            may("latitude", "degrees", ""),
            may("longitude", "degrees", ""),
            may("elevation", "m above the sea", "height of the site"),
            may("trueNorth", "degrees", "true north from the drawing's +y"),
            may("reference", "null", "ties the drawing to a survey").of(&[&[
                must("point", "[x,y]", "point of the drawing"),
                must("easting", "m", ""),
                must("northing", "m", ""),
                must("crs", "text", "coordinate system"),
            ]]),
            may("northArrowAt", "[x,y]", "where the north arrow stands"),
            may("clear", "true", "take the site away"),
        ]],
        "",
    ),
    table(
        "terrain",
        &[&[
            must("boundary", "[[x,y], ...]", "edge of the ground"),
            may("elevation", "m", "height of the ground"),
            may("points", "[[x,y,z], ...]", "survey points"),
            may("lines", "", "lines of equal height").each(&[&[
                must("points", "[[x,y], ...]", "corners of a line or outline, in the plan"),
                must("elevation", "m", "height of the line"),
                may("closed", "bool", "the last point joins the first"),
            ]]),
            may("csv", "path", "file with survey points"),
            may("csvText", "text", "survey points as text"),
            may("subtractReference", "bool", "take the site's reference point off the coordinates"),
            may("contours", "[minor, major]", "contour steps"),
            may("pad", "bool", "flat pad under the house"),
            may("padMargin", "m", "width of the pad round the house"),
        ]],
        "",
    ),
    table("terrain.delete", &[], ""),
    table(
        "terrain.modify",
        &[&[
            may("flat", "", "a flat part").of(&[&[
                must("polygon", "[[x,y], ...]", ""),
                must("elevation", "m", "height of the flat part"),
                may("margin", "m", "slope round the flat part"),
            ]]),
            may("hill", "", "a hill").of(&[&[must("center", "[x,y]", "center"), must("height", "m", ""), must("radius", "m", "")]]),
            may("valley", "", "a valley").of(&[&[must("center", "[x,y]", "center"), must("depth", "m", ""), must("radius", "m", "")]]),
            may("path", "", "a road, driveway, sidewalk or bed").of(&[&[
                must("kind", "road|driveway|sidewalk|bed", ""),
                may("polygon", "[[x,y], ...]", ""),
                may("polyline", "[[x,y], ...]", "middle line"),
                may("thickness", "m", ""),
                may("material", "key", ""),
                may("width", "m", ""),
            ]]),
            may("delete", "\"tm0\"", ""),
        ]],
        "",
    ),
    table("terrain.query", &[&[must("points", "[[x,y], ...]", "up to 1024"), may("surface", "\"modified\"|\"original\"", "which ground")]], ""),
    table("terrain.contours", &[], ""),
    table("terrain.volumes", &[], ""),
    table(
        "plant",
        &[&[
            must("species", "species name", ""),
            must("at", "[x,y]", ""),
            may("age", "years", "age"),
            may("plantedHeight", "m", "height when planted"),
            may("delete", "\"pl0\"", ""),
        ]],
        "",
    ),
    table("plant.edit", &[&[must("id", "\"pl0\"", ""), may("at", "[x,y]", "")]], ""),
    table(
        "plant.species",
        &[&[
            may("add", "", "species to add").each(&[&[
                may("name", "text", ""),
                may("form", "word", "form of the plant"),
                may("crown", "word", "form of the crown"),
                may("matureHeight", "m", "height when grown"),
                may("matureSpread", "m", ""),
                may("plantedHeight", "m", "height when planted"),
                may("yearsToMature", "years", "years to grow"),
                may("mature_height", "m", ""),
                may("mature_spread", "m", ""),
                may("planted_height", "m", ""),
                may("years_to_mature", "years", ""),
            ]]),
            may("file", "path", "file"),
        ]],
        "",
    ),
];
