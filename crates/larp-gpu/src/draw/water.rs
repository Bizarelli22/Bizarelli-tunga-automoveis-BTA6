//! Full-resolution water resolve, adapted from Nerr/larp-nerr f73e22b
//! via aqu1nex (VODKA #533). See the paired tile and coordinate rules in
//! larp-shader's by_hash/code.rs. The title uses the half-size dispatch
//! record even when only the full-size record has been populated.

use super::*;

const RECORD_DISTANCE: u64 = 64;
const WATER_RESOLVE_HASH: &str = "9a33a94e28209a2f";

type Extent = (u64, u32);

pub(super) struct FullRecord {
    pub address: u64,
    pub needs_split: bool,
}

// The +0 record counts four 8x8 groups per active 16x16 tile. We know
// the grid, not the GPU's active count. Only route a redirected record
// through the split pass when the grid can exceed the host X limit.
fn needs_split((width, height): Extent) -> bool {
    let tiles = width.div_ceil(16).saturating_mul(u64::from(height.div_ceil(16)));
    tiles > u64::from(crate::indirect::PART / 4)
}

type Layout = (Extent, Extent, bool);

fn first_layout(seen: &[std::sync::OnceLock<Layout>], layout: Layout) -> bool {
    for slot in seen {
        let mut first = false;
        let saved = slot.get_or_init(|| {
            first = true;
            layout
        });
        if *saved == layout {
            return first;
        }
    }
    false
}

fn full_record(
    address: u64,
    record_bytes: u64,
    (start, bytes): (u64, u64),
    traced: Extent,
    written: Extent,
) -> Option<u64> {
    if traced != written || traced.0 == 0 || traced.1 == 0 || record_bytes < 12 {
        return None;
    }
    let offset = address.checked_sub(start)?;
    if offset % 4 != 0 || offset.checked_add(record_bytes)? > bytes {
        return None;
    }
    let at = address.checked_sub(RECORD_DISTANCE)?;
    (at >= start).then_some(at)
}

fn view_handle(heap: &crate::descriptor::Heap, table: u64, offset_dwords: u32) -> Option<u64> {
    let handle = table.checked_add(u64::from(offset_dwords) * 4)?;
    (heap.handle(heap.index(handle)?)? == handle).then_some(handle)
}

impl State {
    pub(super) fn water_arguments(
        &self,
        pipeline: &HostPipeline,
        address: u64,
        record_bytes: u64,
        span: (u64, u64),
    ) -> Option<FullRecord> {
        let stage = pipeline.stages.first()?;
        if !stage.shader.hash.eq_ignore_ascii_case(WATER_RESOLVE_HASH) {
            return None;
        }
        let &Root::Table(table) = self.roots_ref(true).get(1)? else {
            return None;
        };
        let heap = self.heap_of(table)?;
        if heap.samplers() {
            return None;
        }
        let extent = |offset: u32, kind| -> Option<Extent> {
            if !stage.translated().used.iter().any(|u| {
                u.root == RootType::Table
                    && u.slot == 1
                    && u.kind == kind
                    && u.table_offset_dwords == offset
            }) {
                return None;
            }
            let handle = view_handle(heap, table, offset)?;
            let view = crate::descriptor::view(handle)?;
            let view = crate::descriptor::host::placed_texture(&view).unwrap_or(view);
            let (resource, mip) = match (kind, view) {
                (ResourceType::Srv, View::Shader(r, None))
                | (ResourceType::Uav, View::Unordered(r, _, None)) => (r, 0),
                (ResourceType::Srv, View::Shader(r, Some(d)))
                    if d[1] == D3D12_SRV_DIMENSION_TEXTURE2D.0 as u32 =>
                {
                    (r, d[4])
                }
                (ResourceType::Uav, View::Unordered(r, _, Some(d)))
                    if d[1] == D3D12_UAV_DIMENSION_TEXTURE2D.0 as u32 =>
                {
                    (r, d[2])
                }
                _ => return None,
            };
            let copy = crate::resource::host_copy(resource as This)?;
            // SAFETY: the shared host copy retains the texture for this call.
            let desc = unsafe { copy.texture.GetDesc() };
            if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
                || mip >= u32::from(desc.MipLevels)
            {
                return None;
            }
            Some((
                desc.Width.checked_shr(mip)?.max(1),
                desc.Height.checked_shr(mip)?.max(1),
            ))
        };
        let traced = extent(104, ResourceType::Srv)?;
        let written = extent(128, ResourceType::Uav)?;
        let record = full_record(address, record_bytes, span, traced, written);
        static SEEN: [std::sync::OnceLock<Layout>; 16] = [const { std::sync::OnceLock::new() }; 16];
        if first_layout(&SEEN, (traced, written, record.is_some())) {
            let ray_ids = extent(48, ResourceType::Srv);
            let packed_output = extent(144, ResourceType::Uav);
            tracing::info!(
                ?traced,
                ?written,
                full_record = record.is_some(),
                split_grid = record.is_some() && needs_split(written),
                ?ray_ids,
                ?packed_output,
                "water reflections: temporal resolve"
            );
        }
        record.map(|address| FullRecord { address, needs_split: needs_split(written) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_resolve_preserves_tile_quarters_across_the_group_limit() {
        let part = crate::indirect::PART;
        assert!(!needs_split((127 * 16, 129 * 16)));
        assert!(needs_split((2048, 2048)));
        assert!(!needs_split((1920, 1080)));
        assert!(needs_split((3840, 2160)));
        for tiles in [16_383, 16_384, 240 * 135, 240 * 136] {
            let groups = tiles * 4;
            assert!(groups <= crate::indirect::SPLIT * part);
            let mut seen = vec![0u8; tiles as usize];
            for base in (0..groups).step_by(part as usize) {
                for local in 0..part.min(groups - base) {
                    let group = local + base;
                    let mask = &mut seen[(group >> 2) as usize];
                    let quarter = 1 << (group & 3);
                    assert_eq!(*mask & quarter, 0);
                    *mask |= quarter;
                }
            }
            assert!(seen.iter().all(|&mask| mask == 0xf));
        }
    }

    #[test]
    fn water_record_requires_equal_nonzero_extents() {
        let full = (1920, 1080);
        assert_eq!(full_record(4096 + 64, 12, (4096, 96), full, full), Some(4096));
        assert_eq!(full_record(4096 + 84, 12, (4096, 96), full, full), Some(4116));
        for offset in [0, 60, 65, 88] {
            assert_eq!(full_record(4096 + offset, 12, (4096, 96), full, full), None);
        }
        assert_eq!(full_record(4096 + 64, 12, (4096, 96), (960, 540), full), None);
        assert_eq!(full_record(64, 8, (0, 96), full, full), None);
    }
}
