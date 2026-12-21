//! Electrical devices, connections and light sets (phase 15).
//!
//! Plain data on [`super::ArchModel`]; the 2D plan symbols and 3D housings live in
//! `crates/arch` / `crates/arch3d`, the commands in `crates/engine`.

use super::ArchId;
use crate::Handle;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Offset within the arch-handle range reserved for electrical device proxy handles
/// (label `el{n}`).
pub const ELECTRICAL_HANDLE_OFFSET: u64 = 0x68000;
/// Offset within the arch-handle range reserved for connection proxy handles
/// (label `cn{n}`).
pub const CONNECTION_HANDLE_OFFSET: u64 = 0x70000;
/// Most electrical devices in a drawing.
pub const MAX_ELECTRICAL: usize = 4096;
/// Most connections in a drawing.
pub const MAX_CONNECTIONS: usize = 4096;

/// The kind of electrical device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ElectricalKind {
    /// A standard duplex outlet.
    #[default]
    Duplex,
    /// A GFCI (ground-fault circuit interrupter) outlet.
    Gfci,
    /// A 240 V outlet.
    Outlet240,
    /// A single-pole switch.
    SinglePole,
    /// A three-way switch.
    ThreeWay,
    /// A dimmer switch.
    Dimmer,
    /// A data communication plate.
    Data,
    /// A telephone plate.
    Phone,
    /// A coaxial plate.
    Coax,
    /// An HDMI plate.
    Hdmi,
    /// A USB plate.
    Usb,
    /// A mixed low-voltage combination plate.
    Combo,
}

impl ElectricalKind {
    /// All electrical device kinds in canonical order.
    pub const ALL: [ElectricalKind; 12] = [
        ElectricalKind::Duplex,
        ElectricalKind::Gfci,
        ElectricalKind::Outlet240,
        ElectricalKind::SinglePole,
        ElectricalKind::ThreeWay,
        ElectricalKind::Dimmer,
        ElectricalKind::Data,
        ElectricalKind::Phone,
        ElectricalKind::Coax,
        ElectricalKind::Hdmi,
        ElectricalKind::Usb,
        ElectricalKind::Combo,
    ];

    /// The JSON key for this kind.
    pub fn key(self) -> &'static str {
        match self {
            ElectricalKind::Duplex => "duplex",
            ElectricalKind::Gfci => "gfci",
            ElectricalKind::Outlet240 => "240v",
            ElectricalKind::SinglePole => "single-pole",
            ElectricalKind::ThreeWay => "three-way",
            ElectricalKind::Dimmer => "dimmer",
            ElectricalKind::Data => "data",
            ElectricalKind::Phone => "phone",
            ElectricalKind::Coax => "coax",
            ElectricalKind::Hdmi => "hdmi",
            ElectricalKind::Usb => "usb",
            ElectricalKind::Combo => "combo",
        }
    }

    /// Parse a key into an `ElectricalKind`, or `None` if unknown.
    pub fn parse(s: &str) -> Option<Self> {
        for k in Self::ALL {
            if k.key() == s {
                return Some(k);
            }
        }
        None
    }

    /// Whether this kind is a low-voltage communication plate.
    pub fn is_low_voltage(self) -> bool {
        matches!(
            self,
            ElectricalKind::Data | ElectricalKind::Phone | ElectricalKind::Coax | ElectricalKind::Hdmi | ElectricalKind::Usb | ElectricalKind::Combo
        )
    }

    /// Whether this kind is a switch (drawn on `E-LITE`).
    pub fn is_switch(self) -> bool {
        matches!(self, ElectricalKind::SinglePole | ElectricalKind::ThreeWay | ElectricalKind::Dimmer)
    }

    /// The DXF layer for this kind: outlets on `E-POWR`, switches on `E-LITE`, low-voltage on `E-COMM`.
    pub fn layer(self) -> &'static str {
        if self.is_switch() {
            "E-LITE"
        } else if self.is_low_voltage() {
            "E-COMM"
        } else {
            "E-POWR"
        }
    }

    /// The default height of the plate centre above the level floor (m).
    pub fn default_height(self) -> f64 {
        if self.is_switch() { 1.2 } else { 0.3 }
    }
}

/// The plate style used on a multi-gang electrical device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlateStyle {
    /// A standard toggle plate.
    #[default]
    Toggle,
    /// A decorative plate.
    Decorator,
}

impl PlateStyle {
    /// The JSON key for this style.
    pub fn key(self) -> &'static str {
        match self {
            PlateStyle::Toggle => "toggle",
            PlateStyle::Decorator => "decorator",
        }
    }

    /// Parse a key into a `PlateStyle`, or `None` if unknown.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "toggle" => Some(PlateStyle::Toggle),
            "decorator" => Some(PlateStyle::Decorator),
            _ => None,
        }
    }
}

/// A port type on a multi-port low-voltage combination plate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Port {
    /// Standard data port.
    Data,
    /// Phone port.
    Phone,
    /// Coaxial port.
    Coax,
    /// HDMI port.
    Hdmi,
    /// USB port.
    Usb,
}

impl Port {
    /// The JSON key for this port.
    pub fn key(self) -> &'static str {
        match self {
            Port::Data => "data",
            Port::Phone => "phone",
            Port::Coax => "coax",
            Port::Hdmi => "hdmi",
            Port::Usb => "usb",
        }
    }

    /// Parse a key into a `Port`, or `None` if unknown.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "data" => Some(Port::Data),
            "phone" => Some(Port::Phone),
            "coax" => Some(Port::Coax),
            "hdmi" => Some(Port::Hdmi),
            "usb" => Some(Port::Usb),
            _ => None,
        }
    }
}

/// Maximum number of gangs on an electrical plate.
pub const MAX_GANGS: u8 = 4;
/// Maximum number of ports on a combination plate.
pub const MAX_PORTS: usize = 6;

fn default_gangs() -> u8 {
    1
}

fn is_default_gangs(v: &u8) -> bool {
    *v == 1
}

fn is_default_style(v: &PlateStyle) -> bool {
    *v == PlateStyle::Toggle
}

fn deserialize_gangs<'de, D>(de: D) -> Result<u8, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let v = u8::deserialize(de)?;
    Ok(if v == 0 { 1 } else { v })
}

/// Which side of the wall the device is on. Left/right of the wall's start→end,
/// the same sides as surface keys `wall/w3/left|right`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WallSide {
    #[default]
    Left,
    Right,
}

/// An electrical device mounted on a wall.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ElectricalDevice {
    pub id: ArchId,
    pub kind: ElectricalKind,
    /// The wall the device is mounted on.
    pub wall: ArchId,
    pub side: WallSide,
    /// Distance from the wall's start to the plate centre (m).
    pub offset: f64,
    /// Height of the plate centre above the level floor (m).
    pub height: f64,
    /// When `true`, `height` is measured from the counter top in front, not the floor.
    pub counter: bool,
    /// The level the device is on.
    pub level: u32,
    /// The plate style.
    #[serde(default, skip_serializing_if = "is_default_style")]
    pub style: PlateStyle,
    /// The number of gangs on the plate, defaulting to one.
    #[serde(default = "default_gangs", deserialize_with = "deserialize_gangs", skip_serializing_if = "is_default_gangs")]
    pub gangs: u8,
    /// Ports on a combination plate; empty for all other kinds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ports: Vec<Port>,
}

impl Default for ElectricalDevice {
    fn default() -> Self {
        ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::default(),
            wall: ArchId(0),
            side: WallSide::default(),
            offset: 0.0,
            height: 0.3,
            counter: false,
            level: 0,
            style: PlateStyle::default(),
            gangs: default_gangs(),
            ports: Vec::new(),
        }
    }
}

impl ElectricalDevice {
    /// Validate the plate properties of a device.
    pub fn validate_plate(&self) -> Result<(), String> {
        if !(1..=MAX_GANGS).contains(&self.gangs) {
            return Err(format!("gangs must be between 1 and {MAX_GANGS}"));
        }
        match self.kind {
            ElectricalKind::Combo => {
                if self.ports.is_empty() {
                    return Err("combo plates require at least one port".to_string());
                }
                if self.ports.len() > MAX_PORTS {
                    return Err(format!("combo plates support at most {MAX_PORTS} ports"));
                }
            }
            _ => {
                if !self.ports.is_empty() {
                    return Err("non-combo plates cannot have ports".to_string());
                }
            }
        }
        Ok(())
    }
}

/// A connection from a switch to one or more light fixtures.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Connection {
    pub id: ArchId,
    /// The switch this connection starts from.
    pub from: ArchId,
    /// The light fixtures (`lf{n}`) this connection drives.
    pub to: Vec<ArchId>,
    /// The arc's sagitta as a fraction of half the chord (-1..1); 0 = straight.
    pub bulge: f64,
}

impl Default for Connection {
    fn default() -> Self {
        Connection { id: ArchId(0), from: ArchId(0), to: Vec::new(), bulge: 0.0 }
    }
}

impl Connection {
    /// A connection from `from` to `to` with the given sagitta.
    pub fn new(id: ArchId, from: ArchId, to: Vec<ArchId>, bulge: f64) -> Self {
        Connection { id, from, to, bulge }
    }
}

/// The state of one light in a light set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LightState {
    pub on: bool,
    pub brightness: f64,
}

impl Default for LightState {
    fn default() -> Self {
        LightState { on: true, brightness: 1.0 }
    }
}

/// A named set of light states, keyed by light label (`lf{n}`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LightSet {
    pub name: String,
    pub lights: BTreeMap<String, LightState>,
}

/// The handle of electrical device `id`.
pub fn electrical_handle(id: ArchId) -> Handle {
    Handle(super::ARCH_HANDLE_BASE.saturating_add(ELECTRICAL_HANDLE_OFFSET).saturating_add(u64::from(id.0)))
}

/// Whether `h` falls in the electrical-device handle range.
pub fn is_electrical_handle(h: Handle) -> bool {
    let lo = super::ARCH_HANDLE_BASE.saturating_add(ELECTRICAL_HANDLE_OFFSET);
    h.0 >= lo && h.0 < lo.saturating_add(1u64 << 15)
}

/// The handle of connection `id`.
pub fn connection_handle(id: ArchId) -> Handle {
    Handle(super::ARCH_HANDLE_BASE.saturating_add(CONNECTION_HANDLE_OFFSET).saturating_add(u64::from(id.0)))
}

/// Whether `h` falls in the connection handle range.
pub fn is_connection_handle(h: Handle) -> bool {
    let lo = super::ARCH_HANDLE_BASE.saturating_add(CONNECTION_HANDLE_OFFSET);
    h.0 >= lo && h.0 < lo.saturating_add(1u64 << 15)
}

/// `el{n}`.
pub fn electrical_label(id: ArchId) -> String {
    format!("el{}", id.0)
}

/// `cn{n}`.
pub fn connection_label(id: ArchId) -> String {
    format!("cn{}", id.0)
}

/// Parse an electrical label `el{n}` into an `ArchId`.
pub fn parse_electrical_label(s: &str) -> Option<ArchId> {
    let s = s.trim();
    let digits = if s.starts_with("el") || s.starts_with("EL") { &s[2..] } else { s };
    u32::from_str_radix(digits, 10).ok().map(ArchId)
}

/// Parse a connection label `cn{n}` into an `ArchId`.
pub fn parse_connection_label(s: &str) -> Option<ArchId> {
    let s = s.trim();
    let digits = if s.starts_with("cn") || s.starts_with("CN") { &s[2..] } else { s };
    u32::from_str_radix(digits, 10).ok().map(ArchId)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn electrical_kinds_round_trip_their_keys() {
        let kinds = [
            ElectricalKind::Duplex,
            ElectricalKind::Gfci,
            ElectricalKind::Outlet240,
            ElectricalKind::SinglePole,
            ElectricalKind::ThreeWay,
            ElectricalKind::Dimmer,
        ];
        for k in kinds {
            assert_eq!(ElectricalKind::parse(k.key()), Some(k));
        }
        assert_eq!(ElectricalKind::parse("bogus"), None);
        assert_eq!(ElectricalKind::parse(""), None);
    }

    #[test]
    fn electrical_kind_keys_round_trip_all_twelve() {
        for k in ElectricalKind::ALL {
            assert_eq!(ElectricalKind::parse(k.key()), Some(k));
        }
        assert_eq!(ElectricalKind::parse("bogus"), None);
    }

    #[test]
    fn low_voltage_kinds_are_on_e_comm() {
        for k in [ElectricalKind::Data, ElectricalKind::Phone, ElectricalKind::Coax, ElectricalKind::Hdmi, ElectricalKind::Usb, ElectricalKind::Combo]
        {
            assert!(k.is_low_voltage());
            assert_eq!(k.layer(), "E-COMM");
            assert_eq!(k.default_height(), 0.3);
        }
    }

    #[test]
    fn plate_fields_default_to_one_toggle_gang_and_are_not_serialised() {
        let d = ElectricalDevice::default();
        assert_eq!(d.gangs, 1);
        assert_eq!(d.style, PlateStyle::Toggle);
        assert!(d.ports.is_empty());

        let json = serde_json::to_string(&d).unwrap();
        assert!(!json.contains("\"gangs\""));
        assert!(!json.contains("\"style\""));
        assert!(!json.contains("\"ports\""));

        let from: ElectricalDevice = serde_json::from_str(r#"{"kind":"duplex"}"#).unwrap();
        assert_eq!(from.gangs, 1);
        assert_eq!(from.style, PlateStyle::Toggle);
        assert!(from.ports.is_empty());

        let zero: ElectricalDevice = serde_json::from_str(r#"{"kind":"combo","gangs":0,"ports":["data"]}"#).unwrap();
        assert_eq!(zero.gangs, 1);
    }

    #[test]
    fn validate_plate_refuses_ports_without_combo_and_combo_without_ports() {
        let mut d = ElectricalDevice::default();
        d.kind = ElectricalKind::Duplex;
        d.ports.push(Port::Data);
        assert!(d.validate_plate().is_err());

        let mut combo = ElectricalDevice::default();
        combo.kind = ElectricalKind::Combo;
        assert!(combo.validate_plate().is_err());

        combo.ports = vec![Port::Data, Port::Hdmi, Port::Usb];
        assert!(combo.validate_plate().is_ok());
    }

    #[test]
    fn electrical_handles_and_labels_round_trip() {
        let id = ArchId(7);
        let h = electrical_handle(id);
        assert!(is_electrical_handle(h));
        assert_eq!(electrical_label(id), "el7");
        assert_eq!(parse_electrical_label("el7"), Some(id));
        assert_eq!(parse_electrical_label("EL7"), Some(id));
        assert_eq!(parse_electrical_label("bogus"), None);

        let cn_id = ArchId(3);
        let ch = connection_handle(cn_id);
        assert!(is_connection_handle(ch));
        assert_eq!(connection_label(cn_id), "cn3");
        assert_eq!(parse_connection_label("cn3"), Some(cn_id));
        assert_eq!(parse_connection_label("CN3"), Some(cn_id));
        assert_eq!(parse_connection_label("bogus"), None);

        // Ranges are disjoint.
        assert!(!is_electrical_handle(connection_handle(cn_id)));
        assert!(!is_connection_handle(electrical_handle(id)));
    }

    #[test]
    fn electrical_device_defaults_and_round_trip() {
        let d = ElectricalDevice::default();
        assert_eq!(d.id, ArchId(0));
        assert_eq!(d.kind, ElectricalKind::Duplex);
        assert_eq!(d.wall, ArchId(0));
        assert_eq!(d.side, WallSide::Left);
        assert_eq!(d.offset, 0.0);
        assert_eq!(d.height, 0.3);
        assert!(!d.counter);
        assert_eq!(d.level, 0);

        let json = serde_json::to_string(&d).unwrap();
        let back: ElectricalDevice = serde_json::from_str(&json).unwrap();
        assert_eq!(back, d);
    }

    #[test]
    fn connection_and_light_state_defaults_and_round_trip() {
        let c = Connection::default();
        assert_eq!(c.id, ArchId(0));
        assert_eq!(c.from, ArchId(0));
        assert!(c.to.is_empty());
        assert_eq!(c.bulge, 0.0);

        let json = serde_json::to_string(&c).unwrap();
        let back: Connection = serde_json::from_str(&json).unwrap();
        assert_eq!(back, c);

        let ls = LightState::default();
        assert!(ls.on);
        assert_eq!(ls.brightness, 1.0);

        let json = serde_json::to_string(&ls).unwrap();
        let back: LightState = serde_json::from_str(&json).unwrap();
        assert_eq!(back, ls);
    }

    #[test]
    fn handle_range_boundaries() {
        let el_base = super::super::ARCH_HANDLE_BASE + ELECTRICAL_HANDLE_OFFSET;
        let cn_base = super::super::ARCH_HANDLE_BASE + CONNECTION_HANDLE_OFFSET;

        // Electrical: id 0 is in range, id 32767 is in range, id 32768 is out
        assert!(is_electrical_handle(electrical_handle(ArchId(0))));
        assert!(is_electrical_handle(electrical_handle(ArchId(32767))));
        assert!(!is_electrical_handle(Handle(el_base + 32768)));

        // Connection: id 0 is in range, id 32767 is in range, id 32768 is out
        assert!(is_connection_handle(connection_handle(ArchId(0))));
        assert!(is_connection_handle(connection_handle(ArchId(32767))));
        assert!(!is_connection_handle(Handle(cn_base + 32768)));

        // Electrical and connection ranges are disjoint
        assert!(!is_electrical_handle(connection_handle(ArchId(0))));
        assert!(!is_connection_handle(electrical_handle(ArchId(0))));
    }

    #[test]
    fn label_parsing_edge_cases() {
        // Empty string
        assert_eq!(parse_electrical_label(""), None);
        assert_eq!(parse_connection_label(""), None);

        // Just prefix, no number
        assert_eq!(parse_electrical_label("el"), None);
        assert_eq!(parse_connection_label("cn"), None);

        // Whitespace
        assert_eq!(parse_electrical_label("  "), None);
        assert_eq!(parse_electrical_label("  el7  "), Some(ArchId(7)));

        // Negative number
        assert_eq!(parse_electrical_label("el-1"), None);

        // Very large number (overflow u32)
        assert_eq!(parse_electrical_label("el4294967296"), None);

        // Non-numeric suffix
        assert_eq!(parse_electrical_label("el7x"), None);

        // No prefix (just number)
        assert_eq!(parse_electrical_label("7"), Some(ArchId(7)));
        assert_eq!(parse_connection_label("3"), Some(ArchId(3)));
    }

    #[test]
    fn electrical_kind_edge_cases() {
        // parse with case variations (should fail - keys are lowercase)
        assert_eq!(ElectricalKind::parse("Duplex"), None);
        assert_eq!(ElectricalKind::parse("DUPLEX"), None);

        // is_switch
        assert!(!ElectricalKind::Duplex.is_switch());
        assert!(!ElectricalKind::Gfci.is_switch());
        assert!(!ElectricalKind::Outlet240.is_switch());
        assert!(ElectricalKind::SinglePole.is_switch());
        assert!(ElectricalKind::ThreeWay.is_switch());
        assert!(ElectricalKind::Dimmer.is_switch());

        // layer
        assert_eq!(ElectricalKind::Duplex.layer(), "E-POWR");
        assert_eq!(ElectricalKind::SinglePole.layer(), "E-LITE");

        // default_height
        assert_eq!(ElectricalKind::Duplex.default_height(), 0.3);
        assert_eq!(ElectricalKind::SinglePole.default_height(), 1.2);
    }

    #[test]
    fn light_set_round_trip() {
        let mut ls = LightSet::default();
        ls.name = "Evening".into();
        ls.lights.insert("lf0".into(), LightState { on: true, brightness: 1.0 });
        ls.lights.insert("lf1".into(), LightState { on: false, brightness: 0.0 });

        let json = serde_json::to_string(&ls).unwrap();
        let back: LightSet = serde_json::from_str(&json).unwrap();
        assert_eq!(back, ls);
        assert_eq!(back.lights.len(), 2);
    }
}
