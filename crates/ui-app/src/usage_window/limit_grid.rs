#[derive(Clone, Copy)]
pub(super) struct Size {
    pub(super) columns: usize,
    pub(super) rows: usize,
}

struct Stack<'a, T> {
    size: Size,
    items: Vec<&'a T>,
}

pub(super) type Line<'a, T> = Vec<Vec<&'a T>>;

pub(super) fn packed<T>(
    items: &[T],
    columns: usize,
    size: impl Fn(&T) -> Size,
) -> Vec<Line<'_, T>> {
    let mut lines: Vec<Line<T>> = Vec::new();
    for item in items {
        let joined = lines.iter().enumerate().find_map(|(place, line)| {
            let together = line.iter().flatten().copied().chain([item]);
            Some((place, one_line(together.collect(), columns, &size)?))
        });
        match joined {
            Some((place, line)) => lines[place] = line,
            None => lines.push(vec![vec![item]]),
        }
    }
    lines
}

fn one_line<'a, T>(
    items: Vec<&'a T>,
    columns: usize,
    size: &impl Fn(&T) -> Size,
) -> Option<Line<'a, T>> {
    let tallest = items.iter().map(|item| size(item).rows).max()?;
    let mut stacks: Vec<Stack<T>> = Vec::new();
    for item in items {
        let wanted = size(item);
        let has_room = |stack: &&mut Stack<T>| {
            stack.size.columns == wanted.columns && stack.size.rows + wanted.rows <= tallest
        };
        match stacks.iter_mut().find(has_room) {
            Some(stack) => {
                stack.size.rows += wanted.rows;
                stack.items.push(item);
            }
            None => stacks.push(Stack {
                size: wanted,
                items: vec![item],
            }),
        }
    }
    let taken: usize = stacks.iter().map(|stack| stack.size.columns).sum();
    (taken <= columns).then(|| stacks.into_iter().map(|stack| stack.items).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: (char, usize, usize) = ('Q', 2, 2);

    #[test]
    fn small_items_fill_a_line_and_stack_beside_a_tall_one() {
        let wide = |name| (name, 3, 1);
        let pair = |name| (name, 2, 1);
        let one = |name| (name, 1, 1);
        for (items, expected) in [
            (vec![], ""),
            (vec![wide('A'), wide('B')], "A / B"),
            (vec![one('a'), one('b'), one('c'), one('d')], "a b c / d"),
            (vec![one('a'), wide('A'), one('b')], "a b / A"),
            (vec![pair('P'), pair('R'), one('a'), one('b')], "P a / R b"),
            (vec![SQUARE, one('a')], "Q a"),
            (vec![one('a'), SQUARE, one('b')], "ab Q"),
            (vec![one('a'), one('b'), SQUARE], "ab Q"),
            (vec![SQUARE, one('a'), one('b'), one('c')], "Q ab / c"),
            (vec![pair('P'), SQUARE, one('a')], "P a / Q"),
        ] {
            let lines = packed(&items, 3, |&(_, columns, rows)| Size { columns, rows });
            let stack_text = |stack: &Vec<&(char, usize, usize)>| -> String {
                stack.iter().map(|item| item.0).collect()
            };
            let line_text =
                |line: &Line<_>| line.iter().map(stack_text).collect::<Vec<_>>().join(" ");
            let shown: Vec<String> = lines.iter().map(line_text).collect();
            assert_eq!(shown.join(" / "), expected, "{items:?}");
        }
    }
}
