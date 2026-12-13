use super::period::UsagePeriod;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompareQuery {
    pub period: UsagePeriod,
    pub model: Option<String>,
    pub against: Vec<String>,
}
