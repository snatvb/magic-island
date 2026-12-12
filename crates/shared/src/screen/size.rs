#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IslandSize {
    MenuBar,
    P50,
    P75,
    P100,
    P125,
    P150,
}

impl IslandSize {
    pub fn fixed_factor(self) -> Option<f64> {
        match self {
            IslandSize::MenuBar => None,
            IslandSize::P50 => Some(0.5),
            IslandSize::P75 => Some(0.75),
            IslandSize::P100 => Some(1.0),
            IslandSize::P125 => Some(1.25),
            IslandSize::P150 => Some(1.5),
        }
    }
}
