use std::cell::RefCell;
use std::rc::Rc;

use slint::{Model, ModelRc, VecModel};

pub struct ShownModel<S, T> {
    rows: Rc<VecModel<T>>,
    shown: Rc<RefCell<Vec<S>>>,
}

impl<S, T> Clone for ShownModel<S, T> {
    fn clone(&self) -> Self {
        Self {
            rows: Rc::clone(&self.rows),
            shown: Rc::clone(&self.shown),
        }
    }
}

impl<S, T> Default for ShownModel<S, T> {
    fn default() -> Self {
        Self {
            rows: Rc::new(VecModel::from(Vec::new())),
            shown: Rc::default(),
        }
    }
}

impl<S: Clone + PartialEq, T: Clone + 'static> ShownModel<S, T> {
    pub fn model(&self) -> ModelRc<T> {
        ModelRc::from(Rc::clone(&self.rows))
    }

    pub fn sync(&self, wanted: &[S], to_row: impl Fn(&S) -> T) {
        let mut shown = self.shown.borrow_mut();
        for (index, source) in wanted.iter().enumerate() {
            if shown.get(index) == Some(source) {
                continue;
            }
            let row = to_row(source);
            if index < shown.len() {
                self.rows.set_row_data(index, row);
                shown[index] = source.clone();
            } else {
                self.rows.push(row);
                shown.push(source.clone());
            }
        }
        shown.truncate(wanted.len());
        while self.rows.row_count() > wanted.len() {
            self.rows.remove(self.rows.row_count() - 1);
        }
    }
}
