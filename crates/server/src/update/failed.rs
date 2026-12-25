use magic_island_update::UpdateFailure;

#[derive(Debug)]
pub struct Failed {
    pub why: UpdateFailure,
    pub text: String,
}

impl Failed {
    pub fn new(why: UpdateFailure, text: String) -> Failed {
        Failed { why, text }
    }

    pub fn with_nothing_changed(self) -> Failed {
        Failed {
            text: format!("{}\nNothing was changed.", self.text),
            ..self
        }
    }
}

impl From<String> for Failed {
    fn from(text: String) -> Failed {
        Failed::new(UpdateFailure::Other, text)
    }
}
