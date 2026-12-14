use std::sync::{Arc, Mutex};

use bevy::render::{
    render_resource::{Buffer, BufferDescriptor, BufferUsages, CommandEncoderDescriptor, MapMode},
    renderer::{RenderDevice, RenderQueue},
};

use crate::marching_cubes::pool::BlockKey;

pub const INDEX_COUNT_BYTES: u64 = 4;
pub const READBACK_CAPACITY: usize = 24;

pub(crate) fn f32_at(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(
        bytes[offset..offset + 4]
            .try_into()
            .expect("four bytes of float"),
    )
}

pub(crate) fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().expect("four bytes of int"))
}

struct Pending {
    key: BlockKey,
    slot: usize,
    generation: u64,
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
        generation: u64,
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
            generation,
            value,
            _keepalive: Some(buffer),
        });
        true
    }

    pub fn take_completed(&mut self) -> Vec<(BlockKey, usize, u32, u64)> {
        let mut completed = Vec::new();
        self.pending.retain(|pending| {
            let taken = pending
                .value
                .lock()
                .ok()
                .and_then(|mut value| value.take());
            match taken {
                Some(index_count) => {
                    completed.push((pending.key, pending.slot, index_count, pending.generation));
                    false
                }
                None => true,
            }
        });
        completed
    }

    #[cfg(test)]
    fn inject(&mut self, key: BlockKey, slot: usize, generation: u64) -> Arc<Mutex<Option<u32>>> {
        let value = Arc::new(Mutex::new(None));
        self.pending.push(Pending {
            key,
            slot,
            generation,
            value: Arc::clone(&value),
            _keepalive: None,
        });
        value
    }
}

pub trait ReplyReadback: Sized + Send + Sync + 'static {
    const LABEL: &'static str;
    const BYTES: u64;
    const CAPACITY: usize;

    fn decode_replies(bytes: &[u8]) -> Vec<Self>;
}

struct PendingReplies<T: ReplyReadback> {
    value: Arc<Mutex<Option<Vec<T>>>>,
    _keepalive: Option<Buffer>,
}

pub struct ReplyReadbacks<T: ReplyReadback> {
    capacity: usize,
    pending: Vec<PendingReplies<T>>,
}

impl<T: ReplyReadback> Default for ReplyReadbacks<T> {
    fn default() -> Self {
        Self::with_capacity(T::CAPACITY)
    }
}

impl<T: ReplyReadback> ReplyReadbacks<T> {
    pub fn new() -> Self {
        Self::default()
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
        source: &Buffer,
        count: usize,
    ) -> bool {
        if self.is_full() || count == 0 {
            return false;
        }
        let size = count as u64 * T::BYTES;
        let staging = device.create_buffer(&BufferDescriptor {
            label: Some(T::LABEL),
            size,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
            label: Some(T::LABEL),
        });
        encoder.copy_buffer_to_buffer(source, 0, &staging, 0, size);
        queue.submit([encoder.finish()]);
        let value = Arc::new(Mutex::new(None));
        let shared = Arc::clone(&value);
        let mapped = staging.clone();
        staging.map_async(MapMode::Read, 0..size, move |result| {
            if result.is_err() {
                return;
            }
            let decoded = {
                let view = mapped
                    .get_mapped_range(0..size)
                    .expect("the replies map after a copy");
                T::decode_replies(&view)
            };
            if let Ok(mut completed) = shared.lock() {
                *completed = Some(decoded);
            }
            mapped.unmap();
        });
        self.pending.push(PendingReplies {
            value,
            _keepalive: Some(staging),
        });
        true
    }

    pub fn take_completed(&mut self) -> Vec<T> {
        let mut completed = Vec::new();
        self.pending.retain(|pending| {
            match pending
                .value
                .lock()
                .ok()
                .and_then(|mut value| value.take())
            {
                Some(replies) => {
                    completed.extend(replies);
                    false
                }
                None => true,
            }
        });
        completed
    }

    #[cfg(test)]
    pub(crate) fn inject(&mut self) -> Arc<Mutex<Option<Vec<T>>>> {
        let value = Arc::new(Mutex::new(None));
        self.pending.push(PendingReplies {
            value: Arc::clone(&value),
            _keepalive: None,
        });
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marching_cubes::pool::MAX_BLOCKS_BUILT_PER_FRAME;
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
        assert_eq!(READBACK_CAPACITY, MAX_BLOCKS_BUILT_PER_FRAME * 2);
        assert_eq!(readbacks.capacity(), READBACK_CAPACITY);
        assert!(!readbacks.is_full());
        assert_eq!(readbacks.pending_len(), 0);
    }

    #[test]
    fn a_completed_readback_reports_its_block_and_leaves_the_queue() {
        let mut readbacks = IndexCountReadbacks::with_capacity(4);
        let first = readbacks.inject(key(1), 7, 3);
        let _second = readbacks.inject(key(2), 9, 3);
        assert_eq!(readbacks.pending_len(), 2);
        assert!(readbacks.take_completed().is_empty());
        complete(&first, 0);
        assert_eq!(readbacks.take_completed(), vec![(key(1), 7, 0, 3)]);
        assert_eq!(readbacks.pending_len(), 1);
        assert!(readbacks.take_completed().is_empty());
    }

    #[test]
    fn the_queue_refuses_to_grow_past_its_capacity() {
        let mut readbacks = IndexCountReadbacks::with_capacity(2);
        complete(&readbacks.inject(key(1), 0, 0), 12);
        complete(&readbacks.inject(key(2), 0, 0), 3);
        assert!(readbacks.is_full());
        assert_eq!(readbacks.take_completed().len(), 2);
        assert!(!readbacks.is_full());
    }
}
