//! Parameters of the commands for cabinets, fixtures and counters.

use super::{Param, Table, may, must, table};

const CASEWORK_PLACE: &[Param] = &[
    may("wall", "\"w0\"", ""),
    may("offset", "m", "from the wall's start to its middle"),
    may("at", "[x,y]", ""),
    may("rotation", "degrees", ""),
    may("level", "name|index", ""),
    may("width", "m", ""),
    may("depth", "m", "front to back"),
    may("height", "m", ""),
    may("elevation", "m above the level's floor", "how high its bottom is"),
];

const CABINET_PARTS: &[Param] = &[
    may("fronts", "\"doors\"|\"drawers\"|\"drawerOverDoor\"|\"open\"", "doors, drawers, both or open"),
    may("doors", "n", "number of doors"),
    may("drawers", "n", "number of drawers"),
    may("counter", "bool", "with a countertop"),
    may("sinkBase", "bool", "made for a sink"),
    may("doorStyle", "\"slab\"|\"shaker\"|\"raised-panel\"", "style of the doors"),
    may("drawerStyle", "\"slab\"|\"shaker\"|\"raised-panel\"", "style of the drawers"),
    may("pull", "\"<item-id>\"", ""),
    may("construction", "\"frameless\"|\"framed\"", "cabinet box"),
    may("mount", "\"overlay\"|\"inset\"", "how the fronts sit"),
    may("corner", "\"auto\"|\"none\"|\"blind\"|\"diagonal\"|\"lazySusan\"", "kind of corner cabinet"),
    may("shelves", "n|\"auto\"", "shelves"),
    may("crown", "item|null", ""),
    may("crownSize", "[w,h]|null", "size of the crown"),
    may("lightRail", "item|null", ""),
    may("lightRailSize", "[w,h]|null", "size of the light rail"),
    may("backsplash", "bool", "with a backsplash"),
    may("hinge", "item|null", ""),
    may("latch", "item|null", ""),
    may("hardwareFinish", "name|null", "finish of pulls, hinges and latches"),
];

pub(super) const TABLES: &[Table] = &[
    table(
        "cabinet",
        &[
            &[must("kind", "\"base\"|\"wall\"|\"tall\"", ""), may("widths", "[m, ...]", "make several cabinets of these widths")],
            CASEWORK_PLACE,
            CABINET_PARTS,
        ],
        "",
    ),
    table("cabinet.edit", &[&[must("id", "\"cb0\"", ""), may("kind", "base|wall|tall", "")], CASEWORK_PLACE, CABINET_PARTS], ""),
    table("cabinet.delete", &[&[must("id", "label", "")]], ""),
    table(
        "fixture",
        &[
            &[must(
                "kind",
                "\"sink\"|\"lavatory\"|\"toilet\"|\"bathtub\"|\"shower\"|\"range\"|\"refrigerator\"|\"dishwasher\"|\"utility-sink\"|\"laundry-sink\"|\"faucet-bath\"|\"faucet-kitchen\"|\"faucet-bar\"|\"shower-valve\"|\"tub-filler\"|\"water-heater\"|\"water-heater-tankless\"|\"furnace\"|\"air-handler\"|\"heat-pump\"|\"water-softener\"|\"sump-pump\"|\"electrical-panel\"",
                "",
            )],
            CASEWORK_PLACE,
        ],
        "",
    ),
    table(
        "fixture.edit",
        &[
            &[
                must("id", "\"fx0\"", ""),
                may(
                    "kind",
                    "\"sink\"|\"lavatory\"|\"toilet\"|\"bathtub\"|\"shower\"|\"range\"|\"refrigerator\"|\"dishwasher\"|\"utility-sink\"|\"laundry-sink\"|\"faucet-bath\"|\"faucet-kitchen\"|\"faucet-bar\"|\"shower-valve\"|\"tub-filler\"|\"water-heater\"|\"water-heater-tankless\"|\"furnace\"|\"air-handler\"|\"heat-pump\"|\"water-softener\"|\"sump-pump\"|\"electrical-panel\"",
                    "",
                ),
            ],
            CASEWORK_PLACE,
        ],
        "",
    ),
    table("fixture.delete", &[&[must("id", "label", "")]], ""),
    table("fixture.types", &[], ""),
    table(
        "cabinet.face",
        &[&[
            must("id", "\"cb0\"", ""),
            may("rows", "", "the rows from top to bottom").each(&[&[
                must("kind", "door|drawer|false|opening", ""),
                may("height", "m", ""),
                may("across", "n", "panes or pieces across"),
            ]]),
            may("row", "i", "row of the face"),
            may("split", "\"down\"|\"across\"", "splits the row"),
            may("count", "2..6", "pieces"),
            may("kind", "door|drawer|false|opening", ""),
            may("height", "m|null", "height of the row"),
            may("across", "n", "panes or pieces across"),
            must("appliance", "item|null", "appliance in the row"),
            may("equalize", "true", "make the rows equal"),
            may("doors", "\"auto\"|\"single\"|\"double\"", "door leaves"),
            may("reset", "true", "back to the standard face"),
        ]],
        "",
    ),
    table("cabinet.fill", &[&[must("run", "\"cb0\"", "a cabinet of the run")]], ""),
    table(
        "countertop",
        &[&[
            must("polygon", "[[x,y], ...]", ""),
            must("elevation", "m", "the top above the level floor"),
            must("thickness", "m", ""),
            may("level", "name|index", ""),
        ]],
        "",
    ),
    table("countertop.detach", &[&[must("run", "\"cb3\"", "any cabinet of the automatic counter")]], ""),
    table(
        "countertop.edit",
        &[&[
            must("id", "\"ct0\"", ""),
            may("edge", "i", "edge of the outline"),
            may("move", "m", "how far the edge goes out"),
            may("sagitta", "s", "how far the edge bows"),
            may("radius", "R", "radius of the edge"),
            may("inward", "bool", "bow inward"),
            may("profile", "\"square\"|\"eased\"|\"bevel\"|\"bullnose\"", "profile of the edge"),
            may("waterfall", "bool", "the slab runs to the floor here"),
            may("vertex", "i", "corner of the outline"),
            may("to", "[x,y]", "new place of the corner"),
            may("top", "m", "height of the top"),
            may("thickness", "m", ""),
        ]],
        "",
    ),
    table("countertop.delete", &[&[must("id", "\"ct0\"", "")]], ""),
    table(
        "backsplash",
        &[&[
            may("run", "\"cb0\"|\"ct0\"", "above this counter"),
            may("wall", "\"w0\"", "the whole wall"),
            may("level", "name|index", ""),
            may("height", "m", ""),
            may("top", "ceiling", "runs up to the ceiling"),
            may("material", "key", ""),
        ]],
        "",
    ),
    table(
        "backsplash.edit",
        &[&[
            must("id", "\"bs0\"", ""),
            may("height", "m", ""),
            may("top", "\"ceiling\"|\"auto\"", "runs up to the ceiling"),
            may("material", "key|null", ""),
        ]],
        "",
    ),
    table("backsplash.delete", &[&[must("id", "\"bs0\"", "")]], ""),
    table("arch.default", &[&[must("id", "\"cb0\"|\"o0\"|\"f0\"", "later ones take its settings")]], ""),
];
