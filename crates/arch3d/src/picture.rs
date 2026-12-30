//! Places in a picture (phase 45): where a point or an object of the model lies in the image a camera takes, and what is
//! at a place of it. Places run from 0 to 1, from the lower left corner.

use cadcraft_doc::ArchId;
use cadcraft_doc::arch::Corner;
use cadcraft_geom::Vec3;

use crate::Scene3d;
use crate::camera::Camera;
use crate::incremental::{ObjectKind, object_kind_of};
use crate::lens::{LensView, project_point_lens, ray_at_lens};

/// How far along its ray a place is taken to be when nothing is hit there.
const FAR: f64 = 1000.0;

/// An image: its camera, lens and proportions.
#[derive(Clone, Debug)]
pub struct Picture {
    /// The camera.
    pub camera: Camera,
    /// The lens.
    pub lens: LensView,
    /// Width and height; only their ratio counts.
    pub pixels: [u32; 2],
}

impl Picture {
    /// An image of `pixels` by the camera through the lens.
    pub fn new(camera: Camera, lens: LensView, pixels: [u32; 2]) -> Picture {
        Picture { camera, lens, pixels }
    }

    /// The proportions in a size that keeps places fine enough for single precision.
    fn size(&self) -> (u32, u32) {
        (self.pixels[0].max(1), self.pixels[1].max(1))
    }

    /// Where the point `p` is; beyond 0 to 1 when it is beside the image, `None` behind the camera.
    pub fn place(&self, p: Vec3) -> Option<[f64; 2]> {
        let (w, h) = self.size();
        let px = project_point_lens(&self.camera, &self.lens, (w, h), [p.x, p.y, p.z])?;
        Some([f64::from(px[0]) / f64::from(w), 1.0 - f64::from(px[1]) / f64::from(h)])
    }

    /// The ray from the camera through a place.
    pub fn ray(&self, at: [f64; 2]) -> Option<(Vec3, Vec3)> {
        let (w, h) = self.size();
        ray_at_lens(&self.camera, &self.lens, (w, h), [(at[0] * f64::from(w)) as f32, ((1.0 - at[1]) * f64::from(h)) as f32])
    }

    /// A corner of the part of an object that is in the image, `None` when nothing of it is.
    pub fn corner(&self, scene: &Scene3d, kind: ObjectKind, id: ArchId, corner: Corner) -> Option<[f64; 2]> {
        let mut b: Option<[f64; 4]> = None;
        for m in scene.meshes.iter().filter(|m| m.object == id && object_kind_of(m) == kind) {
            for p in m.positions.iter() {
                let Some([u, v]) = self.place(Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]))) else { continue };
                b = Some(b.map_or([u, v, u, v], |r| [r[0].min(u), r[1].min(v), r[2].max(u), r[3].max(v)]));
            }
        }
        let [u0, v0, u1, v1] = b?;
        if u1 <= 0.0 || v1 <= 0.0 || u0 >= 1.0 || v0 >= 1.0 {
            return None;
        }
        let [u0, v0, u1, v1] = [u0, v0, u1, v1].map(|x| x.clamp(0.0, 1.0));
        Some(match corner {
            Corner::TopLeft => [u0, v1],
            Corner::TopRight => [u1, v1],
            Corner::BottomLeft => [u0, v0],
            Corner::BottomRight => [u1, v0],
            Corner::Center => [(u0 + u1) / 2.0, (v0 + v1) / 2.0],
        })
    }

    /// The place in `other` of what is at `at` in this image. `hit` finds the distance of what the ray meets; `None`
    /// there, or two images from the same eye, go by the direction alone.
    pub fn same_subject(&self, at: [f64; 2], other: &Picture, hit: impl FnOnce(Vec3, Vec3) -> Option<f64>) -> Option<[f64; 2]> {
        let (origin, dir) = self.ray(at)?;
        let far = if self.camera == other.camera { None } else { hit(origin, dir) };
        other.place(origin + dir * far.unwrap_or(FAR))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::FullCamera;

    fn picture(eye: [f64; 3], pixels: [u32; 2]) -> Picture {
        let camera = Camera::Full(FullCamera::new(Vec3::new(eye[0], eye[1], eye[2]), Vec3::new(eye[0], eye[1] + 1.0, eye[2]), 50.0));
        Picture { camera, lens: LensView::default(), pixels }
    }

    #[test]
    fn a_wider_image_keeps_the_subject_and_not_the_place() {
        let (a, b) = (picture([0.0; 3], [960, 640]), picture([0.0; 3], [1200, 400]));
        let subject = Vec3::new(3.0, 10.0, 2.0);
        let (at, want) = (a.place(subject).unwrap(), b.place(subject).unwrap());
        assert!((at[0] - want[0]).abs() > 0.05, "the test needs a place that moves: {at:?} {want:?}");
        let got = a.same_subject(at, &b, |_, _| None).unwrap();
        assert!((got[0] - want[0]).abs() < 1e-3 && (got[1] - want[1]).abs() < 1e-3, "{got:?} {want:?}");
    }

    #[test]
    fn from_another_eye_the_distance_of_the_subject_counts() {
        let (a, b) = (picture([0.0; 3], [960, 640]), picture([2.0, 0.0, 0.0], [960, 640]));
        let subject = Vec3::new(1.0, 10.0, 1.0);
        let at = a.place(subject).unwrap();
        let got = a.same_subject(at, &b, |o, d| Some(((subject - o).dot(d)) / d.dot(d))).unwrap();
        let want = b.place(subject).unwrap();
        assert!((got[0] - want[0]).abs() < 1e-3 && (got[1] - want[1]).abs() < 1e-3, "{got:?} {want:?}");
    }

    #[test]
    fn places_and_rays_are_each_other_back() {
        let a = picture([0.0; 3], [800, 600]);
        for at in [[0.5, 0.5], [0.1, 0.9], [0.95, 0.05]] {
            let (o, d) = a.ray(at).unwrap();
            let back = a.place(o + d * 7.0).unwrap();
            assert!((back[0] - at[0]).abs() < 1e-3 && (back[1] - at[1]).abs() < 1e-3, "{at:?} {back:?}");
        }
        assert_eq!(a.place(Vec3::new(0.0, -5.0, 0.0)), None, "behind the camera");
    }
}
