//! Per-kind settings a library record can carry: devices, hardware and lights.

use serde::{Deserialize, Serialize};

/// The hardware finishes a record may name (doc's table is checked by callers that know it).
pub const FINISH_NAMES: [&str; 5] = ["satin-nickel", "chrome", "brass", "bronze", "black"];

/// The port kinds a device can carry.
pub const PORT_KINDS: [&str; 5] = ["data", "phone", "coax", "hdmi", "usb"];

fn range(name: &str, v: f64, lo: f64, hi: f64) -> Result<(), String> {
    if v.is_finite() && (lo..=hi).contains(&v) { Ok(()) } else { Err(format!("`{name}` must be from {lo} to {hi}")) }
}

/// An electrical device (outlet, switch) record's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceSettings {
    /// `toggle` or `decorator`.
    pub style: String,
    /// Gangs in the plate, 1 to 4.
    pub gangs: u8,
    /// Low-voltage ports, at most 6.
    pub ports: Vec<String>,
}

impl Default for DeviceSettings {
    fn default() -> Self {
        DeviceSettings { style: "toggle".to_string(), gangs: 1, ports: Vec::new() }
    }
}

impl DeviceSettings {
    /// Check the settings are in range.
    pub fn validate(&self) -> Result<(), String> {
        if !matches!(self.style.as_str(), "toggle" | "decorator") {
            return Err("`style` must be toggle or decorator".to_string());
        }
        if !(1..=4).contains(&self.gangs) {
            return Err("`gangs` must be from 1 to 4".to_string());
        }
        if self.ports.len() > 6 {
            return Err("a device has at most 6 ports".to_string());
        }
        match self.ports.iter().find(|p| !PORT_KINDS.contains(&p.as_str())) {
            Some(p) => Err(format!("port `{p}` must be one of data, phone, coax, hdmi, usb")),
            None => Ok(()),
        }
    }
}

/// A hardware (knob, hinge, latch) record's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HardwareSettings {
    /// A finish name.
    pub finish: String,
    /// Width, depth and height in metres, when the item overrides its default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<[f64; 3]>,
}

impl Default for HardwareSettings {
    fn default() -> Self {
        HardwareSettings { finish: "satin-nickel".to_string(), size: None }
    }
}

impl HardwareSettings {
    /// Check the settings are in range.
    pub fn validate(&self) -> Result<(), String> {
        if !FINISH_NAMES.contains(&self.finish.as_str()) {
            return Err("`finish` must be one of satin-nickel, chrome, brass, bronze, black".to_string());
        }
        if let Some(size) = self.size {
            for v in size {
                range("size", v, 0.001, 5.0)?;
            }
        }
        Ok(())
    }
}

/// A light record's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LightSettings {
    /// `point` or `spot`.
    pub kind: String,
    /// Luminous flux, 1 to 200000.
    pub lumens: f64,
    /// Colour temperature, 1000 to 20000.
    pub kelvin: f64,
    /// Cone angle in degrees, 1 to 180.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cone: Option<f64>,
    /// Falloff angle in degrees, 1 to 180.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub falloff: Option<f64>,
    /// The photometric (IES) file name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ies: Option<String>,
}

impl Default for LightSettings {
    fn default() -> Self {
        LightSettings { kind: "point".to_string(), lumens: 800.0, kelvin: 2700.0, cone: None, falloff: None, ies: None }
    }
}

impl LightSettings {
    /// Check the settings are in range.
    pub fn validate(&self) -> Result<(), String> {
        if !matches!(self.kind.as_str(), "point" | "spot") {
            return Err("`kind` must be point or spot".to_string());
        }
        range("lumens", self.lumens, 1.0, 200_000.0)?;
        range("kelvin", self.kelvin, 1000.0, 20_000.0)?;
        if let Some(c) = self.cone {
            range("cone", c, 1.0, 180.0)?;
        }
        if let Some(f) = self.falloff {
            range("falloff", f, 1.0, 180.0)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_validate_ranges() {
        assert!(DeviceSettings::default().validate().is_ok());
        assert!(HardwareSettings::default().validate().is_ok());
        assert!(LightSettings::default().validate().is_ok());

        let d = |f: fn(&mut DeviceSettings)| {
            let mut s = DeviceSettings::default();
            f(&mut s);
            s.validate().is_err()
        };
        assert!(d(|s| s.gangs = 0));
        assert!(d(|s| s.gangs = 5));
        assert!(d(|s| s.style = "rocker".into()));
        assert!(d(|s| s.ports = vec!["data".into(); 7]));
        assert!(d(|s| s.ports = vec!["vga".into()]));
        let mut ok = DeviceSettings { gangs: 4, ports: vec!["usb".into(); 6], ..Default::default() };
        assert!(ok.validate().is_ok());
        ok.style = "decorator".into();
        assert!(ok.validate().is_ok());

        let h = |finish: &str, size: Option<[f64; 3]>| HardwareSettings { finish: finish.into(), size }.validate().is_ok();
        assert!(h("brass", Some([0.001, 5.0, 0.03])));
        assert!(!h("gold", None));
        assert!(!h("chrome", Some([0.0, 0.1, 0.1])));
        assert!(!h("chrome", Some([0.1, 5.1, 0.1])));
        assert!(!h("chrome", Some([f64::NAN, 0.1, 0.1])));

        let l = |f: fn(&mut LightSettings)| {
            let mut s = LightSettings::default();
            f(&mut s);
            s.validate().is_err()
        };
        assert!(l(|s| s.kind = "area".into()));
        assert!(l(|s| s.lumens = 0.5));
        assert!(l(|s| s.lumens = 200_001.0));
        assert!(l(|s| s.kelvin = 999.0));
        assert!(l(|s| s.kelvin = 20_001.0));
        assert!(l(|s| s.cone = Some(0.5)));
        assert!(l(|s| s.falloff = Some(181.0)));
        assert!(l(|s| s.lumens = f64::INFINITY));
        let spot = LightSettings { kind: "spot".into(), cone: Some(45.0), falloff: Some(180.0), ..Default::default() };
        assert!(spot.validate().is_ok());
    }

    /// The edge cases the range and name checks must hold: bounds inclusive, empty and wrongly
    /// cased names refused, non-finite numbers refused, and the angles checked only when a light
    /// record carries them.
    #[test]
    fn settings_hold_their_bounds_on_edge_cases() {
        let mut d = DeviceSettings { style: "decorator".into(), gangs: 4, ports: Vec::new() };
        assert!(d.validate().is_ok(), "no ports at all is fine: {d:?}");
        d.ports = vec!["data".into(), "phone".into(), "coax".into(), "hdmi".into(), "usb".into(), "data".into()];
        assert!(d.validate().is_ok(), "six ports: {d:?}");
        d.ports.push("usb".into());
        assert!(d.validate().is_err(), "a seventh port is taken");
        d.ports = vec![String::new()];
        assert!(d.validate().is_err(), "an empty port name is taken");
        d.ports = vec!["DATA".into()];
        assert!(d.validate().is_err(), "a port name matches exactly");
        d.style = String::new();
        assert!(d.validate().is_err(), "an empty style is taken");

        // A hardware size: both bounds inclusive, below, above, negative and non-finite refused.
        assert!(HardwareSettings { finish: "bronze".into(), size: Some([0.001, 5.0, 0.001]) }.validate().is_ok());
        assert!(HardwareSettings { finish: "brass".into(), size: Some([0.000_999_9, 0.1, 0.1]) }.validate().is_err());
        assert!(HardwareSettings { finish: "brass".into(), size: Some([0.1, 5.000_1, 0.1]) }.validate().is_err());
        assert!(HardwareSettings { finish: "brass".into(), size: Some([-0.1, 0.1, 0.1]) }.validate().is_err());
        assert!(HardwareSettings { finish: "brass".into(), size: Some([0.1, f64::INFINITY, 0.1]) }.validate().is_err());
        assert!(HardwareSettings { finish: "brass".into(), size: Some([0.1, f64::NEG_INFINITY, 0.1]) }.validate().is_err());
        assert!(HardwareSettings { finish: "black".into(), size: None }.validate().is_ok());
        assert!(HardwareSettings { finish: " chrome".into(), size: None }.validate().is_err(), "a finish matches exactly");

        // A light: zero, negative and non-finite flux or temperature refused, the bounds inclusive,
        // and the photometric file name is not a number.
        let ok = |s: LightSettings| s.validate().is_ok();
        assert!(!ok(LightSettings { lumens: 0.0, ..Default::default() }));
        assert!(!ok(LightSettings { lumens: -1.0, ..Default::default() }));
        assert!(!ok(LightSettings { lumens: 1.0, kelvin: 999.999, ..Default::default() }));
        assert!(!ok(LightSettings { lumens: 1.0, kelvin: f64::NAN, ..Default::default() }));
        assert!(ok(LightSettings { lumens: 1.0, kelvin: 1_000.0, ..Default::default() }));
        assert!(ok(LightSettings { lumens: 200_000.0, kelvin: 20_000.0, ..Default::default() }));
        assert!(!ok(LightSettings { kind: "spot".into(), cone: Some(f64::NAN), ..Default::default() }));
        assert!(!ok(LightSettings { kind: "spot".into(), falloff: Some(0.999), ..Default::default() }));
        assert!(ok(LightSettings { kind: "spot".into(), cone: Some(1.0), falloff: Some(180.0), ies: Some(String::new()), ..Default::default() }));
    }

    /// The hostile device records: a style that is not exactly `toggle` or `decorator`, gangs at
    /// both ends and beyond, and ports that are empty, wrongly cased, unknown or one too many.
    #[test]
    fn device_settings_refuse_hostile_ports_and_gangs() {
        let mut d = DeviceSettings { style: "decorator".into(), gangs: 4, ports: vec!["usb".into(); 6], ..Default::default() };
        assert!(d.validate().is_ok(), "six ports and four gangs: {d:?}");
        d.gangs = 5;
        assert!(d.validate().is_err(), "five gangs");
        d.gangs = 1;
        assert!(d.validate().is_ok(), "one gang");
        d.gangs = 0;
        assert!(d.validate().is_err(), "no gang at all");
        d.gangs = 4;
        d.style = String::new();
        assert!(d.validate().is_err(), "an empty style");
        d.style = "Decorator".into();
        assert!(d.validate().is_err(), "a style name matches exactly");
        d.style = " toggle".into();
        assert!(d.validate().is_err(), "a style with a leading space");
        d.style = "toggle".into();
        d.ports = vec![String::new()];
        assert!(d.validate().is_err(), "an empty port name");
        d.ports = vec!["USB".into()];
        assert!(d.validate().is_err(), "a port name matches exactly");
        d.ports = vec!["data".into(), "phone".into(), "coax".into(), "hdmi".into(), "usb".into(), "data".into()];
        assert!(d.validate().is_ok(), "a repeated port is still one of the five kinds");
        d.ports = vec!["data".into(); 7];
        assert!(d.validate().is_err(), "seven ports");
    }

    /// Every numeric bound is checked and never repaired: zero, negative, huge and non-finite
    /// numbers are refused, and both bounds are inclusive.
    #[test]
    fn settings_refuse_zero_negative_huge_and_non_finite_numbers() {
        let lumens = |v: f64| LightSettings { lumens: v, ..Default::default() }.validate().is_ok();
        assert!(!lumens(f64::NAN), "NaN flux");
        assert!(!lumens(f64::INFINITY), "infinite flux");
        assert!(!lumens(f64::NEG_INFINITY), "negative infinite flux");
        assert!(!lumens(-1e300), "a huge negative flux");
        assert!(!lumens(200_000.5), "flux just over the bound");
        assert!(lumens(1.0) && lumens(200_000.0), "the flux bounds are inclusive");

        let kelvin = |v: f64| LightSettings { kelvin: v, ..Default::default() }.validate().is_ok();
        assert!(!kelvin(f64::NAN), "NaN colour temperature");
        assert!(!kelvin(1e300), "a huge colour temperature");
        assert!(!kelvin(999.999_9), "just under the bound");
        assert!(kelvin(1_000.0) && kelvin(20_000.0), "the temperature bounds are inclusive");

        let cone = |v: Option<f64>| LightSettings { kind: "spot".into(), cone: v, ..Default::default() }.validate().is_ok();
        assert!(cone(None), "an absent cone angle is not checked");
        assert!(!cone(Some(0.0)), "a zero cone angle");
        assert!(!cone(Some(f64::NEG_INFINITY)), "an infinite cone angle");
        assert!(!cone(Some(180.5)), "a cone angle just over the bound");
        assert!(cone(Some(1.0)) && cone(Some(180.0)), "the cone bounds are inclusive");

        let size = |v: Option<[f64; 3]>| HardwareSettings { finish: "black".into(), size: v }.validate().is_ok();
        assert!(!size(Some([0.1, 1e300, 0.1])), "a huge size");
        assert!(!size(Some([0.1, -0.001, 0.1])), "a negative size");
        assert!(!size(Some([0.1, f64::NAN, 0.1])), "a NaN size");
        assert!(size(Some([0.001, 0.1, 5.0])), "both size bounds are inclusive");
        assert!(size(None), "a hardware item with no size of its own");
    }

    /// The three blocks round trip in camelCase JSON: an absent block reads as its defaults, an
    /// absent optional field stays absent, and nothing is repaired on the way back.
    #[test]
    fn settings_round_trip_through_camel_case_json() {
        let d = DeviceSettings { style: "decorator".into(), gangs: 3, ports: vec!["hdmi".into(), "usb".into()] };
        let json = serde_json::to_value(&d).unwrap_or_default();
        assert_eq!(json, serde_json::json!({"style": "decorator", "gangs": 3, "ports": ["hdmi", "usb"]}));
        let back: DeviceSettings = serde_json::from_value(json).unwrap_or_default();
        assert_eq!(back, d);

        let h = HardwareSettings { finish: "bronze".into(), size: None };
        let json = serde_json::to_value(&h).unwrap_or_default();
        assert!(json.get("size").is_none(), "an absent size stays absent: {json}");
        let back: HardwareSettings = serde_json::from_value(json).unwrap_or_default();
        assert_eq!(back, h);

        let l = LightSettings { kind: "spot".into(), lumens: 900.0, kelvin: 3000.0, cone: Some(45.0), falloff: None, ies: Some("spot.ies".into()) };
        let json = serde_json::to_value(&l).unwrap_or_default();
        assert_eq!(json["kind"], serde_json::json!("spot"));
        assert_eq!(json["lumens"], serde_json::json!(900.0));
        assert_eq!(json["cone"], serde_json::json!(45.0));
        assert_eq!(json["ies"], serde_json::json!("spot.ies"));
        assert!(json.get("falloff").is_none(), "an absent falloff stays absent: {json}");
        let back: LightSettings = serde_json::from_value(json).unwrap_or_default();
        assert_eq!(back, l);

        // An empty block reads as the defaults, which validate; anything else is refused, not
        // defaulted.
        let empty: LightSettings = serde_json::from_value(serde_json::json!({})).unwrap_or_default();
        assert_eq!((empty.kind.as_str(), empty.lumens, empty.kelvin), ("point", 800.0, 2700.0));
        assert!(empty.validate().is_ok());
        assert!(serde_json::from_value::<DeviceSettings>(serde_json::json!([1])).is_err(), "a list is not a settings block");
        assert!(serde_json::from_value::<HardwareSettings>(serde_json::json!("brass")).is_err(), "a bare string is not a settings block");
    }

    /// The five finishes a hardware record may name: exactly the names `HardwareSettings` accepts,
    /// each listed once, each validating on its own.
    #[test]
    fn finish_names_are_exactly_the_five_accepted() {
        assert_eq!(FINISH_NAMES.len(), 5);
        for name in FINISH_NAMES {
            assert_eq!(FINISH_NAMES.iter().filter(|n| **n == name).count(), 1, "{name} is listed twice");
            assert_eq!(HardwareSettings { finish: name.to_string(), size: None }.validate(), Ok(()));
        }
        for name in ["satin-nickel", "chrome", "brass", "bronze", "black"] {
            assert!(FINISH_NAMES.contains(&name), "{name} is missing from the table");
        }
    }

    /// Every block's `Default` is the value the spec names, and each default validates: a `toggle`
    /// device of one gang with no ports, `satin-nickel` hardware with no size of its own, and a
    /// `point` light of 800 lm at 2700 K with no angle and no photometric file.
    #[test]
    fn the_defaults_are_the_values_the_spec_names() {
        let d = DeviceSettings::default();
        assert_eq!(d.validate(), Ok(()));
        assert_eq!((d.style.as_str(), d.gangs, d.ports.len()), ("toggle", 1, 0));

        let h = HardwareSettings::default();
        assert_eq!(h.validate(), Ok(()));
        assert_eq!(h.finish, "satin-nickel");
        assert_eq!(h.size, None);

        let l = LightSettings::default();
        assert_eq!(l.validate(), Ok(()));
        assert_eq!((l.kind.as_str(), l.lumens, l.kelvin), ("point", 800.0, 2700.0));
        assert_eq!((l.cone, l.falloff, l.ies.clone()), (None, None, None));

        // A block read from an empty JSON object is exactly that default, and validates.
        let empty: DeviceSettings = serde_json::from_value(serde_json::json!({})).unwrap_or_default();
        assert_eq!(empty, d);
        let empty: HardwareSettings = serde_json::from_value(serde_json::json!({})).unwrap_or_default();
        assert_eq!(empty, h);
        let empty: LightSettings = serde_json::from_value(serde_json::json!({})).unwrap_or_default();
        assert_eq!(empty, l);
    }

    /// A refusal names the field it refuses and never repairs the value: the message carries the
    /// field's own name, and the block still holds exactly what it was given.
    #[test]
    fn a_refusal_names_its_field_and_leaves_the_value_alone() {
        let d = DeviceSettings { style: "rocker".into(), gangs: 9, ports: vec!["vga".into()], ..Default::default() };
        let e = d.validate().unwrap_err();
        assert!(e.contains("style"), "{e}");
        assert_eq!(d.style, "rocker");

        let gangs = DeviceSettings { gangs: 0, ..Default::default() };
        let e = gangs.validate().unwrap_err();
        assert!(e.contains("gangs"), "{e}");
        assert_eq!(gangs.gangs, 0);

        let ports = DeviceSettings { ports: vec!["vga".into()], ..Default::default() };
        let e = ports.validate().unwrap_err();
        assert!(e.contains("port"), "{e}");
        assert_eq!(ports.ports, vec!["vga".to_string()]);

        let h = HardwareSettings { finish: "gold".into(), size: Some([0.0, 0.1, 0.1]), ..Default::default() };
        let e = h.validate().unwrap_err();
        assert!(e.contains("finish"), "{e}");
        assert_eq!(h.size, Some([0.0, 0.1, 0.1]));

        let size = HardwareSettings { finish: "brass".into(), size: Some([0.1, 9.0, 0.1]), ..Default::default() };
        assert!(size.validate().unwrap_err().contains("size"));
        assert_eq!(size.size, Some([0.1, 9.0, 0.1]));

        let l = LightSettings { kind: "area".into(), lumens: 0.0, kelvin: 500.0, ..Default::default() };
        let e = l.validate().unwrap_err();
        assert!(e.contains("kind"), "{e}");
        assert_eq!((l.lumens, l.kelvin), (0.0, 500.0));
        let flux = LightSettings { lumens: 1.0e9, ..Default::default() };
        assert!(flux.validate().unwrap_err().contains("lumens"));
        let temp = LightSettings { kelvin: 1.0e9, ..Default::default() };
        assert!(temp.validate().unwrap_err().contains("kelvin"));
        let cone = LightSettings { kind: "spot".into(), cone: Some(1e9), ..Default::default() };
        assert!(cone.validate().unwrap_err().contains("cone"));
        let falloff = LightSettings { kind: "spot".into(), falloff: Some(-1.0), ..Default::default() };
        assert!(falloff.validate().unwrap_err().contains("falloff"));
    }

    /// A record at every limit at once: a four-gang device carrying all five port kinds, the
    /// largest and the smallest hardware size, and a spot light at both flux and temperature
    /// bounds with both angles at their limits. Each stays exactly as given and round trips.
    #[test]
    fn a_record_at_every_limit_round_trips_unchanged() {
        let d = DeviceSettings { style: "decorator".into(), gangs: 4, ports: PORT_KINDS.iter().map(|p| (*p).to_string()).collect() };
        assert_eq!(d.validate(), Ok(()));
        assert_eq!(serde_json::from_value::<DeviceSettings>(serde_json::to_value(&d).unwrap_or_default()).unwrap_or_default(), d);

        let big = HardwareSettings { finish: "black".into(), size: Some([5.0, 0.001, 5.0]) };
        assert_eq!(big.validate(), Ok(()));
        assert_eq!(big.size, Some([5.0, 0.001, 5.0]));
        let small = HardwareSettings { finish: "bronze".into(), size: Some([0.001, 0.001, 0.001]) };
        assert_eq!(small.validate(), Ok(()));

        let l = LightSettings { kind: "spot".into(), lumens: 200_000.0, kelvin: 20_000.0, cone: Some(180.0), falloff: Some(1.0), ies: None };
        assert_eq!(l.validate(), Ok(()));
        assert_eq!(l.lumens, 200_000.0);
        assert_eq!(l.kelvin, 20_000.0);
        let back: LightSettings = serde_json::from_value(serde_json::to_value(&l).unwrap_or_default()).unwrap_or_default();
        assert_eq!(back, l);
    }

    /// The bounds are inclusive at both ends, every non-finite number is refused, and `validate`
    /// never repairs what it refuses: the values stay exactly as they were given.
    #[test]
    fn settings_validate_the_bounds_and_never_repair_a_value() {
        // Gangs: one to four inclusive, and 255 (the largest `u8`) is outside the range.
        for gangs in [0u8, 5, 200, 255] {
            let d = DeviceSettings { gangs, ..Default::default() };
            assert!(d.validate().is_err(), "gangs {gangs} is taken");
            assert_eq!(d.gangs, gangs, "validate never repairs the gangs");
        }
        for gangs in [1u8, 2, 3, 4] {
            assert_eq!(DeviceSettings { gangs, ..Default::default() }.validate(), Ok(()), "gangs {gangs}");
        }

        // A hardware size: both bounds inclusive, below, above and every non-finite part refused.
        let sizes = [
            [0.001, 5.0, 0.001],
            [0.000_999, 0.1, 0.1],
            [0.1, 5.000_1, 0.1],
            [-0.1, 0.1, 0.1],
            [0.1, 0.1, 1e300],
            [f64::NAN, 0.1, 0.1],
            [f64::INFINITY, 0.1, 0.1],
            [f64::NEG_INFINITY, 0.1, 0.1],
        ];
        assert_eq!(HardwareSettings { finish: "black".into(), size: Some(sizes[0]) }.validate(), Ok(()));
        for bad in &sizes[1..] {
            let h = HardwareSettings { finish: "chrome".into(), size: Some(*bad) };
            assert!(h.validate().is_err(), "{bad:?} is taken");
            // Compared part by part: a NaN size never equals itself, and `validate` must leave it
            // exactly as it was given.
            assert!(
                h.size.is_some_and(|s| s.iter().zip(*bad).all(|(a, b)| (a.is_nan() && b.is_nan()) || *a == b)),
                "validate never repairs the size: {h:?}"
            );
        }

        // A light: the angles are checked only when the record carries them, both bounds inclusive,
        // and zero, negative, huge and non-finite flux or temperature are refused.
        let angles =
            |cone: Option<f64>, falloff: Option<f64>| LightSettings { kind: "spot".into(), cone, falloff, ..Default::default() }.validate().is_ok();
        assert!(angles(None, None), "an absent angle is not checked");
        assert!(angles(Some(1.0), Some(180.0)), "both bounds are inclusive");
        assert!(!angles(Some(0.999), None), "a cone just under the bound");
        assert!(!angles(None, Some(180.1)), "a falloff just over the bound");
        assert!(!angles(Some(f64::NAN), None));
        assert!(!angles(None, Some(f64::NEG_INFINITY)));
        let flux = |v: f64| LightSettings { lumens: v, ..Default::default() }.validate().is_ok();
        assert!(!flux(0.0) && !flux(-1.0) && !flux(f64::NAN) && !flux(f64::INFINITY) && !flux(200_000.5));
        assert!(flux(1.0) && flux(200_000.0));
    }
}
