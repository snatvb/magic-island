use super::Choice;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CountedMachines {
    Own,
    #[default]
    All,
}

impl Choice for CountedMachines {
    const ALL: &'static [Self] = &[CountedMachines::Own, CountedMachines::All];
    const LABELS: &'static [&'static str] = &["This machine", "All"];

    fn word(self) -> &'static str {
        match self {
            CountedMachines::Own => "this_machine",
            CountedMachines::All => "all",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MachinesLook {
    #[default]
    Groups,
    Icons,
}

impl Choice for MachinesLook {
    const ALL: &'static [Self] = &[MachinesLook::Groups, MachinesLook::Icons];
    const LABELS: &'static [&'static str] = &["Groups", "Icons"];

    fn word(self) -> &'static str {
        match self {
            MachinesLook::Groups => "groups",
            MachinesLook::Icons => "icons",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MachineIcon {
    Laptop,
    #[default]
    Desktop,
    Server,
    Terminal,
    Home,
    Briefcase,
    Gamepad,
    Cloud,
    Tower,
    Cube,
    Robot,
    Office,
    Flask,
    Plane,
    Bolt,
    Star,
}

impl Choice for MachineIcon {
    const ALL: &'static [Self] = &[
        MachineIcon::Laptop,
        MachineIcon::Desktop,
        MachineIcon::Server,
        MachineIcon::Terminal,
        MachineIcon::Home,
        MachineIcon::Briefcase,
        MachineIcon::Gamepad,
        MachineIcon::Cloud,
        MachineIcon::Tower,
        MachineIcon::Cube,
        MachineIcon::Robot,
        MachineIcon::Office,
        MachineIcon::Flask,
        MachineIcon::Plane,
        MachineIcon::Bolt,
        MachineIcon::Star,
    ];
    const LABELS: &'static [&'static str] = &[
        "Laptop", "Desktop", "Server", "Terminal", "Home", "Work", "Games", "Cloud", "Tower",
        "Cube", "Robot", "Office", "Flask", "Plane", "Bolt", "Star",
    ];

    fn word(self) -> &'static str {
        match self {
            MachineIcon::Laptop => "laptop",
            MachineIcon::Desktop => "desktop",
            MachineIcon::Server => "server",
            MachineIcon::Terminal => "terminal",
            MachineIcon::Home => "home",
            MachineIcon::Briefcase => "briefcase",
            MachineIcon::Gamepad => "gamepad",
            MachineIcon::Cloud => "cloud",
            MachineIcon::Tower => "tower",
            MachineIcon::Cube => "cube",
            MachineIcon::Robot => "robot",
            MachineIcon::Office => "office",
            MachineIcon::Flask => "flask",
            MachineIcon::Plane => "plane",
            MachineIcon::Bolt => "bolt",
            MachineIcon::Star => "star",
        }
    }
}
