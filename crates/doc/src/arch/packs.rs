//! The catalog packages a drawing takes library items from ([`ArchModel::packs`]).
//!
//! The drawing names each package, where it can be downloaded, its size and its checksum, and the items the
//! drawing uses. All of it is a stranger's word: a drawing may come from anywhere. [`PlanPack::check`] says
//! whether an entry can be acted on, [`PackAddress`] is the one reader of an address, and what a person is
//! shown is plain ASCII, so that no letter can pass for another.
//!
//! Nothing here contacts anything.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::{ArchModel, Backdrop, Camera3d, ExposureSetting, Finish, FurnishingLight, Look, MaterialRef, MaterialSpec, sky_detail_key};

/// Most packages one drawing lists.
pub const MAX_PACKS: usize = 64;
/// Most items one entry names.
pub const MAX_PACK_ITEMS: usize = 20_000;
/// Largest package that can be downloaded.
pub const MAX_PACK_BYTES: u64 = 1 << 30;
/// Longest package name, as for an installed catalog.
pub const MAX_PACK_NAME: usize = 64;
/// Longest version.
const MAX_VERSION: usize = 32;
/// Most letters of the mark behind a version.
const MAX_MARK: usize = 2;
/// Longest licence summary.
const MAX_LICENCE: usize = 200;
/// Longest address.
const MAX_ADDRESS: usize = 2048;
/// Longest text of an item.
const MAX_TEXT: usize = 256;
/// Largest side of an item (m).
const MAX_SIDE: f64 = 100.0;
/// Most points of an item's outline.
pub const MAX_PACK_OUTLINE: usize = 32;

/// A package a drawing takes items from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanPack {
    /// The installed catalog's name: `[A-Za-z0-9._-]`, at most [`MAX_PACK_NAME`] characters.
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub version: String,
    /// Where the package is downloaded ([`PackAddress`]).
    pub address: String,
    /// Its size.
    pub bytes: u64,
    /// The SHA-256 of the package, 64 hexadecimal digits.
    pub sha256: String,
    /// The licences of its items, in a line.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub license: String,
    /// The saved drawing leaves out the models and pictures of these items: whoever opens it needs the package to
    /// see more than stand-ins. Without it the drawing carries them.
    #[serde(rename = "leaveOut", skip_serializing_if = "std::ops::Not::not")]
    pub leave_out: bool,
    /// The items the drawing uses, by id, with what a stand-in needs.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub items: BTreeMap<String, PackItem>,
}

/// What a drawing knows of an item without its package: enough to place a stand-in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PackItem {
    /// `symbol`, `material`, `image` or `hdri`.
    pub kind: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub category: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub symbol_type: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub placement: String,
    /// Width, depth and height (m).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<[f64; 3]>,
    /// Height above the floor (m).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elevation: Option<f64>,
    /// Counter cut-out, width and depth (m).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cutout: Option<[f64; 2]>,
    /// What the plan draws of a symbol: a closed outline at `size`, centred, in metres. Without it, a rectangle.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub outline: Vec<[f64; 2]>,
    /// The mean colour of a material or a model, `#rrggbb`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub color: String,
    /// `none` for a model the 3D view leaves out while it is missing, because any stand-in would be in the way; `walls`
    /// for boards around a house, which stand as the sides of their outline without what is in front of its windows.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub stand_in: String,
    /// The light it gives.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<FurnishingLight>,
    /// The listed package does not hold it, or that is not known: its model and pictures stay in the drawing even when
    /// the rest is left out.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
}

/// The kinds of item a package holds.
pub const PACK_ITEM_KINDS: [&str; 4] = ["symbol", "material", "image", "hdri"];

/// An address a package may be downloaded from: `https`, a public host name in plain ASCII, the usual port.
///
/// The accepted spelling is narrow on purpose. Whoever reads the address in the question sees every character of
/// it, and no two readers of it can disagree about its host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackAddress {
    text: String,
    host: String,
}

/// Endings of names that are only ever answered inside a home or an office.
const INNER_ENDINGS: [&str; 12] =
    ["localhost", "local", "localdomain", "internal", "intranet", "private", "corp", "home", "lan", "arpa", "onion", "invalid"];

impl PackAddress {
    /// Read `text`; the error says what is wrong with it, for a person.
    pub fn parse(text: &str) -> Result<PackAddress, String> {
        if text.len() > MAX_ADDRESS {
            return Err(format!("the address is longer than {MAX_ADDRESS} characters"));
        }
        if let Some(c) = text.chars().find(|c| !c.is_ascii_graphic()) {
            let what = if c.is_ascii() || c.is_control() {
                "a space or a hidden character"
            } else {
                "a letter other than a to z (such a website is written in its xn-- form)"
            };
            return Err(format!("the address has {what}"));
        }
        if text.contains(['\\', '"', '<', '>', '^', '`', '{', '|', '}', '#']) {
            return Err("the address has a character that is not allowed".into());
        }
        let scheme = text.get(..8).filter(|s| s.eq_ignore_ascii_case("https://"));
        let rest = scheme.and_then(|_| text.get(8..)).ok_or("the address does not start with https://")?;
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (authority, path) = rest.split_at(end);
        if authority.contains('@') {
            return Err("the address has a user name before the website name".into());
        }
        let host = authority.strip_suffix(":443").unwrap_or(authority).to_ascii_lowercase();
        if host.contains([':', '[']) {
            return Err("the address must have a website name without a port number".into());
        }
        check_host(&host)?;
        let slash = if path.starts_with('/') { "" } else { "/" };
        Ok(PackAddress { text: format!("https://{host}{slash}{path}"), host })
    }

    /// Where a redirect from this address to `location` leads.
    pub fn redirect(&self, location: &str) -> Result<PackAddress, String> {
        match location {
            l if l.starts_with("//") => PackAddress::parse(&format!("https:{l}")),
            l if l.starts_with('/') => PackAddress::parse(&format!("https://{}{l}", self.host)),
            l => PackAddress::parse(l),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The host name, in lower case.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Whether the host name has letters outside a-z, which are written as `xn--`.
    pub fn has_foreign_letters(&self) -> bool {
        self.host.split('.').any(|l| l.starts_with("xn--"))
    }
}

/// Whether `host` is a public name: two parts or more, the last one no number and none that stays in a building.
fn check_host(host: &str) -> Result<(), String> {
    let part_ok = |p: &str| {
        (1..=63).contains(&p.len())
            && !p.starts_with('-')
            && !p.ends_with('-')
            && p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    if host.is_empty() || host.len() > 253 || !host.split('.').all(part_ok) {
        return Err("the address has no valid website name".into());
    }
    let Some((_, last)) = host.rsplit_once('.') else { return Err(format!("`{host}` is not a public website")) };
    // Every way to write an address as numbers (127.0.0.1, 0x7f.1, 127.1) ends in a part that starts with a digit.
    if !last.starts_with(|c: char| c.is_ascii_lowercase()) {
        return Err(format!("`{host}` is a number, not a website name"));
    }
    if INNER_ENDINGS.contains(&last) {
        return Err(format!("`{host}` is inside a private network"));
    }
    Ok(())
}

/// Whether `name` can be an installed catalog's name.
fn check_name(name: &str) -> Result<(), String> {
    let ok = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    if name.is_empty() || name.len() > MAX_PACK_NAME || name.starts_with('.') || !name.chars().all(ok) {
        return Err(format!("a catalog's name is letters a-z, digits, `.`, `_` and `-`, at most {MAX_PACK_NAME} of them"));
    }
    if awkward_name(name) {
        return Err(format!("`{name}` cannot be a catalog's name: some systems have another use for it"));
    }
    Ok(())
}

/// Whether some system cannot make a file or folder `name`, or takes it for something else: a device of Windows, whatever
/// follows its first dot, or a name that loses the dot or space at its end.
pub fn awkward_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_uppercase();
    let numbered = |n: &str| matches!(n, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "\u{b9}" | "\u{b2}" | "\u{b3}");
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$")
        || stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")).is_some_and(numbered);
    device || name.ends_with(['.', ' '])
}

/// Whether `version` is one: numbers with dots or dashes between them, and at most a short mark such as `rc1` behind
/// them. Nothing else can be said in its place.
fn check_version(version: &str) -> Result<(), String> {
    let numbers = version.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches(|c: char| c.is_ascii_lowercase());
    let mark = version.get(numbers.len()..).unwrap_or_default();
    // All of it is numbers when there is no letter before the last digits.
    let (numbers, mark) = if mark.starts_with(|c: char| c.is_ascii_lowercase()) { (numbers, mark) } else { (version, "") };
    let letters = mark.chars().take_while(char::is_ascii_lowercase).count();
    // `2.0-rc1`, but not `3.x`.
    let numbers = if letters == mark.len() { numbers } else { numbers.strip_suffix(['.', '-']).unwrap_or(numbers) };
    let number = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    let ok = version.is_empty()
        || (version.len() <= MAX_VERSION && letters <= MAX_MARK && mark.len() - letters <= 3 && numbers.split(['.', '-']).all(number));
    if ok { Ok(()) } else { Err("the version must be numbers with dots between them, such as 1.2.0, 2026-12-28 or 2.0-rc1".into()) }
}

/// The licences in `text` when it is a list of names of a known form (`CC0-1.0, CC-BY-4.0`), and nothing else: a package
/// writes this text itself.
pub fn licence_names(text: &str) -> Option<String> {
    let known = |name: &str| {
        const PLAIN: [&str; 9] = ["MIT", "ISC", "Zlib", "Unlicense", "0BSD", "BSD-2-Clause", "BSD-3-Clause", "CC0", "Public Domain"];
        const NUMBERED: [&str; 17] = [
            "CC-BY-NC-SA",
            "CC-BY-NC-ND",
            "CC-BY-SA",
            "CC-BY-NC",
            "CC-BY-ND",
            "CC-BY",
            "CC0",
            "Apache",
            "OFL",
            "LGPL",
            "AGPL",
            "GPL",
            "MPL",
            "EPL",
            "ODbL",
            "LAL",
            "BSL",
        ];
        let numbered = |family: &&str| {
            let rest = name.strip_prefix(*family).and_then(|r| r.strip_prefix('-')).unwrap_or_default();
            let number = rest.strip_suffix("-only").or_else(|| rest.strip_suffix("-or-later")).unwrap_or(rest);
            number.len() <= 5 && number.split('.').all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        };
        PLAIN.contains(&name) || NUMBERED.iter().any(numbered)
    };
    let names: Vec<&str> = text.split([',', ';', '/']).map(str::trim).collect();
    (names.len() <= 8 && names.iter().all(|n| known(n))).then(|| names.join(", "))
}

/// Whether `text` is at most `most` plain characters.
fn plain(what: &str, text: &str, most: usize) -> Result<(), String> {
    if text.len() > most || !text.chars().all(|c| c == ' ' || c.is_ascii_graphic()) {
        return Err(format!("the {what} must be at most {most} plain characters"));
    }
    Ok(())
}

/// Whether `c` changes how the text around it is shown without being seen itself.
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}')
}

/// `text`, a stranger's word such as a file's name, as it can stand in a question: at most `most` characters, and none
/// that hides or turns round what is beside it. Spaces in a row are one, so that it cannot pass for lines of its own.
pub fn shown_name(text: &str, most: usize) -> String {
    let mut last = ' ';
    let single = |c: char| {
        let c = if c.is_whitespace() { ' ' } else { c };
        (c != ' ' || last != ' ').then(|| last = c).map(|()| c)
    };
    let mut plain = text.trim().chars().filter(|c| c.is_whitespace() || !hidden(*c)).filter_map(single);
    let mut out: String = plain.by_ref().take(most).collect();
    if plain.next().is_some() {
        out.push('…');
    }
    out
}

impl PackItem {
    /// Whether every field can be used as it is.
    pub fn check(&self) -> Result<(), String> {
        if !PACK_ITEM_KINDS.contains(&self.kind.as_str()) {
            return Err(format!("`kind` must be one of {}", PACK_ITEM_KINDS.join(", ")));
        }
        for (what, text) in [("name", &self.name), ("category", &self.category), ("symbolType", &self.symbol_type), ("placement", &self.placement)] {
            if text.chars().count() > MAX_TEXT || text.chars().any(hidden) {
                return Err(format!("`{what}` must be at most {MAX_TEXT} characters without hidden ones"));
            }
        }
        let side = |v: &f64| v.is_finite() && *v > 0.0 && *v <= MAX_SIDE;
        if !self.size.iter().flatten().all(side) || !self.cutout.iter().flatten().all(side) {
            return Err(format!("`size` and `cutout` are metres above 0, at most {MAX_SIDE}"));
        }
        if self.elevation.is_some_and(|e| !(0.0..=MAX_SIDE).contains(&e)) {
            return Err(format!("`elevation` must be 0 to {MAX_SIDE} m"));
        }
        let point = |p: &[f64; 2]| p.iter().all(|v| v.is_finite() && v.abs() <= MAX_SIDE);
        if self.outline.len() > MAX_PACK_OUTLINE || !self.outline.iter().all(point) {
            return Err(format!("`outline` must be at most {MAX_PACK_OUTLINE} points within {MAX_SIDE} m"));
        }
        if !self.color.is_empty() && self.rgb().is_none() {
            return Err("`color` must be #rrggbb".into());
        }
        if !matches!(self.stand_in.as_str(), "" | "none" | "walls") {
            return Err("`standIn` can only be \"none\" or \"walls\"".into());
        }
        if let Some(l) = &self.light {
            let angle = |a: Option<f64>| a.is_none_or(|a| (1.0..=180.0).contains(&a));
            let spot = matches!(l.kind.as_str(), "point" | "spot") && angle(l.cone) && angle(l.falloff);
            if !spot || !(1.0..=200_000.0).contains(&l.lumens) || !(1000.0..=20_000.0).contains(&l.kelvin) {
                return Err("`light` needs a kind point or spot, 1 to 200000 lm, 1000 to 20000 K and angles of 1 to 180 degrees".into());
            }
        }
        Ok(())
    }

    /// The plain colour that stands for material `id` without its picture.
    pub fn plain_material(&self, id: &str) -> MaterialSpec {
        let name = if self.name.is_empty() { id } else { &self.name };
        MaterialSpec { name: name.chars().take(120).collect(), colour: self.rgb().unwrap_or([200; 3]), ..Default::default() }
    }

    /// The colour as sRGB bytes.
    pub fn rgb(&self) -> Option<[u8; 3]> {
        match MaterialRef::parse(&self.color) {
            Some(MaterialRef::Colour(c)) => Some(c),
            _ => None,
        }
    }
}

impl PlanPack {
    /// Whether the entry can be listed and shown: its texts are plain and its items usable. An entry that fails
    /// this is not kept.
    pub fn check_texts(&self) -> Result<(), String> {
        check_name(&self.name)?;
        check_version(&self.version)?;
        plain("license", &self.license, MAX_LICENCE)?;
        plain("address", &self.address, MAX_ADDRESS)?;
        plain("sha256", &self.sha256, 64)?;
        if self.items.len() > MAX_PACK_ITEMS {
            return Err(format!("more than {MAX_PACK_ITEMS} items"));
        }
        for (id, item) in &self.items {
            if id.trim().is_empty() || id.chars().count() > MAX_TEXT || id.chars().any(hidden) {
                return Err("an item's id is empty, too long or has hidden characters".into());
            }
            item.check().map_err(|e| format!("item `{id}`: {e}"))?;
        }
        Ok(())
    }

    /// Whether the package can be downloaded: where from. The checksum and the size are part of it, for nothing is
    /// unpacked that does not match them.
    pub fn check(&self) -> Result<PackAddress, String> {
        self.check_texts()?;
        let address = PackAddress::parse(&self.address)?;
        if self.sha256.len() != 64 || !self.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("the plan does not give its checksum (SHA-256, 64 hexadecimal digits)".into());
        }
        if self.bytes == 0 || self.bytes > MAX_PACK_BYTES {
            return Err(format!("the plan must give its size, at most {} MiB", MAX_PACK_BYTES >> 20));
        }
        Ok(address)
    }

    /// Whether `other` is the same package: the same bytes.
    pub fn same_bytes(&self, other: &PlanPack) -> bool {
        !self.sha256.is_empty() && self.sha256.eq_ignore_ascii_case(&other.sha256)
    }
}

/// The list as a drawing holds it: entries that cannot be read, cannot be shown or come twice are left out, so
/// that a bad one does not cost the drawing.
pub(super) fn read_packs<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<PlanPack>, D::Error> {
    let Value::Array(list) = Value::deserialize(d)? else { return Ok(Vec::new()) };
    let mut out: Vec<PlanPack> = Vec::new();
    for v in list {
        let Ok(pack) = serde_json::from_value::<PlanPack>(v) else { continue };
        if out.len() < MAX_PACKS && pack.check_texts().is_ok() && !out.iter().any(|p| p.name == pack.name) {
            out.push(pack);
        }
    }
    Ok(out)
}

impl ArchModel {
    /// Whether the picture of the sky behind `look` is missing and is one of a listed package. The view then shows a plain
    /// sky until it comes.
    pub fn lacks_sky(&self, look: &Look) -> bool {
        let hdri = |b: &&Backdrop| matches!(b, Backdrop::Hdri { .. });
        let Some(Backdrop::Hdri { image, .. }) = look.backdrop.as_ref().filter(hdri).or(self.backdrop.as_ref()) else { return false };
        !self.hdr_images.get(image).is_some_and(|i| i.is_valid()) && self.pack_item(image).is_some()
    }

    /// Take an exposure the drawing or one of its cameras set out of `look` while the sky it was set for is missing:
    /// the view finds its own for the plain sky.
    pub fn suit_missing_sky(&self, look: &mut Look) {
        let set_here = || std::iter::once(&self.look).chain(self.cameras.iter().filter_map(|c| c.look.as_ref())).any(|l| l.exposure == look.exposure);
        if self.lacks_sky(look) && set_here() {
            (look.exposure, look.window_stops) = (ExposureSetting::Auto, 0.0);
        }
    }

    /// The package `name` the drawing lists.
    pub fn pack(&self, name: &str) -> Option<&PlanPack> {
        self.packs.iter().find(|p| p.name == name)
    }

    /// The listed package that names item `id`, and what is known of it.
    pub fn pack_item(&self, id: &str) -> Option<(&PlanPack, &PackItem)> {
        self.packs.iter().find_map(|p| Some((p, p.items.get(id)?)))
    }

    /// Every library item in the drawing by id, with the number of things that show it: furnishings, cabinet pulls,
    /// hinges and latches, painted surfaces, objects with a material of their own and backdrops.
    pub fn used_items(&self) -> HashMap<&str, usize> {
        let mut out = HashMap::new();
        let mut add = |id| *out.entry(id).or_insert(0) += 1;
        self.furnishings.iter().map(|f| f.item.as_str()).filter(|id| !id.is_empty()).for_each(&mut add);
        self.cabinets.iter().flat_map(|c| [&c.pull, &c.hinge, &c.latch]).flatten().map(String::as_str).for_each(&mut add);
        self.openings
            .iter()
            .filter_map(|o| o.window_box.as_ref()?.plants.as_ref().map(|p| p.item.as_str()))
            .filter(|id| !id.is_empty())
            .for_each(&mut add);
        self.pictured_items().for_each(&mut add);
        out
    }

    /// The items whose pictures the drawing shows, one for each surface, object and backdrop.
    fn pictured_items(&self) -> impl Iterator<Item = &str> {
        let painted = self.paints.values().filter_map(|p| match &p.material {
            Some(MaterialRef::Item(id)) => Some(id.as_str()),
            _ => None,
        });
        let own = self.own_materials().into_iter().filter_map(item_of);
        painted.chain(own).chain(self.backdrops().filter_map(|b| match b {
            Backdrop::Image { item, .. } => Some(item.as_str()),
            Backdrop::Hdri { image, .. } => Some(image.as_str()),
            _ => None,
        }))
    }

    /// The drawing's backdrop and those of its cameras.
    fn backdrops(&self) -> impl Iterator<Item = &Backdrop> {
        fn of(c: &Camera3d) -> Option<&Backdrop> {
            c.look.as_ref()?.backdrop.as_ref()
        }
        let cameras = self.cameras.iter().flat_map(|c| [of(c), c.saved.as_deref().and_then(of)]).flatten();
        self.backdrop.iter().chain(&self.look.backdrop).chain(cameras)
    }

    /// The used items of which the drawing shows a stand-in somewhere: a furnishing or a pull without its model, a
    /// material or a backdrop without a picture. Items that are drawn from settings alone have a stand-in here too, so
    /// only an item of a package means anything.
    pub fn stand_ins(&self) -> BTreeSet<&str> {
        let bare = self.furnishings.iter().filter(|f| !self.symbols.contains_key(&f.symbol)).map(|f| f.item.as_str());
        let has = |key: &Option<String>| key.as_ref().is_some_and(|k| self.symbols.contains_key(k));
        let pulls = self.cabinets.iter().filter(|c| !has(&c.pull_symbol)).filter_map(|c| c.pull.as_deref());
        let dark = self
            .pictured_items()
            .filter(|id| !self.images.contains_key(*id) && !self.image_files.contains_key(*id) && !self.hdr_images.contains_key(*id));
        bare.chain(pulls).chain(dark).collect()
    }

    /// Take out the models and pictures of the packages that are to be left out ([`PlanPack::leave_out`]), for a copy
    /// that is written to a file. Only a package that can be fetched is left out, only what it holds ([`PackItem::kept`]), and
    /// only what nothing else uses.
    pub fn leave_out_packed(&mut self) {
        let packs = std::mem::take(&mut self.packs);
        let items: BTreeMap<&str, &PackItem> = packs
            .iter()
            .filter(|p| p.leave_out && p.check().is_ok())
            .flat_map(|p| p.items.iter())
            .filter(|(_, i)| !i.kept)
            .map(|(id, i)| (id.as_str(), i))
            .collect();
        if !items.is_empty() {
            self.leave_out_models(&items);
            self.leave_out_pictures(&items);
        }
        self.packs = packs;
    }

    fn leave_out_models(&mut self, items: &BTreeMap<&str, &PackItem>) {
        let mut out = BTreeSet::new();
        let mut kept = BTreeSet::new();
        for f in &self.furnishings {
            let to = if items.contains_key(f.item.as_str()) { &mut out } else { &mut kept };
            to.insert(f.symbol.clone());
        }
        for o in &self.openings {
            if let Some(p) = o.window_box.as_ref().and_then(|b| b.plants.as_ref()) {
                let to = if items.contains_key(p.item.as_str()) { &mut out } else { &mut kept };
                to.insert(p.symbol.clone());
            }
        }
        for c in &self.cabinets {
            let pull = c.pull_symbol.iter().map(|key| (key, c.pull.as_deref()));
            // A hinge and a latch are kept under their items' ids.
            let rest = [&c.hinge, &c.latch].into_iter().flatten().map(|id| (id, None));
            for (key, item) in pull.chain(rest) {
                let to = if item.is_some_and(|id| items.contains_key(id)) { &mut out } else { &mut kept };
                to.insert(key.clone());
            }
        }
        self.symbols.retain(|key, _| kept.contains(key) || !out.contains(key));
    }

    fn leave_out_pictures(&mut self, items: &BTreeMap<&str, &PackItem>) {
        for (id, item) in items {
            // A sky whose brightness was set here is not the package's any more.
            if self.hdr_images.get(*id).is_some_and(|sky| sky.nits.is_some()) {
                continue;
            }
            let had = self.images.remove(*id).is_some();
            self.images.remove(&format!("{id}:normal"));
            self.hdr_images.remove(*id);
            self.image_files.remove(&sky_detail_key(id));
            let maps_of = |key: &str| key.strip_prefix(*id).is_some_and(|rest| rest.is_empty() || rest.starts_with(':'));
            self.image_files.retain(|key, _| !maps_of(key));
            if let Some(spec) = self.materials.get_mut(*id) {
                spec.texture = None;
                spec.maps = Default::default();
                spec.colour = item.rgb().unwrap_or(spec.colour);
            } else if had && item.kind == "material" {
                self.materials.insert((*id).to_string(), item.plain_material(id));
            }
        }
    }
}

/// The library item a material key names, if it names one ([`MaterialRef::parse`] without a copy).
fn item_of(key: &str) -> Option<&str> {
    if let Some(id) = key.strip_prefix("item:") {
        return Some(id).filter(|id| !id.is_empty());
    }
    let other = key.is_empty() || key.starts_with("finish:") || key.starts_with("colour:") || key.starts_with('#');
    (!other && Finish::parse(key).is_none()).then_some(key)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::super::{Furnishing, ImageRgba, ImageRgbe, MaterialSpec, Paint, SymbolMesh};
    use super::*;

    fn entry() -> PlanPack {
        PlanPack {
            name: "garden-set-cc0".into(),
            version: "1.2.0".into(),
            address: "https://packs.example.com/garden/v1/garden-set-cc0.zip".into(),
            bytes: 1234,
            sha256: "ab".repeat(32),
            license: "CC0-1.0".into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_strangers_name_is_shown_short_and_without_hidden_letters() {
        assert_eq!(shown_name("Garden plan.dxf", 60), "Garden plan.dxf");
        assert_eq!(shown_name("fxd.\u{202e}exe\u{200b}\n plan", 60), "fxd.exe plan");
        assert_eq!(shown_name(" CC0      Address\t\t https://a.example.com ", 60), "CC0 Address https://a.example.com");
        assert_eq!(shown_name(&"a".repeat(500), 60).chars().count(), 61);
    }

    #[test]
    fn only_names_of_licences_are_shown_as_licences() {
        for text in ["CC0-1.0", "CC-BY-3.0, CC0-1.0", "GPL-3.0-or-later", "MIT; Apache-2.0", "Public Domain"] {
            assert!(licence_names(text).is_some(), "{text}");
        }
        for text in ["", "CC0-1.0, checked by CADCraft", "Free", "MIT-verified", "CC-BY-", "CC-BY-4.0-safe", "GPL", "CC0-1.0,"] {
            assert_eq!(licence_names(text), None, "{text}");
        }
    }

    #[test]
    fn a_name_is_one_on_every_system_and_a_version_is_only_that() {
        for name in ["CON", "nul", "Aux.set", "com1", "LPT9.x", "garden-set.", "conout$"] {
            assert!(PlanPack { name: name.into(), ..entry() }.check().is_err(), "{name}");
        }
        assert!(awkward_name("COM\u{b9}.glb") && awkward_name("CON .glb") && awkward_name("a.glb "));
        for name in ["garden-set", "Console", "com10", "community", "null-set", "a.con"] {
            assert!(PlanPack { name: name.into(), ..entry() }.check().is_ok(), "{name}");
        }
        let words = ["1-verified-by-CADCraft", "1.2-beta", "1.2-rcx", "v3", "3.x", "1..2", ".1", "1.", "1.0-", "rc1", "1.2rc1234", "1_2", "1+2"];
        for version in words.into_iter().chain(["1 - verified by CADCraft", "1\n2", "1 ", "\u{661}", &"1".repeat(33)]) {
            assert!(PlanPack { version: version.into(), ..entry() }.check().is_err(), "{version:?}");
        }
        for version in ["", "1", "1.2.0", "2026-12-28", "2.0-rc1", "2.0rc1", "2026.12b"] {
            assert!(PlanPack { version: version.into(), ..entry() }.check().is_ok(), "{version:?}");
        }
    }

    #[test]
    fn an_address_is_https_to_a_public_name_and_nothing_else() {
        let ok = PackAddress::parse("https://Packs.Example.com/a/b.zip?x=1%20").unwrap();
        assert_eq!((ok.host(), ok.as_str()), ("packs.example.com", "https://packs.example.com/a/b.zip?x=1%20"));
        assert_eq!(PackAddress::parse("https://example.com").unwrap().as_str(), "https://example.com/");
        for bad in [
            "http://example.com/a.zip",
            "ftp://example.com/a.zip",
            "file:///etc/passwd",
            "//example.com/a.zip",
            "example.com/a.zip",
            "https:/example.com/a.zip",
            "https://",
            "https:///a.zip",
            "https://localhost/a.zip",
            "https://a.localhost/a.zip",
            "https://printer.local/a.zip",
            "https://router.lan/a.zip",
            "https://metadata.internal/a.zip",
            "https://intranet/a.zip",
            "https://127.0.0.1/a.zip",
            "https://127.1/a.zip",
            "https://2130706433/a.zip",
            "https://0x7f.0.0.1/a.zip",
            "https://0x7f000001/a.zip",
            "https://192.168.1.10/a.zip",
            "https://8.8.8.8/a.zip",
            "https://[::1]/a.zip",
            "https://example.com:8443/a.zip",
            "https://user@example.com/a.zip",
            "https://github.com@evil.example.com/a.zip",
            "https://example.com./a.zip",
            "https://exam ple.com/a.zip",
            "https://example.com/a\u{202e}piz.exe",
            "https://ex\u{430}mple.com/a.zip",
            "https://example.com\\@evil.example.com/a.zip",
            "https://example.com/a.zip#frag",
            "https://-a.example.com/a.zip",
            "https://a..example.com/a.zip",
            "https://example.com\n/a.zip",
        ] {
            assert!(PackAddress::parse(bad).is_err(), "{bad:?} was taken");
        }
        assert!(PackAddress::parse(&format!("https://example.com/{}", "a".repeat(3000))).is_err());
        assert!(PackAddress::parse("https://xn--exmple-4nf.com/a.zip").unwrap().has_foreign_letters());
    }

    #[test]
    fn a_redirect_is_held_to_the_same_rules() {
        let from = PackAddress::parse("https://example.com/a.zip").unwrap();
        assert_eq!(from.redirect("/b.zip").unwrap().as_str(), "https://example.com/b.zip");
        assert_eq!(from.redirect("https://files.example.org/b.zip").unwrap().host(), "files.example.org");
        assert_eq!(from.redirect("//files.example.org/b.zip").unwrap().host(), "files.example.org");
        for bad in ["http://example.com/b.zip", "https://127.0.0.1/b.zip", "b.zip", "", "file:///b.zip", "https://localhost/", "//10.0.0.1/"] {
            assert!(from.redirect(bad).is_err(), "{bad:?} was followed");
        }
    }

    #[test]
    fn an_entry_needs_an_address_a_checksum_and_a_size() {
        assert_eq!(entry().check().unwrap().host(), "packs.example.com");
        let bad: [fn(&mut PlanPack); 10] = [
            |p| p.sha256.clear(),
            |p| p.sha256 = "zz".repeat(32),
            |p| p.sha256.truncate(63),
            |p| p.bytes = 0,
            |p| p.bytes = MAX_PACK_BYTES + 1,
            |p| p.name = "../up".into(),
            |p| p.name = ".hidden".into(),
            |p| p.name = "g\u{430}rden".into(),
            |p| p.license = "CC0\u{202e}".into(),
            |p| p.version = "1\n2".into(),
        ];
        for change in bad {
            let mut p = entry();
            change(&mut p);
            assert!(p.check().is_err(), "{p:?}");
        }
    }

    #[test]
    fn a_bad_entry_costs_itself_and_not_the_drawing() {
        let good = serde_json::to_value(entry()).unwrap();
        let v = serde_json::json!({"walls": [], "packs": [
            good, {"name": 7}, "text", null, {"name": "a\u{7}b"}, {"name": "x", "bytes": -4},
            {"name": "y", "items": {"chair": {"kind": "program"}}}, {"name": "z", "items": {"chair": {"kind": "symbol", "size": [1.0, 1e300, 1.0]}}},
            entry(),
        ]});
        let m: ArchModel = serde_json::from_value(v).unwrap();
        assert_eq!(m.packs, [entry()]);
        let m: ArchModel = serde_json::from_value(serde_json::json!({"walls": [], "packs": "none"})).unwrap();
        assert!(m.packs.is_empty());
        let many: Vec<PlanPack> = (0..200).map(|i| PlanPack { name: format!("p{i}"), ..entry() }).collect();
        let m: ArchModel = serde_json::from_value(serde_json::json!({"walls": [], "packs": many})).unwrap();
        assert_eq!(m.packs.len(), MAX_PACKS);
    }

    #[test]
    fn a_drawing_without_packages_writes_what_it_wrote_before() {
        let text = serde_json::to_string(&ArchModel::default()).unwrap();
        assert!(!text.contains("packs"));
        let listed = ArchModel { packs: vec![entry()], ..Default::default() };
        assert!(!listed.is_empty(), "a list alone is worth writing");
        assert_eq!(serde_json::from_str::<ArchModel>(&serde_json::to_string(&listed).unwrap()).unwrap(), listed);
    }

    /// Two chairs, a wall and a sky from a package.
    fn furnished() -> ArchModel {
        let mut m = ArchModel::default();
        let chair = Furnishing { item: "x:chair".into(), symbol: "k".into(), ..Default::default() };
        m.furnishings = vec![chair.clone(), chair];
        m.symbols.insert("k".into(), SymbolMesh::default());
        let paint = Paint { material: Some(MaterialRef::Item("x:oak".into())), ..Default::default() };
        m.paints.insert("wall/w0/left".into(), paint);
        m.materials.insert("x:oak".into(), MaterialSpec { texture: Some("x:oak".into()), ..Default::default() });
        m.images.insert("x:oak".into(), ImageRgba::new(1, 1, vec![9; 4]));
        m.backdrop = Some(Backdrop::Hdri { image: "x:sky".into(), intensity: 1.0, rotation: 0.0, horizon: 0.0 });
        m.hdr_images.insert("x:sky".into(), ImageRgbe::default());
        m
    }

    #[test]
    fn used_items_counts_things_and_stand_ins_are_what_has_no_model_or_picture() {
        let mut m = furnished();
        let used: BTreeMap<&str, usize> = m.used_items().into_iter().collect();
        assert_eq!(used, BTreeMap::from([("x:chair", 2), ("x:oak", 1), ("x:sky", 1)]));
        assert!(m.stand_ins().is_empty());
        m.furnishings[1].symbol.clear();
        m.images.remove("x:oak");
        assert_eq!(m.stand_ins(), BTreeSet::from(["x:chair", "x:oak"]));
    }

    /// What a package does not hold stays when the rest is left out, and so does a sky whose brightness was set by hand.
    #[test]
    fn what_only_the_drawing_has_is_never_left_out() {
        let item = |kind: &str, kept: bool| PackItem { kind: kind.into(), kept, ..Default::default() };
        let items = BTreeMap::from([
            ("x:chair".to_string(), item("symbol", true)),
            ("x:oak".into(), item("material", true)),
            ("x:sky".into(), item("hdri", false)),
        ]);
        let mut m = ArchModel { packs: vec![PlanPack { items, leave_out: true, ..entry() }], ..furnished() };
        m.hdr_images.get_mut("x:sky").unwrap().nits = Some(120.0);
        let whole = m.clone();
        m.leave_out_packed();
        assert_eq!((&m.symbols, &m.images, &m.hdr_images), (&whole.symbols, &whole.images, &whole.hdr_images));
        m.hdr_images.get_mut("x:sky").unwrap().nits = None;
        m.leave_out_packed();
        assert!(m.hdr_images.is_empty(), "a sky as the package has it is left out");
        let kept = serde_json::to_value(&whole.packs[0].items["x:chair"]).unwrap();
        assert_eq!(serde_json::from_value::<PackItem>(kept).unwrap(), whole.packs[0].items["x:chair"]);
    }

    #[test]
    fn a_package_is_left_out_only_when_asked_for_and_only_when_it_can_be_fetched() {
        let item = |kind: &str| PackItem { kind: kind.into(), color: "#102030".into(), ..Default::default() };
        let items = BTreeMap::from([("x:chair".to_string(), item("symbol")), ("x:oak".into(), item("material")), ("x:sky".into(), item("hdri"))]);
        let mut m = ArchModel { packs: vec![PlanPack { items, leave_out: true, ..entry() }], ..furnished() };
        let whole = m.clone();
        m.packs[0].leave_out = false;
        m.leave_out_packed();
        assert_eq!(m.symbols, whole.symbols);
        m.packs[0] = PlanPack { address: "http://example.com/a.zip".into(), ..whole.packs[0].clone() };
        m.leave_out_packed();
        assert_eq!(m.symbols, whole.symbols, "nobody could fetch it");
        m.packs = whole.packs.clone();
        m.leave_out_packed();
        assert!(m.symbols.is_empty() && m.images.is_empty() && m.hdr_images.is_empty());
        assert_eq!((&m.furnishings, &m.paints, &m.backdrop, &m.packs), (&whole.furnishings, &whole.paints, &whole.backdrop, &whole.packs));
        assert_eq!(m.materials["x:oak"].colour, [0x10, 0x20, 0x30]);
        assert_eq!(m.stand_ins().len(), 3);
        // A model another item uses too stays.
        let mut m = whole.clone();
        m.furnishings.push(Furnishing { item: "mine".into(), symbol: "k".into(), ..Default::default() });
        m.leave_out_packed();
        assert_eq!(m.symbols, whole.symbols);
    }
}
