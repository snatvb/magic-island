use magic_island_shared::screen::IslandSize;

use crate::platform::{DEFAULT_ISLAND_SIZE, ISLAND_SIZES};

pub fn resolved(saved: Option<IslandSize>) -> IslandSize {
    match saved {
        Some(size) if ISLAND_SIZES.contains(&size) => size,
        _ => DEFAULT_ISLAND_SIZE,
    }
}
