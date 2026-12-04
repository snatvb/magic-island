#[cfg(test)]
mod builder {
    use std::cell::RefCell;
    use std::rc::Rc;

    use slint::{Model, ModelRc, VecModel};

    use crate::OdometerGlyph;

    pub trait GlyphRows {
        fn count(&self) -> usize;
        fn glyph_at(&self, index: usize) -> Option<OdometerGlyph>;
        fn rewrite(&self, index: usize, glyph: OdometerGlyph);
        fn push_front(&self, glyphs: &[OdometerGlyph]);
        fn drop_front(&self, count: usize);
    }

    impl GlyphRows for VecModel<OdometerGlyph> {
        fn count(&self) -> usize {
            self.row_count()
        }

        fn glyph_at(&self, index: usize) -> Option<OdometerGlyph> {
            self.row_data(index)
        }

        fn rewrite(&self, index: usize, glyph: OdometerGlyph) {
            self.set_row_data(index, glyph);
        }

        fn push_front(&self, glyphs: &[OdometerGlyph]) {
            for (offset, glyph) in glyphs.iter().enumerate() {
                self.insert(offset, glyph.clone());
            }
        }

        fn drop_front(&self, count: usize) {
            for _ in 0..count {
                self.remove(0);
            }
        }
    }

    pub fn glyph(character: char) -> OdometerGlyph {
        OdometerGlyph {
            digit: character.to_digit(10).map_or(-1, |digit| digit as i32),
            text: character.to_string().into(),
        }
    }

    fn glyphs_of(text: &str) -> Vec<OdometerGlyph> {
        text.chars().map(glyph).collect()
    }

    pub fn sync_rows<R: GlyphRows + ?Sized>(rows: &R, text: &str) {
        let next = glyphs_of(text);
        let shown = rows.count();
        let common = shown.min(next.len());
        for offset in 1..=common {
            let wanted = &next[next.len() - offset];
            if rows.glyph_at(shown - offset).as_ref() != Some(wanted) {
                rows.rewrite(shown - offset, wanted.clone());
            }
        }
        if next.len() > shown {
            rows.push_front(&next[..next.len() - shown]);
        }
        if shown > next.len() {
            rows.drop_front(shown - next.len());
        }
    }

    #[derive(Default)]
    pub struct OdometerModel {
        rows: Rc<VecModel<OdometerGlyph>>,
    }

    impl OdometerModel {
        pub fn update(&self, text: &str) {
            sync_rows(&*self.rows, text);
        }

        pub fn glyphs(&self) -> ModelRc<OdometerGlyph> {
            ModelRc::from(self.rows.clone())
        }
    }

    impl From<&str> for OdometerModel {
        fn from(text: &str) -> Self {
            let model = Self::default();
            model.update(text);
            model
        }
    }

    #[derive(PartialEq, Eq, Debug)]
    pub enum RowEvent {
        Rewrote(usize),
        PushedFront(usize),
        DroppedFront(usize),
    }

    #[derive(Default)]
    pub struct Recorder {
        rows: RefCell<Vec<OdometerGlyph>>,
        events: RefCell<Vec<RowEvent>>,
    }

    impl GlyphRows for Recorder {
        fn count(&self) -> usize {
            self.rows.borrow().len()
        }

        fn glyph_at(&self, index: usize) -> Option<OdometerGlyph> {
            self.rows.borrow().get(index).cloned()
        }

        fn rewrite(&self, index: usize, glyph: OdometerGlyph) {
            self.rows.borrow_mut()[index] = glyph;
            self.events.borrow_mut().push(RowEvent::Rewrote(index));
        }

        fn push_front(&self, glyphs: &[OdometerGlyph]) {
            for (offset, glyph) in glyphs.iter().enumerate() {
                self.rows.borrow_mut().insert(offset, glyph.clone());
            }
            self.events
                .borrow_mut()
                .push(RowEvent::PushedFront(glyphs.len()));
        }

        fn drop_front(&self, count: usize) {
            for _ in 0..count {
                self.rows.borrow_mut().remove(0);
            }
            self.events.borrow_mut().push(RowEvent::DroppedFront(count));
        }
    }

    impl Recorder {
        pub fn show(&self, text: &str) {
            sync_rows(self, text);
        }

        pub fn text(&self) -> String {
            self.rows
                .borrow()
                .iter()
                .map(|glyph| glyph.text.to_string())
                .collect()
        }

        pub fn digit(&self, index: usize) -> i32 {
            self.rows.borrow()[index].digit
        }

        pub fn take_events(&self) -> Vec<RowEvent> {
            self.events.borrow_mut().drain(..).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::builder::{OdometerModel, Recorder, RowEvent, glyph};
    use crate::OdometerProbe;
    use slint::Model;
    use std::time::Duration;

    const MID_FRAME: Duration = Duration::from_millis(140);
    const SETTLED: Duration = Duration::from_millis(560);

    fn settle(probe: &OdometerProbe) {
        std::thread::sleep(SETTLED);
        slint::platform::update_timers_and_animations();
        render(probe);
    }

    fn show_number(text: &str) -> (OdometerProbe, OdometerModel) {
        crate::test_platform::install();
        let probe = OdometerProbe::new().expect("odometer probe on the software platform");
        let model = OdometerModel::from(text);
        probe.set_glyphs(model.glyphs());
        settle(&probe);
        (probe, model)
    }

    fn render_once(probe: &OdometerProbe) -> Vec<slint::Rgb8Pixel> {
        let width = probe.get_probe_width().ceil() as u32 + 4;
        let height = probe.get_probe_digit_height().ceil() as u32 + 2;
        crate::test_platform::render_last_window_to_buffer(width, height)
    }

    fn render(probe: &OdometerProbe) -> Vec<slint::Rgb8Pixel> {
        let _ = render_once(probe);
        render_once(probe)
    }

    fn cell_region(probe: &OdometerProbe, index: usize) -> Vec<u8> {
        let buffer = render(probe);
        let row_stride = probe.get_probe_width().ceil() as usize + 4;
        let digit_width = probe.get_probe_digit_width();
        let left = (index as f32 * digit_width).round() as usize + 2;
        let right = ((index + 1) as f32 * digit_width).round() as usize - 1;
        let bottom = probe.get_probe_digit_height().floor() as usize;
        let mut region = Vec::new();
        for row in 0..bottom {
            for column in left..right {
                let pixel = &buffer[row * row_stride + column];
                region.push(pixel.r);
                region.push(pixel.g);
                region.push(pixel.b);
            }
        }
        region
    }

    #[test]
    fn the_first_fill_lays_out_every_glyph() {
        let recorder = Recorder::default();
        recorder.show("$9.99");
        assert_eq!(recorder.text(), "$9.99");
        assert_eq!(recorder.digit(1), 9);
        assert_eq!(recorder.take_events(), vec![RowEvent::PushedFront(5)]);
    }

    #[test]
    fn a_model_of_a_number_holds_every_glyph() {
        let model = OdometerModel::from("$9.99");
        let glyphs = model.glyphs();
        assert_eq!(glyphs.row_count(), 5);
        assert_eq!(glyphs.row_data(0), Some(glyph('$')));
        assert_eq!(glyphs.row_data(1), Some(glyph('9')));
        assert_eq!(glyphs.row_data(2), Some(glyph('.')));
    }

    #[test]
    fn a_growing_number_rewrites_rows_and_adds_one_row_on_the_left() {
        let recorder = Recorder::default();
        recorder.show("$9.99");
        recorder.take_events();
        recorder.show("$10.00");
        assert_eq!(recorder.text(), "$10.00");
        assert_eq!(
            recorder.take_events(),
            vec![
                RowEvent::Rewrote(4),
                RowEvent::Rewrote(3),
                RowEvent::Rewrote(1),
                RowEvent::Rewrote(0),
                RowEvent::PushedFront(1),
            ]
        );
    }

    #[test]
    fn a_shrinking_number_drops_the_leftmost_row() {
        let recorder = Recorder::default();
        recorder.show("$10.00");
        recorder.take_events();
        recorder.show("$9.99");
        assert_eq!(recorder.text(), "$9.99");
        assert_eq!(
            recorder.take_events(),
            vec![
                RowEvent::Rewrote(5),
                RowEvent::Rewrote(4),
                RowEvent::Rewrote(2),
                RowEvent::Rewrote(1),
                RowEvent::DroppedFront(1),
            ]
        );
    }

    #[test]
    fn an_unchanged_digit_row_is_not_touched() {
        let recorder = Recorder::default();
        recorder.show("$9.99");
        recorder.take_events();
        recorder.show("$9.98");
        assert_eq!(recorder.text(), "$9.98");
        assert_eq!(recorder.take_events(), vec![RowEvent::Rewrote(4)]);
        recorder.show("$9.98");
        assert_eq!(recorder.take_events(), Vec::new());
    }

    #[test]
    fn static_characters_stay_static() {
        let recorder = Recorder::default();
        recorder.show("⚡ 99 t/s");
        assert_eq!(recorder.text(), "⚡ 99 t/s");
        assert_eq!(recorder.digit(0), -1);
        assert_eq!(recorder.digit(1), -1);
        assert_eq!(recorder.digit(2), 9);
        assert_eq!(recorder.digit(3), 9);
        assert_eq!(recorder.digit(7), -1);
        recorder.show("⚡ 100 t/s");
        assert_eq!(recorder.text(), "⚡ 100 t/s");
        assert_eq!(recorder.digit(0), -1);
        assert_eq!(recorder.digit(1), -1);
        assert_eq!(recorder.digit(2), 1);
    }

    #[test]
    fn a_changed_digit_rolls_and_lands_on_the_new_digit() {
        let (probe, model) = show_number("999");
        let before = cell_region(&probe, 2);
        assert!(before.iter().any(|value| *value > 0));
        model.update("998");
        std::thread::sleep(MID_FRAME);
        slint::platform::update_timers_and_animations();
        let rolling = cell_region(&probe, 2);
        settle(&probe);
        let landed = cell_region(&probe, 2);
        let (reference, _) = show_number("998");
        let target = cell_region(&reference, 2);
        assert_ne!(before, target, "9 and 8 must not render alike");
        assert_ne!(rolling, before, "the drum never moved");
        assert_ne!(rolling, landed, "the drum jumped straight to the target");
        assert_eq!(landed, target, "the drum did not land on 8");
    }

    #[test]
    fn a_neighbour_digit_does_not_move_while_its_sibling_rolls() {
        let (probe, model) = show_number("999");
        let first = cell_region(&probe, 0);
        let second = cell_region(&probe, 1);
        assert!(first.iter().any(|value| *value > 0));
        model.update("998");
        std::thread::sleep(MID_FRAME);
        slint::platform::update_timers_and_animations();
        assert_eq!(cell_region(&probe, 0), first);
        assert_eq!(cell_region(&probe, 1), second);
        settle(&probe);
        assert_eq!(cell_region(&probe, 0), first);
        assert_eq!(cell_region(&probe, 1), second);
    }

    #[test]
    fn a_first_shown_digit_sits_at_its_value_without_rolling() {
        crate::test_platform::install();
        let probe = OdometerProbe::new().expect("odometer probe on the software platform");
        let model = OdometerModel::from("998");
        probe.set_glyphs(model.glyphs());
        let first = cell_region(&probe, 2);
        assert!(first.iter().any(|value| *value > 0));
        std::thread::sleep(SETTLED);
        slint::platform::update_timers_and_animations();
        assert_eq!(cell_region(&probe, 2), first);
    }

    fn shown_width(text: &str, font_family: &str) -> f32 {
        crate::test_platform::install();
        let probe = OdometerProbe::new().expect("odometer probe on the software platform");
        probe.set_font_family(font_family.into());
        let model = OdometerModel::from(text);
        probe.set_glyphs(model.glyphs());
        settle(&probe);
        probe.get_probe_width()
    }

    #[test]
    fn digits_of_different_shapes_share_one_cell_width() {
        assert!(shown_width("111111", "") > 0.0);
        assert_eq!(shown_width("111111", ""), shown_width("888888", ""));
        assert_eq!(
            shown_width("111111", "Comic Sans MS"),
            shown_width("888888", "Comic Sans MS")
        );
    }
}
