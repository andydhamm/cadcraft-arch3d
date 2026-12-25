//! Door hardware (phase 30): handle, function, deadbolt, hinges and finish as
//! data on `Opening`, plus the finish catalogue shared with cabinet hardware in
//! `casework`. Plain data; no 3D.

use serde::{Deserialize, Serialize};

/// The handle a door carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DoorHandle {
    /// A knob.
    Knob,
    /// A lever (the default).
    #[default]
    Lever,
    /// A pair of handles (one per side).
    Handleset,
    /// No handle (e.g. a pocket door).
    None,
}

impl DoorHandle {
    /// The JSON spelling of this handle.
    pub fn key(self) -> &'static str {
        match self {
            DoorHandle::Knob => "knob",
            DoorHandle::Lever => "lever",
            DoorHandle::Handleset => "handleset",
            DoorHandle::None => "none",
        }
    }

    /// Parses a door handle name (exact lower case).
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "knob" => Some(Self::Knob),
            "lever" => Some(Self::Lever),
            "handleset" => Some(Self::Handleset),
            "none" => Some(Self::None),
            _ => None,
        }
    }
}

/// What a door does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DoorFunction {
    /// A normal passage door.
    #[default]
    Passage,
    /// A door with a privacy latch.
    Privacy,
    /// An entry door (exterior, deadbolt).
    Entry,
    /// A decorative door that does not open.
    Dummy,
}

impl DoorFunction {
    /// The JSON spelling of this function.
    pub fn key(self) -> &'static str {
        match self {
            DoorFunction::Passage => "passage",
            DoorFunction::Privacy => "privacy",
            DoorFunction::Entry => "entry",
            DoorFunction::Dummy => "dummy",
        }
    }

    /// Parses a door function name (exact lower case).
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "passage" => Some(Self::Passage),
            "privacy" => Some(Self::Privacy),
            "entry" => Some(Self::Entry),
            "dummy" => Some(Self::Dummy),
            _ => None,
        }
    }
}

/// The hardware of a door: handle, function, deadbolt, hinge count and finish.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DoorHardware {
    pub handle: DoorHandle,
    pub function: DoorFunction,
    pub deadbolt: bool,
    /// Number of hinges (2..=5).
    pub hinges: u8,
    /// A finish name from [`HARDWARE_FINISHES`].
    pub finish: String,
}

impl Default for DoorHardware {
    fn default() -> Self {
        Self { handle: DoorHandle::default(), function: DoorFunction::default(), deadbolt: false, hinges: 3, finish: "satin-nickel".to_string() }
    }
}

/// The known hardware finishes with their display colour (RGB, 0..=255).
pub const HARDWARE_FINISHES: [(&str, [u8; 3]); 5] =
    [("satin-nickel", [176, 174, 168]), ("chrome", [216, 218, 222]), ("brass", [196, 160, 72]), ("bronze", [92, 70, 52]), ("black", [24, 24, 26])];

/// The display colour of a known hardware finish, or `None` for an unknown name.
pub fn finish_colour(name: &str) -> Option<[u8; 3]> {
    HARDWARE_FINISHES.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}

impl DoorHardware {
    /// Rejects hinge counts outside 2..=5 and unknown finishes.
    pub fn validate(&self) -> Result<(), String> {
        if !(2..=5).contains(&self.hinges) {
            return Err(format!("hinges {} must be between 2 and 5", self.hinges));
        }
        if finish_colour(&self.finish).is_none() {
            return Err(format!("unknown hardware finish `{}`", self.finish));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn door_hardware_defaults_and_keys() {
        let h = DoorHardware::default();
        assert_eq!(h.handle, DoorHandle::Lever);
        assert_eq!(h.function, DoorFunction::Passage);
        assert!(!h.deadbolt);
        assert_eq!(h.hinges, 3);
        assert_eq!(h.finish, "satin-nickel");
    }

    #[test]
    fn door_handle_keys_round_trip() {
        assert_eq!(DoorHandle::Knob.key(), "knob");
        assert_eq!(DoorHandle::Lever.key(), "lever");
        assert_eq!(DoorHandle::Handleset.key(), "handleset");
        assert_eq!(DoorHandle::None.key(), "none");
        assert_eq!(DoorHandle::parse("knob"), Some(DoorHandle::Knob));
        assert_eq!(DoorHandle::parse("lever"), Some(DoorHandle::Lever));
        assert_eq!(DoorHandle::parse("handleset"), Some(DoorHandle::Handleset));
        assert_eq!(DoorHandle::parse("none"), Some(DoorHandle::None));
        assert_eq!(DoorHandle::parse("bogus"), None);

        assert_eq!(DoorFunction::Passage.key(), "passage");
        assert_eq!(DoorFunction::Privacy.key(), "privacy");
        assert_eq!(DoorFunction::Entry.key(), "entry");
        assert_eq!(DoorFunction::Dummy.key(), "dummy");
        assert_eq!(DoorFunction::parse("passage"), Some(DoorFunction::Passage));
        assert_eq!(DoorFunction::parse("privacy"), Some(DoorFunction::Privacy));
        assert_eq!(DoorFunction::parse("entry"), Some(DoorFunction::Entry));
        assert_eq!(DoorFunction::parse("dummy"), Some(DoorFunction::Dummy));
        assert_eq!(DoorFunction::parse("bogus"), None);
    }

    #[test]
    fn door_hardware_serde_and_finishes() {
        // A complete round trip, and missing keys take the defaults.
        let h = DoorHardware::default();
        let json = serde_json::to_string(&h).unwrap();
        let back: DoorHardware = serde_json::from_str(&json).unwrap();
        assert_eq!(back, h);
        let empty: DoorHardware = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, h);

        // The finish catalogue.
        assert_eq!(finish_colour("satin-nickel"), Some([176, 174, 168]));
        assert_eq!(finish_colour("chrome"), Some([216, 218, 222]));
        assert_eq!(finish_colour("brass"), Some([196, 160, 72]));
        assert_eq!(finish_colour("bronze"), Some([92, 70, 52]));
        assert_eq!(finish_colour("black"), Some([24, 24, 26]));
        assert_eq!(finish_colour("titanium"), None);
    }

    #[test]
    fn door_hardware_validate_refuses_bad_hinges_and_finish() {
        for bad in [0u8, 1, 6, 255] {
            let h = DoorHardware { hinges: bad, ..DoorHardware::default() };
            assert!(h.validate().is_err(), "hinges {bad} should be rejected");
        }
        for good in [2u8, 3, 4, 5] {
            let h = DoorHardware { hinges: good, ..DoorHardware::default() };
            assert!(h.validate().is_ok(), "hinges {good} should be accepted");
        }
        let h = DoorHardware { finish: "titanium".into(), ..DoorHardware::default() };
        assert!(h.validate().is_err(), "unknown finish should be rejected");
        let h = DoorHardware { finish: "black".into(), ..DoorHardware::default() };
        assert!(h.validate().is_ok(), "known finish should be accepted");
    }

    #[test]
    fn door_hardware_serde_field_names_and_full_round_trip() {
        let h = DoorHardware { handle: DoorHandle::Knob, function: DoorFunction::Entry, deadbolt: true, hinges: 4, finish: "brass".to_string() };
        let json = serde_json::to_value(&h).unwrap();
        assert_eq!(json["handle"], "knob");
        assert_eq!(json["function"], "entry");
        assert_eq!(json["deadbolt"], true);
        assert_eq!(json["hinges"], 4);
        assert_eq!(json["finish"], "brass");
        let back: DoorHardware = serde_json::from_value(json).unwrap();
        assert_eq!(back, h);
    }

    #[test]
    fn door_handle_and_function_serde_serialization() {
        for h in [DoorHandle::Knob, DoorHandle::Lever, DoorHandle::Handleset, DoorHandle::None] {
            let json = serde_json::to_string(&h).unwrap();
            assert_eq!(json, format!("\"{}\"", h.key()), "{h:?}");
            let back: DoorHandle = serde_json::from_str(&json).unwrap();
            assert_eq!(back, h);
        }
        for f in [DoorFunction::Passage, DoorFunction::Privacy, DoorFunction::Entry, DoorFunction::Dummy] {
            let json = serde_json::to_string(&f).unwrap();
            assert_eq!(json, format!("\"{}\"", f.key()), "{f:?}");
            let back: DoorFunction = serde_json::from_str(&json).unwrap();
            assert_eq!(back, f);
        }
    }

    #[test]
    fn finish_colour_is_exact_case_sensitive() {
        assert_eq!(finish_colour("satin-nickel"), Some([176, 174, 168]));
        assert_eq!(finish_colour("Satin-Nickel"), None);
        assert_eq!(finish_colour("SATIN-NICKEL"), None);
        assert_eq!(finish_colour("satin nickel"), None);
        assert_eq!(finish_colour("satin-nickel "), None);
        assert_eq!(finish_colour(" satin-nickel"), None);
        assert_eq!(finish_colour(""), None);
    }
}
