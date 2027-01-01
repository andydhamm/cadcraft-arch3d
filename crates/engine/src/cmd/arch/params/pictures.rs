//! Parameters of the commands for cameras, the look and renders.

use super::{Param, ParamTable, may, must, table};

const EXPOSURE: &[Param] = &[must("ev100", "-10..24", "")];

const SUN: &[Param] = &[
    may("on", "bool", ""),
    may("intensity", "0..200000", "lx"),
    may("shadows", "bool", ""),
    may("disc", "0..10", "degrees"),
    may("angle", "name|null", "a saved sun angle"),
];

/// Where the sun is, for one picture.
const SUN_PLACE: &[Param] = &[
    may("date", "YYYY-MM-DD", "with time"),
    may("time", "HH:MM|solar-noon", ""),
    may("azimuth", "degrees", "clockwise from true north, with elevation"),
    may("elevation", "degrees", "above the horizon"),
];

/// The sun and the focus of a stored look.
const KEPT: &[Param] = &[may("sun", "false|\"default\"", "").of(&[SUN]), may("focus", "null|m", "")];

pub(super) const SUN_ONCE: &[Param] = &[may("sun", "false|\"default\"", "").of(&[SUN, SUN_PLACE])];

const FOCUS_PICK: &[Param] = &[may("focus", "null|m", "").of(&[&[must("pick", "[x,y]", "the pixel to focus on")]])];

pub(super) const SKY: &[Param] = &[
    may("on", "bool", ""),
    may("turbidity", "1.7..10", "haze"),
    may("stars", "bool", ""),
    may("pictureSun", "bool", "the sun of the backdrop's picture"),
    may("moon", "", "").of(&[&[
        may("lux", "0..10", ""),
        may("azimuth", "degrees", "clockwise from true north"),
        may("elevation", "-90..90", "degrees"),
    ]]),
];

/// How large and how fine a camera's picture is; `render` takes them from the camera when it names none itself.
const PICTURE: &[Param] = &[
    may("size", "null|[w,h]", "size of its picture"),
    may("spp", "null|1..65536", "samples per pixel of its picture"),
    may("bounces", "null|0..32", "light bounces of its picture"),
    may("denoise", "null|bool|filter|learned", ""),
];

const CLIP: &[Param] = &[must("min", "[x,y,z]", ""), must("max", "[x,y,z]", "")];

const FILM: &[Param] = &[
    may("bloom", "0..1", ""),
    may("bloomThreshold", ">0", "where the glow starts"),
    may("vignette", "0..1", ""),
    may("whiteBalance", "null|1500..15000", "K"),
    may("contrast", "0.5..2", ""),
    may("saturation", "0..2", ""),
    may("lift", "-0.5..0.5", "of the shadows"),
];

pub(super) const LOOK: &[Param] = &[
    may("technique", "standard|path|clay|technical|photoreal", "way of drawing"),
    may("exposure", "\"auto\"", "").of(&[EXPOSURE]),
    may("toneMap", "aces|hable|none", "tone curve"),
    may("sky", "bool", "").of(&[SKY]),
    may("lightSet", "name|null", "which lights are on"),
    may("cutaway", "bool", "hide walls in front"),
    may("clip", "null", "box outside which nothing is drawn").of(&[CLIP]),
    may("nearClip", "null|m", "nothing nearer than this is drawn"),
    may("projection", "rectilinear|panini", "lens projection"),
    may("compression", "0..1", "strength of the panini projection"),
    may("shift", "-1..1", "vertical lens shift"),
    may("aperture", "null|0.5..64", "lens opening"),
    may("film", "null|\"photoreal\"", "").of(&[FILM]),
    may("windowStops", "0..10", "how much darker a camera in a room sees the open air; path tracer"),
    may("bounceLight", "bool", "the shaded picture shows the light bounced in a room"),
];

pub(super) const VIEWPOINT: &[Param] = &[
    may("target", "[x,y,z]", "point the camera looks at"),
    may("azimuth", "degrees", "clockwise from +y"),
    may("elevation", "degrees above the horizon", "direction to the eye"),
    may("distance", "m", ""),
    may("eye", "[x,y,z]|[x,y]", "where the camera stands"),
    may("eyeHeight", "m", "height of the eye"),
    may("fov", "degrees", "vertical field of view"),
];

/// A camera given as an object.
pub(super) const CAMERA: &[Param] = &[may("kind", "orbit|full", "")];

pub(super) const TABLES: &[ParamTable] = &[
    table("view3d", &[], ""),
    table(
        "camera",
        &[
            &[
                must("name", "text", "name of the camera to make"),
                may("kind", "orbit|full|overview", ""),
                may("level", "name|index", "overview: the level shown"),
                may("lowerLevels", "bool", "also show the levels below"),
            ],
            LOOK,
            FOCUS_PICK,
            &[may("sun", "false|\"default\"", "").of(&[SUN])],
            VIEWPOINT,
            PICTURE,
        ],
        "`render` with this camera uses its `size`, `spp`, `bounces` and `denoise`",
    ),
    table("camera.use", &[&[must("name", "camera", "the one to make active")]], ""),
    table("camera.delete", &[&[must("name", "camera", "")]], ""),
    table("camera.list", &[], ""),
    table("camera.reset", &[&[may("name", "camera", "default: the active one")]], ""),
    table(
        "camera.orbit",
        &[&[
            may("name", "camera", "default: the active one"),
            may("azimuthBy", "degrees", "to turn by"),
            may("elevationBy", "degrees", "to turn by, within ±89"),
            may("distanceFactor", "factor > 0", "distance times this"),
        ]],
        "",
    ),
    table(
        "camera.edit",
        &[
            &[
                may("name", "camera", "default: the active one"),
                may("rename", "text", "new name"),
                may("level", "name|index", ""),
                may("lowerLevels", "bool", "also show the levels below"),
            ],
            LOOK,
            KEPT,
            VIEWPOINT,
            PICTURE,
        ],
        "null takes a picture setting away",
    ),
    table(
        "walkthrough",
        &[&[
            must("eye", "[x,y,z]|[x,y]", "where the camera stands"),
            must("yaw", "degrees", "clockwise from +y"),
            may("forward", "steps", "steps forward"),
            may("strafe", "steps", "steps to the right"),
            may("turn", "degrees", ""),
            may("step", "m", "length of a step"),
        ]],
        "",
    ),
    table("look", &[LOOK, KEPT], ""),
    table(
        "render",
        &[
            &[
                may("path", "path", "file to write"),
                may("size", "[w,h]", "size of the picture"),
                may("camera", "name", "").of(&[CAMERA, VIEWPOINT]),
                may("final", "bool|\"raster\"|\"path\"", "final quality"),
                may("style", "shaded|shaded-edges|hidden-line|glass-house|clay|technical|line-drawing|vector|watercolor|duotone", ""),
                may("inks", "[dark, paper]", "two #rrggbb, style duotone"),
                may("ground", "bool", "with ground"),
                may("stage", "\"asBuilt\"|\"after\"", "the house as built, or as it will be"),
                may("budget", "whole number", "tile budget"),
                may("samplePoints", "[[x,y,z], ...]", "points whose light is reported"),
                may("spp", "1..65536", "samples per pixel"),
                may("bounces", "0..32", "light bounces"),
                may("seed", "0..4294967295", "random seed"),
                may("denoise", "bool|filter|learned", ""),
                may("rt", "bool", "use the graphics card's ray tracing"),
                may("snapshots", "[n, ...]", "up to 8, ascending, each 1..spp"),
                may("furnace", "", "white furnace test")
                    .of(&[&[must("albedo", "0..1", "reflectance used for every surface"), must("emission", "0..1000", "light of the furnace")]]),
                may("albedo", "0..1", "every surface plain, with this reflectance"),
                may("rung", "0..7", "step of the realism ladder"),
                may("edges", "bool", "rounded edges").of(&[&[must("radius", "0..0.05", "m")]]),
                may("materials", "basic|full", "material detail"),
                may("variation", "bool", "color variation"),
                may("clamp", "null|(0,1e6]", "cap on bright samples"),
                may("adaptive", "bool", "stop where the picture is clean"),
                may("noiseTarget", "0.001..1", "noise at which it stops"),
                may("timeBudget", "1..86400 s", "time at which it stops"),
                may("denoiseModel", "base|small", "size of the learned denoiser"),
                may("roughnessGuide", "bool", "denoiser sees the roughness"),
                may("pfm", "path", "linear picture file"),
                may("pfmStage", "radiance|film", "what the linear picture holds"),
                may("calibrate", "", "test objects instead of the house").of(&[&[
                    may("objects", "", "test objects").each(&[&[
                        may("shape", "sphere|box", ""),
                        may("at", "[x,y,z]", "place"),
                        may("size", "m|[x,y,z]", ""),
                        may("segments", "n", "segments of the sphere"),
                        may("material", "", "").of(&[&[
                            may("color", "[r,g,b]", ""),
                            may("metalness", "0..1", ""),
                            may("roughness", "0..1", ""),
                            may("emission", "factor", "own light"),
                            may("clearcoat", "0..1", ""),
                            may("clearcoatRoughness", "0..1", "roughness of the coat"),
                            may("anisotropy", "0..1", "stretch of the highlight"),
                            may("anisotropyRotation", "degrees", "turn of the stretch"),
                            may("sheen", "0..1", ""),
                            may("sheenRoughness", "0..1", "roughness of the sheen"),
                            may("transmission", "0..1", "light let through"),
                            may("thin", "bool", "a thin sheet"),
                            may("ior", "number", "index of refraction"),
                            may("thickness", "m", ""),
                            may("edgeRadius", "m", "rounded edges"),
                            may("variation", "bool", "color variation")
                                .of(&[&[may("scale", "m", "size of the spots"), may("amount", "0..1", "strength")]]),
                        ]]),
                    ]]),
                    may("lights", "", "test lights").each(&[&[
                        may("at", "[x,y,z]", "place"),
                        may("candela", "cd", "light strength"),
                        may("kelvin", "K", "color temperature"),
                    ]]),
                ]]),
            ],
            &[may("exposureFactor", "factor > 0", "brighter or darker, on top of the fixed exposure")],
            LOOK,
            SUN_ONCE,
            FOCUS_PICK,
        ],
        "",
    ),
    table(
        "render.ladder",
        &[&[
            must("camera", "name", ""),
            must("path", "folder", "where the eight pictures go"),
            may("size", "[w,h]", "size of the picture"),
            may("spp", "n", "samples per pixel"),
            may("seed", "whole number", "random seed"),
            may("noiseTarget", "0.001..1", "noise at which it stops"),
            may("timeBudget", "s", "time at which it stops"),
        ]],
        "",
    ),
    table(
        "pick3d",
        &[
            &[
                must("camera", "name", "").of(&[CAMERA, VIEWPOINT]),
                must("size", "[w,h]", "size of the picture"),
                must("pixel", "[x,y]", "pixel under the pointer"),
            ],
            LOOK,
            SUN_ONCE,
            FOCUS_PICK,
        ],
        "",
    ),
    table(
        "build3d",
        &[&[
            may("probe", "[[x,y,z], ...]", "points: which part is there?"),
            may("ceiling", "[[x,y], ...]", "points: how high is the ceiling there?"),
            may("level", "name|index", ""),
            may("incremental", "bool", "rebuild only what changed"),
            may("digest", "bool", "reply with a checksum"),
            may("stage", "\"asBuilt\"|\"after\"", "the house as built, or as it will be"),
        ]],
        "",
    ),
    table("denoiser.info", &[], ""),
    table(
        "backdrop",
        &[&[
            may("kind", "color|gradient|image|hdri|sky|none", ""),
            may("color", "#rrggbb", ""),
            may("topColor", "#rrggbb", "upper color"),
            may("bottomColor", "#rrggbb", "lower color"),
            may("item", "item", ""),
            may("path", "path", "an .hdr picture"),
            may("projection", "flat|equirect", "how the picture is laid round the house"),
            may("intensity", "0..100", "a factor"),
            may("skyLuminance", "cd/m²", "of the middle of an hdri sky"),
            may("rotation", "degrees", ""),
            may("horizon", "-45..45", "degrees to move the horizon"),
        ]],
        "",
    ),
];
