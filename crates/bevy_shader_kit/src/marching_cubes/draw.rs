use std::any::TypeId;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use bevy::{
    core_pipeline::core_3d::{Opaque3d, Transparent3d},
    ecs::{
        query::ROQueryItem,
        system::{SystemParamItem, lifetimeless::SRes},
    },
    log::error_once,
    pbr::{
        DrawMaterial, PreparedMaterial, SetMaterialBindGroup, SetMeshBindGroup,
        SetMeshViewBindGroup, SetMeshViewBindingArrayBindGroup,
    },
    prelude::*,
    render::{
        Extract,
        erased_render_asset::ErasedRenderAssets,
        render_phase::{
            DrawFunctionId, DrawFunctions, PhaseItem, RenderCommand, RenderCommandResult,
            SetItemPipeline, TrackedRenderPass,
        },
        render_resource::IndexFormat,
        sync_world::MainEntity,
    },
};

use crate::marching_cubes::pool::{SlotBuffers, VoxelSlotBuffers};
use crate::marching_cubes::render::VoxelMaterial;

pub const MAIN_OPAQUE_DRAW: usize = 0;
pub const MAIN_TRANSPARENT_DRAW: usize = 3;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoxelSlotDraw {
    pub slot: u32,
}

#[derive(Resource, Default)]
pub struct VoxelSlotTable {
    slots: HashMap<MainEntity, u32>,
}

impl VoxelSlotTable {
    pub fn rebuild(&mut self, entries: impl IntoIterator<Item = (MainEntity, u32)>) {
        self.slots.clear();
        self.slots.extend(entries);
    }

    pub fn slot_of(&self, entity: MainEntity) -> Option<u32> {
        self.slots.get(&entity).copied()
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VoxelDrawCounts {
    pub wired: u32,
    pub drawn: u32,
    pub skipped: u32,
}

#[derive(Resource, Default)]
pub struct VoxelSlotGpus {
    pub buffers: Option<VoxelSlotBuffers>,
    pub wired: AtomicU32,
    pub drawn: AtomicU32,
    pub skipped: AtomicU32,
}

impl VoxelSlotGpus {
    pub fn slot_buffers(&self, slot: u32) -> Option<&SlotBuffers> {
        self.buffers.as_ref()?.get(slot as usize)
    }

    pub fn take_counts(&self) -> VoxelDrawCounts {
        VoxelDrawCounts {
            wired: self.wired.swap(0, Ordering::Relaxed),
            drawn: self.drawn.swap(0, Ordering::Relaxed),
            skipped: self.skipped.swap(0, Ordering::Relaxed),
        }
    }
}

pub struct DrawVoxelIndirectCmd;

impl<P: PhaseItem> RenderCommand<P> for DrawVoxelIndirectCmd {
    type Param = (SRes<VoxelSlotTable>, SRes<VoxelSlotGpus>);
    type ViewQuery = ();
    type ItemQuery = ();

    fn render<'w>(
        item: &P,
        _view: ROQueryItem<'w, '_, Self::ViewQuery>,
        _entity: Option<ROQueryItem<'w, '_, Self::ItemQuery>>,
        param: SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let table = param.0.into_inner();
        let gpus = param.1.into_inner();
        let slot = table.slot_of(item.main_entity());
        let buffers = slot.and_then(|slot| gpus.slot_buffers(slot));
        let Some(buffers) = buffers else {
            gpus.skipped.fetch_add(1, Ordering::Relaxed);
            return RenderCommandResult::Skip;
        };
        pass.set_vertex_buffer(0, buffers.vertex_buffer.slice(..));
        pass.set_index_buffer(buffers.index_buffer.slice(..), IndexFormat::Uint32);
        pass.draw_indexed_indirect(&buffers.args, 0);
        gpus.drawn.fetch_add(1, Ordering::Relaxed);
        RenderCommandResult::Success
    }
}

pub type DrawVoxelIndirect = (
    SetItemPipeline,
    SetMeshViewBindGroup<0>,
    SetMeshViewBindingArrayBindGroup<1>,
    SetMeshBindGroup<2>,
    SetMaterialBindGroup<3>,
    DrawVoxelIndirectCmd,
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoxelDrawFunctions {
    pub opaque: DrawFunctionId,
    pub transparent: DrawFunctionId,
}

pub fn main_pass_entries<Label>(
    entries: &[(Label, DrawFunctionId)],
    stock: &VoxelDrawFunctions,
) -> Option<(usize, usize)> {
    let opaque = entries.get(MAIN_OPAQUE_DRAW)?.1;
    let transparent = entries.get(MAIN_TRANSPARENT_DRAW)?.1;
    if opaque != stock.opaque || transparent != stock.transparent {
        return None;
    }
    Some((MAIN_OPAQUE_DRAW, MAIN_TRANSPARENT_DRAW))
}

pub fn retarget_voxel_draw_functions(
    opaque: Res<DrawFunctions<Opaque3d>>,
    transparent: Res<DrawFunctions<Transparent3d>>,
    mut materials: ResMut<ErasedRenderAssets<PreparedMaterial>>,
    slot_gpus: ResMut<VoxelSlotGpus>,
) {
    let stock = VoxelDrawFunctions {
        opaque: opaque.read().id::<DrawMaterial>(),
        transparent: transparent.read().id::<DrawMaterial>(),
    };
    let voxel = VoxelDrawFunctions {
        opaque: opaque.read().id::<DrawVoxelIndirect>(),
        transparent: transparent.read().id::<DrawVoxelIndirect>(),
    };
    let voxel_material = TypeId::of::<VoxelMaterial>();
    let mut wired = 0;
    for (id, prepared) in materials.iter_mut() {
        if id.type_id() != voxel_material {
            continue;
        }
        if main_pass_entries(&prepared.properties.draw_functions, &voxel).is_some() {
            wired += 1;
            continue;
        }
        let Some((opaque_at, transparent_at)) =
            main_pass_entries(&prepared.properties.draw_functions, &stock)
        else {
            error_once!("the voxel material carries main pass draw functions this plugin did not add");
            continue;
        };
        let Some(properties) = Arc::get_mut(&mut prepared.properties) else {
            error_once!("the voxel material is shared, so its draw functions were left alone");
            continue;
        };
        properties.draw_functions[opaque_at].1 = voxel.opaque;
        properties.draw_functions[transparent_at].1 = voxel.transparent;
        wired += 1;
    }
    slot_gpus.wired.store(wired, Ordering::Relaxed);
}

pub fn extract_voxel_slots(
    drawn: Extract<Query<(Entity, &VoxelSlotDraw)>>,
    table: ResMut<VoxelSlotTable>,
) {
    table.into_inner().rebuild(
        drawn
            .iter()
            .map(|(entity, drawn)| (MainEntity::from(entity), drawn.slot)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(value: u32) -> DrawFunctionId {
        DrawFunctionId(value)
    }

    fn stock_entries() -> (Vec<(u32, DrawFunctionId)>, VoxelDrawFunctions) {
        let stock = VoxelDrawFunctions {
            opaque: id(1),
            transparent: id(2),
        };
        let mut entries: Vec<(u32, DrawFunctionId)> =
            (0..11).map(|index| (index, id(10 + index))).collect();
        entries[MAIN_OPAQUE_DRAW] = (0, stock.opaque);
        entries[MAIN_TRANSPARENT_DRAW] = (3, stock.transparent);
        (entries, stock)
    }

    #[test]
    fn the_main_pass_entries_are_the_ones_the_stock_material_carries() {
        let (entries, stock) = stock_entries();
        assert_eq!(main_pass_entries(&entries, &stock), Some((0, 3)));
    }

    #[test]
    fn entries_that_are_already_retargeted_are_left_alone() {
        let (mut entries, stock) = stock_entries();
        let voxel = VoxelDrawFunctions {
            opaque: id(90),
            transparent: id(91),
        };
        let (opaque_at, transparent_at) = main_pass_entries(&entries, &stock).unwrap();
        entries[opaque_at].1 = voxel.opaque;
        entries[transparent_at].1 = voxel.transparent;
        assert_eq!(main_pass_entries(&entries, &stock), None);
        assert_eq!(entries[MAIN_OPAQUE_DRAW].1, voxel.opaque);
        assert_eq!(entries[MAIN_TRANSPARENT_DRAW].1, voxel.transparent);
    }

    #[test]
    fn a_material_without_both_main_pass_entries_is_not_retargeted() {
        let (_, stock) = stock_entries();
        let short = vec![(0, stock.opaque); 3];
        assert_eq!(main_pass_entries(&short, &stock), None);
        let other = vec![(0, id(7)); 11];
        assert_eq!(main_pass_entries(&other, &stock), None);
    }

    #[test]
    fn the_slot_table_maps_each_entity_to_its_slot() {
        let mut table = VoxelSlotTable::default();
        assert!(table.is_empty());
        let first = MainEntity::from(Entity::from_raw_u32(7).unwrap());
        let second = MainEntity::from(Entity::from_raw_u32(8).unwrap());
        table.rebuild([(first, 3), (second, 4)]);
        assert_eq!(table.len(), 2);
        assert_eq!(table.slot_of(first), Some(3));
        assert_eq!(table.slot_of(second), Some(4));
        let absent = MainEntity::from(Entity::from_raw_u32(9).unwrap());
        assert_eq!(table.slot_of(absent), None);
    }

    #[test]
    fn a_rebuild_drops_the_entities_that_are_gone() {
        let mut table = VoxelSlotTable::default();
        let first = MainEntity::from(Entity::from_raw_u32(7).unwrap());
        let second = MainEntity::from(Entity::from_raw_u32(8).unwrap());
        table.rebuild([(first, 3), (second, 4)]);
        table.rebuild([(second, 0)]);
        assert_eq!(table.slot_of(first), None);
        assert_eq!(table.slot_of(second), Some(0));
    }

    #[test]
    fn there_are_no_slot_buffers_before_the_pool_exists() {
        let gpus = VoxelSlotGpus::default();
        assert!(gpus.buffers.is_none());
        assert!(gpus.slot_buffers(0).is_none());
    }

    #[test]
    fn the_draw_counts_are_read_once() {
        let gpus = VoxelSlotGpus::default();
        gpus.wired.fetch_add(2, Ordering::Relaxed);
        gpus.drawn.fetch_add(3, Ordering::Relaxed);
        gpus.skipped.fetch_add(1, Ordering::Relaxed);
        assert_eq!(
            gpus.take_counts(),
            VoxelDrawCounts {
                wired: 2,
                drawn: 3,
                skipped: 1
            }
        );
        assert_eq!(gpus.take_counts(), VoxelDrawCounts::default());
    }
}
