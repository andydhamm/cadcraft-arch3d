//! The frame of a dormer's roof: its rafters laid out on its own slopes, as a roof's
//! are, at the spacing of the main roof, with a ridge or hips where its slopes
//! meet and the ends of its rafters cut where they run into the main roof.
//!
//! A dormer's roof is straight on a straight or bent main roof, and on a flat
//! deck, so its facets are slopes of their own. A curved dormer roof, and a
//! dormer on a curved main roof, have no frame: the note says so, and the
//! dormer's walls have no frame either way.

use cadcraft_doc::arch::{ArchId, DormerKind, Roof};

use super::Lay;
use super::lines::Beam;
use super::slope::{Fold, Slope};
use super::{SHEATHING, asked};
use crate::dormer::Built;
use crate::frame::Timber;
use crate::frame::member::{Host, Laid, Member, RoofNote};

/// A dormer as its frame is laid out from: what the dormer works out to, and
/// the roof it stands in (for the spacing and size of its rafters).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DormerIn {
    pub built: Built,
    pub roof: Roof,
}

/// What the frame of one dormer works out to.
pub(crate) struct DormerMade {
    pub members: Vec<Member>,
    pub notes: Vec<RoofNote>,
}

fn say(id: ArchId, text: String) -> DormerMade {
    DormerMade { members: Vec::new(), notes: vec![RoofNote::new(Host::new(crate::frame::Framed::Dormer, id), text)] }
}

/// Whether the dormer's roof gets a frame: a straight roof of its own on a
/// main roof that is not smooth.
fn framed(i: &DormerIn) -> Option<&'static str> {
    if matches!(i.built.kind, DormerKind::Arched | DormerKind::Eyebrow) {
        return Some("its roof is curved and is not framed, and its walls are not framed");
    }
    let smooth = i.roof.planes.get(i.built.plane).is_some_and(|p| p.profile.as_ref().is_some_and(|q| q.smooth));
    smooth.then_some("its roof is not framed on a curved roof, and its walls are not framed")
}

/// The frame of the dormer `i`.
pub(crate) fn lay(id: ArchId, i: &DormerIn, timber: &Timber) -> DormerMade {
    if let Some(why) = framed(i) {
        return say(id, why.to_string());
    }
    let (size, spacing) = asked(&i.roof, i.built.plane, timber);
    let mut slopes: Vec<Slope> = Vec::new();
    for (k, p) in i.built.planes().iter().enumerate() {
        let Some(fits) = size.fitting(timber.standard, p.thickness - SHEATHING) else {
            return say(id, format!("its roof is too thin for rafters: {:.3} m thick", p.thickness));
        };
        if let Some(slope) = Slope::new(k, p, fits, spacing) {
            slopes.push(slope);
        }
    }
    slopes = super::slope::joined(slopes);
    slopes.retain(|s| !s.is_sliver());
    if slopes.is_empty() {
        return say(id, "its roof has no slope to frame".to_string());
    }
    let (mut lines, _) = super::slope::meet(&mut slopes, &[]);
    lines = super::lines::merged(&mut slopes, lines);
    let on = super::lines::carried_on(&mut slopes, &mut lines);
    for s in &mut slopes {
        let half = s.size.width / 2.0;
        for side in s.sides.iter_mut().flatten().filter(|side| matches!(side.what, super::slope::What::Line(_)) && side.inset == 0.0) {
            side.inset = half;
        }
    }
    let ridge = i.roof.framing.as_deref().filter(|f| f.check().is_ok()).and_then(|f| f.ridge.as_ref()).or(timber.layout.ridge.as_ref());
    let beams: Vec<Beam> = lines
        .iter()
        .enumerate()
        .filter_map(|(k, l)| super::lines::beam(&slopes, (k, l), on.contains(&k), (ridge, timber.standard), (&[], &[])))
        .collect();
    let beams = super::lines::cut(&slopes, beams);
    let mut lay = Lay { out: Laid::new(crate::frame::Framed::Dormer, id), rests: Vec::new(), ceilings: &[], timber, rakes: Vec::new(), peaks: false };
    for b in &beams {
        lay.beam(b, &slopes);
    }
    let starts = super::starts(&slopes, &beams, &[], (false, &[], timber.standard));
    let hips: Vec<&Beam> = beams.iter().filter(|b| b.fold == Fold::Hip).collect();
    for (s, start) in slopes.iter().zip(starts) {
        super::rafters::lay(&mut lay, s, (&[][..], &hips[..]), start, false);
    }
    let members = lay.out.done();
    if members.is_empty() {
        return say(id, "its roof has no slope to frame".to_string());
    }
    DormerMade { members, notes: vec![RoofNote::new(Host::new(crate::frame::Framed::Dormer, id), "its walls are not framed".to_string())] }
}
