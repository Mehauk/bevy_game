use std::collections::{HashMap, HashSet};

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::{
        render_resource::{
            Buffer, BufferDescriptor, BufferUsages, Extent3d, TextureDimension, TextureFormat,
            TextureUsages,
        },
        renderer::{RenderDevice, RenderQueue},
    },
};

use crate::marching_cubes::constants::{
    CELLS_PER_BLOCK, DENSITY_TEXELS, MAX_INDICES_PER_BLOCK, MAX_POOL_BLOCKS,
    MAX_VERTICES_PER_BLOCK, VERTEX_ID_VOLUME,
};

pub const TERRAIN_VERTEX_BYTES: u64 = 32;
pub const INDEX_BYTES: u64 = 4;
pub const INDIRECT_ARGS_BYTES: u64 = 20;
pub const MAX_BLOCKS_BUILT_PER_FRAME: usize = 12;
pub const SLOT_VERTEX_BUFFER_BYTES: u64 = MAX_VERTICES_PER_BLOCK as u64 * TERRAIN_VERTEX_BYTES;
pub const SLOT_INDEX_BUFFER_BYTES: u64 = MAX_INDICES_PER_BLOCK as u64 * INDEX_BYTES;
pub const SLOT_ARGS_USAGE: BufferUsages = BufferUsages::STORAGE
    .union(BufferUsages::INDIRECT)
    .union(BufferUsages::COPY_DST)
    .union(BufferUsages::COPY_SRC);

pub const DENSITY_VOLUME_BYTES: u64 = DENSITY_TEXELS as u64 * INDEX_BYTES;
pub const VERTEX_ID_TEXELS: u32 = VERTEX_ID_VOLUME[0] * VERTEX_ID_VOLUME[1] * VERTEX_ID_VOLUME[2];
pub const VERTEX_ID_VOLUME_BYTES: u64 = VERTEX_ID_TEXELS as u64 * INDEX_BYTES;
pub const NONEMPTY_CELLS_BYTES: u64 = CELLS_PER_BLOCK as u64 * INDEX_BYTES;
pub const VERT_REQUEST_BYTES: u64 = 3 * CELLS_PER_BLOCK as u64 * INDEX_BYTES;
pub const COUNTER_WORDS: usize = 8;
pub const COUNTER_BYTES: u64 = COUNTER_WORDS as u64 * INDEX_BYTES;
pub const COUNTER_NONEMPTY: usize = 0;
pub const COUNTER_VERTS: usize = 1;
pub const DISPATCH_VERTS: usize = 2;
pub const DISPATCH_CELLS: usize = 5;
pub const THREADS_PER_WORKGROUP: u32 = 64;
pub const DISPATCH_VERTS_BYTES: u64 = DISPATCH_VERTS as u64 * INDEX_BYTES;
pub const DISPATCH_CELLS_BYTES: u64 = DISPATCH_CELLS as u64 * INDEX_BYTES;

pub fn indirect_dispatch_groups(items: u32) -> u32 {
    items.div_ceil(THREADS_PER_WORKGROUP)
}

pub const VERTEX_ID_FORMAT: TextureFormat = TextureFormat::R32Uint;

pub fn vertex_id_scratch_image() -> Image {
    let mut image = Image::new_fill(
        Extent3d {
            width: VERTEX_ID_VOLUME[0],
            height: VERTEX_ID_VOLUME[1],
            depth_or_array_layers: VERTEX_ID_VOLUME[2],
        },
        TextureDimension::D3,
        &[0u8; 4],
        VERTEX_ID_FORMAT,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage |= TextureUsages::STORAGE_BINDING;
    image
}

pub struct VoxelScratch {
    pub nonempty_cells: Buffer,
    pub vert_requests: Buffer,
    pub counters: Buffer,
}

impl VoxelScratch {
    pub fn new(device: &RenderDevice, queue: &RenderQueue) -> Self {
        Self {
            nonempty_cells: zeroed_buffer(
                device,
                queue,
                "mc_nonempty_cells",
                NONEMPTY_CELLS_BYTES,
                BufferUsages::STORAGE | BufferUsages::COPY_DST,
            ),
            vert_requests: zeroed_buffer(
                device,
                queue,
                "mc_vert_requests",
                VERT_REQUEST_BYTES,
                BufferUsages::STORAGE | BufferUsages::COPY_DST,
            ),
            counters: zeroed_buffer(
                device,
                queue,
                "mc_counters",
                COUNTER_BYTES,
                BufferUsages::STORAGE | BufferUsages::INDIRECT | BufferUsages::COPY_DST,
            ),
        }
    }

    pub fn reset(&self, queue: &RenderQueue) {
        queue.write_buffer(&self.counters, 0, &[0u8; COUNTER_BYTES as usize]);
    }
}

fn zeroed_buffer(
    device: &RenderDevice,
    queue: &RenderQueue,
    label: &'static str,
    bytes: u64,
    usage: BufferUsages,
) -> Buffer {
    let buffer = device.create_buffer(&BufferDescriptor {
        label: Some(label),
        size: bytes,
        usage,
        mapped_at_creation: false,
    });
    queue.write_buffer(&buffer, 0, &vec![0u8; bytes as usize]);
    buffer
}

pub struct SlotBuffers {
    pub vertex_buffer: Buffer,
    pub index_buffer: Buffer,
    pub args: Buffer,
}

pub struct VoxelSlotBuffers {
    slots: Vec<SlotBuffers>,
}

impl VoxelSlotBuffers {
    pub fn new(device: &RenderDevice, queue: &RenderQueue) -> Self {
        Self::with_slots(device, queue, MAX_POOL_BLOCKS as usize)
    }

    pub fn with_slots(device: &RenderDevice, queue: &RenderQueue, slots: usize) -> Self {
        Self {
            slots: (0..slots)
                .map(|_| SlotBuffers {
                    vertex_buffer: device.create_buffer(&BufferDescriptor {
                        label: Some("voxel_slot_vertices"),
                        size: SLOT_VERTEX_BUFFER_BYTES,
                        usage: BufferUsages::STORAGE
                            | BufferUsages::VERTEX
                            | BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    }),
                    index_buffer: device.create_buffer(&BufferDescriptor {
                        label: Some("voxel_slot_indices"),
                        size: SLOT_INDEX_BUFFER_BYTES,
                        usage: BufferUsages::STORAGE
                            | BufferUsages::INDEX
                            | BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    }),
                    args: zeroed_buffer(
                        device,
                        queue,
                        "voxel_slot_args",
                        INDIRECT_ARGS_BYTES,
                        SLOT_ARGS_USAGE,
                    ),
                })
                .collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn get(&self, slot: usize) -> Option<&SlotBuffers> {
        self.slots.get(slot)
    }
}
pub const POOL_MEMORY_BYTES: u64 = MAX_POOL_BLOCKS as u64
    * (SLOT_VERTEX_BUFFER_BYTES + SLOT_INDEX_BUFFER_BYTES + INDIRECT_ARGS_BYTES);

pub const CELL_WORD_Z_SHIFT: u32 = 24;
pub const CELL_WORD_Y_SHIFT: u32 = 16;
pub const CELL_WORD_X_SHIFT: u32 = 8;
pub const CELL_WORD_LOW_MASK: u32 = 0xFF;

pub fn pack_cell_word(z: u32, y: u32, x: u32, low: u32) -> u32 {
    (z << CELL_WORD_Z_SHIFT) | (y << CELL_WORD_Y_SHIFT) | (x << CELL_WORD_X_SHIFT) | low
}

pub fn unpack_cell_x(word: u32) -> u32 {
    (word >> CELL_WORD_X_SHIFT) & CELL_WORD_LOW_MASK
}

pub fn unpack_cell_y(word: u32) -> u32 {
    (word >> CELL_WORD_Y_SHIFT) & CELL_WORD_LOW_MASK
}

pub fn unpack_cell_z(word: u32) -> u32 {
    word >> CELL_WORD_Z_SHIFT
}

pub fn unpack_cell_low(word: u32) -> u32 {
    word & CELL_WORD_LOW_MASK
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlockKey {
    pub origin_voxel: [i32; 3],
    pub lod: u32,
}

impl BlockKey {
    pub fn new(origin_voxel: [i32; 3], lod: u32) -> Self {
        Self { origin_voxel, lod }
    }
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    key: Option<BlockKey>,
    last_used: u64,
    index_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acquire {
    Existing(usize),
    New(usize),
    Deferred,
}

pub struct VoxelPool {
    slots: Vec<Slot>,
    free: Vec<usize>,
    occupied: HashMap<BlockKey, usize>,
    empty: HashSet<BlockKey>,
    frame: u64,
    built_this_frame: usize,
    empty_hits: u64,
    evictions: u64,
}

impl Default for VoxelPool {
    fn default() -> Self {
        Self::new()
    }
}

impl VoxelPool {
    pub fn new() -> Self {
        Self::with_slots(MAX_POOL_BLOCKS as usize)
    }

    pub fn with_slots(slots: usize) -> Self {
        Self {
            slots: vec![
                Slot {
                    key: None,
                    last_used: 0,
                    index_count: 0,
                };
                slots
            ],
            free: (0..slots).rev().collect(),
            occupied: HashMap::new(),
            empty: HashSet::new(),
            frame: 0,
            built_this_frame: 0,
            empty_hits: 0,
            evictions: 0,
        }
    }

    pub fn begin_frame(&mut self, frame: u64) {
        self.frame = frame;
        self.built_this_frame = 0;
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn occupied_slots(&self) -> usize {
        self.occupied.len()
    }

    pub fn free_slots(&self) -> usize {
        self.free.len()
    }

    pub fn empty_cache_len(&self) -> usize {
        self.empty.len()
    }

    pub fn empty_cache_hits(&self) -> u64 {
        self.empty_hits
    }

    pub fn evictions(&self) -> u64 {
        self.evictions
    }

    pub fn slot_of(&self, key: BlockKey) -> Option<usize> {
        self.occupied.get(&key).copied()
    }

    pub fn holds(&self, key: BlockKey) -> bool {
        self.occupied.contains_key(&key) || self.empty.contains(&key)
    }

    pub fn index_count(&self, slot: usize) -> u32 {
        self.slots[slot].index_count
    }

    pub fn drawn_blocks(&self) -> impl Iterator<Item = BlockKey> + '_ {
        self.slots
            .iter()
            .filter(|slot| slot.index_count > 0)
            .filter_map(|slot| slot.key)
    }

    pub fn is_finished(&self, key: BlockKey) -> bool {
        match self.occupied.get(&key) {
            Some(slot) => self.slots[*slot].index_count > 0,
            None => self.empty.contains(&key),
        }
    }

    pub fn is_known_empty(&mut self, key: BlockKey) -> bool {
        let known = self.empty.contains(&key);
        if known {
            self.empty_hits += 1;
        }
        known
    }

    pub fn acquire(&mut self, key: BlockKey) -> Acquire {
        if let Some(slot) = self.occupied.get(&key).copied() {
            self.slots[slot].last_used = self.frame;
            return Acquire::Existing(slot);
        }
        if self.empty.contains(&key) {
            self.empty_hits += 1;
            return Acquire::Deferred;
        }
        if self.built_this_frame >= MAX_BLOCKS_BUILT_PER_FRAME {
            return Acquire::Deferred;
        }
        let slot = match self.free.pop() {
            Some(slot) => slot,
            None => match self.eviction_candidate() {
                Some(slot) => {
                    self.evictions += 1;
                    self.recycle_slot(slot);
                    slot
                }
                None => return Acquire::Deferred,
            },
        };
        self.built_this_frame += 1;
        self.slots[slot] = Slot {
            key: Some(key),
            last_used: self.frame,
            index_count: 0,
        };
        self.occupied.insert(key, slot);
        Acquire::New(slot)
    }

    pub fn record_index_count(&mut self, slot: usize, index_count: u32) {
        self.slots[slot].index_count = index_count;
    }

    pub fn touch(&mut self, key: BlockKey) {
        if let Some(slot) = self.occupied.get(&key).copied() {
            self.slots[slot].last_used = self.frame;
        }
    }

    pub fn mark_empty(&mut self, key: BlockKey) -> bool {
        let Some(slot) = self.occupied.remove(&key) else {
            return false;
        };
        self.empty.insert(key);
        self.free_slot(slot);
        true
    }

    pub fn release(&mut self, key: BlockKey) -> bool {
        let held = self.occupied.remove(&key);
        let cached = self.empty.remove(&key);
        if let Some(slot) = held {
            self.free_slot(slot);
        }
        held.is_some() || cached
    }

    pub fn evict(&mut self, key: BlockKey) -> Option<usize> {
        let slot = self.occupied.remove(&key)?;
        self.evictions += 1;
        self.free_slot(slot);
        Some(slot)
    }

    pub fn forget_invisible(&mut self, visible: impl Fn(BlockKey) -> bool) {
        let mut stale: Vec<BlockKey> = self.occupied.keys().copied().collect();
        stale.extend(self.empty.iter().copied());
        for key in stale {
            if visible(key) {
                continue;
            }
            self.empty.remove(&key);
            if let Some(slot) = self.occupied.remove(&key) {
                self.free_slot(slot);
            }
        }
    }

    fn eviction_candidate(&self) -> Option<usize> {
        let mut best: Option<(u64, usize)> = None;
        for (index, slot) in self.slots.iter().enumerate() {
            if slot.key.is_none() {
                continue;
            }
            match best {
                Some((last, _)) if slot.last_used >= last => {}
                _ => best = Some((slot.last_used, index)),
            }
        }
        best.map(|(_, index)| index)
    }

    fn recycle_slot(&mut self, slot: usize) {
        if let Some(key) = self.slots[slot].key {
            self.occupied.remove(&key);
        }
        self.slots[slot] = Slot {
            key: None,
            last_used: 0,
            index_count: 0,
        };
    }

    fn free_slot(&mut self, slot: usize) {
        self.recycle_slot(slot);
        self.free.push(slot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marching_cubes::constants::CELLS_PER_AXIS;

    fn key(x: i32, lod: u32) -> BlockKey {
        BlockKey::new([x, 0, 0], lod)
    }

    #[test]
    fn the_slot_args_buffer_feeds_both_the_draw_and_the_readback() {
        assert!(SLOT_ARGS_USAGE.contains(BufferUsages::INDIRECT));
        assert!(SLOT_ARGS_USAGE.contains(BufferUsages::COPY_SRC));
        assert!(SLOT_ARGS_USAGE.contains(BufferUsages::COPY_DST));
    }

    #[test]
    fn a_fresh_pool_has_every_slot_free() {
        let pool = VoxelPool::new();
        assert_eq!(pool.len(), MAX_POOL_BLOCKS as usize);
        assert_eq!(pool.free_slots(), MAX_POOL_BLOCKS as usize);
        assert_eq!(pool.occupied_slots(), 0);
        assert!(!pool.is_empty());
    }

    #[test]
    fn slot_buffers_fit_the_declared_budget() {
        assert_eq!(SLOT_VERTEX_BUFFER_BYTES, 786_432);
        assert_eq!(SLOT_INDEX_BUFFER_BYTES, 589_824);
        assert_eq!(INDIRECT_ARGS_BYTES, 20);
        assert_eq!(POOL_MEMORY_BYTES, 1_056_979_968);
    }

    #[test]
    fn the_shared_scratch_buffers_are_the_declared_sizes() {
        assert_eq!(DENSITY_VOLUME_BYTES, 364_500);
        assert_eq!(VERTEX_ID_TEXELS, 107_811);
        assert_eq!(VERTEX_ID_VOLUME_BYTES, 431_244);
        assert_eq!(NONEMPTY_CELLS_BYTES, 143_748);
        assert_eq!(VERT_REQUEST_BYTES, 431_244);
        assert_eq!(COUNTER_BYTES, 32);
    }

    #[test]
    fn the_indirect_dispatch_rounds_up_to_whole_workgroups() {
        assert_eq!(indirect_dispatch_groups(0), 0);
        assert_eq!(indirect_dispatch_groups(1), 1);
        assert_eq!(indirect_dispatch_groups(THREADS_PER_WORKGROUP), 1);
        assert_eq!(indirect_dispatch_groups(THREADS_PER_WORKGROUP + 1), 2);
        assert_eq!(indirect_dispatch_groups(CELLS_PER_BLOCK), 562);
    }

    #[test]
    fn the_counter_words_hold_both_dispatch_triples() {
        assert_eq!(COUNTER_NONEMPTY + 1, COUNTER_VERTS);
        assert_eq!(COUNTER_VERTS + 1, DISPATCH_VERTS);
        assert_eq!(DISPATCH_VERTS + 3, DISPATCH_CELLS);
        assert_eq!(DISPATCH_CELLS + 3, COUNTER_WORDS);
    }

    #[test]
    fn the_vertex_id_scratch_is_a_packed_r32uint_volume() {
        let image = vertex_id_scratch_image();
        let descriptor = &image.texture_descriptor;
        assert_eq!(descriptor.size.width, VERTEX_ID_VOLUME[0]);
        assert_eq!(descriptor.size.height, VERTEX_ID_VOLUME[1]);
        assert_eq!(descriptor.size.depth_or_array_layers, VERTEX_ID_VOLUME[2]);
        assert_eq!(descriptor.format, VERTEX_ID_FORMAT);
        assert!(descriptor.usage.contains(TextureUsages::STORAGE_BINDING));
    }

    #[test]
    fn packed_cell_words_survive_a_round_trip() {
        let far = CELLS_PER_AXIS - 1;
        let word = pack_cell_word(far, far, far, CELL_WORD_LOW_MASK);
        assert_eq!(unpack_cell_z(word), far);
        assert_eq!(unpack_cell_y(word), far);
        assert_eq!(unpack_cell_x(word), far);
        assert_eq!(unpack_cell_low(word), CELL_WORD_LOW_MASK);
        for z in [0u32, 1, 17, 32] {
            for y in [0u32, 5, 20, 32] {
                for x in [0u32, 9, 26, 32] {
                    for low in [0u32, 1, 45, 255] {
                        let word = pack_cell_word(z, y, x, low);
                        assert_eq!(unpack_cell_z(word), z);
                        assert_eq!(unpack_cell_y(word), y);
                        assert_eq!(unpack_cell_x(word), x);
                        assert_eq!(unpack_cell_low(word), low);
                    }
                }
            }
        }
    }

    #[test]
    fn a_second_request_for_a_block_reuses_its_slot() {
        let mut pool = VoxelPool::new();
        pool.begin_frame(0);
        let Acquire::New(first) = pool.acquire(key(1, 0)) else {
            panic!("the first request must allocate");
        };
        pool.begin_frame(1);
        assert_eq!(pool.acquire(key(1, 0)), Acquire::Existing(first));
        assert_eq!(pool.occupied_slots(), 1);
        assert_eq!(pool.free_slots(), (MAX_POOL_BLOCKS - 1) as usize);
    }

    #[test]
    fn only_blocks_that_got_triangles_are_drawn() {
        let mut pool = VoxelPool::new();
        pool.begin_frame(0);
        let Acquire::New(carved) = pool.acquire(key(1, 0)) else {
            panic!("the first request must allocate");
        };
        let Acquire::New(hollow) = pool.acquire(key(2, 0)) else {
            panic!("the second request must allocate");
        };
        pool.record_index_count(carved, 12);
        assert_eq!(pool.drawn_blocks().collect::<Vec<_>>(), vec![key(1, 0)]);
        pool.record_index_count(hollow, 0);
        assert_eq!(pool.drawn_blocks().collect::<Vec<_>>(), vec![key(1, 0)]);
    }

    #[test]
    fn only_a_handful_of_blocks_is_built_in_one_frame() {
        let mut pool = VoxelPool::new();
        pool.begin_frame(0);
        for index in 0..MAX_BLOCKS_BUILT_PER_FRAME {
            assert!(matches!(pool.acquire(key(index as i32, 0)), Acquire::New(_)));
        }
        assert_eq!(pool.acquire(key(99, 0)), Acquire::Deferred);
        pool.begin_frame(1);
        assert!(matches!(pool.acquire(key(99, 0)), Acquire::New(_)));
    }

    #[test]
    fn a_full_pool_evicts_the_least_recently_used_block() {
        let mut pool = VoxelPool::with_slots(3);
        pool.begin_frame(0);
        let a = pool.acquire(key(0, 0));
        let b = pool.acquire(key(1, 0));
        let c = pool.acquire(key(2, 0));
        pool.begin_frame(1);
        pool.acquire(key(0, 0));
        pool.acquire(key(1, 0));
        let Acquire::New(slot) = pool.acquire(key(3, 0)) else {
            panic!("a slot must be reclaimed");
        };
        assert_eq!(pool.slot_of(key(2, 0)), None);
        assert_eq!(pool.evictions(), 1);
        assert!(matches!(a, Acquire::New(_)));
        assert!(matches!(b, Acquire::New(_)));
        assert!(matches!(c, Acquire::New(_)));
        assert_eq!(pool.slot_of(key(3, 0)), Some(slot));
        assert_eq!(pool.occupied_slots(), 3);
        assert_eq!(pool.free_slots(), 0);
    }

    #[test]
    fn an_evicted_slot_is_never_handed_out_twice() {
        let mut pool = VoxelPool::with_slots(3);
        pool.begin_frame(0);
        pool.acquire(key(0, 0));
        pool.acquire(key(1, 0));
        pool.acquire(key(2, 0));
        for frame in 1..6i32 {
            pool.begin_frame(frame as u64);
            assert!(matches!(pool.acquire(key(10 + frame, 0)), Acquire::New(_)));
            assert_eq!(
                pool.occupied_slots() + pool.free_slots(),
                3,
                "frame {frame} handed one slot to two blocks"
            );
        }
        assert_eq!(pool.evictions(), 5);
    }

    #[test]
    fn an_empty_block_needs_no_slot_and_stays_cached() {
        let mut pool = VoxelPool::new();
        pool.begin_frame(0);
        let Acquire::New(slot) = pool.acquire(key(7, 2)) else {
            panic!("the first request must allocate");
        };
        pool.record_index_count(slot, 0);
        assert!(pool.mark_empty(key(7, 2)));
        assert_eq!(pool.free_slots(), MAX_POOL_BLOCKS as usize);
        assert!(pool.is_known_empty(key(7, 2)));
        pool.begin_frame(1);
        assert_eq!(pool.acquire(key(7, 2)), Acquire::Deferred);
        assert_eq!(pool.empty_cache_len(), 1);
        assert!(pool.empty_cache_hits() >= 2);
    }

    #[test]
    fn releasing_a_block_clears_its_empty_entry() {
        let mut pool = VoxelPool::new();
        pool.begin_frame(0);
        pool.acquire(key(4, 1));
        pool.mark_empty(key(4, 1));
        assert!(pool.is_known_empty(key(4, 1)));
        assert!(pool.release(key(4, 1)));
        assert!(!pool.is_known_empty(key(4, 1)));
        pool.begin_frame(1);
        assert!(matches!(pool.acquire(key(4, 1)), Acquire::New(_)));
    }

    #[test]
    fn forget_invisible_keeps_blocks_still_in_view() {
        let mut pool = VoxelPool::new();
        pool.begin_frame(0);
        pool.acquire(key(0, 0));
        pool.acquire(key(1, 0));
        pool.mark_empty(key(0, 0));
        pool.forget_invisible(|block| block.origin_voxel[0] == 0);
        assert!(pool.is_known_empty(key(0, 0)));
        assert_eq!(pool.occupied_slots(), 0);
        assert_eq!(pool.free_slots(), MAX_POOL_BLOCKS as usize);
    }

    #[test]
    fn blocks_that_left_the_view_are_forgotten() {
        let mut pool = VoxelPool::new();
        pool.begin_frame(0);
        pool.acquire(key(0, 0));
        pool.acquire(key(1, 0));
        pool.mark_empty(key(1, 0));
        pool.forget_invisible(|block| block.origin_voxel[0] == 0);
        assert_eq!(pool.occupied_slots(), 1);
        assert_eq!(pool.empty_cache_len(), 0);
        assert_eq!(pool.free_slots(), MAX_POOL_BLOCKS as usize - 1);
    }
}
