use magic_island_domain::period::Period;
use magic_island_domain::session::Provider;
use magic_island_pricing::CacheReads;
use magic_island_shared::screen::IslandSize;

mod updates;

pub use updates::*;

pub trait Choice: Copy + PartialEq + 'static {
    const ALL: &'static [Self];
    const LABELS: &'static [&'static str];

    fn word(self) -> &'static str;

    fn index(self) -> u8 {
        Self::ALL
            .iter()
            .position(|known| *known == self)
            .unwrap_or_default() as u8
    }

    fn from_index_or(index: u8, fallback: Self) -> Self {
        Self::ALL
            .get(usize::from(index))
            .copied()
            .unwrap_or(fallback)
    }

    fn of_word(word: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|known| known.word() == word)
    }

    fn read(value: Option<&toml::Value>) -> Option<Self> {
        value.and_then(toml::Value::as_str).and_then(Self::of_word)
    }

    fn label(self) -> &'static str {
        Self::LABELS[usize::from(self.index())]
    }
}

pub fn labels<C: Choice>() -> Vec<String> {
    C::ALL
        .iter()
        .map(|known| known.label().to_string())
        .collect()
}

pub(super) fn serialize_choice<C: Choice, S: serde::Serializer>(
    value: &C,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(value.word())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ShareRings {
    Off,
    #[default]
    Money,
    Tokens,
}

impl Choice for ShareRings {
    const ALL: &'static [Self] = &[ShareRings::Off, ShareRings::Money, ShareRings::Tokens];
    const LABELS: &'static [&'static str] = &["Off", "$", "Tokens"];

    fn word(self) -> &'static str {
        match self {
            ShareRings::Off => "off",
            ShareRings::Money => "money",
            ShareRings::Tokens => "tokens",
        }
    }
}

impl Choice for CacheReads {
    const ALL: &'static [Self] = &[CacheReads::Skipped, CacheReads::Counted];
    const LABELS: &'static [&'static str] = &["Off", "On"];

    fn word(self) -> &'static str {
        match self {
            CacheReads::Skipped => "skipped",
            CacheReads::Counted => "counted",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SharePeriod {
    Today,
    #[default]
    Week,
    Month,
}

impl Choice for SharePeriod {
    const ALL: &'static [Self] = &[SharePeriod::Today, SharePeriod::Week, SharePeriod::Month];
    const LABELS: &'static [&'static str] = &["Today", "7 days", "30 days"];

    fn word(self) -> &'static str {
        match self {
            SharePeriod::Today => "today",
            SharePeriod::Week => "week",
            SharePeriod::Month => "month",
        }
    }
}

impl Choice for Period {
    const ALL: &'static [Self] = &[
        Period::Today,
        Period::Hours24,
        Period::Days7,
        Period::Days30,
    ];
    const LABELS: &'static [&'static str] = &["Today", "Last 24 hours", "7 days", "30 days"];

    fn word(self) -> &'static str {
        match self {
            Period::Today => "today",
            Period::Hours24 => "24h",
            Period::Days7 => "7d",
            Period::Days30 => "30d",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LimitRingMode {
    #[default]
    Both,
    FiveHour,
    Week,
    Fuller,
    Off,
}

impl Choice for LimitRingMode {
    const ALL: &'static [Self] = &[
        LimitRingMode::Both,
        LimitRingMode::FiveHour,
        LimitRingMode::Week,
        LimitRingMode::Fuller,
        LimitRingMode::Off,
    ];
    const LABELS: &'static [&'static str] = &["Both", "5 h", "Week", "Fuller", "Off"];

    fn word(self) -> &'static str {
        match self {
            LimitRingMode::Both => "both",
            LimitRingMode::FiveHour => "five_hour",
            LimitRingMode::Week => "week",
            LimitRingMode::Fuller => "fuller",
            LimitRingMode::Off => "off",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LimitsFrom {
    #[default]
    MostSpent,
    Agent(Provider),
}

const LIMITS_FROM_COUNT: usize = Provider::ALL.len() + 1;

const LIMITS_FROM_ALL: [LimitsFrom; LIMITS_FROM_COUNT] = {
    let mut all = [LimitsFrom::MostSpent; LIMITS_FROM_COUNT];
    let mut index = 0;
    while index < Provider::ALL.len() {
        all[index + 1] = LimitsFrom::Agent(Provider::ALL[index]);
        index += 1;
    }
    all
};

const LIMITS_FROM_LABELS: [&str; LIMITS_FROM_COUNT] = {
    let mut labels = [""; LIMITS_FROM_COUNT];
    let mut index = 0;
    while index < LIMITS_FROM_COUNT {
        labels[index] = LIMITS_FROM_ALL[index].name();
        index += 1;
    }
    labels
};

impl Choice for LimitsFrom {
    const ALL: &'static [Self] = &LIMITS_FROM_ALL;
    const LABELS: &'static [&'static str] = &LIMITS_FROM_LABELS;

    fn word(self) -> &'static str {
        match self {
            LimitsFrom::MostSpent => "most_spent",
            LimitsFrom::Agent(provider) => provider.key(),
        }
    }
}

impl LimitsFrom {
    pub fn provider(self) -> Option<Provider> {
        match self {
            LimitsFrom::MostSpent => None,
            LimitsFrom::Agent(provider) => Some(provider),
        }
    }

    pub fn shown_as(self, grok_name: GrokName) -> &'static str {
        match self {
            LimitsFrom::MostSpent => self.label(),
            LimitsFrom::Agent(provider) => grok_name.agent_name(provider),
        }
    }

    const fn name(self) -> &'static str {
        match self {
            LimitsFrom::MostSpent => "Most spent",
            LimitsFrom::Agent(provider) => provider.name(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GrokName {
    #[default]
    GrokBuild,
    Cursor,
}

impl Choice for GrokName {
    const ALL: &'static [Self] = &[GrokName::GrokBuild, GrokName::Cursor];
    const LABELS: &'static [&'static str] = &[Provider::Grok.name(), "Cursor"];

    fn word(self) -> &'static str {
        match self {
            GrokName::GrokBuild => "grok_build",
            GrokName::Cursor => "cursor",
        }
    }
}

impl GrokName {
    pub fn agent_name(self, provider: Provider) -> &'static str {
        match provider {
            Provider::Grok => self.label(),
            other => other.name(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum OuterRing {
    #[default]
    FiveHour,
    Week,
}

impl Choice for OuterRing {
    const ALL: &'static [Self] = &[OuterRing::FiveHour, OuterRing::Week];
    const LABELS: &'static [&'static str] = &["5 h", "Week"];

    fn word(self) -> &'static str {
        match self {
            OuterRing::FiveHour => "five_hour",
            OuterRing::Week => "week",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ShareWindow {
    FiveHour,
    Week,
    #[default]
    Off,
}

impl ShareWindow {
    pub fn other(self) -> ShareWindow {
        match self {
            ShareWindow::Week => ShareWindow::FiveHour,
            ShareWindow::FiveHour => ShareWindow::Week,
            ShareWindow::Off => ShareWindow::Off,
        }
    }
}

impl Choice for ShareWindow {
    const ALL: &'static [Self] = &[ShareWindow::FiveHour, ShareWindow::Week, ShareWindow::Off];
    const LABELS: &'static [&'static str] = &["5 h", "Week", "Off"];

    fn word(self) -> &'static str {
        match self {
            ShareWindow::Week => "week",
            ShareWindow::FiveHour => "five_hour",
            ShareWindow::Off => "off",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TimeMark {
    Off,
    #[default]
    Tint,
    On,
}

impl Choice for TimeMark {
    const ALL: &'static [Self] = &[TimeMark::Off, TimeMark::Tint, TimeMark::On];
    const LABELS: &'static [&'static str] = &["Off", "Tint", "On"];

    fn word(self) -> &'static str {
        match self {
            TimeMark::Off => "off",
            TimeMark::Tint => "tint",
            TimeMark::On => "on",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IslandSpeedMode {
    #[default]
    Throughput,
    Combined,
}

impl Choice for IslandSpeedMode {
    const ALL: &'static [Self] = &[IslandSpeedMode::Throughput, IslandSpeedMode::Combined];
    const LABELS: &'static [&'static str] = &["Throughput", "Combined"];

    fn word(self) -> &'static str {
        match self {
            IslandSpeedMode::Throughput => "throughput",
            IslandSpeedMode::Combined => "combined",
        }
    }
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedWindow {
    S5,
    S15,
    S30,
    M1,
    M2,
    M5,
}

pub const ISLAND_SPEED_DEFAULT: SpeedWindow = SpeedWindow::M1;
pub const ROW_SPEED_DEFAULT: SpeedWindow = SpeedWindow::M5;

impl Choice for SpeedWindow {
    const ALL: &'static [Self] = &[
        SpeedWindow::S5,
        SpeedWindow::S15,
        SpeedWindow::S30,
        SpeedWindow::M1,
        SpeedWindow::M2,
        SpeedWindow::M5,
    ];
    const LABELS: &'static [&'static str] = &["5 s", "15 s", "30 s", "60 s", "2 m", "5 m"];

    fn word(self) -> &'static str {
        match self {
            SpeedWindow::S5 => "5s",
            SpeedWindow::S15 => "15s",
            SpeedWindow::S30 => "30s",
            SpeedWindow::M1 => "60s",
            SpeedWindow::M2 => "2m",
            SpeedWindow::M5 => "5m",
        }
    }
}

impl SpeedWindow {
    pub fn seconds(self) -> i64 {
        match self {
            SpeedWindow::S5 => 5,
            SpeedWindow::S15 => 15,
            SpeedWindow::S30 => 30,
            SpeedWindow::M1 => 60,
            SpeedWindow::M2 => 120,
            SpeedWindow::M5 => 300,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeedWindows {
    pub island: SpeedWindow,
    pub row: SpeedWindow,
}

impl Default for SpeedWindows {
    fn default() -> SpeedWindows {
        SpeedWindows {
            island: ISLAND_SPEED_DEFAULT,
            row: ROW_SPEED_DEFAULT,
        }
    }
}

impl Choice for IslandSize {
    const ALL: &'static [Self] = &[
        IslandSize::MenuBar,
        IslandSize::P50,
        IslandSize::P75,
        IslandSize::P100,
        IslandSize::P125,
        IslandSize::P150,
    ];
    const LABELS: &'static [&'static str] = &["Menu bar", "50%", "75%", "100%", "125%", "150%"];

    fn word(self) -> &'static str {
        match self {
            IslandSize::MenuBar => "menu-bar",
            IslandSize::P50 => "50%",
            IslandSize::P75 => "75%",
            IslandSize::P100 => "100%",
            IslandSize::P125 => "125%",
            IslandSize::P150 => "150%",
        }
    }
}

pub(super) fn serialize_optional_choice<C: Choice, S: serde::Serializer>(
    value: &Option<C>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match value {
        Some(value) => serialize_choice(value, serializer),
        None => serializer.serialize_none(),
    }
}
