//! MOVE, COPY, ROTATE, MIRROR and ERASE of posts and beams, which are arch data rather than
//! entities.

use cadcraft_doc::Handle;
use cadcraft_doc::arch::{MAX_BEAMS, MAX_POSTS, beam_handle, beam_id_of_handle, post_handle, post_id_of_handle};
use cadcraft_geom::Mat3;

use crate::cmd::bad;
use crate::{Result, Session};

/// The handles in `hs` naming a post or a beam of the drawing, each once. Refuses a copy that
/// would pass a cap.
pub(super) fn of(s: &Session, hs: &[Handle], copy: bool) -> Result<Vec<Handle>> {
    let model = &s.doc()?.arch;
    let mut seen = std::collections::HashSet::new();
    let found: Vec<Handle> = hs
        .iter()
        .copied()
        .filter(|h| {
            let post = post_id_of_handle(*h).is_some_and(|id| model.post(id).is_some());
            (post || beam_id_of_handle(*h).is_some_and(|id| model.beam(id).is_some())) && seen.insert(*h)
        })
        .collect();
    let posts = found.iter().filter(|h| post_id_of_handle(**h).is_some()).count();
    let over = |have: usize, more: usize, cap: usize| more > 0 && have.saturating_add(more) > cap;
    if copy && (over(model.posts.len(), posts, MAX_POSTS) || over(model.beams.len(), found.len() - posts, MAX_BEAMS)) {
        return Err(bad("copy", format!("at most {MAX_POSTS} posts and {MAX_BEAMS} beams are allowed")));
    }
    Ok(found)
}

/// Transform (or copy) the posts and beams `hs` by `m`; returns the handles edited or made.
pub(super) fn apply(s: &mut Session, hs: &[Handle], m: &Mat3, copy: bool) -> Result<Vec<Handle>> {
    let turn = m.rotation().to_degrees();
    let mirror = m.is_mirroring();
    let d = s.doc_mut()?;
    let mut out = Vec::with_capacity(hs.len());
    for h in hs {
        if let Some(mut p) = post_id_of_handle(*h).and_then(|id| d.arch.post(id).cloned()) {
            p.at = m.apply(p.at);
            p.rotation = if mirror { turn - p.rotation } else { p.rotation + turn }.rem_euclid(360.0);
            p.check().map_err(|e| bad("move", e))?;
            if copy {
                out.push(post_handle(d.arch.push_post(p)));
            } else if let Some(slot) = d.arch.posts.iter_mut().find(|x| x.id == p.id) {
                *slot = p;
                out.push(*h);
            }
        } else if let Some(mut b) = beam_id_of_handle(*h).and_then(|id| d.arch.beam(id).cloned()) {
            (b.start, b.end) = (m.apply(b.start), m.apply(b.end));
            if mirror {
                b.curve = b.curve.map(|c| c.mirrored());
            }
            b.check().map_err(|e| bad("move", e))?;
            if copy {
                out.push(beam_handle(d.arch.push_beam(b)));
            } else if let Some(slot) = d.arch.beams.iter_mut().find(|x| x.id == b.id) {
                *slot = b;
                out.push(*h);
            }
        }
    }
    d.touch_arch();
    Ok(out)
}

/// Delete the posts and beams among `hs`; returns how many went.
pub(super) fn erase(s: &mut Session, hs: &[Handle]) -> Result<usize> {
    let found = of(s, hs, false)?;
    if found.is_empty() {
        return Ok(0);
    }
    let d = s.doc_mut()?;
    d.arch.posts.retain(|p| !found.contains(&post_handle(p.id)));
    d.arch.beams.retain(|b| !found.contains(&beam_handle(b.id)));
    d.touch_arch();
    Ok(found.len())
}
