/// Directional light + ambient, matching WGSL `Uniforms` (shaders/mesh.wgsl).
///
/// Frame: +X east, +Y north, +Z up (as `camera::Orbit::eye`). `dir` points FROM the
/// surface TOWARD the light (shader does `dot(n, dir)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub dir: [f32; 3],
    pub ambient: f32,
}

impl Light {
    /// Sun from the south-west, with a stronger southern emphasis and a modest elevation, ambient 0.25.
    pub const DEFAULT: Light = Light { dir: [-0.20006001, -0.75022507, 0.63018906], ambient: 0.25 };

    /// A light shining from `dir` (toward the light, any length) with `ambient` (see [`Light::normalized`]).
    pub const fn new(dir: [f32; 3], ambient: f32) -> Self {
        Light { dir, ambient }
    }

    /// Unit dir (zero/non-finite -> [0,0,1]); ambient clamped 0..=1 (NaN -> 0).
    pub fn normalized(&self) -> Light {
        let mut d = self.dir;
        for c in d.iter_mut() {
            if !c.is_finite() {
                *c = 0.0;
            }
        }
        // Scale by the max component to avoid overflow/underflow on squaring.
        let max = d.iter().fold(0.0f32, |m, &c| m.max(c.abs()));
        let dir = if max.is_finite() && max > 0.0 {
            let scale = 1.0 / max;
            let x = d[0] * scale;
            let y = d[1] * scale;
            let z = d[2] * scale;
            let len = (x * x + y * y + z * z).sqrt();
            if len.is_finite() && len > 0.0 { [x / len, y / len, z / len] } else { [0.0, 0.0, 1.0] }
        } else {
            [0.0, 0.0, 1.0]
        };
        let ambient = if self.ambient.is_finite() { self.ambient.clamp(0.0, 1.0) } else { 0.0 };
        Light { dir, ambient }
    }
}

/// A directional sun: `dir` points from the surface toward the sun, `intensity` scales its
/// radiance (1.0 = the full-strength default).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sun {
    /// Direction toward the sun (any length; see [`Light::normalized`]).
    pub dir: [f32; 3],
    /// Radiance scale, 1.0 for the default sun.
    pub intensity: f32,
}

impl Default for Sun {
    /// Straight overhead, full strength.
    fn default() -> Self {
        Sun { dir: [0.0, 0.0, 1.0], intensity: 1.0 }
    }
}

impl Light {
    /// A light from a [`Sun`] and an `ambient` level. The sun's intensity is carried by the PBR
    /// block (`pipeline::PbrUniform::new`), not by [`Light`], which has no intensity.
    pub fn from_sun(s: &Sun, ambient: f32) -> Light {
        Light { dir: s.dir, ambient }.normalized()
    }
}

impl Default for Light {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_default_is_south_west_up_and_normalised() {
        let l = Light::default();
        assert_eq!(l, Light::DEFAULT);
        let n = l.normalized();
        let len = (n.dir[0] * n.dir[0] + n.dir[1] * n.dir[1] + n.dir[2] * n.dir[2]).sqrt();
        assert!((len - 1.0).abs() < 1e-6);
        assert!(n.dir[0] < 0.0);
        assert!(n.dir[1] < 0.0);
        assert!(n.dir[2] > 0.0);
        assert_eq!(n.ambient, 0.25);
        assert!((n.dir[0] - Light::DEFAULT.dir[0]).abs() < 1e-6);
        assert!((n.dir[1] - Light::DEFAULT.dir[1]).abs() < 1e-6);
        assert!((n.dir[2] - Light::DEFAULT.dir[2]).abs() < 1e-6);
    }

    #[test]
    fn default_sun_separates_south_and_west_faces() {
        let dir = Light::DEFAULT.normalized().dir;
        let south = dir[0] * 0.0 + dir[1] * (-1.0) + dir[2] * 0.0;
        let west = dir[0] * (-1.0) + dir[1] * 0.0 + dir[2] * 0.0;
        let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();

        assert!(south > 0.0);
        assert!(west > 0.0);
        assert!(south - west >= 0.3);
        assert!(dir[2] > 0.5);
        assert!((len - 1.0).abs() < 1e-4);
    }

    #[test]
    fn light_normalized_is_unit_length_and_zero_or_nan_safe() {
        let zero = Light { dir: [0.0; 3], ambient: 0.5 };
        assert_eq!(zero.normalized().dir, [0.0, 0.0, 1.0]);

        let nan = Light { dir: [f32::NAN, f32::NAN, f32::NAN], ambient: 0.5 };
        assert_eq!(nan.normalized().dir, [0.0, 0.0, 1.0]);

        let inf = Light { dir: [f32::INFINITY, 0.0, 0.0], ambient: 0.5 };
        assert_eq!(inf.normalized().dir, [0.0, 0.0, 1.0]);

        let v = Light { dir: [3.0, 4.0, 0.0], ambient: 0.5 };
        let n = v.normalized();
        let len = (n.dir[0] * n.dir[0] + n.dir[1] * n.dir[1] + n.dir[2] * n.dir[2]).sqrt();
        assert!((len - 1.0).abs() < 1e-6);
    }

    #[test]
    fn light_ambient_is_clamped_to_zero_one() {
        let low = Light { dir: [0.0, 0.0, 1.0], ambient: -0.5 };
        assert_eq!(low.normalized().ambient, 0.0);

        let high = Light { dir: [0.0, 0.0, 1.0], ambient: 1.5 };
        assert_eq!(high.normalized().ambient, 1.0);

        let nan = Light { dir: [0.0, 0.0, 1.0], ambient: f32::NAN };
        assert_eq!(nan.normalized().ambient, 0.0);

        let ok = Light { dir: [0.0, 0.0, 1.0], ambient: 0.7 };
        assert_eq!(ok.normalized().ambient, 0.7);
    }

    #[test]
    fn from_sun_normalises_and_clamps() {
        let l = Light::from_sun(&Sun { dir: [0.0, 0.0, 5.0], intensity: 2.0 }, 2.0);
        assert_eq!(l.dir, [0.0, 0.0, 1.0]);
        assert_eq!(l.ambient, 1.0);
    }

    #[test]
    fn light_new_constructor() {
        let l = Light::new([1.0, 2.0, 3.0], 0.5);
        assert_eq!(l.dir, [1.0, 2.0, 3.0]);
        assert_eq!(l.ambient, 0.5);
    }

    #[test]
    fn light_normalized_mixed_finite_nan() {
        let l = Light { dir: [f32::NAN, 1.0, 0.0], ambient: 0.5 };
        let n = l.normalized();
        assert_eq!(n.dir, [0.0, 1.0, 0.0]);

        let l2 = Light { dir: [0.0, f32::INFINITY, 1.0], ambient: 0.5 };
        let n2 = l2.normalized();
        let len = (n2.dir[0] * n2.dir[0] + n2.dir[1] * n2.dir[1] + n2.dir[2] * n2.dir[2]).sqrt();
        assert!((len - 1.0).abs() < 1e-6);
        assert_eq!(n2.dir[0], 0.0);
    }

    #[test]
    fn light_normalized_extreme_values() {
        let big = Light { dir: [1e30, 0.0, 0.0], ambient: 0.5 };
        let n = big.normalized();
        assert!((n.dir[0] - 1.0).abs() < 1e-6);
        assert_eq!(n.dir[1], 0.0);
        assert_eq!(n.dir[2], 0.0);

        let small = Light { dir: [1e-30, 0.0, 0.0], ambient: 0.5 };
        let n2 = small.normalized();
        assert!((n2.dir[0] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn light_ambient_boundary_values() {
        let zero = Light { dir: [0.0, 0.0, 1.0], ambient: 0.0 };
        assert_eq!(zero.normalized().ambient, 0.0);

        let one = Light { dir: [0.0, 0.0, 1.0], ambient: 1.0 };
        assert_eq!(one.normalized().ambient, 1.0);
    }

    /// The phase-29 fault: the old default lay on the diagonal of an axis-aligned house, so a
    /// south face and a west face took the same `n.l`. The written-out constants must be off the
    /// diagonal, unit as written, and unchanged by normalising them.
    #[test]
    fn default_sun_is_off_the_house_diagonal() {
        let dir = Light::DEFAULT.dir;
        let across = (dir[0].abs() - dir[1].abs()).abs();
        assert!(across > 0.4, "{} {}", dir[0], dir[1]);
        assert!(dir[2] > 0.5);
        assert!(dir[0] < 0.0 && dir[1] < 0.0 && dir[2] > 0.0);

        let n = Light::DEFAULT.normalized();
        for i in 0..3 {
            assert!((n.dir[i] - dir[i]).abs() < 1e-6, "{i}: {} {}", n.dir[i], dir[i]);
        }
        assert_eq!(n.ambient, Light::DEFAULT.ambient);
    }

    /// Two hip planes mirrored about the south-west diagonal took the same `n.l` under the old
    /// diagonal default (0.856 each); they must differ now.
    #[test]
    fn default_sun_separates_hip_planes_about_the_diagonal() {
        let dir = Light::DEFAULT.normalized().dir;
        let hip = |x: f64, y: f64| {
            let len = (x * x + y * y + 0.5 * 0.5).sqrt();
            let n = [x / len, y / len, 0.5 / len];
            dir[0] as f64 * n[0] + dir[1] as f64 * n[1] + dir[2] as f64 * n[2]
        };
        let a = hip(-0.6, -0.4);
        let b = hip(-0.4, -0.6);
        assert!(a > 0.0 && b > 0.0);
        assert!((a - b).abs() >= 0.08, "{a} {b}");
    }

    /// `normalized` is idempotent on finite input and survives huge, subnormal and negative-zero
    /// components without overflowing, underflowing or returning a non-finite vector.
    #[test]
    fn light_normalized_round_trips_and_survives_hostile_directions() {
        let once = Light { dir: [0.3, -0.5, 0.8], ambient: 0.0 }.normalized();
        let twice = Light { dir: once.dir, ambient: 0.0 }.normalized();
        // Normalising a unit vector again must not move it; `f32` rounding allows one ulp.
        for i in 0..3 {
            assert!((twice.dir[i] - once.dir[i]).abs() <= 1e-6, "{i}: {} {}", once.dir[i], twice.dir[i]);
        }
        assert!(once.dir.iter().all(|c| c.is_finite()));

        let huge = Light { dir: [f32::MAX, -f32::MAX, f32::MAX], ambient: 0.0 }.normalized();
        let len =
            (huge.dir[0] as f64 * huge.dir[0] as f64 + huge.dir[1] as f64 * huge.dir[1] as f64 + huge.dir[2] as f64 * huge.dir[2] as f64).sqrt();
        assert!((len - 1.0).abs() < 1e-6);
        assert!((huge.dir[0] - huge.dir[2]).abs() < 1e-6);
        assert!(huge.dir[0] > 0.5 && huge.dir[1] < -0.5);

        let tiny = Light { dir: [1e-38, 0.0, 0.0], ambient: 0.0 }.normalized();
        assert!((tiny.dir[0] - 1.0).abs() < 1e-6);

        let neg_zero = Light { dir: [-0.0, -0.0, 2.0], ambient: 0.0 }.normalized();
        assert_eq!(neg_zero.dir, [0.0, 0.0, 1.0]);
    }

    /// `from_sun` carries the direction and the ambient level, never the sun's intensity (which the
    /// PBR block carries), and falls back to straight up for a zero-length direction.
    #[test]
    fn from_sun_carries_direction_and_not_intensity() {
        let weak = Light::from_sun(&Sun { dir: [-2.0, -0.5, 0.25], intensity: 0.0 }, 0.5);
        let strong = Light::from_sun(&Sun { dir: [-2.0, -0.5, 0.25], intensity: 1000.0 }, 0.5);
        assert_eq!(weak, strong);

        let up = Light::from_sun(&Sun::default(), 0.25);
        assert_eq!(up.dir, [0.0, 0.0, 1.0]);
        assert_eq!(up.ambient, 0.25);

        let zero = Light::from_sun(&Sun { dir: [0.0; 3], intensity: 1.0 }, 0.25);
        assert_eq!(zero.dir, [0.0, 0.0, 1.0]);
    }
}
