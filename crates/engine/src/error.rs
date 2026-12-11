#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum EngineError {
    #[error("unknown command `{0}`")]
    UnknownCommand(String),
    #[error("command `{0}` is not available right now: {1}")]
    Disabled(String, String),
    #[error("invalid parameters for `{cmd}`: {msg}")]
    BadParams { cmd: String, msg: String },
    #[error("no active document")]
    NoDocument,
    #[error("{0}")]
    Other(String),
    /// A command panicked; the guard kept the drawing as it was (a bug: please report it).
    #[error("internal error in `{0}` (the drawing was kept as it was): {1}")]
    Internal(String, String),
}

impl From<cadcraft_doc::DocError> for EngineError {
    fn from(e: cadcraft_doc::DocError) -> Self {
        EngineError::Other(e.to_string())
    }
}

impl EngineError {
    /// The error as the command history says it to a person: a refusal of input
    /// ([`EngineError::BadParams`]) is its message alone, as a sentence; any other error is its
    /// [`Display`](std::fmt::Display) text.
    pub fn sentence(&self) -> String {
        let EngineError::BadParams { msg, .. } = self else { return self.to_string() };
        let mut chars = msg.chars();
        let mut out: String = chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default();
        if !out.ends_with(['.', '!', '?']) {
            out.push('.');
        }
        out
    }
}

pub type Result<T> = std::result::Result<T, EngineError>;
