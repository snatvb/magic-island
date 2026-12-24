struct Line<T> {
    taken: usize,
    items: Vec<T>,
}

pub(super) fn packed<T>(items: Vec<T>, columns: usize, span: impl Fn(&T) -> usize) -> Vec<Vec<T>> {
    let mut lines: Vec<Line<T>> = Vec::new();
    for item in items {
        let wanted = span(&item);
        let roomy = lines.iter_mut().find(|line| line.taken + wanted <= columns);
        match roomy {
            Some(line) => {
                line.taken += wanted;
                line.items.push(item);
            }
            None => lines.push(Line {
                taken: wanted,
                items: vec![item],
            }),
        }
    }
    lines.into_iter().map(|line| line.items).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_goes_to_the_first_line_with_room_for_it() {
        for (spans, expected) in [
            (vec![], vec![]),
            (vec![3, 3, 1, 1, 1], vec![vec![3], vec![3], vec![1, 1, 1]]),
            (vec![2, 2, 1, 1], vec![vec![2, 1], vec![2, 1]]),
            (vec![1, 3, 1, 1, 1], vec![vec![1, 1, 1], vec![3], vec![1]]),
            (vec![4, 1], vec![vec![4], vec![1]]),
        ] {
            assert_eq!(
                packed(spans.clone(), 3, |span| *span),
                expected,
                "{spans:?}"
            );
        }
    }
}
