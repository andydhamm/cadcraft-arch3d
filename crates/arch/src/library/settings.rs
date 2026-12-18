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
}
