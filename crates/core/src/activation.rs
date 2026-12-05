#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivationPolicy {
    Regular,
    Accessory,
}

impl ActivationPolicy {
    pub fn for_window(window_open: bool) -> Self {
        if window_open {
            Self::Regular
        } else {
            Self::Accessory
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_window_makes_the_app_regular() {
        assert_eq!(
            ActivationPolicy::for_window(true),
            ActivationPolicy::Regular
        );
    }

    #[test]
    fn a_closed_window_returns_the_app_to_accessory() {
        assert_eq!(
            ActivationPolicy::for_window(false),
            ActivationPolicy::Accessory
        );
    }
}
