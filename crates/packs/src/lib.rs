//! Downloads the catalog packages a drawing lists and installs them.
//!
//! A drawing can come from a stranger, so everything it says of a package is a stranger's word. The rules, in the order
//! they are kept:
//!
//! 1. [`fetch`] is called by a person's yes and by nothing else. The engine and the agent server cannot reach this
//!    crate (`cargo xtask layers`), so no command, script, drawing or agent has a way to start a download.
//! 2. The address is `https` to a public host name on the usual port ([`cadcraft_doc::arch::PackAddress`]). So is every
//!    address a redirect leads to.
//! 3. Every address a name resolves to must be public ([`is_public`]), and the connection goes to the addresses that
//!    were looked at. No proxy is used: with one, somebody else would look the name up.
//! 4. The request says `CADCraft` and nothing of the person or the drawing.
//! 5. The file is as long as the drawing says and has the SHA-256 the drawing says, before anything reads it.
//! 6. The archive holds plain files of the kinds a package may hold, within limits ([`Limits`]), and no path leaves the
//!    folder ([`unpack`]).
//! 7. The installer checks each entry as it checks a folder a person gives it. A catalog of the same name from another
//!    address is replaced only when that was asked for by itself.
//!
//! Whatever goes wrong, and when the person cancels, the scratch folder goes with everything in it.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![cfg(not(target_arch = "wasm32"))]

mod https;
mod progress;
mod public;
mod scratch;
mod unpack;

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

use cadcraft_doc::arch::{PackAddress, PlanPack};
use cadcraft_engine::library::catalog::{INSTALL_STOPPED, InstallHow, install};
use cadcraft_engine::library::{Installed, Library, LibraryIo, NO_FOLDER, NO_READERS, library_io};
use sha2::{Digest, Sha256};

pub use https::HttpsTransport;
pub use progress::{Progress, Stage};
pub use public::is_public;
pub use unpack::{Limits, unpack};

/// Most redirects followed.
const MAX_REDIRECTS: usize = 5;
/// How long nothing may arrive.
const STALL: Duration = Duration::from_secs(60);
/// How often a waiting download looks whether it was cancelled.
const TICK: Duration = Duration::from_millis(50);

/// What a server answered to one request; redirects are not followed for the caller.
pub struct Answer {
    pub status: u16,
    /// The `Location` of a redirect.
    pub location: Option<String>,
    /// The `Content-Length`.
    pub length: Option<u64>,
    pub body: Box<dyn Read + Send>,
}

/// Asks for one address. [`HttpsTransport`] is the program's; a test has its own.
pub trait Transport: Send + Sync {
    fn get(&self, address: &PackAddress) -> Result<Answer, String>;
}

/// Why a package was not installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// The person stopped it.
    Cancelled,
    /// It did not go: the network, the server, the disk. Trying again may help.
    Failed(String),
    /// It is not what the drawing says, or breaks a rule.
    Refused(String),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchError::Cancelled => f.write_str("cancelled"),
            FetchError::Failed(why) | FetchError::Refused(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for FetchError {}

/// What a fetch needs of the library, taken before it starts: it may run beside the program.
pub struct Shelf {
    io: &'static LibraryIo,
    user_dir: PathBuf,
    /// The ids of every other catalog.
    taken: BTreeSet<String>,
    /// Whether a catalog of the package's name is installed, and where it came from.
    named: bool,
    origin: Option<PlanPack>,
}

impl Shelf {
    /// The place of package `name` in `library`.
    pub fn of(library: &Library, name: &str) -> Result<Shelf, FetchError> {
        Ok(Shelf {
            io: library_io().ok_or_else(|| FetchError::Failed(NO_READERS.into()))?,
            user_dir: library.user_dir().ok_or_else(|| FetchError::Failed(NO_FOLDER.into()))?,
            taken: library.ids_beside(name),
            named: library.has_catalog(name),
            origin: library.pack_origin(name).cloned(),
        })
    }
}

/// Whether installing `pack` would replace a catalog of its name that came from another address, or from an unknown one:
/// that needs a yes of its own. The answer is where the installed one came from, empty when nobody knows.
pub fn replaces(library: &Library, pack: &PlanPack) -> Option<String> {
    replaced(library.has_catalog(&pack.name), library.pack_origin(&pack.name), pack)
}

fn replaced(named: bool, origin: Option<&PlanPack>, pack: &PlanPack) -> Option<String> {
    let same = origin.is_some_and(|o| o.address == pack.address || o.same_bytes(pack));
    (named && !same).then(|| origin.map(|o| o.address.clone()).unwrap_or_default())
}

/// Download, check and install `pack`. `replace` is a person's yes to replacing a catalog of its name from another
/// address ([`replaces`]). The caller reads the library again afterwards.
pub fn fetch(transport: &Arc<dyn Transport>, shelf: &Shelf, pack: &PlanPack, replace: bool, progress: &Progress) -> Result<Installed, FetchError> {
    let address = pack.check().map_err(FetchError::Refused)?;
    if let Some(from) = replaced(shelf.named, shelf.origin.as_ref(), pack).filter(|_| !replace) {
        let from = if from.is_empty() { "a folder or an unknown address".to_string() } else { from };
        return Err(FetchError::Refused(format!("you already have a different catalog named {}, from {from}; it was not replaced", pack.name)));
    }
    let root = shelf.user_dir.join("installed");
    let scratch = scratch::Scratch::new(&root).map_err(|e| FetchError::Failed(format!("cannot write to {}: {e}", root.display())))?;
    let file = scratch.path().join("package.zip");
    download(transport, &address, pack, &file, progress)?;
    let folder = scratch.path().join("unpacked");
    progress.enter(Stage::Unpacking, pack.bytes);
    unpack(&file, &folder, &Limits::default(), progress)?;
    // Not needed any more, and as large as the rest.
    let _ = std::fs::remove_file(&file);
    let go_on = |done: usize, of: usize| {
        progress.enter(Stage::Installing, of as u64);
        progress.reach(done as u64);
        !progress.cancelled()
    };
    let how = InstallHow { taken: &|id, _| shelf.taken.contains(id), origin: Some(pack), name: Some(&pack.name), go_on: &go_on };
    install(shelf.io, &shelf.user_dir, &folder, &how).map_err(|e| if e == INSTALL_STOPPED { FetchError::Cancelled } else { FetchError::Refused(e) })
}

/// What the thread that talks to the server sends.
enum Arrived {
    /// The server has the file, this long if it says so.
    Start(Option<u64>),
    Bytes(Vec<u8>),
    End,
    Error(FetchError),
}

/// Put the file at `address` into `file` and hold it to the size and the checksum in `pack`.
fn download(transport: &Arc<dyn Transport>, address: &PackAddress, pack: &PlanPack, file: &Path, progress: &Progress) -> Result<(), FetchError> {
    progress.enter(Stage::Connecting, pack.bytes);
    let disk = |e: std::io::Error| FetchError::Failed(format!("cannot save the file: {e}"));
    let mut out = std::fs::File::create_new(file).map_err(disk)?;
    let arrived = ask(Arc::clone(transport), address.clone(), pack.bytes)?;
    let mut hash = Sha256::new();
    let mut have: u64 = 0;
    let mut heard = Instant::now();
    loop {
        if progress.cancelled() {
            return Err(FetchError::Cancelled);
        }
        match arrived.recv_timeout(TICK) {
            Ok(Arrived::Start(length)) => {
                if let Some(n) = length.filter(|n| *n != pack.bytes) {
                    return Err(wrong_size(n, pack.bytes));
                }
                progress.enter(Stage::Downloading, pack.bytes);
            }
            Ok(Arrived::Bytes(b)) => {
                have += b.len() as u64;
                if have > pack.bytes {
                    return Err(wrong_size(have, pack.bytes));
                }
                hash.update(&b);
                out.write_all(&b).map_err(disk)?;
                progress.reach(have);
            }
            Ok(Arrived::End) => break,
            Ok(Arrived::Error(e)) => return Err(e),
            Err(RecvTimeoutError::Timeout) if heard.elapsed() > STALL => {
                return Err(FetchError::Failed(format!("{} stopped sending the file for {} seconds", address.host(), STALL.as_secs())));
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Err(FetchError::Failed("the download stopped".into())),
        }
        heard = Instant::now();
    }
    if have != pack.bytes {
        return Err(FetchError::Failed(format!("the download broke off after {have} of {} bytes", pack.bytes)));
    }
    out.flush().map_err(disk)?;
    progress.enter(Stage::Checking, pack.bytes);
    let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if !sum.eq_ignore_ascii_case(&pack.sha256) {
        return Err(FetchError::Refused(
            "the file on the website is not the one this plan was made with (its checksum is different), so it was not used".into(),
        ));
    }
    Ok(())
}

fn wrong_size(there: u64, said: u64) -> FetchError {
    FetchError::Refused(format!(
        "the file on the website is not the one this plan was made with (it has another size: {there} bytes, not {said}), so it was not used"
    ))
}

/// Ask for the file on a thread of its own, so that a silent server holds up nobody who cancels. It ends by itself once
/// nobody listens.
fn ask(transport: Arc<dyn Transport>, address: PackAddress, most: u64) -> Result<Receiver<Arrived>, FetchError> {
    let (tx, rx) = sync_channel(16);
    let work = move || {
        let mut answer = match follow(&*transport, address) {
            Ok(a) => a,
            Err(e) => return drop(tx.send(Arrived::Error(e))),
        };
        if tx.send(Arrived::Start(answer.length)).is_err() {
            return;
        }
        // One byte more than there may be says that there is more.
        let mut left = most.saturating_add(1);
        while left > 0 {
            let mut buf = vec![0; usize::try_from(left).unwrap_or(usize::MAX).min(64 << 10)];
            let message = match answer.body.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    left -= n as u64;
                    buf.truncate(n);
                    Arrived::Bytes(buf)
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => Arrived::Error(FetchError::Failed(format!("the download broke off: {e}"))),
            };
            if tx.send(message).is_err() {
                return;
            }
        }
        drop(tx.send(Arrived::End));
    };
    std::thread::Builder::new()
        .name("cadcraft-pack".into())
        .spawn(work)
        .map_err(|e| FetchError::Failed(format!("cannot start the download: {e}")))?;
    Ok(rx)
}

/// The answer that holds the file, after the redirects on the way. Each is held to the rules the first address is.
fn follow(transport: &dyn Transport, mut address: PackAddress) -> Result<Answer, FetchError> {
    for _ in 0..=MAX_REDIRECTS {
        let answer = transport.get(&address).map_err(|e| FetchError::Failed(format!("{}: {e}", address.host())))?;
        match answer.status {
            200 => return Ok(answer),
            301 | 302 | 303 | 307 | 308 => {
                let to = answer.location.ok_or_else(|| FetchError::Failed(format!("{} did not say where the file is", address.host())))?;
                address = address
                    .redirect(&to)
                    .map_err(|e| FetchError::Refused(format!("{} points to another address that is not allowed: {e}", address.host())))?;
            }
            404 | 410 => return Err(FetchError::Failed(format!("the file is not on {}, or not any more", address.host()))),
            s => return Err(FetchError::Failed(format!("{} reported error {s}", address.host()))),
        }
    }
    Err(FetchError::Refused("the website points to another address too many times".into()))
}

#[cfg(test)]
mod tests;
