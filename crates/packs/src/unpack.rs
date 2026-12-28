//! Unpacks a package into a folder, or refuses it.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

use cadcraft_engine::library::catalog::{MAX_CATALOG_BYTES, MAX_ITEM_FILE_BYTES, join_relative, safe_relative};
use zip::CompressionMethod;
use zip::read::{ZipArchive, ZipFile};

use crate::{FetchError, Progress};

/// The kinds of file a package holds beside its `catalog.json`: models, pictures and the text of licences.
const KINDS: [&str; 7] = ["glb", "png", "jpg", "jpeg", "hdr", "md", "txt"];
/// Largest text file.
const MAX_TEXT_BYTES: u64 = 4 << 20;
/// Most bytes the archive's own list of files may take to read.
const MAX_LIST_BYTES: u64 = 16 << 20;

/// How much a package may unpack to.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub files: usize,
    /// All files together.
    pub bytes: u64,
    /// How many times larger than packed a file over [`Limits::small`] may be.
    pub ratio: u64,
    pub small: u64,
}

impl Default for Limits {
    fn default() -> Self {
        // A catalog has at most 20,000 items; a scanned material has six files.
        Limits { files: 60_000, bytes: 4 << 30, ratio: 200, small: 1 << 20 }
    }
}

/// Reads as the file does, until a set number of bytes was read: the list of a hostile archive ends there and not in
/// the machine's memory.
struct Metered<R> {
    from: R,
    left: u64,
}

impl<R: Read> Read for Metered<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.from.read(buf)?;
        self.left = self.left.checked_sub(n as u64).ok_or_else(|| std::io::Error::other("its list of files is too long"))?;
        Ok(n)
    }
}

impl<R: Seek> Seek for Metered<R> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.from.seek(to)
    }
}

fn refused(why: impl std::fmt::Display) -> FetchError {
    FetchError::Refused(format!("the package is not well formed: {why}"))
}

/// Unpack the archive `file` into the new folder `into`. Every entry is looked at before the first is written.
pub fn unpack(file: &Path, into: &Path, limits: &Limits, progress: &Progress) -> Result<(), FetchError> {
    let disk = |e: std::io::Error| FetchError::Failed(format!("cannot unpack the package: {e}"));
    let from = Metered { from: BufReader::new(File::open(file).map_err(disk)?), left: MAX_LIST_BYTES };
    let mut archive = ZipArchive::new(from).map_err(refused)?;
    if archive.has_duplicate_names() {
        return Err(refused("two files have one name"));
    }
    let mut plan = Plan { limits, names: BTreeSet::new(), bytes: 0, files: Vec::new() };
    for i in 0..archive.len() {
        if archive.len() > limits.files {
            return Err(refused(format!("more than {} files", limits.files)));
        }
        // The list is read; what is left to read of an entry here is its own small header.
        let entry = archive.by_index_raw(i).map_err(refused)?;
        plan.look(i, &entry)?;
    }
    if !plan.names.contains("catalog.json") {
        return Err(refused("it has no catalog.json at its top"));
    }
    let Plan { files, bytes, .. } = plan;
    let mut from = archive.into_inner();
    from.left = u64::MAX;
    from.seek(SeekFrom::Start(0)).map_err(disk)?;
    let mut archive = ZipArchive::new(from).map_err(refused)?;
    std::fs::create_dir(into).map_err(disk)?;
    progress.enter(crate::Stage::Unpacking, bytes);
    let mut done = 0;
    for (i, name, size) in files {
        let path = join_relative(into, &name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(disk)?;
        }
        let mut out = File::create_new(&path).map_err(disk)?;
        let mut entry = archive.by_index(i).map_err(refused)?;
        // What the list says is all that is read, whatever the packed data goes on to say.
        let mut left = size;
        let mut buf = vec![0; 256 << 10];
        while left > 0 {
            if progress.cancelled() {
                return Err(FetchError::Cancelled);
            }
            let want = usize::try_from(left).unwrap_or(usize::MAX).min(buf.len());
            let part = buf.get_mut(..want).unwrap_or_default();
            let n = entry.read(part).map_err(|e| refused(format!("`{name}` cannot be unpacked: {e}")))?;
            if n == 0 {
                return Err(refused(format!("`{name}` is shorter than its list says")));
            }
            out.write_all(part.get(..n).unwrap_or_default()).map_err(disk)?;
            left -= n as u64;
            done += n as u64;
            progress.reach(done);
        }
        // The end of the data is where its own checksum is held against it.
        if entry.read(&mut [0; 1]).map_err(|e| refused(format!("`{name}` cannot be unpacked: {e}")))? != 0 {
            return Err(refused(format!("`{name}` is longer than its list says")));
        }
    }
    Ok(())
}

/// The files to be written, as far as they were looked at.
struct Plan<'a> {
    limits: &'a Limits,
    /// Their names in lower case: two that differ by case alone are one file on some systems.
    names: BTreeSet<String>,
    bytes: u64,
    /// The place in the archive, the name and the size.
    files: Vec<(usize, String, u64)>,
}

impl Plan<'_> {
    fn look<R: Read>(&mut self, i: usize, entry: &ZipFile<'_, R>) -> Result<(), FetchError> {
        let name = std::str::from_utf8(entry.name_raw()).map_err(|_| refused("a file's name is not text"))?;
        let shown: String = name.chars().take(80).map(|c| if c.is_control() { '?' } else { c }).collect();
        let bad = |why: &str| refused(format!("`{shown}` {why}"));
        let folder = name.ends_with('/');
        let plain = name.strip_suffix('/').unwrap_or(name);
        if !safe_relative(plain) || plain.split('/').any(awkward) {
            return Err(bad("is not a plain path inside the package"));
        }
        // The kind of a Unix file is in the high bits: anything but a file or a folder is a link or a device.
        let kind = entry.unix_mode().unwrap_or_default() & 0o170_000;
        if entry.is_symlink() || !matches!((kind, folder), (0, _) | (0o100_000, false) | (0o040_000, true)) {
            return Err(bad("is a link or no ordinary file"));
        }
        if entry.encrypted() {
            return Err(bad("is encrypted"));
        }
        if folder {
            return if entry.size() == 0 { Ok(()) } else { Err(bad("is a folder with contents")) };
        }
        if !matches!(entry.compression(), CompressionMethod::Stored | CompressionMethod::Deflated) {
            return Err(bad("is packed in a way packages do not use"));
        }
        let most = most_bytes(plain).ok_or_else(|| bad("is not a kind of file a package holds"))?;
        let size = entry.size();
        if size > most {
            return Err(bad("is too large"));
        }
        if size > self.limits.small && size / entry.compressed_size().max(1) > self.limits.ratio {
            return Err(bad("unpacks to far more than it is"));
        }
        self.bytes = self.bytes.saturating_add(size);
        if self.bytes > self.limits.bytes {
            return Err(refused(format!("it unpacks to more than {} MiB", self.limits.bytes >> 20)));
        }
        if !self.names.insert(plain.to_lowercase()) {
            return Err(bad("is there twice"));
        }
        self.files.push((i, plain.to_string(), size));
        Ok(())
    }
}

/// Whether a part of a path means something else, or cannot be made, on some system.
fn awkward(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")).is_some_and(|n| n.len() == 1 && n != "0");
    device || part.ends_with(['.', ' ']) || part.contains(['<', '>', '"', '|', '?', '*'])
}

/// The largest a file of this name may be; `None` for a kind no package holds.
fn most_bytes(name: &str) -> Option<u64> {
    if name == "catalog.json" {
        return Some(MAX_CATALOG_BYTES as u64);
    }
    let kind = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    match kind.as_str() {
        "md" | "txt" => Some(MAX_TEXT_BYTES),
        k if KINDS.contains(&k) => Some(MAX_ITEM_FILE_BYTES as u64),
        _ => None,
    }
}
