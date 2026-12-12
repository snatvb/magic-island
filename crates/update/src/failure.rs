use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckError {
    Transport(String),
    Status(u16),
    Parse(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    Transport,
    Status(u16),
    Parse,
}

impl CheckError {
    pub fn kind(&self) -> FailureKind {
        match self {
            CheckError::Transport(_) => FailureKind::Transport,
            CheckError::Status(code) => FailureKind::Status(*code),
            CheckError::Parse(_) => FailureKind::Parse,
        }
    }
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CheckError::Transport(text) => write!(f, "cannot reach GitHub: {text}"),
            CheckError::Status(code) => write!(f, "GitHub answered HTTP {code}"),
            CheckError::Parse(text) => write!(f, "release cannot be read: {text}"),
        }
    }
}

#[derive(Default)]
pub struct FailureLog {
    kinds: Vec<FailureKind>,
}

impl FailureLog {
    pub fn is_new_kind(&mut self, error: &CheckError) -> bool {
        let kind = error.kind();
        if self.kinds.contains(&kind) {
            return false;
        }
        self.kinds.push(kind);
        true
    }
}
