//! Parameters of the commands for roofs.

use super::{Param, ParamTable, may, must, table};

const ROOF: &[Param] = &[
    may("pitch", "rise in 12", ""),
    may("overhang", "m", ""),
    may("thickness", "m", ""),
    may("fascia", "bool", "with a fascia"),
    may("soffit", "bool", "with a soffit"),
    may("style", "hip|gable|shed|flat|gambrel|mansard|dutchGable|halfHip|arched|curved", ""),
    may("lowWall", "\"w0\"", "wall a shed or flat roof falls to"),
    may("upperPitch", "rise in 12", "of the upper part"),
    may("breakHeight", "m above the eave", "where the slope changes"),
    may("rise", "m", "height of an arched or curved roof"),
    may("curvePoints", "[[run, height], ...]", "points of the roof's curve"),
    may("fall", "rise over run", "slope of a flat roof"),
    may("parapetHeight", "m, 0: none", "height of the parapet"),
    may("parapetCapThickness", "m", ""),
];

/// What dresses the edges of the whole roof.
const EDGES: &[Param] = &[
    may("returnLength", "m, 0: none", "how far the eave turns the corner"),
    may("rafterTailSpacing", "m, 0: none", "distance between rafter tails"),
    may("rafterEnd", "plumb|taper", "cut of the rafter tails"),
    may("gableTrim", "none|beams|truss", "timber in the gable"),
    may("beamSpacing", "m", "distance between beam ends"),
    may("memberWidth", "m", "width of the timber"),
    may("memberDepth", "m", "depth of the timber"),
    may("gutters", "bool", "with gutters"),
];

pub(super) const TABLES: &[ParamTable] = &[
    table(
        "roofauto",
        &[
            &[
                may("level", "name|index", "the top one when left out; what no higher storey stands on is roofed"),
                may("walls", "", "what it does over single walls").each(&[&[
                    must("wall", "\"w0\"", ""),
                    may("roof", "auto|hip|gable|valley|shed|dutchGable|halfHip", ""),
                    may("pitch", "rise in 12", ""),
                    may("overhang", "m", ""),
                    may("eaveHeight", "m", "above the level's floor"),
                ]]),
            ],
            ROOF,
            EDGES,
        ],
        "",
    ),
    table(
        "roof.framing",
        &[&[
            may("ids", "all|[ids]", "roofs, or planes such as \"r0p1\" for the rafters of that slope alone"),
            may("rafterSize", "\"2x8\"|\"38x184\"|null", "a name or mm"),
            may("rafterSpacing", "m|null", "distance between rafters"),
            may("ridgeSize", "\"2x10\"|\"38x235\"|null", "of the whole roof"),
            may("lookouts", "bool|null", "level pieces over the gable walls carry the overhang"),
            may("ties", "bool|null", "pieces from plate to plate where no ceiling joists hold the rafters"),
            may("system", "rafters|trusses|null", "what carries the roof"),
            may("trussKind", "auto|kingPost|fink|howe|scissor|mono|null", "auto: by the span, the roof and the ceiling"),
            may("id", "\"r0\"", "one"),
        ]],
        "null: as in the house",
    ),
    table("wall.gable", &[&[must("id", "\"w1\"", ""), must("gable", "bool", "this wall ends in a gable")]], ""),
    table(
        "roofplane",
        &[
            &[
                must("polygon", "[[x,y], ...]", ""),
                must("baseEdge", "[x0,y0,x1,y1]", "the line over the wall from which it rises"),
                may("pitch", "rise in 12", ""),
                may("thickness", "m", ""),
                may("fasciaDepth", "m|bool", "depth of the fascia"),
                may("soffitDepth", "m|bool", "depth of the soffit"),
                may("level", "name|index", ""),
                may("curve", "arc|eyebrow", ""),
                may("rise", "m", "height of the curve"),
                may("curvePoints", "[[run, height], ...]", "points of the roof's curve"),
            ],
            EDGES,
        ],
        "the edge settings are for the whole roof",
    ),
    table(
        "roofplane.edit",
        &[
            &[
                must("id", "\"r0p1\"", ""),
                may("pitch", "rise in 12", ""),
                may("thickness", "m", ""),
                may("fasciaDepth", "m|bool", "depth of the fascia"),
                may("soffitDepth", "m|bool", "depth of the soffit"),
                may("curve", "arc|eyebrow", ""),
                may("rise", "m", "height of the curve"),
                may("curvePoints", "[[run, height], ...]", "points of the roof's curve"),
            ],
            EDGES,
        ],
        "the edge settings are for the whole roof",
    ),
    table("roof.edit", &[&[must("id", "\"r0\"", "")], ROOF, EDGES], ""),
    table(
        "wall.roof",
        &[&[
            must("id", "\"w1\"", ""),
            may("roof", "auto|hip|gable|valley|shed|dutchGable|halfHip", ""),
            may("pitch", "rise in 12|null", ""),
            may("overhang", "m", ""),
            may("eaveHeight", "m", "above the level's floor"),
        ]],
        "",
    ),
];
