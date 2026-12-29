//! Snapshot hair colour and strand-width uploads when recording the copy (#1881 / #4932).
//!
//! The title fills three small textures from buffers every frame: two with
//! strand colours and one with strand widths. Each character references rows
//! whose positions can change as characters come and go. At 30-45 fps the title
//! can reuse the buffer before submission, so a deferred copy can pair this
//! frame's row indices with next frame's rows (causing hair/beards to flash
//! wrong colours or corrupted/pixelated strand widths).
//!
//! The compute programs' descriptor tables identify the three textures
//! ([`views`], [`note_entries`]). Subsequent uploads to any of them are read
//! immediately at recording in `crate::list`.

use std::sync::Mutex;
use std::sync::atomic::{
    AtomicU64, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};

use crate::descriptor::View;

/// The three tables: two for strand colours and one for strand widths.
const TABLE_COUNT: usize = 3;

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

/// Makes vertices of hair strands using the strand-width table.
const STRAND_WIDTH: &str = "72f552f4553fb5f9";

/// Where the resolve's first table (root slot 0) holds the colour views, in bytes.
pub(crate) const VIEWS_AT: [u64; 2] = [31 * 32, 32 * 32];
const RESOLVE_VIEWS: [(usize, u64); 2] = [(0, VIEWS_AT[0]), (1, VIEWS_AT[1])];
/// Where `STRAND_WIDTH`'s first table (root slot 0) holds the width view, in bytes (240 dwords).
const WIDTH_VIEWS: [(usize, u64); 1] = [(2, 30 * 32)];

/// The three textures, as the last resolve or width shader named them (0: none yet).
///
/// `holds()` stays lock-free on the recording hot path, while `note_entries()`
/// and `forget()` synchronize through `lock` + `forgets` so a released resource
/// address can never be published after `forget()` ran.
struct Tables {
    slots: [AtomicUsize; TABLE_COUNT],
    forgets: AtomicU64,
    lock: Mutex<()>,
}

static TABLES: Tables = Tables::new();

impl Tables {
    const fn new() -> Tables {
        Tables {
            slots: [const { AtomicUsize::new(0) }; TABLE_COUNT],
            forgets: AtomicU64::new(0),
            lock: Mutex::new(()),
        }
    }

    fn note_entries(
        &self,
        entries: &[(usize, u64)],
        mut read_view: impl FnMut(u64) -> Option<View>,
    ) {
        if entries.is_empty() {
            return;
        }
        for _ in 0..2 {
            let before = self.forgets.load(Acquire);
            let mut resolved = [None; TABLE_COUNT];
            let mut unchanged = true;
            for &(table, at) in entries {
                if table < TABLE_COUNT
                    && let Some(View::Shader(resource, _)) = read_view(at)
                {
                    resolved[table] = Some(resource);
                    if self.slots[table].load(Acquire) != resource {
                        unchanged = false;
                    }
                }
            }
            // Steady-state fast path: skip mutex once all slots match and no forget interleaved.
            if unchanged && self.forgets.load(Acquire) == before {
                return;
            }
            let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            if self.forgets.load(Acquire) != before {
                continue;
            }
            for (slot, resource) in self.slots.iter().zip(resolved) {
                if let Some(resource) = resource {
                    slot.store(resource, Release);
                }
            }
            return;
        }
    }

    fn holds(&self, resource: usize) -> bool {
        resource != 0 && self.slots.iter().any(|t| t.load(Relaxed) == resource)
    }

    fn forget(&self, resource: usize) {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.forgets.fetch_add(1, Release);
        for table in &self.slots {
            if table.load(Relaxed) == resource {
                table.store(0, Release);
            }
        }
    }
}

/// The `(table_index, byte_offset)` entries in root table 0 read by compute program `hash`.
pub(crate) fn views(hash: &str) -> &'static [(usize, u64)] {
    if RESOLVE.contains(&hash) {
        &RESOLVE_VIEWS
    } else if hash == STRAND_WIDTH {
        &WIDTH_VIEWS
    } else {
        &[]
    }
}

/// Record the hair table textures listed in `entries`, resolving each descriptor
/// byte offset outside the tables lock.
pub(crate) fn note_entries(
    entries: &[(usize, u64)],
    read_view: impl FnMut(u64) -> Option<View>,
) {
    TABLES.note_entries(entries, read_view);
}

/// The title released the object `resource` (`crate::resource`).
pub(crate) fn forget(resource: usize) {
    if resource != 0 {
        TABLES.forget(resource);
    }
}

pub(crate) fn is_table(resource: usize) -> bool {
    TABLES.holds(resource)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_colour_and_strand_width_tables_and_forgets_released_resources() {
        let tables = Tables::new();
        assert!(!tables.holds(0) && !tables.holds(0x10));

        // Colour resolve updates slots 0 and 1.
        tables.note_entries(views(RESOLVE[0]), |at| match at {
            a if a == VIEWS_AT[0] => Some(View::Shader(0x10, None)),
            a if a == VIEWS_AT[1] => Some(View::Shader(0x20, None)),
            _ => None,
        });
        assert!(tables.holds(0x10) && tables.holds(0x20) && !tables.holds(0x30));

        // Strand-width shader updates slot 2 without clobbering colour slots.
        tables.note_entries(views(STRAND_WIDTH), |at| {
            (at == 30 * 32).then_some(View::Shader(0x30, None))
        });
        assert!(tables.holds(0x10) && tables.holds(0x20) && tables.holds(0x30));

        // Releasing the width texture revokes only slot 2.
        tables.forget(0x30);
        assert!(tables.holds(0x10) && tables.holds(0x20) && !tables.holds(0x30));

        // Interleaving forget during lookup must never publish a released address.
        let mut first = true;
        let mut calls = 0;
        tables.note_entries(views(STRAND_WIDTH), |_| {
            calls += 1;
            if first {
                first = false;
                tables.forget(0x40);
                Some(View::Shader(0x40, None))
            } else {
                None
            }
        });
        assert_eq!(calls, 2);
        assert!(!tables.holds(0x40));
    }
}
