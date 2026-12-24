use slint::SharedString;

use crate::LimitTileView;

use super::limit_groups::PanelGroup;

const TILES_IN_LINE: i32 = 3;

#[derive(Default)]
struct TileGrid {
    tiles: Vec<LimitTileView>,
    line: i32,
    column: i32,
}

impl TileGrid {
    fn start_line(&mut self) {
        if self.column > 0 {
            self.line += 1;
            self.column = 0;
        }
    }

    fn put(&mut self, tile: LimitTileView) {
        self.tiles.push(LimitTileView {
            line: self.line,
            column: self.column,
            ..tile
        });
        self.column += 1;
    }

    fn put_group(&mut self, group: &PanelGroup) {
        let named = LimitTileView {
            provider: group.provider.key().into(),
            machine_icon: group.machine_icon(),
            ..LimitTileView::default()
        };
        let tiles = group.bars.iter().enumerate().map(|(index, bar)| {
            let lead = if index == 0 {
                named.clone()
            } else {
                LimitTileView::default()
            };
            LimitTileView {
                bar: bar.clone(),
                ..lead
            }
        });
        for tiles in tiles.collect::<Vec<_>>().chunks(TILES_IN_LINE as usize) {
            if self.column + tiles.len() as i32 > TILES_IN_LINE {
                self.start_line();
            }
            for tile in tiles {
                self.put(tile.clone());
            }
        }
        if let Some(problem) = &group.problem {
            self.start_line();
            self.put(LimitTileView {
                problem: SharedString::from(problem.as_str()),
                ..named
            });
            self.start_line();
        }
    }
}

pub fn limit_tiles(groups: &[PanelGroup]) -> Vec<LimitTileView> {
    let mut grid = TileGrid::default();
    let mut machine = None;
    for group in groups {
        if group.machine_name() != machine {
            grid.start_line();
            machine = group.machine_name();
        }
        grid.put_group(group);
    }
    grid.tiles
}

pub fn tile_lines(tiles: &[LimitTileView]) -> i32 {
    tiles.last().map_or(0, |tile| tile.line + 1)
}

pub fn tile_columns(tiles: &[LimitTileView]) -> i32 {
    let used = tiles.iter().map(|tile| tile.column + 1);
    used.max().unwrap_or(1)
}
