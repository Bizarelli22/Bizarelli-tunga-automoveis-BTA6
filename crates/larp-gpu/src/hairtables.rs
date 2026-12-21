//! The two tables of the hair's colours, read when the title records their
//! copy (#1881 / larpcity/larp#3450: hair flickers grey at 30-45 FPS).
//!
//! The title keeps the colours of the hair on screen in two small textures,
//! a row for each, and copies both whole from a buffer every frame. A hair's
//! entry names its rows, and the rows move as characters come and go. Reading
//! the buffer at submission (`defer_fill`) could pick up the next frame's
//! rows, causing hair and beards to flash grey or wrong colours. Reading the
//! copy immediately at recording (`fill_now`) eliminates that race.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use crate::descriptor::View;

/// The hair resolve's programs (`CS_ResolveToGBufferTiled_0` to `_7`).
const RESOLVE: [&str; 8] = [
    "1c8165626a581de4",
    "0ccc14877cbec21e",
    "a83a0864ccef9b67",
    "738350c1a01b713a",
    "d240837d597ce9d1",
    "f7fecc64e2b98ed5",
    "0c0380d9ec648626",
    "54bcc8478432ba15",
];

/// Where the resolve's first table (root slot 0) holds their views, in bytes.
pub(crate) const VIEWS_AT: [u64; 2] = [31 * 32, 32 * 32];

struct Tables([AtomicUsize; 2]);

static TABLES: Tables = Tables::new();

impl Tables {
    const fn new() -> Tables {
        Tables([const { AtomicUsize::new(0) }; 2])
    }

    fn note(&self, views: [Option<View>; 2]) {
        for (table, view) in self.0.iter().zip(views) {
            if let Some(View::Shader(resource, _)) = view {
                table.store(resource, Relaxed);
            }
        }
    }

    fn holds(&self, resource: usize) -> bool {
        resource != 0 && self.0.iter().any(|t| t.load(Relaxed) == resource)
    }
}

pub(crate) fn resolves(hash: &str) -> bool {
    RESOLVE.contains(&hash)
}

pub(crate) fn note(views: [Option<View>; 2]) {
    TABLES.note(views);
}

pub(crate) fn is_table(resource: usize) -> bool {
    TABLES.holds(resource)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_textures_the_last_resolve_named_are_tables() {
        let tables = Tables::new();
        assert!(!tables.holds(0) && !tables.holds(0x10));
        tables.note([Some(View::Shader(0x10, None)), Some(View::Shader(0x20, None))]);
        assert!(tables.holds(0x10) && tables.holds(0x20) && !tables.holds(0x30));
        tables.note([Some(View::Shader(0x30, None)), None]);
        assert!(!tables.holds(0x10) && tables.holds(0x20) && tables.holds(0x30));
    }
}
