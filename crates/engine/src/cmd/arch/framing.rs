//! `post`, `beam`, their `.edit` and `.delete`, and the `posts` and `beams` rows of `arch.inspect`.

use super::paint::with_materials;
use cadcraft_doc::EntityKind;
use cadcraft_doc::arch::curve::OvalArc;
use cadcraft_doc::arch::{
    ArchId, ArchModel, ArchShape, BEAM_LAYER, Beam, MAX_BEAMS, MAX_POSTS, POST_LAYER, Post, PostShape, beam_handle, beam_label, handle_json,
    post_handle, post_label,
};
use cadcraft_geom::Vec2;
use serde_json::{Map, Value, json};

use super::timber;
use crate::cmd::{CommandSpec, bad};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{Result, Session};

/// The plan level new objects go on.
fn current_level(model: &ArchModel) -> u32 {
    model.plan_level.unwrap_or(0)
}

/// `level`: a level's name or index; the shown level when not given.
fn parse_level(cmd: &str, model: &ArchModel, p: &Value) -> Result<u32> {
    let raw = match p.get("level") {
        None | Some(Value::Null) => return Ok(current_level(model)),
        Some(v) => v,
    };
    let found = match raw {
        Value::Number(n) => n.as_u64().and_then(|i| u32::try_from(i).ok()).filter(|i| model.level(*i).is_some()),
        Value::String(s) => model
            .levels
            .iter()
            .find(|l| l.name.eq_ignore_ascii_case(s.trim()))
            .map(|l| l.index)
            .or_else(|| s.trim().parse::<u32>().ok().filter(|i| model.level(*i).is_some())),
        _ => None,
    };
    found.ok_or_else(|| bad(cmd, format!("unknown level {raw}")))
}

fn point(cmd: &str, p: &Value, key: &str) -> Result<Option<Vec2>> {
    let Some(v) = p.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let pair = v.as_array().filter(|a| a.len() == 2);
    let at = |i: usize| pair.and_then(|a| a.get(i)).and_then(Value::as_f64).filter(|n| n.is_finite());
    match (at(0), at(1)) {
        (Some(x), Some(y)) => Ok(Some(Vec2::new(x, y))),
        _ => Err(bad(cmd, format!("`{key}` must be [x, y] of finite numbers"))),
    }
}

pub(super) fn number(cmd: &str, p: &Value, key: &str) -> Result<Option<f64>> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_f64().filter(|n| n.is_finite()).map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be a finite number"))),
    }
}

/// The material key under `key`: `None` leaves it, null clears it.
pub(super) fn material_key(cmd: &str, p: &Value, key: &str) -> Result<Option<Option<String>>> {
    match p.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(v) => match v.as_str() {
            Some(s) if !s.trim().is_empty() && s.chars().count() <= 128 => Ok(Some(Some(s.to_string()))),
            _ => Err(bad(cmd, format!("`{key}` must be a non-empty key of at most 128 characters"))),
        },
    }
}

/// `pt3` or `bm3` (or a bare number) to an id.
fn parse_id(cmd: &str, p: &Value, prefix: &str) -> Result<ArchId> {
    let raw = match p.get("id") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => return Err(bad(cmd, format!("`id` (\"{prefix}0\") is required"))),
    };
    let t = raw.trim();
    let digits = t.get(..2).filter(|pre| pre.eq_ignore_ascii_case(prefix)).and_then(|_| t.get(2..)).unwrap_or(t);
    digits.parse::<u32>().map(ArchId).map_err(|_| bad(cmd, format!("unknown id `{raw}`")))
}

fn xy(p: Vec2) -> Value {
    json!([p.x, p.y])
}

fn post_row(p: &Post) -> Value {
    let mut row = json!({
        "id": post_label(p.id), "handle": handle_json(post_handle(p.id)), "level": p.level, "at": xy(p.at),
        "shape": p.shape, "size": p.size, "height": p.height, "rotation": p.rotation, "material": p.material, "layer": p.layer,
    });
    timber::post_fields(&mut row, &p.parts);
    row
}

fn beam_row(model: &ArchModel, b: &Beam) -> Value {
    let mut row = json!({
        "id": beam_label(b.id), "handle": handle_json(beam_handle(b.id)), "level": b.level, "from": xy(b.start), "to": xy(b.end),
        "curved": b.curve.is_some(), "width": b.width, "depth": b.depth, "length": b.length(), "bottom": model.beam_bottom(b),
        "restsOnPosts": b.bottom.is_none(), "material": b.material, "layer": b.layer,
    });
    timber::beam_fields(&mut row, &b.parts);
    row
}

/// `arch.inspect {"posts": true, "beams": true}`: one row per object, in model order.
pub(crate) fn inspect_framing(model: &ArchModel, p: &Value, out: &mut Map<String, Value>) {
    if p.get("posts").and_then(Value::as_bool) == Some(true) {
        out.insert("posts".to_string(), model.posts.iter().map(post_row).collect());
    }
    if p.get("beams").and_then(Value::as_bool) == Some(true) {
        out.insert("beams".to_string(), model.beams.iter().map(|b| beam_row(model, b)).collect());
    }
}

/// Fill `post` from the params both `post` and `post.edit` take.
fn post_params(cmd: &str, p: &Value, post: &mut Post) -> Result<()> {
    post.at = point(cmd, p, "at")?.unwrap_or(post.at);
    post.height = number(cmd, p, "height")?.unwrap_or(post.height);
    timber::post_parts(cmd, p, post)?;
    if let Some(v) = p.get("shape").filter(|v| !v.is_null()) {
        post.shape = match v.as_str() {
            Some("square") => PostShape::Square,
            Some("round") => PostShape::Round,
            _ => return Err(bad(cmd, "`shape` must be \"square\" or \"round\"")),
        };
    }
    post.size = number(cmd, p, "size")?.unwrap_or(post.size);
    post.rotation = number(cmd, p, "rotation")?.unwrap_or(post.rotation);
    if let Some(m) = material_key(cmd, p, "material")? {
        post.material = m;
    }
    post.check().map_err(|e| bad(cmd, e))
}

fn run_post(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "post";
    let model = &s.doc()?.arch;
    if model.posts.len() >= MAX_POSTS {
        return Err(bad(cmd, format!("at most {MAX_POSTS} posts are allowed")));
    }
    if point(cmd, p, "at")?.is_none() {
        return Err(bad(cmd, "`at` is required"));
    }
    let level = parse_level(cmd, model, p)?;
    let height = model.level(level).map_or(Post::default().height, |l| l.ceiling_height);
    let mut post = Post { level, height, ..Default::default() };
    post_params(cmd, p, &mut post)?;
    let doc = s.doc_mut()?;
    let id = doc.arch.push_post(post);
    doc.ensure_layer(POST_LAYER);
    doc.touch_arch();
    Ok(doc.arch.post(id).map_or(Value::Null, post_row))
}

fn run_post_edit(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "post.edit";
    let id = parse_id(cmd, p, "pt")?;
    let unknown = || bad(cmd, format!("unknown post `{}`", post_label(id)));
    let mut post = s.doc()?.arch.post(id).ok_or_else(unknown)?.clone();
    post_params(cmd, p, &mut post)?;
    let row = post_row(&post);
    let doc = s.doc_mut()?;
    *doc.arch.posts.iter_mut().find(|x| x.id == id).ok_or_else(unknown)? = post;
    doc.touch_arch();
    Ok(row)
}

fn run_post_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "post.delete";
    let id = parse_id(cmd, p, "pt")?;
    if s.doc()?.arch.post(id).is_none() {
        return Err(bad(cmd, format!("unknown post `{}`", post_label(id))));
    }
    let doc = s.doc_mut()?;
    doc.arch.posts.retain(|x| x.id != id);
    doc.touch_arch();
    Ok(json!({ "deleted": post_label(id) }))
}

/// Fill `beam` from the params both `beam` and `beam.edit` take.
fn beam_params(cmd: &str, p: &Value, beam: &mut Beam) -> Result<()> {
    beam.start = point(cmd, p, "from")?.unwrap_or(beam.start);
    beam.end = point(cmd, p, "to")?.unwrap_or(beam.end);
    beam.width = number(cmd, p, "width")?.unwrap_or(beam.width);
    // `through`: a third point of the arc; null straightens the beam.
    if p.get("through").is_some() {
        beam.curve = match point(cmd, p, "through")? {
            None => None,
            Some(mid) => {
                let arc = OvalArc::through(beam.start, mid, beam.end).and_then(|a| a.to_curve());
                Some(arc.ok_or_else(|| bad(cmd, "`from`, `through` and `to` must not be in a line"))?)
            }
        };
    }
    beam.depth = number(cmd, p, "depth")?.unwrap_or(beam.depth);
    // Null sets the beam back to resting on its posts.
    if p.get("bottom").is_some() {
        beam.bottom = number(cmd, p, "bottom")?;
    }
    if let Some(m) = material_key(cmd, p, "material")? {
        beam.material = m;
    }
    timber::beam_parts(cmd, p, beam)?;
    beam.check().map_err(|e| bad(cmd, e))
}

fn run_beam(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "beam";
    let model = &s.doc()?.arch;
    if model.beams.len() >= MAX_BEAMS {
        return Err(bad(cmd, format!("at most {MAX_BEAMS} beams are allowed")));
    }
    if point(cmd, p, "from")?.is_none() || point(cmd, p, "to")?.is_none() {
        return Err(bad(cmd, "`from` and `to` are required"));
    }
    let level = parse_level(cmd, model, p)?;
    let mut beam = Beam { level, ..Default::default() };
    beam_params(cmd, p, &mut beam)?;
    timber::check_fit(cmd, &s.doc()?.arch, &beam)?;
    let doc = s.doc_mut()?;
    let id = doc.arch.push_beam(beam);
    doc.ensure_layer(BEAM_LAYER);
    doc.touch_arch();
    Ok(doc.arch.beam(id).map_or(Value::Null, |b| beam_row(&doc.arch, b)))
}

fn run_beam_edit(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "beam.edit";
    let id = parse_id(cmd, p, "bm")?;
    let unknown = || bad(cmd, format!("unknown beam `{}`", beam_label(id)));
    let mut beam = s.doc()?.arch.beam(id).ok_or_else(unknown)?.clone();
    beam_params(cmd, p, &mut beam)?;
    timber::check_fit(cmd, &s.doc()?.arch, &beam)?;
    let doc = s.doc_mut()?;
    *doc.arch.beams.iter_mut().find(|x| x.id == id).ok_or_else(unknown)? = beam.clone();
    doc.touch_arch();
    Ok(beam_row(&doc.arch, &beam))
}

fn run_beam_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "beam.delete";
    let id = parse_id(cmd, p, "bm")?;
    if s.doc()?.arch.beam(id).is_none() {
        return Err(bad(cmd, format!("unknown beam `{}`", beam_label(id))));
    }
    let doc = s.doc_mut()?;
    doc.arch.beams.retain(|x| x.id != id);
    doc.touch_arch();
    Ok(json!({ "deleted": beam_label(id) }))
}

/// A click on a post's cross-section means its centre.
fn snap(model: &ArchModel, p: Vec2) -> Vec2 {
    let level = current_level(model);
    let near = model.posts.iter().filter(|x| x.level == level && x.covers(p));
    near.min_by(|a, b| a.at.dist(p).total_cmp(&b.at.dist(p))).map_or(p, |x| x.at)
}

pub(super) fn outline_preview(ring: &[Vec2]) -> Vec<EntityKind> {
    ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| EntityKind::Line(cadcraft_doc::Line { a: a.to3(0.0), b: b.to3(0.0) })).collect()
}

/// A refusal as a re-prompt message (no `invalid parameters for` lead).
fn retry(e: crate::EngineError) -> crate::EngineError {
    match e {
        crate::EngineError::BadParams { msg, .. } => crate::EngineError::Other(msg),
        other => other,
    }
}

/// A typed size: a finite number above zero.
fn typed(t: &str) -> Result<f64> {
    t.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0).ok_or_else(|| crate::EngineError::Other("Enter a number above zero.".into()))
}

/// The styles of the post tool, and what may hang under a beam, as its prompts spell them.
const STYLE_WORDS: [&str; 5] = ["Plain", "Craftsman", "Round", "Boxed", "PAired"];
const UNDER_WORDS: [&str; 9] = ["None", "Segment", "Round", "Ellipse", "Tudor", "STraight", "Curved", "Bracket", "COrbel"];

/// The word of `words` that `typed` names, by its capitals or in full.
fn chosen(words: &[&'static str], typed: &str) -> Result<&'static str> {
    let prompt = Prompt::new("", Accept::TEXT).kw(words);
    let found = prompt.match_keyword(typed).unwrap_or_else(|| typed.trim().to_string());
    let word = words.iter().find(|w| w.eq_ignore_ascii_case(&found)).copied();
    word.ok_or_else(|| crate::EngineError::Other(format!("Choose one of {}.", words.join(", "))))
}

/// The object `a` with the fields of the object `b`.
fn merged(mut a: Value, b: Value) -> Value {
    if let (Some(a), Value::Object(b)) = (a.as_object_mut(), b) {
        a.extend(b);
    }
    a
}

/// The `post` tool: every click places a post, Enter ends.
#[derive(Default)]
struct PostM {
    /// The ready-made post to place, by its name.
    style: Option<&'static str>,
    shape: PostShape,
    size: Option<f64>,
    height: Option<f64>,
    /// The keyword whose value is being typed.
    ask: Option<&'static str>,
}

impl PostM {
    fn post(&self, model: &ArchModel, at: Vec2) -> Post {
        let level = current_level(model);
        let d = Post::default();
        let height = self.height.unwrap_or_else(|| model.level(level).map_or(d.height, |l| l.ceiling_height));
        let mut post = Post { level, at, shape: self.shape, size: self.size.unwrap_or(d.size), height, ..d };
        if self.style.is_some() {
            // A style that does not fit is refused at the click; the preview then shows a plain post.
            let _ = post_params("post", &self.params(&post.clone()), &mut post);
        }
        post
    }

    /// The command that places `post`: a style brings its own shape and, unless one was typed, size.
    fn params(&self, post: &Post) -> Value {
        let base = json!({ "at": xy(post.at), "height": post.height, "level": post.level });
        let more = match self.style {
            Some(style) => json!({ "style": style, "size": self.size }),
            None => json!({ "size": post.size, "shape": post.shape }),
        };
        merged(base, more)
    }
}

impl Interactive for PostM {
    fn name(&self) -> &'static str {
        "post"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        match self.ask {
            Some("Size") => Prompt::new("Enter post size", Accept::NUMBER).default(self.size.unwrap_or(Post::default().size).to_string()),
            Some("sTyle") => Prompt::new("Enter an option", Accept::TEXT).kw(&STYLE_WORDS),
            Some(_) => Prompt::new("Enter post height", Accept::NUMBER),
            None => Prompt::new("Specify the centre of the post", Accept::POINT).kw(&["Size", "Height", "Square", "Round", "sTyle"]),
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let i = match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Text(t) if t.trim().is_empty() => Input::Enter,
            Input::Text(t) if self.ask.is_none() => self.prompt(s).match_keyword(&t).map_or(Input::Text(t), Input::Keyword),
            other => other,
        };
        match (self.ask, i) {
            (Some("sTyle"), Input::Text(t) | Input::Keyword(t)) => {
                self.style = Some(chosen(&STYLE_WORDS, &t)?).filter(|w| *w != "Plain");
                self.ask = None;
            }
            (Some(k), Input::Text(t)) => {
                let v = Some(typed(&t)?);
                if k == "Size" {
                    self.size = v
                } else {
                    self.height = v
                }
                self.ask = None;
            }
            (Some(_), Input::Enter) => self.ask = None,
            (None, Input::Keyword(k)) if k.eq_ignore_ascii_case("Size") => self.ask = Some("Size"),
            (None, Input::Keyword(k)) if k.eq_ignore_ascii_case("Height") => self.ask = Some("Height"),
            (None, Input::Keyword(k)) if k.eq_ignore_ascii_case("sTyle") => self.ask = Some("sTyle"),
            (None, Input::Keyword(k)) if k.eq_ignore_ascii_case("Square") => (self.shape, self.style) = (PostShape::Square, None),
            (None, Input::Keyword(k)) if k.eq_ignore_ascii_case("Round") => (self.shape, self.style) = (PostShape::Round, None),
            (None, Input::Point(p)) if p.is_finite() => {
                let post = self.post(&s.doc()?.arch, p);
                s.execute("post", &self.params(&post)).map_err(retry)?;
            }
            (None, Input::Enter) => return Ok(Step::Done),
            _ => {}
        }
        Ok(Step::Continue)
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        let Ok(doc) = s.doc() else { return Vec::new() };
        if !cursor.is_finite() {
            return Vec::new();
        }
        self.post(&doc.arch, cursor).plan_rings().iter().flat_map(|ring| outline_preview(ring)).collect()
    }
}

/// The `beam` tool: beams chain from click to click, a click on a post meaning its centre.
#[derive(Default)]
struct BeamM {
    from: Option<Vec2>,
    /// The next beam is an arc: its middle point is being asked for, or has been given.
    arc: bool,
    through: Option<Vec2>,
    width: Option<f64>,
    depth: Option<f64>,
    /// The arch or the braces under the next beams, by name.
    under: Option<&'static str>,
    ask: Option<&'static str>,
}

impl Interactive for BeamM {
    fn name(&self) -> &'static str {
        "beam"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        let d = Beam::default();
        match self.ask {
            Some("Under") => Prompt::new("Enter an option", Accept::TEXT).kw(&UNDER_WORDS),
            Some("Width") => Prompt::new("Enter beam width", Accept::NUMBER).default(self.width.unwrap_or(d.width).to_string()),
            Some(_) => Prompt::new("Enter beam depth", Accept::NUMBER).default(self.depth.unwrap_or(d.depth).to_string()),
            None => {
                let message = match (self.from, self.arc, self.through) {
                    (None, ..) => "Specify the start of the beam",
                    (Some(_), true, None) => "Specify a point on the arc",
                    _ => "Specify the next point of the beam",
                };
                Prompt::new(message, Accept::POINT).kw(&["Width", "Depth", "Arc", "Line", "Under"]).base_opt(self.from)
            }
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let i = match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Text(t) if t.trim().is_empty() => Input::Enter,
            Input::Text(t) if self.ask.is_none() => self.prompt(s).match_keyword(&t).map_or(Input::Text(t), Input::Keyword),
            other => other,
        };
        match (self.ask, i) {
            (Some("Under"), Input::Text(t) | Input::Keyword(t)) => {
                self.under = Some(chosen(&UNDER_WORDS, &t)?).filter(|w| *w != "None");
                self.ask = None;
            }
            (Some(k), Input::Text(t)) => {
                let v = Some(typed(&t)?);
                if k == "Width" {
                    self.width = v
                } else {
                    self.depth = v
                }
                self.ask = None;
            }
            (Some(_), Input::Enter) => self.ask = None,
            (None, Input::Keyword(k)) if k.eq_ignore_ascii_case("Width") => self.ask = Some("Width"),
            (None, Input::Keyword(k)) if k.eq_ignore_ascii_case("Depth") => self.ask = Some("Depth"),
            (None, Input::Keyword(k)) if k.eq_ignore_ascii_case("Under") => self.ask = Some("Under"),
            (None, Input::Keyword(k)) if k.eq_ignore_ascii_case("Arc") => self.arc = true,
            (None, Input::Keyword(k)) if k.eq_ignore_ascii_case("Line") => (self.arc, self.through) = (false, None),
            (None, Input::Point(p)) if p.is_finite() && self.from.is_some() && self.arc && self.through.is_none() => {
                self.through = Some(p);
            }
            (None, Input::Point(p)) if p.is_finite() => {
                let p = snap(&s.doc()?.arch, p);
                if let Some(from) = self.from {
                    let d = Beam::default();
                    let level = current_level(&s.doc()?.arch);
                    let mut params = json!({ "from": xy(from), "to": xy(p), "width": self.width.unwrap_or(d.width),
                        "depth": self.depth.unwrap_or(d.depth), "level": level });
                    if let (Some(mid), Some(map)) = (self.through, params.as_object_mut()) {
                        map.insert("through".to_string(), xy(mid));
                    }
                    if let Some(word) = self.under {
                        let key = if ArchShape::parse(word).is_some() { "arch" } else { "brace" };
                        params = merged(params, json!({ key: word }));
                    }
                    s.execute("beam", &params).map_err(retry)?;
                }
                self.from = Some(p);
                self.through = None;
            }
            (None, Input::Enter) => return Ok(Step::Done),
            _ => {}
        }
        Ok(Step::Continue)
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        let (Some(start), Ok(doc)) = (self.from, s.doc()) else { return Vec::new() };
        if !cursor.is_finite() {
            return Vec::new();
        }
        let width = self.width.unwrap_or(Beam::default().width);
        let end = snap(&doc.arch, cursor);
        let curve = self.through.and_then(|mid| OvalArc::through(start, mid, end)).and_then(|a| a.to_curve());
        outline_preview(&Beam { start, end, curve, width, ..Default::default() }.outline())
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("post", "Post", |s, p| with_materials("post", s, p, run_post))
            .menu(&["Architecture", "Walls", "Posts and Beams", "Post"])
            .params(concat!("{at: [x,y], shape?: square | round, size?: m, height?: m, rotation?: degrees, material?: key, level?: name | index, ", timber::post_parts_doc!(), "}"))
            .interactive(|_| Ok(Box::new(PostM::default()))),
        CommandSpec::new("post.edit", "Edit Post", |s, p| with_materials("post.edit", s, p, run_post_edit))
            .menu(&["Architecture", "Walls", "Posts and Beams", "Edit Post"])
            .params(concat!("{id: \"pt0\", at?: [x,y], shape?: square | round, size?: m, height?: m, rotation?: degrees, material?: key | null, ", timber::post_parts_doc!(), "}")),
        CommandSpec::new("post.delete", "Delete Post", run_post_delete)
            .menu(&["Architecture", "Walls", "Posts and Beams", "Delete Post"])
            .params("{id: \"pt0\"}"),
        CommandSpec::new("beam", "Beam", |s, p| with_materials("beam", s, p, run_beam))
            .menu(&["Architecture", "Walls", "Posts and Beams", "Beam"])
            .params(concat!("{from: [x,y], to: [x,y], through?: [x,y] (an arc), width?: m, depth?: m, bottom?: m (default: on the posts), material?: key, level?: name | index, ", timber::beam_parts_doc!(), "}"))
            .interactive(|_| Ok(Box::new(BeamM::default()))),
        CommandSpec::new("beam.edit", "Edit Beam", |s, p| with_materials("beam.edit", s, p, run_beam_edit))
            .menu(&["Architecture", "Walls", "Posts and Beams", "Edit Beam"])
            .params(concat!("{id: \"bm0\", from?: [x,y], to?: [x,y], through?: [x,y] | null, width?: m, depth?: m, bottom?: m | null, material?: key | null, ", timber::beam_parts_doc!(), "}")),
        CommandSpec::new("beam.delete", "Delete Beam", run_beam_delete)
            .menu(&["Architecture", "Walls", "Posts and Beams", "Delete Beam"])
            .params("{id: \"bm0\"}"),
    ]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn inspect(s: &mut Session) -> Value {
        s.execute("arch.inspect", &json!({ "posts": true, "beams": true })).unwrap()
    }

    #[test]
    fn the_tools_place_posts_and_chain_beams_between_their_centres() {
        let mut s = Session::new();
        s.start("post").unwrap();
        for x in [0.0, 3.0, 6.0] {
            s.input(Input::Point(Vec2::new(x, 0.0))).unwrap();
        }
        s.input(Input::Enter).unwrap();
        s.start("beam").unwrap();
        // Clicks a little off each post.
        for x in [0.05, 3.04, 5.95] {
            s.input(Input::Point(Vec2::new(x, 0.03))).unwrap();
        }
        s.input(Input::Enter).unwrap();
        let v = inspect(&mut s);
        assert_eq!(v["posts"].as_array().unwrap().len(), 3);
        assert_eq!(v["beams"][0]["to"], json!([3.0, 0.0]));
        assert_eq!(v["beams"][1]["from"], json!([3.0, 0.0]));
        assert_eq!(v["beams"][1]["to"], json!([6.0, 0.0]));
        assert_eq!(v["beams"][0]["bottom"], v["posts"][0]["height"]);
        assert!(s.doc().unwrap().arch.walls.is_empty() && s.doc().unwrap().arch.rooms.is_empty());
    }

    #[test]
    fn the_tools_place_round_posts_and_arc_beams() {
        let mut s = Session::new();
        s.start("post").unwrap();
        s.input(Input::Text("Round".into())).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        s.start("beam").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Text("Arc".into())).unwrap();
        s.input(Input::Point(Vec2::new(1.0, 1.0))).unwrap();
        s.input(Input::Point(Vec2::new(2.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        let v = inspect(&mut s);
        assert_eq!(v["posts"][0]["shape"], "round");
        assert_eq!(v["beams"][0]["curved"], true);
        // Mirroring keeps the arc on the mirrored side.
        let h = beam_handle(ArchId(0)).hex();
        s.execute("mirror", &json!({ "handles": [h], "p1": [0.0, 0.0], "p2": [1.0, 0.0], "erase": true })).unwrap();
        let ring = s.doc().unwrap().arch.beams[0].outline();
        assert!(ring.iter().all(|p| p.y < 0.2) && ring.iter().any(|p| p.y < -0.9), "{ring:?}");
        s.execute("beam.edit", &json!({ "id": "bm0", "through": null })).unwrap();
        assert_eq!(inspect(&mut s)["beams"][0]["curved"], false);
    }

    #[test]
    fn edit_delete_and_undo() {
        let mut s = Session::new();
        s.execute("post", &json!({ "at": [0.0, 0.0], "height": 2.0 })).unwrap();
        s.execute("beam", &json!({ "from": [0.0, 0.0], "to": [2.0, 0.0] })).unwrap();
        s.execute("post.edit", &json!({ "id": "pt0", "height": 2.3 })).unwrap();
        assert_eq!(inspect(&mut s)["beams"][0]["bottom"], 2.3);
        s.execute("beam.edit", &json!({ "id": "bm0", "bottom": 1.0 })).unwrap();
        assert_eq!(inspect(&mut s)["beams"][0]["bottom"], 1.0);
        s.execute("beam.edit", &json!({ "id": "bm0", "bottom": null })).unwrap();
        assert_eq!(inspect(&mut s)["beams"][0]["bottom"], 2.3);
        s.execute("beam.delete", &json!({ "id": "bm0" })).unwrap();
        assert!(s.doc().unwrap().arch.beams.is_empty());
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().arch.beams.len(), 1);
        for bad in [json!({}), json!({ "at": [0.0, 1e300] }), json!({ "at": [0, 0], "size": -1 })] {
            assert!(s.execute("post", &bad).is_err(), "{bad}");
        }
        assert!(s.execute("beam", &json!({ "from": [1, 1], "to": [1, 1] })).is_err());
    }

    #[test]
    fn move_copy_rotate_and_erase_take_posts_and_beams() {
        let mut s = Session::new();
        s.execute("post", &json!({ "at": [1.0, 0.0] })).unwrap();
        s.execute("beam", &json!({ "from": [1.0, 0.0], "to": [3.0, 0.0] })).unwrap();
        let hs = json!([post_handle(ArchId(0)).hex(), beam_handle(ArchId(0)).hex()]);
        s.execute("move", &json!({ "handles": hs, "delta": [0.0, 2.0] })).unwrap();
        let arch = |s: &Session| s.doc().unwrap().arch.clone();
        assert_eq!((arch(&s).posts[0].at, arch(&s).beams[0].end), (Vec2::new(1.0, 2.0), Vec2::new(3.0, 2.0)));
        s.execute("copy", &json!({ "handles": hs, "delta": [0.0, 1.0] })).unwrap();
        assert_eq!((arch(&s).posts.len(), arch(&s).beams.len()), (2, 2));
        s.execute("rotate", &json!({ "handles": hs, "base": [0.0, 0.0], "angle": 90.0 })).unwrap();
        assert!(arch(&s).posts[0].at.near(Vec2::new(-2.0, 1.0), 1e-9) && (arch(&s).posts[0].rotation - 90.0).abs() < 1e-9);
        assert!(s.execute("scale", &json!({ "handles": hs, "base": [0.0, 0.0], "factor": 2.0 })).is_err());
        assert_eq!(s.execute("erase", &json!({ "handles": hs })).unwrap()["erased"], 2);
        assert_eq!((arch(&s).posts.len(), arch(&s).beams.len()), (1, 1));
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(arch(&s).posts.len(), 2);
    }
}
