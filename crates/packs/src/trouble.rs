//! What kept a website from giving the file, in words that say what to do.

use cadcraft_doc::arch::shown_name;

/// What went wrong between this computer and a website.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Its name was not found, or no way leads to it.
    Unreached,
    /// It is there and takes no connection.
    TurnedAway,
    /// Nothing came in time.
    Silent,
    /// It could not show that it is the website it is taken for.
    Insecure,
    /// What came is no answer of a website.
    Strange,
    /// The connection ended in the middle.
    Lost,
}

impl Trouble {
    /// The sentence for `host`, without its full stop.
    pub fn says(self, host: &str) -> String {
        match self {
            Trouble::Unreached => format!("{host} cannot be reached. Check your internet connection, then try again"),
            Trouble::TurnedAway => format!("{host} does not accept the connection. Try again later"),
            Trouble::Silent => format!("{host} did not answer in time. Check your internet connection, or try again later"),
            Trouble::Insecure => {
                format!(
                    "there is no secure connection to {host}. Check your internet connection and the date and time of your computer, then try again"
                )
            }
            Trouble::Strange => format!(
                "{host} did not answer as expected. Check your internet connection and whether you have to sign in to the network, then try again"
            ),
            Trouble::Lost => format!("the connection to {host} was lost. Check your internet connection, then try again"),
        }
    }

    /// What an error of the system between here and a website means.
    pub(crate) fn of_io(e: &std::io::Error) -> Trouble {
        use std::io::ErrorKind as K;
        match e.kind() {
            K::ConnectionRefused => Trouble::TurnedAway,
            K::TimedOut | K::WouldBlock => Trouble::Silent,
            K::ConnectionReset | K::ConnectionAborted | K::NotConnected | K::BrokenPipe | K::UnexpectedEof => Trouble::Lost,
            K::InvalidData => Trouble::Insecure,
            // A name that is not found has no kind of its own, and there are many ways for a network not to be there.
            _ => Trouble::Unreached,
        }
    }
}

/// Why a website gave no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoAnswer {
    /// With what the system says of it.
    Trouble(Trouble, String),
    /// Something else, in plain words.
    Other(String),
}

impl NoAnswer {
    pub(crate) fn trouble(what: Trouble, system: &dyn std::fmt::Display) -> NoAnswer {
        // Some of these carry a whole certificate.
        NoAnswer::Trouble(what, shown_name(&system.to_string(), 200))
    }
}

impl From<String> for NoAnswer {
    fn from(why: String) -> Self {
        NoAnswer::Other(why)
    }
}

impl From<&str> for NoAnswer {
    fn from(why: &str) -> Self {
        NoAnswer::Other(why.into())
    }
}
