#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IslandCursor {
    #[default]
    Arrow,
    Pointing,
    OpenHand,
    ClosedHand,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorFacts {
    pub pointer_inside: bool,
    pub modifier_held: bool,
    pub dragging: bool,
    pub wants_pointing: bool,
}

pub fn island_cursor(facts: CursorFacts) -> IslandCursor {
    if facts.dragging {
        IslandCursor::ClosedHand
    } else if facts.pointer_inside && facts.modifier_held {
        IslandCursor::OpenHand
    } else if facts.wants_pointing {
        IslandCursor::Pointing
    } else {
        IslandCursor::Arrow
    }
}

#[derive(Default)]
pub struct ShownCursor {
    shown: IslandCursor,
}

impl ShownCursor {
    pub fn change_to(&mut self, wanted: IslandCursor) -> Option<IslandCursor> {
        if wanted == self.shown {
            return None;
        }
        self.shown = wanted;
        Some(wanted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use IslandCursor::{Arrow, ClosedHand, OpenHand, Pointing};

    fn facts(
        pointer_inside: bool,
        modifier_held: bool,
        dragging: bool,
        wants_pointing: bool,
    ) -> CursorFacts {
        CursorFacts {
            pointer_inside,
            modifier_held,
            dragging,
            wants_pointing,
        }
    }

    #[test]
    fn island_cursor_follows_the_priority_table() {
        let cases = [
            (facts(false, false, false, false), Arrow),
            (facts(false, false, false, true), Pointing),
            (facts(true, false, false, false), Arrow),
            (facts(true, false, false, true), Pointing),
            (facts(false, true, false, false), Arrow),
            (facts(false, true, false, true), Pointing),
            (facts(true, true, false, false), OpenHand),
            (facts(true, true, false, true), OpenHand),
            (facts(true, false, true, false), ClosedHand),
            (facts(true, false, true, true), ClosedHand),
            (facts(true, true, true, true), ClosedHand),
            (facts(false, true, true, false), ClosedHand),
        ];
        for (facts, expected) in cases {
            assert_eq!(island_cursor(facts), expected, "{facts:?}");
        }
    }

    #[test]
    fn shown_cursor_reports_only_a_change() {
        let mut shown = ShownCursor::default();

        assert_eq!(shown.change_to(Arrow), None);
        assert_eq!(shown.change_to(OpenHand), Some(OpenHand));
        assert_eq!(shown.change_to(OpenHand), None);
        assert_eq!(shown.change_to(ClosedHand), Some(ClosedHand));
        assert_eq!(shown.change_to(Arrow), Some(Arrow));
    }
}
