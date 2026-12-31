//! Parameters of the commands for doors, windows, niches, dormers and skylights.

use super::{Param, ParamTable, may, must, table};

const GRILLE: &[Param] = &[must("across", "n", "panes across"), must("down", "n", ""), may("part", "whole|top", "the part of the glass with bars")];

pub(super) const SHUTTERS: &[Param] = &[
    may("kind", "louvred|panelled|boardAndBatten", ""),
    may("width", "m", "each shutter; half the opening's width when not given"),
    may("material", "key", ""),
    may("hardware", "bool", "hinges and a holdback"),
];

pub(super) const WINDOW_BOX: &[Param] = &[
    may("width", "m", "as wide as the frame when not given"),
    may("depth", "m", "0.2 when not given"),
    may("height", "m", "0.2 when not given"),
    may("material", "key", ""),
    may("plants", "null|item", "plants from the library, under the sill").of(&[BOX_PLANTS]),
];

pub(super) const BOX_PLANTS: &[Param] = &[may("item", "library item id", "a 3D model from the library"), may("count", "n", "5 when not given")];

pub(super) const HARDWARE: &[Param] = &[
    may("handle", "none|knob|lever|handleset", ""),
    may("function", "passage|privacy|entry|dummy", ""),
    may("deadbolt", "bool", ""),
    may("hinges", "n", ""),
    may("finish", "word", ""),
];

const ANY_OPENING: &[Param] = &[
    must("wall", "\"w0\"", ""),
    may("offset", "m", "from the wall's start to its middle"),
    may("width", "m", ""),
    may("height", "m", ""),
    may("sill", "m", "its bottom above the wall's, or above the floor of `level` when that is given"),
    may("mark", "text", "type mark such as D112101"),
    may("label", "text", "free text label"),
    may("recessDepth", "m", "how deep the frame sits in the wall"),
    may("casingWidth", "m", "width of the plain casing"),
    may("fit", "bool", "move or shrink the opening until it fits"),
    may("level", "name|index", ""),
    may("at", "[x,y]", "dropped onto the wall"),
    may("casingSides", "left|right|both|none", "wall faces with casing"),
];

pub(super) const TABLES: &[ParamTable] = &[
    table(
        "door",
        &[
            &[
                may("style", "style name", "sets operation, leaves and leaf"),
                may("operation", "swing|dual-swing|sliding|pocket|bifold|overhead|fixed|shower|none", ""),
                may("leaves", "n", ""),
                may("leaf", "slab|panelled|glazed|half-glazed|sectional|one-piece|none", ""),
                may("styleNumber", "1..99", "number at the end of the mark"),
                may("hinge", "left|right", "side of the hinge"),
                may("swing", "in|out", "which way the door opens"),
                may("grille", "null", "bars on the glass").of(&[GRILLE]),
                may("sillSides", "left|right|both|none", "wall faces with a sill"),
                may("hardware", "null", "").of(&[HARDWARE]),
            ],
            ANY_OPENING,
        ],
        "",
    ),
    table(
        "window",
        &[
            &[
                may("style", "style name", "sets operation, leaves and leaf"),
                may("operation", "single-hung|double-hung|slider|casement|awning|hopper|fixed|picture", ""),
                may("projection", "flat|bay|box|bow", "how a window stands out of the wall"),
                may("sashes", "n", "window sashes"),
                may("styleNumber", "1..99", "number at the end of the mark"),
                may("projectionDepth", "m", "how far a bay, box or bow window stands out"),
                may("sideAngle", "degrees", "angle of the side sashes of a bay"),
                may("grille", "null", "bars on the glass").of(&[GRILLE]),
                may("topShape", "square|round|segment|ellipse|tudor|roof", "shape of the head"),
                may("topRise", "m", "height of a segment head"),
                may("roofOffset", "m, 0..1", "gap between a roof-shaped head and the roof"),
                may("sillSides", "left|right|both|none", "wall faces with a sill"),
            ],
            ANY_OPENING,
        ],
        "",
    ),
    table(
        "garagedoor",
        &[
            &[
                may("style", "style name", "sets operation, leaves and leaf"),
                may("operation", "swing|dual-swing|sliding|pocket|bifold|overhead|fixed|shower|none", ""),
                may("leaves", "n", ""),
                may("leaf", "slab|panelled|glazed|half-glazed|sectional|one-piece|none", ""),
                may("styleNumber", "1..99", "number at the end of the mark"),
                may("grille", "null", "bars on the glass").of(&[GRILLE]),
                may("sillSides", "left|right|both|none", "wall faces with a sill"),
            ],
            ANY_OPENING,
        ],
        "",
    ),
    table(
        "casedopening",
        &[
            &[
                may("style", "\"cased\"", "sets operation, leaves and leaf"),
                may("topShape", "square|round|segment|ellipse|tudor|roof", "shape of the head"),
                may("topRise", "m", "height of a segment head"),
                may("roofOffset", "m, 0..1", "gap between a roof-shaped head and the roof"),
            ],
            ANY_OPENING,
        ],
        "",
    ),
    table(
        "arch.opening.move",
        &[&[must("id", "\"o0\"", ""), may("offset", "m", "from the wall's start to its middle"), may("at", "[x,y]", "dropped onto the wall")]],
        "",
    ),
    table(
        "opening.center",
        &[&[
            may("id", "\"o0\"", "the opening to centre"),
            may("ids", "[\"o0\"]", "each opening to centre, in the order given"),
            must("on", "wall|room", "the wall's own middle, or the middle of the room beside it"),
            may("room", "\"r0\"", "which room when the wall has one on each side"),
        ]],
        "",
    ),
    table(
        "opening.edit",
        &[&[
            must("id", "\"o0\"", ""),
            may("width", "m", ""),
            may("height", "m", ""),
            may("sill", "m", "its bottom above the wall's"),
            may("hinge", "left|right", "side of the hinge, of a door"),
            may("swing", "in|out", "which way the door opens"),
            may("topShape", "square|round|segment|ellipse|tudor|roof", "shape of the head, of a window or a cased opening"),
            may("topRise", "m", "height of a segment head"),
            may("roofOffset", "m, 0..1", "gap between a roof-shaped head and the roof"),
            may("recessDepth", "m", "how deep the frame sits in the wall"),
            may("casingWidth", "m", "width of the plain casing"),
            may("sillSides", "left|right|both|none", "wall faces with a sill"),
            may("casingSides", "left|right|both|none", "wall faces with casing"),
            may("style", "style name", "sets operation, leaves and leaf"),
            may("grille", "\"plain\"", "bars on the glass, or none").of(&[GRILLE]),
            may("hardware", "null|item", "").of(&[HARDWARE]),
            may("label", "text", "free text label"),
            may("mark", "text", "type mark such as D112101"),
            may(
                "operation",
                "swing|dual-swing|sliding|pocket|bifold|overhead|fixed|shower|none|single-hung|double-hung|slider|casement|awning|hopper|fixed|picture",
                "",
            ),
            may("leaves", "n", "of a door"),
            may("leaf", "slab|panelled|glazed|half-glazed|sectional|one-piece|none", ""),
            may("styleNumber", "1..99", "number at the end of the mark"),
            may("projection", "flat|bay|box|bow", "how a window stands out of the wall"),
            may("sashes", "n", "window sashes"),
            may("projectionDepth", "m", "how far a bay, box or bow window stands out"),
            may("sideAngle", "degrees", "angle of the side sashes of a bay"),
            may("shutters", "null", "a pair beside the frame, on the outside face").of(&[SHUTTERS]),
            may("windowBox", "null", "a box under the sill, on the outside face").of(&[WINDOW_BOX]),
        ]],
        "",
    ),
    table("opening.join", &[&[must("ids", "[\"o0\", \"o2\"]", "the two single swing doors")]], ""),
    table(
        "opening.corner",
        &[&[must("ids", "[\"o0\", \"o1\"]", "the two windows"), may("post", "m", "width of the post between the panes; 0 for glass meeting glass")]],
        "",
    ),
    table("opening.uncorner", &[&[must("id", "\"o0\"", "the corner window")]], ""),
    table("opening.unjoin", &[&[must("id", "\"o0\"", "the double door")]], ""),
    table(
        "niche",
        &[&[
            must("wall", "\"w2\"", ""),
            may("offset", "m", "from the wall's start to its middle"),
            may("width", "m", "default 0.6"),
            may("height", "m", "default 0.9"),
            may("sill", "m", "default 1.0"),
            may("depth", "m", "default 0.1"),
            may("side", "left|right", "wall face the niche is cut in"),
            may("material", "key", ""),
            may("level", "name|index", ""),
            may("at", "[x,y]", "dropped onto the wall"),
        ]],
        "",
    ),
    table(
        "dormer",
        &[&[
            must("at", "[x,y]", "the middle of its front"),
            may("kind", "gable|hip|shed|arched|eyebrow", ""),
            may("width", "m", ""),
            may("wallHeight", "m", "height of the side walls"),
            may("pitch", "rise in 12", "slope"),
            may("rise", "m", "height of an arched or eyebrow roof"),
            may("overhang", "m", ""),
            may("wallThickness", "m", "thickness of the walls"),
            may("windowWidth", "m", "width of the window"),
            may("windowHeight", "m", "height of the window"),
            may("level", "name|index", ""),
        ]],
        "",
    ),
    table(
        "skylight",
        &[&[
            must("at", "[x,y]", "the middle of its front"),
            may("width", "m", ""),
            may("length", "m", "length up the slope"),
            may("level", "name|index", ""),
        ]],
        "",
    ),
    table(
        "dormer.edit",
        &[&[
            must("id", "\"dm0\"", ""),
            may("kind", "gable|hip|shed|arched|eyebrow", ""),
            may("at", "[x,y]", "the middle of its front"),
            may("width", "m", ""),
            may("wallHeight", "m", "height of the side walls"),
            may("pitch", "rise in 12", "slope"),
            may("rise", "m", "height of an arched or eyebrow roof"),
            may("overhang", "m", ""),
            may("wallThickness", "m", "thickness of the walls"),
            may("windowWidth", "m", "width of the window"),
            may("windowHeight", "m", "height of the window"),
            may("length", "m", "of a skylight"),
        ]],
        "",
    ),
    table("dormer.delete", &[&[must("id", "\"dm0\"", "")]], ""),
];
