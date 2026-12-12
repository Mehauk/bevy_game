use std::sync::{Arc, Mutex};

use bevy::render::{
    render_resource::{Buffer, BufferDescriptor, BufferUsages, CommandEncoderDescriptor, MapMode},
    renderer::{RenderDevice, RenderQueue},
};

use crate::marching_cubes::pool::{BlockKey, MAX_BLOCKS_BUILT_PER_FRAME};

pub const INDEX_COUNT_BYTES: u64 = 4;
pub const READBACK_CAPACITY: usize = MAX_BLOCKS_BUILT_PER_FRAME * 2;

struct Pending {
    key: BlockKey,
    slot: usize,
    value: Arc<Mutex<Option<u32>>>,
    _keepalive: Option<Buffer>,
}

pub struct IndexCountReadbacks {
    capacity: usize,
    pending: Vec<Pending>,
}

impl Default for IndexCountReadbacks {
    fn default() -> Self {
        Self::new()
    }
}

impl IndexCountReadbacks {
    pub fn new() -> Self {
        Self::with_capacity(READBACK_CAPACITY)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            capacity,
            pending: Vec::new(),
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    pub fn is_full(&self) -> bool {
        self.pending.len() >= self.capacity
    }

    pub fn begin(
        &mut self,
        device: &RenderDevice,
        queue: &RenderQueue,
        slot_args: &Buffer,
        key: BlockKey,
        slot: usize,
    ) -> bool {
        if self.is_full() {
            return false;
        }
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("voxel_index_count"),
            size: INDEX_COUNT_BYTES,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("voxel_index_count"),
        });
        encoder.copy_buffer_to_buffer(slot_args, 0, &buffer, 0, INDEX_COUNT_BYTES);
        queue.submit([encoder.finish()]);
        let value = Arc::new(Mutex::new(None));
        let shared = Arc::clone(&value);
        let mapped = buffer.clone();
        buffer.map_async(MapMode::Read, 0..INDEX_COUNT_BYTES, move |result| {
            if result.is_err() {
                return;
            }
            let index_count = {
                let view = mapped
                    .get_mapped_range(0..INDEX_COUNT_BYTES)
                    .expect("the index count maps after a copy");
                u32::from_le_bytes([view[0], view[1], view[2], view[3]])
            };
            if let Ok(mut completed) = shared.lock() {
                *completed = Some(index_count);
            }
            mapped.unmap();
        });
        self.pending.push(Pending {
            key,
            slot,
            value,
            _keepalive: Some(buffer),
        });
        true
    }

    pub fn take_completed(&mut self) -> Vec<(BlockKey, usize, u32)> {
        let mut completed = Vec::new();
        self.pending.retain(|pending| {
            let taken = pending
                .value
                .lock()
                .ok()
                .and_then(|mut value| value.take());
            match taken {
                Some(index_count) => {
                    completed.push((pending.key, pending.slot, index_count));
                    false
                }
                None => true,
            }
        });
        completed
    }

    #[cfg(test)]
    fn inject(&mut self, key: BlockKey, slot: usize) -> Arc<Mutex<Option<u32>>> {
        let value = Arc::new(Mutex::new(None));
        self.pending.push(Pending {
            key,
            slot,
            value: Arc::clone(&value),
            _keepalive: None,
        });
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marching_cubes::types::IndirectArgs;
    use crate::wesl_probe::{MC_TYPES, struct_fields};
    use bevy::render::render_resource::ShaderType;
    use std::mem::offset_of;

    fn key(index: u32) -> BlockKey {
        BlockKey {
            origin_voxel: [index as i32, 0, 0],
            lod: 0,
        }
    }

    fn complete(value: &Arc<Mutex<Option<u32>>>, index_count: u32) {
        *value.lock().unwrap() = Some(index_count);
    }

    #[test]
    fn the_index_count_sits_at_the_front_of_the_indirect_args() {
        assert_eq!(INDEX_COUNT_BYTES, 4);
        assert_eq!(offset_of!(IndirectArgs, index_count), 0);
        assert_eq!(IndirectArgs::min_size().get(), 20);
        assert_eq!(struct_fields(MC_TYPES, "IndirectArgs")[0], "index_count");
    }

    #[test]
    fn the_queue_holds_two_frames_of_builds() {
        let readbacks = IndexCountReadbacks::new();
        assert_eq!(readbacks.capacity(), MAX_BLOCKS_BUILT_PER_FRAME * 2);
        assert!(!readbacks.is_full());
        assert_eq!(readbacks.pending_len(), 0);
    }

    #[test]
    fn a_completed_readback_reports_its_block_and_leaves_the_queue() {
        let mut readbacks = IndexCountReadbacks::with_capacity(4);
        let first = readbacks.inject(key(1), 7);
        let _second = readbacks.inject(key(2), 9);
        assert_eq!(readbacks.pending_len(), 2);
        assert!(readbacks.take_completed().is_empty());
        complete(&first, 0);
        assert_eq!(readbacks.take_completed(), vec![(key(1), 7, 0)]);
        assert_eq!(readbacks.pending_len(), 1);
        assert!(readbacks.take_completed().is_empty());
    }

    #[test]
    fn the_queue_refuses_to_grow_past_its_capacity() {
        let mut readbacks = IndexCountReadbacks::with_capacity(2);
        complete(&readbacks.inject(key(1), 0), 12);
        complete(&readbacks.inject(key(2), 0), 3);
        assert!(readbacks.is_full());
        assert_eq!(readbacks.take_completed().len(), 2);
        assert!(!readbacks.is_full());
    }
}
