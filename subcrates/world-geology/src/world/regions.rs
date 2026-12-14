use bevy::prelude::*;
use bevy_shader_kit::smoothstep;

#[derive(Clone, Copy, Debug)]
pub struct MacroRegion {
    pub name: &'static str,
    pub center: Vec2,
    pub axes: Vec2,
    pub rotation: f32,
    pub base_height: f32,
    pub peak_height: f32,
    pub y_scale: f32,
    pub roughness: f32,
    pub warp: f32,
    pub volumetric: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RegionBlend {
    pub weight: f32,
    pub base_height: f32,
    pub peak_height: f32,
    pub y_scale: f32,
    pub roughness: f32,
    pub warp: f32,
    pub volumetric: f32,
}

pub const REGIONS: [MacroRegion; 5] = [
    MacroRegion {
        name: "central_tundra",
        center: Vec2::new(0.0, 250.0),
        axes: Vec2::new(1600.0, 1250.0),
        rotation: 0.0,
        base_height: 120.0,
        peak_height: 260.0,
        y_scale: 0.55,
        roughness: 0.30,
        warp: 0.12,
        volumetric: 0.0,
    },
    MacroRegion {
        name: "alpine_spine",
        center: Vec2::new(-150.0, -500.0),
        axes: Vec2::new(1500.0, 1700.0),
        rotation: 0.15,
        base_height: 430.0,
        peak_height: 850.0,
        y_scale: 1.00,
        roughness: 0.85,
        warp: 0.45,
        volumetric: 0.55,
    },
    MacroRegion {
        name: "fjord_cliffs",
        center: Vec2::new(250.0, -2350.0),
        axes: Vec2::new(1900.0, 750.0),
        rotation: -0.10,
        base_height: 170.0,
        peak_height: 430.0,
        y_scale: 0.90,
        roughness: 0.70,
        warp: 0.30,
        volumetric: 1.00,
    },
    MacroRegion {
        name: "karst_canyon",
        center: Vec2::new(-2450.0, 250.0),
        axes: Vec2::new(950.0, 1550.0),
        rotation: 0.05,
        base_height: 210.0,
        peak_height: 520.0,
        y_scale: 0.85,
        roughness: 0.75,
        warp: 0.60,
        volumetric: 0.80,
    },
    MacroRegion {
        name: "volcanic_highland",
        center: Vec2::new(2500.0, 650.0),
        axes: Vec2::new(950.0, 1350.0),
        rotation: -0.05,
        base_height: 250.0,
        peak_height: 620.0,
        y_scale: 0.95,
        roughness: 0.80,
        warp: 0.50,
        volumetric: 0.70,
    },
];

pub const BACKGROUND: RegionBlend = RegionBlend {
    weight: 1.0,
    base_height: 60.0,
    peak_height: 150.0,
    y_scale: 0.5,
    roughness: 0.35,
    warp: 0.15,
    volumetric: 0.0,
};

pub fn influence(region: &MacroRegion, x: f32, z: f32) -> f32 {
    let dx = x - region.center.x;
    let dz = z - region.center.y;
    let (s, c) = region.rotation.sin_cos();
    let lx = (dx * c + dz * s) / region.axes.x;
    let lz = (-dx * s + dz * c) / region.axes.y;
    let d = (lx * lx + lz * lz).sqrt();
    smoothstep(1.0, 0.35, d)
}

fn fade(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

pub fn blend_regions(x: f32, z: f32) -> RegionBlend {
    let mut out = RegionBlend::default();
    let mut total = 0.0f32;
    for region in REGIONS {
        let w = influence(&region, x, z);
        if w <= 0.0 {
            continue;
        }
        total += w;
        out.base_height += w * region.base_height;
        out.peak_height += w * region.peak_height;
        out.y_scale += w * region.y_scale;
        out.roughness += w * region.roughness;
        out.warp += w * region.warp;
        out.volumetric += w * region.volumetric;
    }
    out.weight = total;
    if total > 1.0e-4 {
        out.base_height /= total;
        out.peak_height /= total;
        out.y_scale /= total;
        out.roughness /= total;
        out.warp /= total;
        out.volumetric /= total;
    }
    let coverage = smoothstep(0.0, 1.0, total);
    out.base_height = fade(BACKGROUND.base_height, out.base_height, coverage);
    out.peak_height = fade(BACKGROUND.peak_height, out.peak_height, coverage);
    out.y_scale = fade(BACKGROUND.y_scale, out.y_scale, coverage);
    out.roughness = fade(BACKGROUND.roughness, out.roughness, coverage);
    out.warp = fade(BACKGROUND.warp, out.warp, coverage);
    out.volumetric = fade(BACKGROUND.volumetric, out.volumetric, coverage);
    out
}

pub fn region_name_at(x: f32, z: f32) -> &'static str {
    let mut best = "open_sea";
    let mut best_w = 0.0f32;
    for region in REGIONS {
        let w = influence(&region, x, z);
        if w > best_w {
            best_w = w;
            best = region.name;
        }
    }
    best
}

pub fn teleport_points() -> [(&'static str, Vec3); 5] {
    [
        ("central_tundra", Vec3::new(0.0, 260.0, 250.0)),
        ("alpine_spine", Vec3::new(-150.0, 900.0, -500.0)),
        ("fjord_cliffs", Vec3::new(250.0, 320.0, -2350.0)),
        ("karst_canyon", Vec3::new(-2450.0, 420.0, 250.0)),
        ("volcanic_highland", Vec3::new(2500.0, 520.0, 650.0)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_region_is_strongest_at_its_own_center() {
        for region in REGIONS {
            assert!(influence(&region, region.center.x, region.center.y) > 0.99);
            for other in REGIONS {
                if other.name == region.name {
                    continue;
                }
                let here = influence(&region, region.center.x, region.center.y);
                let there = influence(&other, region.center.x, region.center.y);
                assert!(here > there, "{} should win its own center", region.name);
            }
        }
    }

    #[test]
    fn influence_fades_to_zero_outside_the_region() {
        let region = &REGIONS[0];
        assert_eq!(influence(region, region.center.x + 3000.0, region.center.y), 0.0);
    }

    #[test]
    fn the_blend_normalizes_its_channels() {
        for (x, z) in [(0.0, 250.0), (-150.0, -500.0), (2500.0, 650.0), (4000.0, 4000.0)] {
            let blend = blend_regions(x, z);
            assert!((0.0..=1.0).contains(&blend.y_scale));
            assert!((0.0..=1.0).contains(&blend.roughness));
            assert!((0.0..=1.0).contains(&blend.warp));
            assert!((0.0..=1.0).contains(&blend.volumetric));
            assert!(blend.peak_height >= blend.base_height);
        }
    }

    #[test]
    fn the_fjord_region_is_the_most_volumetric() {
        let fjord = blend_regions(250.0, -2350.0);
        let tundra = blend_regions(0.0, 250.0);
        assert!(fjord.volumetric > tundra.volumetric);
        assert!(fjord.warp > tundra.warp);
    }

    #[test]
    fn the_open_sea_blends_nothing() {
        let blend = blend_regions(4090.0, 4090.0);
        assert_eq!(blend.weight, 0.0);
        assert_eq!(region_name_at(4090.0, 4090.0), "open_sea");
    }

    #[test]
    fn the_gap_between_regions_falls_back_to_the_background_floor() {
        let blend = blend_regions(4000.0, 4000.0);
        assert_eq!(blend.weight, 0.0);
        assert_eq!(blend.base_height, BACKGROUND.base_height);
        assert!(blend.base_height > 0.0, "gaps must be rolling land, not a flat sea-level plane");
    }

    #[test]
    fn teleport_points_land_inside_their_region() {
        for (name, at) in teleport_points() {
            assert_eq!(region_name_at(at.x, at.z), name);
        }
    }
}
