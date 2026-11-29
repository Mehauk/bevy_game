use water_harness::{
    cpu::CpuOcean,
    scenarios::{FREEZE_FRAMES, QUERY, VIEWER, scenarios},
};

#[test]
fn debug_boat_wakes() {
    let scenario = scenarios()
        .into_iter()
        .find(|s| s.name == "boat_wakes")
        .unwrap();
    let mut ocean = CpuOcean::new(&scenario, VIEWER);
    for _ in 0..scenario.frames {
        ocean.step();
    }
    for _ in 0..FREEZE_FRAMES {
        ocean.freeze();
    }
    println!("per-lod dyn at probe: {:?}", ocean.dyn_at(15.25, 15.25));
    println!("sample height: {}", ocean.sample(15.25, 15.25).height);
}
