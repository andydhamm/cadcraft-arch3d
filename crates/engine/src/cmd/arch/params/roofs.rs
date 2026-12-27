//! Parameters of the commands for roofs.

use super::{Param, Table, may, must, table};

const ROOF: &[Param] = &[
    may("pitchRise", "number", "the rise of the slope"),
    may("pitchRun", "number", "the run of the slope, default 12"),
    may("overhang", "m", ""),
    may("thickness", "m", ""),
    may("fascia", "bool", "with a fascia"),
    may("soffit", "bool", "with a soffit"),
    may("style", "hip|gable|shed|flat|gambrel|mansard|dutchGable|halfHip|arched|curved", ""),
    may("lowWall", "\"w0\"", "wall a shed or flat roof falls to"),
    may("upperRise", "number", "the rise of the upper part, over the same run"),
    may("breakHeight", "m above the eave", "where the slope changes"),
    may("rise", "m", "height of an arched or curved roof"),
    may("through", "[[run, height], ...]", "points of the roof's curve"),
    may("fall", "rise over run", "slope of a flat roof"),
    may("parapet", "m, 0: none", "height of the parapet"),
    may("parapetCap", "m", "thickness of the parapet's cap"),
    may("returns", "m, 0: none", "how far the eave turns the corner"),
    may("rafterTails", "m, 0: none", "distance between rafter tails"),
    may("rafterEnd", "plumb|taper", "cut of the rafter tails"),
    may("gableTrim", "none|beams|truss", "timber in the gable"),
    may("beamSpacing", "m", "distance between beam ends"),
    may("memberWidth", "m", "width of the timber"),
    may("memberDepth", "m", "depth of the timber"),
    may("gutters", "bool", "with gutters"),
];

pub(super) const TABLES: &[Table] = &[
    table(
        "roofauto",
        &[
            &[
                may("level", "name|index", ""),
                may("walls", "", "what it does over single walls").each(&[&[
                    must("wall", "\"w0\"", ""),
                    may("directive", "auto|hip|gable|valley|shed|dutchGable|halfHip", ""),
                    may("pitch", "rise in 12", ""),
                    may("overhang", "m", ""),
                    may("eaveHeight", "m", "above the level's floor"),
                ]]),
            ],
            ROOF,
        ],
        "",
    ),
    table("wall.gable", &[&[must("wall", "\"w1\"", ""), must("gable", "bool", "this wall ends in a gable")]], ""),
    table(
        "roofplane",
        &[&[
            may("points", "[[x,y], ...]", ""),
            may("base", "[x0,y0,x1,y1]", "the line over the wall from which it rises"),
            may("pitchRise", "number", "the rise of the slope"),
            may("pitchRun", "number", "the run of the slope, default 12"),
            may("thickness", "m", ""),
            may("fascia", "m", "depth of the fascia"),
            may("soffit", "m", "depth of the soffit"),
            may("level", "name|index", ""),
            may("curve", "arc|eyebrow", ""),
            may("rise", "m", "height of the curve"),
            may("through", "[[run, height], ...]", "points of the roof's curve"),
            may("edit", "\"r0p1\"", "changes this plane; else points and base are required"),
        ]],
        "",
    ),
    table("roof.edit", &[&[must("id", "\"r0\"", "")], ROOF], ""),
    table(
        "wall.roof",
        &[&[
            must("wall", "\"w1\"", ""),
            may("roof", "auto|hip|gable|valley|shed|dutchGable|halfHip", ""),
            may("pitch", "rise in 12|null", ""),
            may("overhang", "m", ""),
            may("eaveHeight", "m", "above the level's floor"),
        ]],
        "",
    ),
];
