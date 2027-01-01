//! Parameters of the commands for lights, light sets, illuminance and the sun.

use super::pictures::{CAMERA, SKY, SUN_ONCE, VIEWPOINT};
use super::{Param, ParamTable, may, must, table};

const LAMP: &[Param] = &[
    may("at", "[x,y]", ""),
    may("closed", "bool", "the last point joins the first"),
    may("facing", "\"down\"|\"out\"", "way a strip shines"),
    may("height", "m above the level's floor", "mounting height"),
    may("rotation", "degrees", ""),
    may("tilt", "degrees", ""),
    may("lumens", "lm", "light output"),
    may("kelvin", "K", "color temperature"),
    may("cone", "degrees", "beam angle"),
    may("falloff", "degrees", "angle over which the beam fades"),
    may("kind", "\"point\"|\"spot\"|\"area\"", ""),
    may("width", "m", ""),
    may("length", "m", ""),
    may("ies", "\"file.ies\"|null", "light distribution file"),
    may("on", "bool", ""),
    may("points", "[[x,y], ...]", "line of an LED strip"),
    may("lumensPerMeter", "lm/m", "light output of a strip"),
];

pub(super) const TABLES: &[ParamTable] = &[
    table(
        "lightfixture",
        &[
            &[
                may("type", "catalog name", "see lightfixture.types"),
                may("room", "\"r0\"", "a grid of lights in this room, or a strip round it"),
                may("rows", "n", ""),
                may("cols", "n", ""),
                may("under", "[\"cb0\", ...]", "a strip under these wall cabinets, side by side"),
                may("tray", "\"tr0\"", "a strip round this tray"),
                may("inset", "m", "of a strip round a room or a tray"),
                may("level", "name|index", ""),
            ],
            LAMP,
        ],
        "",
    ),
    table("lightfixture.edit", &[&[must("id", "\"lf0\"", "")], LAMP], ""),
    table("lightfixture.delete", &[&[must("id", "label", "")]], ""),
    table("lightfixture.types", &[], ""),
    table(
        "lightset",
        &[&[
            must("name", "text", ""),
            must("lights", "", "state of each light").by_label(&[&[may("on", "bool", ""), may("brightness", "0..1", "dimmed to")]]),
        ]],
        "",
    ),
    table("lightset.delete", &[&[must("name", "text", "")]], ""),
    table("lightset.list", &[], ""),
    table(
        "illuminance",
        &[
            &[
                must("at", "[x,y,z]", "place"),
                may("normal", "[x,y,z]", "the way the surface faces, default up"),
                may("method", "\"direct\"|\"path\"|\"probes\"", "way of computing"),
                may("bounces", "0..32", "light bounces"),
                may("seed", "0..4294967295", "random seed"),
                may("threads", "0..8", "threads for method probes (0 = as many as the machine has, up to 8)"),
                may("sky", "bool", "").of(&[SKY]),
                may("spp", "n", "samples per pixel"),
                may("denoise", "bool", "smooth the noise out"),
                may("rt", "bool", "trace on the graphics card's ray tracing cores"),
                may("lightSet", "name|null", "which lights are on"),
            ],
            SUN_ONCE,
        ],
        "",
    ),
    table("sun", &[&[may("latitude", "degrees", ""), must("date", "YYYY-MM-DD", ""), must("time", "HH:MM|solar-noon", "")]], ""),
    table(
        "sunangle",
        &[&[
            must("name", "text", ""),
            may("date", "YYYY-MM-DD", ""),
            may("time", "HH:MM|solar-noon", ""),
            may("azimuth", "degrees", "clockwise from true north"),
            may("elevation", "degrees", "above the horizon"),
            may("replace", "bool", "replace the one with this name"),
        ]],
        "",
    ),
    table("sunangle.delete", &[&[must("name", "text", "")]], ""),
    table("sunangle.list", &[], ""),
    table(
        "sunstudy",
        &[
            &[
                must("date", "YYYY-MM-DD", ""),
                may("from", "\"08:00\"", "first time"),
                may("to", "\"18:00\"", "last time"),
                may("step", "\"1h\"", "time between pictures"),
                must("path", "\"dir/prefix\"", "where the pictures go"),
                may("size", "[w,h]", "size of the picture"),
                may("camera", "name", "").of(&[CAMERA, VIEWPOINT]),
                may("final", "bool", "final quality"),
                may("ground", "bool", "with ground"),
                may("kind", "orbit|full", ""),
            ],
            VIEWPOINT,
        ],
        "",
    ),
];
