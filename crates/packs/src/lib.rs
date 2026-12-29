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
//! 5. The file is as long as the drawing says and has the SHA-256 the drawing says, before anything reads it. That says
//!    that it is the file the drawing names, not who made it: whoever wrote the drawing wrote both. A server that is so slow
//!    that nobody would wait is left ([`Pace`]).
//! 6. The archive holds plain files of the kinds a package may hold, within limits ([`Limits`]), and no path leaves the
//!    folder ([`unpack`]).
//! 7. The installer checks each entry as it checks a folder a person gives it. A catalog of the same name from another
//!    address is replaced only when that was asked for by itself; what is there is looked at when the fetch begins and
//!    again in the moment of the swap.
//!
//! Whatever goes wrong, and when the person cancels, the scratch folder goes with everything in it.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![cfg(not(target_arch = "wasm32"))]

mod https;
mod progress;
mod public;
mod scratch;
mod trouble;
mod unpack;

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

use cadcraft_doc::arch::{PackAddress, PlanPack, shown_name};
use cadcraft_engine::library::catalog::{INSTALL_STOPPED, InstallHow, install};
use cadcraft_engine::library::{Installed, Library, LibraryIo, NO_FOLDER, NO_READERS, library_io};
use sha2::{Digest, Sha256};

pub use https::HttpsTransport;
pub use progress::{Progress, Stage};
pub use public::is_public;
pub use trouble::{NoAnswer, Trouble};
pub use unpack::{Limits, unpack};

/// Most redirects followed.
const MAX_REDIRECTS: usize = 5;
/// How long nothing may arrive.
const STALL: Duration = Duration::from_secs(60);
/// How often a waiting download looks whether it was cancelled.
const TICK: Duration = Duration::from_millis(50);

/// How long a download may take in all: this long, and a second more for each so many bytes. A real line is faster even
/// where it is slow; a server that sends a byte now and then would hold the program up for years.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    pub grace: Duration,
    pub bytes_per_second: u64,
}

impl Default for Pace {
    fn default() -> Self {
        Pace { grace: Duration::from_secs(180), bytes_per_second: 24 << 10 }
    }
}

impl Pace {
    fn for_bytes(self, bytes: u64) -> Duration {
        self.grace + Duration::from_secs(bytes / self.bytes_per_second.max(1))
    }
}

/// A package that was fetched and installed.
#[derive(Clone, Debug, PartialEq)]
pub struct Fetched {
    pub installed: Installed,
    /// The website the file came from in the end, after the redirects.
    pub host: String,
    /// What the unpacked files take on the disk.
    pub unpacked: u64,
}

impl Deref for Fetched {
    type Target = Installed;

    fn deref(&self) -> &Installed {
        &self.installed
    }
}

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
    /// The answer of `address`, whose body ends with an error after `most` bytes.
    fn get(&self, address: &PackAddress, most: u64) -> Result<Answer, NoAnswer>;
}

/// Why a package was not installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// The person stopped it.
    Cancelled,
    /// The connection to `host` did not come about or did not last. `system` is what the system says of it.
    Connection { trouble: Trouble, host: String, system: String },
    /// It did not go: the server, the disk. Trying again may help.
    Failed(String),
    /// It is not what the drawing says, or breaks a rule.
    Refused(String),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchError::Cancelled => f.write_str("cancelled"),
            FetchError::Connection { trouble, host, .. } => f.write_str(&trouble.says(host)),
            FetchError::Failed(why) | FetchError::Refused(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for FetchError {}

/// What a fetch needs of the library, taken before it starts: it may run beside the program.
pub struct Shelf {
    io: &'static LibraryIo,
    user_dir: PathBuf,
    /// The ids of every other catalog, each with the catalog that has it.
    taken: BTreeMap<String, String>,
    /// Whether a catalog of the package's name is installed, and where it came from.
    named: bool,
    origin: Option<PlanPack>,
    pub pace: Pace,
}

impl Shelf {
    /// The place of package `name` in `library`.
    pub fn of(library: &Library, name: &str) -> Result<Shelf, FetchError> {
        Ok(Shelf {
            io: library_io().ok_or_else(|| FetchError::Failed(NO_READERS.into()))?,
            user_dir: library.user_dir().ok_or_else(|| FetchError::Failed(NO_FOLDER.into()))?,
            taken: library.ids_beside(name),
            named: library.has_catalog(name),
            origin: library.downloaded_from(name).cloned(),
            pace: Pace::default(),
        })
    }

    /// The same place as it is on the disk now: another package of the same yes, or another program, may have installed
    /// something since the library was read.
    fn now(&self, name: &str) -> Shelf {
        let library = Library::with_user_dir(Some(self.user_dir.clone()));
        let mut taken = self.taken.clone();
        taken.extend(library.ids_beside(name));
        Shelf {
            io: self.io,
            user_dir: self.user_dir.clone(),
            taken,
            named: library.has_catalog(name),
            origin: library.downloaded_from(name).cloned(),
            pace: self.pace,
        }
    }
}

/// Whether installing `pack` would replace a catalog of its name that came from another address, or from an unknown one:
/// that needs a yes of its own. The answer is where the installed one came from, empty when nobody knows.
pub fn replaces(library: &Library, pack: &PlanPack) -> Option<String> {
    replaced(library.has_catalog(&pack.name), library.downloaded_from(&pack.name), pack)
}

fn replaced(named: bool, origin: Option<&PlanPack>, pack: &PlanPack) -> Option<String> {
    let same = origin.is_some_and(|o| o.name == pack.name && (o.address == pack.address || o.same_bytes(pack)));
    (named && !same).then(|| origin.map(|o| o.address.clone()).unwrap_or_default())
}

/// Download, check and install `pack`. `replace` is a person's yes to replacing a catalog of its name from another
/// address ([`replaces`]). The caller reads the library again afterwards.
pub fn fetch(transport: &Arc<dyn Transport>, shelf: &Shelf, pack: &PlanPack, replace: bool, progress: &Progress) -> Result<Fetched, FetchError> {
    let address = pack.check().map_err(FetchError::Refused)?;
    let shelf = shelf.now(&pack.name);
    let may_go = |named: bool, origin: Option<&PlanPack>| match replaced(named, origin, pack).filter(|_| !replace) {
        None => Ok(()),
        Some(from) => {
            let from = if from.is_empty() { "a folder or an unknown address".to_string() } else { from };
            Err(format!("you already have a different catalog named {}, from {from}; it was not replaced", pack.name))
        }
    };
    may_go(shelf.named, shelf.origin.as_ref()).map_err(FetchError::Refused)?;
    let root = shelf.user_dir.join("installed");
    let scratch = scratch::Scratch::new(&root).map_err(|e| FetchError::Failed(format!("cannot write to {}: {e}", root.display())))?;
    let file = scratch.path().join("package.zip");
    let host = download(transport, &address, pack, &file, shelf.pace, progress)?;
    let folder = scratch.path().join("unpacked");
    progress.enter(Stage::Unpacking, pack.bytes);
    let unpacked = unpack(&file, &folder, &Limits::default(), progress)?;
    // Not needed any more, and as large as the rest.
    let _ = std::fs::remove_file(&file);
    let go_on = |done: usize, of: usize| {
        progress.enter(Stage::Installing, of as u64);
        progress.reach(done as u64);
        !progress.cancelled()
    };
    let how = InstallHow {
        taken: &|id, _| shelf.taken.get(id).cloned(),
        origin: Some(pack),
        downloaded: true,
        name: Some(&pack.name),
        go_on: &go_on,
        replace: &|origin| may_go(true, origin),
    };
    let installed = cadcraft_doc::work::until(&progress.stop(), || install(shelf.io, &shelf.user_dir, &folder, &how));
    let installed = installed.map_err(|e| if e == INSTALL_STOPPED { FetchError::Cancelled } else { FetchError::Refused(e) })?;
    Ok(Fetched { installed, host, unpacked })
}

/// What the thread that talks to the server sends.
enum Arrived {
    /// The server at this host has the file, this long if it says so.
    Start(String, Option<u64>),
    Bytes(Vec<u8>),
    End,
    Error(FetchError),
}

/// Put the file at `address` into `file` and hold it to the size and the checksum in `pack`; the host it came from.
fn download(
    transport: &Arc<dyn Transport>,
    address: &PackAddress,
    pack: &PlanPack,
    file: &Path,
    pace: Pace,
    progress: &Progress,
) -> Result<String, FetchError> {
    progress.enter(Stage::Connecting, pack.bytes);
    let disk = |e: std::io::Error| FetchError::Failed(format!("cannot save the file: {e}"));
    let mut out = std::fs::File::create_new(file).map_err(disk)?;
    let arrived = ask(Arc::clone(transport), address.clone(), pack.bytes)?;
    let mut hash = Sha256::new();
    let mut have: u64 = 0;
    let (began, patience) = (Instant::now(), pace.for_bytes(pack.bytes));
    let mut heard = Instant::now();
    let mut host = address.host().to_string();
    loop {
        if progress.cancelled() {
            return Err(FetchError::Cancelled);
        }
        if began.elapsed() > patience {
            let waited = patience.as_secs().div_ceil(60);
            return Err(FetchError::Failed(format!("{host} sends the file too slowly: it was not here after {waited} minutes")));
        }
        match arrived.recv_timeout(TICK) {
            Ok(Arrived::Start(from, length)) => {
                host = from;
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
                return Err(lost(Trouble::Lost, &host, format!("nothing came for {} seconds", STALL.as_secs())));
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Err(FetchError::Failed("the download stopped".into())),
        }
        heard = Instant::now();
    }
    if have != pack.bytes {
        return Err(lost(Trouble::Lost, &host, format!("the download broke off after {have} of {} bytes", pack.bytes)));
    }
    out.flush().map_err(disk)?;
    progress.enter(Stage::Checking, pack.bytes);
    let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if !sum.eq_ignore_ascii_case(&pack.sha256) {
        return Err(FetchError::Refused(
            "the file on the website is not the one this plan was made with (its checksum is different), so it was not used".into(),
        ));
    }
    Ok(host)
}

fn lost(trouble: Trouble, host: &str, system: String) -> FetchError {
    FetchError::Connection { trouble, host: host.to_string(), system }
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
        let (host, mut answer) = match follow(&*transport, address, most.saturating_add(1)) {
            Ok(a) => a,
            Err(e) => return drop(tx.send(Arrived::Error(e))),
        };
        if tx.send(Arrived::Start(host.clone(), answer.length)).is_err() {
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
                Err(e) => Arrived::Error(lost(Trouble::Lost, &host, format!("the download broke off: {}", shown_name(&e.to_string(), 200)))),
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

/// The answer that holds the file and the host that gave it, after the redirects on the way. Each is held to the rules the
/// first address is.
fn follow(transport: &dyn Transport, mut address: PackAddress, most: u64) -> Result<(String, Answer), FetchError> {
    for _ in 0..=MAX_REDIRECTS {
        let answer = transport.get(&address, most).map_err(|e| match e {
            NoAnswer::Trouble(trouble, system) => lost(trouble, address.host(), system),
            NoAnswer::Other(why) => FetchError::Failed(format!("{}: {}", address.host(), shown_name(&why, 200))),
        })?;
        match answer.status {
            200 => return Ok((address.host().to_string(), answer)),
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
