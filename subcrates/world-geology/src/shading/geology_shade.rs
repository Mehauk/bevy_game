pub const GEOLOGY_CELLS_PER_TILE: f32 = 16.0;
pub const GEOLOGY_SAND_ROUGHNESS: f32 = 0.85;
pub const GEOLOGY_ROCK_ROUGHNESS: f32 = 0.72;
pub const GEOLOGY_SLOPE_LOW: f32 = 0.65;
pub const GEOLOGY_SLOPE_HIGH: f32 = 0.85;
pub const GEOLOGY_SLOPE_NOISE: f32 = 0.25;
pub const GEOLOGY_SILT_COVERAGE: f32 = 0.56;
pub const GEOLOGY_PATCH_FREQUENCY: f32 = 0.04;
pub const GEOLOGY_CLIMATE_FREQUENCY: f32 = 0.0016;
pub const GEOLOGY_ZONE_LOW_Y: f32 = 5.5;
pub const GEOLOGY_ZONE_HIGH_Y: f32 = 45.0;
pub const GEOLOGY_ZONE_SPAN: f32 = 12.0;
pub const GEOLOGY_ZONE_CLIMATE_SWING: f32 = 18.0;
pub const GEOLOGY_MOSS_COVERAGE: f32 = 0.42;
pub const GEOLOGY_FROST_COVERAGE: f32 = 0.75;
pub const GEOLOGY_ELEVATION_LOW_Y: f32 = -18.0;
pub const GEOLOGY_ELEVATION_HIGH_Y: f32 = 34.0;
pub const GEOLOGY_STRATA_FREQUENCY: f32 = 0.75;
pub const GEOLOGY_STRATA_PEAK: f32 = 1.15;
pub const GEOLOGY_STRATA_SHARPNESS: f32 = 4.0;
pub const GEOLOGY_STRATA_WARP_FREQUENCY: f32 = 0.02;
pub const GEOLOGY_STRATA_WARP_GAIN: f32 = 1.4;
pub const GEOLOGY_STRATA_SLOPE_BEND: f32 = 3.3;
pub const GEOLOGY_STRATA_PINCH_FREQUENCY: f32 = 0.006;
pub const GEOLOGY_STRATA_PINCH_GAIN: f32 = 0.55;
pub const GEOLOGY_STRATA_FINE_RATIO: f32 = 3.0;
pub const GEOLOGY_STRATA_FINE_GAIN: f32 = 0.85;
pub const GEOLOGY_STRATA_FINE_METRES: f32 = 2.8;
pub const GEOLOGY_CRUST_FREQUENCY: f32 = 0.03;
pub const GEOLOGY_CRUST_LEVEL: f32 = 0.42;
pub const GEOLOGY_CRUST_EDGE: f32 = 0.12;
pub const GEOLOGY_CRUST_COVERAGE: f32 = 0.55;
pub const GEOLOGY_CRUST_RAGGED_FREQUENCY: f32 = 0.25;
pub const GEOLOGY_CRUST_RAGGED_METRES: f32 = 4.0;
pub const GEOLOGY_CRUST_RAGGED_GAIN: f32 = 0.40;
pub const GEOLOGY_BAND_FREQUENCY: f32 = 0.165;
pub const GEOLOGY_BAND_METRES: f32 = 38.0;
pub const GEOLOGY_BAND_WARP_FREQUENCY: f32 = 0.006;
pub const GEOLOGY_BAND_WARP_GAIN: f32 = 2.6;
pub const GEOLOGY_BAND_WIGGLE_FREQUENCY: f32 = 0.02;
pub const GEOLOGY_BAND_WIGGLE_GAIN: f32 = 0.8;
pub const GEOLOGY_BAND_PEAK: f32 = 1.15;
pub const GEOLOGY_BAND_SHARPNESS: f32 = 3.0;
pub const GEOLOGY_BAND_GAIN: f32 = 0.70;
pub const GEOLOGY_GRAIN_FREQUENCY: f32 = 2.0;
pub const GEOLOGY_GRAIN_OCTAVE_RATIO: f32 = 2.03;
pub const GEOLOGY_GRAIN_SLOPE_CELLS: f32 = 2.0;
pub const GEOLOGY_GRAIN_GAIN: f32 = 0.55;
pub const GEOLOGY_GRAIN_FLAT_KEEP: f32 = 0.65;
pub const GEOLOGY_MIP_NEAR_RATIO: f32 = 0.25;
pub const GEOLOGY_MIP_FAR_RATIO: f32 = 2.0;

pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn geology_strata_band(sin_value: f32) -> f32 {
    (sin_value * GEOLOGY_STRATA_PEAK)
        .clamp(0.0, 1.0)
        .powf(GEOLOGY_STRATA_SHARPNESS)
}

pub fn strata_lamination(phase: f32, footprint: f32) -> f32 {
    geology_strata_band((phase * GEOLOGY_STRATA_FINE_RATIO).sin())
        * geology_mip_cut(GEOLOGY_STRATA_FINE_METRES, footprint)
        * GEOLOGY_STRATA_FINE_GAIN
}

pub fn geology_band_shape(sin_value: f32) -> f32 {
    (sin_value * GEOLOGY_BAND_PEAK)
        .clamp(0.0, 1.0)
        .powf(GEOLOGY_BAND_SHARPNESS)
}

pub fn geology_band_drift(carrier: f32, meander: f32, wiggle: f32, footprint: f32) -> f32 {
    let phase = carrier * GEOLOGY_BAND_FREQUENCY + meander + wiggle;
    geology_band_shape(phase.sin()) * geology_mip_cut(GEOLOGY_BAND_METRES, footprint)
}

pub fn crust_threshold(ragged: f32) -> f32 {
    GEOLOGY_CRUST_LEVEL + ragged * GEOLOGY_CRUST_RAGGED_GAIN
}

pub fn geology_crust_coverage(noise: f32) -> f32 {
    geology_crust_coverage_at(noise, 0.0)
}

pub fn geology_crust_coverage_at(noise: f32, ragged: f32) -> f32 {
    let level = crust_threshold(ragged);
    smoothstep(level, level + GEOLOGY_CRUST_EDGE, 0.5 + 0.5 * noise) * GEOLOGY_CRUST_COVERAGE
}

pub fn geology_mip_cut(cell_metres: f32, footprint: f32) -> f32 {
    1.0 - smoothstep(
        cell_metres * GEOLOGY_MIP_NEAR_RATIO,
        cell_metres * GEOLOGY_MIP_FAR_RATIO,
        footprint,
    )
}

pub fn geology_grain_octave_gains(ratio: f32) -> [f32; 4] {
    [1.0, 1.0, 1.0 / ratio, 1.0 / (ratio * ratio)]
}

pub fn geology_grain_octave_frequencies(ratio: f32) -> [f32; 4] {
    [
        GEOLOGY_GRAIN_FREQUENCY / (ratio * ratio),
        GEOLOGY_GRAIN_FREQUENCY,
        GEOLOGY_GRAIN_FREQUENCY * ratio,
        GEOLOGY_GRAIN_FREQUENCY * ratio * ratio,
    ]
}

pub fn geology_sediment(up: f32, patch: f32) -> f32 {
    smoothstep(
        GEOLOGY_SLOPE_LOW,
        GEOLOGY_SLOPE_HIGH,
        up + (patch - 0.5) * GEOLOGY_SLOPE_NOISE,
    )
}

pub fn geology_roughness(sediment: f32) -> f32 {
    GEOLOGY_ROCK_ROUGHNESS + (GEOLOGY_SAND_ROUGHNESS - GEOLOGY_ROCK_ROUGHNESS) * sediment
}

pub fn geology_grain_cover(sediment: f32) -> f32 {
    1.0 + (GEOLOGY_GRAIN_FLAT_KEEP - 1.0) * sediment
}

pub fn geology_zone_shift(climate: f32) -> f32 {
    (climate - 0.5) * GEOLOGY_ZONE_CLIMATE_SWING
}

pub fn geology_lowland(height: f32, climate: f32) -> f32 {
    let line = GEOLOGY_ZONE_LOW_Y + geology_zone_shift(climate);
    1.0 - smoothstep(line - GEOLOGY_ZONE_SPAN, line + GEOLOGY_ZONE_SPAN, height)
}

pub fn geology_summit(height: f32, climate: f32) -> f32 {
    let line = GEOLOGY_ZONE_HIGH_Y + geology_zone_shift(climate);
    smoothstep(line - GEOLOGY_ZONE_SPAN, line + GEOLOGY_ZONE_SPAN, height)
}

pub fn geology_elevation_blend(height: f32, climate: f32) -> f32 {
    let shift = geology_zone_shift(climate);
    smoothstep(
        GEOLOGY_ELEVATION_LOW_Y + shift,
        GEOLOGY_ELEVATION_HIGH_Y + shift,
        height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marching_cubes::{
        GRAIN_GRADIENT_CHANNELS, NOISE_CHANNELS, NOISE_VOLUME_COUNT, NOISE_VOLUME_SIZE,
        RELIEF_AMPLITUDE,
    };
    use crate::wesl_probe::{GEOLOGY_SHADE, constant, function_body, struct_fields};
    use bevy_shader_kit::noise3d::GRADIENT_STEP_TEXELS;

    fn same(a: f32, b: f32) -> bool {
        (a - b).abs() < 1.0e-4
    }

    fn rgb(name: &str) -> [f32; 3] {
        let marker = format!("const {name}: vec3<f32> = vec3<f32>(");
        let at = GEOLOGY_SHADE
            .find(&marker)
            .unwrap_or_else(|| panic!("{name} must declare a vec3<f32> colour"));
        let tail = &GEOLOGY_SHADE[at + marker.len()..];
        let body = &tail[..tail.find(')').expect("a closed colour literal")];
        let channels: Vec<f32> = body
            .split(',')
            .map(|token| token.trim().parse().expect("a colour channel"))
            .collect();
        let [red, green, blue] = channels.as_slice() else {
            panic!("{name} must hold three channels");
        };
        [*red, *green, *blue]
    }

    #[test]
    fn the_shader_constants_match_the_rust_table() {
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_CELLS_PER_TILE"), GEOLOGY_CELLS_PER_TILE));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_SAND_ROUGHNESS"), GEOLOGY_SAND_ROUGHNESS));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_ROCK_ROUGHNESS"), GEOLOGY_ROCK_ROUGHNESS));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_SLOPE_LOW"), GEOLOGY_SLOPE_LOW));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_SLOPE_HIGH"), GEOLOGY_SLOPE_HIGH));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_SLOPE_NOISE"), GEOLOGY_SLOPE_NOISE));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_PATCH_FREQUENCY"), GEOLOGY_PATCH_FREQUENCY));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_CLIMATE_FREQUENCY"),
            GEOLOGY_CLIMATE_FREQUENCY
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_ZONE_LOW_Y"),
            GEOLOGY_ZONE_LOW_Y
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_ZONE_HIGH_Y"),
            GEOLOGY_ZONE_HIGH_Y
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_ZONE_SPAN"),
            GEOLOGY_ZONE_SPAN
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_ZONE_CLIMATE_SWING"),
            GEOLOGY_ZONE_CLIMATE_SWING
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_ELEVATION_LOW_Y"),
            GEOLOGY_ELEVATION_LOW_Y
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_ELEVATION_HIGH_Y"),
            GEOLOGY_ELEVATION_HIGH_Y
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_MOSS_COVERAGE"),
            GEOLOGY_MOSS_COVERAGE
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_FROST_COVERAGE"),
            GEOLOGY_FROST_COVERAGE
        ));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_STRATA_FREQUENCY"), GEOLOGY_STRATA_FREQUENCY));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_STRATA_PEAK"), GEOLOGY_STRATA_PEAK));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_STRATA_SHARPNESS"),
            GEOLOGY_STRATA_SHARPNESS
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_STRATA_WARP_FREQUENCY"),
            GEOLOGY_STRATA_WARP_FREQUENCY
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_STRATA_WARP_GAIN"),
            GEOLOGY_STRATA_WARP_GAIN
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_STRATA_SLOPE_BEND"),
            GEOLOGY_STRATA_SLOPE_BEND
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_STRATA_PINCH_FREQUENCY"),
            GEOLOGY_STRATA_PINCH_FREQUENCY
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_STRATA_PINCH_GAIN"),
            GEOLOGY_STRATA_PINCH_GAIN
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_STRATA_FINE_RATIO"),
            GEOLOGY_STRATA_FINE_RATIO
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_STRATA_FINE_GAIN"),
            GEOLOGY_STRATA_FINE_GAIN
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_STRATA_FINE_METRES"),
            GEOLOGY_STRATA_FINE_METRES
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_CRUST_FREQUENCY"),
            GEOLOGY_CRUST_FREQUENCY
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_CRUST_LEVEL"),
            GEOLOGY_CRUST_LEVEL
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_CRUST_EDGE"),
            GEOLOGY_CRUST_EDGE
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_CRUST_COVERAGE"),
            GEOLOGY_CRUST_COVERAGE
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_CRUST_RAGGED_FREQUENCY"),
            GEOLOGY_CRUST_RAGGED_FREQUENCY
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_CRUST_RAGGED_METRES"),
            GEOLOGY_CRUST_RAGGED_METRES
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_CRUST_RAGGED_GAIN"),
            GEOLOGY_CRUST_RAGGED_GAIN
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_BAND_FREQUENCY"),
            GEOLOGY_BAND_FREQUENCY
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_BAND_METRES"),
            GEOLOGY_BAND_METRES
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_BAND_WARP_FREQUENCY"),
            GEOLOGY_BAND_WARP_FREQUENCY
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_BAND_WARP_GAIN"),
            GEOLOGY_BAND_WARP_GAIN
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_BAND_WIGGLE_FREQUENCY"),
            GEOLOGY_BAND_WIGGLE_FREQUENCY
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_BAND_WIGGLE_GAIN"),
            GEOLOGY_BAND_WIGGLE_GAIN
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_BAND_PEAK"),
            GEOLOGY_BAND_PEAK
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_BAND_SHARPNESS"),
            GEOLOGY_BAND_SHARPNESS
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_BAND_GAIN"),
            GEOLOGY_BAND_GAIN
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_SILT_COVERAGE"),
            GEOLOGY_SILT_COVERAGE
        ));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_GRAIN_FREQUENCY"), GEOLOGY_GRAIN_FREQUENCY));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_GRAIN_OCTAVE_RATIO"),
            GEOLOGY_GRAIN_OCTAVE_RATIO
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_GRAIN_SLOPE_CELLS"),
            GEOLOGY_GRAIN_SLOPE_CELLS
        ));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_GRAIN_GAIN"), GEOLOGY_GRAIN_GAIN));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_GRAIN_FLAT_KEEP"),
            GEOLOGY_GRAIN_FLAT_KEEP
        ));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_MIP_NEAR_RATIO"), GEOLOGY_MIP_NEAR_RATIO));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_MIP_FAR_RATIO"), GEOLOGY_MIP_FAR_RATIO));
    }

    #[test]
    fn every_noise_sample_goes_through_the_cell_size_conversion() {
        assert_eq!(
            constant(GEOLOGY_SHADE, "GEOLOGY_CELLS_PER_TILE") as i32,
            NOISE_VOLUME_SIZE as i32,
            "a noise tile holds a fixed number of cells, so frequencies are cells per metre"
        );
        for name in [
            "geology_strata",
            "geology_band",
            "geology_climate",
            "geology_surface_shade",
        ] {
            let body = function_body(GEOLOGY_SHADE, name);
            assert!(
                body.contains("geology_cell("),
                "{name} must sample through the cell-size helper"
            );
            assert!(
                !body.contains("sample_noise_3d"),
                "{name} must not sample the kit directly, or its frequencies are tile rates"
            );
        }
        let slope = function_body(GEOLOGY_SHADE, "geology_grain_octave_slope");
        assert!(
            slope.contains("cells_per_metre / GEOLOGY_CELLS_PER_TILE"),
            "the baked gradient is sampled in cells, so its position needs the same conversion"
        );
        assert!(
            !slope.contains("sample_noise_3d"),
            "the grain must not sample the kit directly, or its frequencies are tile rates"
        );
    }

    #[test]
    fn the_strata_are_crisp_bands_not_a_smooth_wave() {
        assert!(same(geology_strata_band(-1.0), 0.0));
        assert!(same(geology_strata_band(0.0), 0.0));
        assert!(same(geology_strata_band(1.0), 1.0));
        assert!(geology_strata_band(0.5) < 0.2, "the beds must stay thin against the rock");
        let mut mean = 0.0;
        for step in 0..=64 {
            let phase = step as f32 * std::f32::consts::TAU / 64.0;
            mean += geology_strata_band(phase.sin());
        }
        assert!(
            mean / 65.0 < 0.3,
            "most of a bed cycle must read as rock, not as a stripe"
        );
        let body = function_body(GEOLOGY_SHADE, "geology_strata");
        assert!(body.contains("pow("), "the beds need the sharpening power");
    }

    #[test]
    fn the_rock_ramp_spans_hue_and_not_only_lightness() {
        let deep = rgb("GEOLOGY_ROCK_DEEP");
        let umber = rgb("GEOLOGY_ROCK_UMBER");
        let slab = rgb("GEOLOGY_ROCK_SLAB");
        let bed = rgb("GEOLOGY_ROCK_BED");
        for colour in [deep, umber, bed] {
            let high = colour.iter().fold(0.0f32, |best, c| best.max(*c));
            let low = colour.iter().fold(f32::MAX, |best, c| best.min(*c));
            assert!(high - low > 0.03, "{colour:?} is grey, so its beds can only change brightness");
        }
        assert!(
            umber[0] > umber[2] && deep[2] > deep[0],
            "the climate must rotate the dark rock between umber and slate, or every region shares one hue"
        );
        assert!(
            bed[0] > bed[2] && slab[0] <= slab[2],
            "the bright beds must rotate between pale grey and cream"
        );
        let foot = (deep[0] + deep[1] + deep[2]) / 3.0;
        let crest = (bed[0] + bed[1] + bed[2]) / 3.0;
        assert!(
            crest / foot < 2.6,
            "a {crest:.3} over {foot:.3} swing is what prints the beds as bright hairlines"
        );
        assert!(
            crest / foot > 1.6,
            "a {crest:.3} over {foot:.3} swing hides the beds entirely and the rock reads as moulded clay"
        );
    }

    #[test]
    fn the_climate_varies_far_broader_than_the_patch_mottling() {
        assert!(
            GEOLOGY_CLIMATE_FREQUENCY * 10.0 < GEOLOGY_PATCH_FREQUENCY,
            "climate zones must be regions, not another speckle"
        );
        assert!(
            function_body(GEOLOGY_SHADE, "geology_surface_shade").contains("geology_climate("),
            "the rock colour must be tinted by the climate, not fixed for the whole world"
        );
    }

    #[test]
    fn the_altitudinal_zones_reach_both_ends_of_the_relief() {
        assert!(same(
            geology_lowland(GEOLOGY_ZONE_LOW_Y - GEOLOGY_ZONE_SPAN, 0.5),
            1.0
        ));
        assert!(same(
            geology_lowland(GEOLOGY_ZONE_LOW_Y + GEOLOGY_ZONE_SPAN, 0.5),
            0.0
        ));
        assert!(same(
            geology_summit(GEOLOGY_ZONE_HIGH_Y - GEOLOGY_ZONE_SPAN, 0.5),
            0.0
        ));
        assert!(same(
            geology_summit(GEOLOGY_ZONE_HIGH_Y + GEOLOGY_ZONE_SPAN, 0.5),
            1.0
        ));
        assert!(
            GEOLOGY_ZONE_LOW_Y + GEOLOGY_ZONE_SPAN < GEOLOGY_ZONE_HIGH_Y - GEOLOGY_ZONE_SPAN,
            "the zones overlap, so the midlands get tinted twice and read as a band"
        );
        assert!(
            GEOLOGY_ZONE_HIGH_Y - GEOLOGY_ZONE_SPAN < RELIEF_AMPLITUDE,
            "frost that starts above the highest crest never appears"
        );
        let body = function_body(GEOLOGY_SHADE, "geology_surface_shade");
        assert!(
            body.contains("GEOLOGY_SOIL_MOSS"),
            "the lowlands must be tinted where the albedo is composed"
        );
        assert!(
            body.contains("GEOLOGY_ROCK_FROST"),
            "the crests must be tinted where the albedo is composed"
        );
        assert!(
            body.find("GEOLOGY_SILT_COVERAGE") < body.find("GEOLOGY_SOIL_MOSS"),
            "soil collects on the talus, so the silt has to be composed first"
        );
    }

    #[test]
    fn the_zone_lines_wander_with_the_climate_without_ever_meeting() {
        assert!(same(geology_zone_shift(0.5), 0.0));
        assert!(geology_zone_shift(1.0) > 0.0);
        assert!(geology_zone_shift(0.0) < 0.0);
        assert!(
            GEOLOGY_ZONE_CLIMATE_SWING > GEOLOGY_ZONE_SPAN,
            "a swing under the blend span only softens the zone edge instead of moving the line"
        );
        for step in 0..=10 {
            let climate = step as f32 / 10.0;
            for row in 0..=40 {
                let height = RELIEF_AMPLITUDE * (row as f32 / 20.0 - 1.0);
                assert!(
                    geology_lowland(height, climate) * geology_summit(height, climate) < 1.0e-4,
                    "climate {climate} at {height} m gets tinted both moss and frost"
                );
            }
        }
        assert!(
            function_body(GEOLOGY_SHADE, "geology_surface_shade")
                .contains("GEOLOGY_ZONE_CLIMATE_SWING"),
            "the zone lines have to move with the climate, or every region shares one flat contour"
        );
    }

    #[test]
    fn each_zone_adds_a_hue_the_rock_ramp_cannot_mix_towards() {
        let moss = rgb("GEOLOGY_SOIL_MOSS");
        let frost = rgb("GEOLOGY_ROCK_FROST");
        let bed = rgb("GEOLOGY_ROCK_BED");
        let silt = rgb("GEOLOGY_SILT_DARK");
        let mean = |colour: [f32; 3]| (colour[0] + colour[1] + colour[2]) / 3.0;
        assert!(
            moss[1] > moss[0] && moss[1] > moss[2],
            "the lowlands need a green the rock ramp cannot mix towards, or the zone is only a shadow"
        );
        assert!(
            mean(moss) < mean(silt),
            "valley floors collect darker than the talus on the slopes above them"
        );
        assert!(
            frost[2] > frost[0] && mean(frost) > mean(bed),
            "the crests need a paler and cooler stone than the brightest bed, or the zone cannot be seen"
        );
        assert!(
            GEOLOGY_MOSS_COVERAGE < 1.0 && GEOLOGY_FROST_COVERAGE < 1.0,
            "a zone that fully replaces the rock erases the strata underneath it"
        );
    }

    #[test]
    fn the_albedo_hues_with_altitude_across_the_whole_relief() {
        assert!(
            geology_elevation_blend(GEOLOGY_ELEVATION_LOW_Y, 0.5) < 0.01,
            "the valley floors must sit at the warm end of the ramp"
        );
        assert!(
            geology_elevation_blend(GEOLOGY_ELEVATION_HIGH_Y, 0.5) > 0.99,
            "the crests must sit at the cool end of the ramp"
        );
        let middle = geology_elevation_blend(
            0.5 * (GEOLOGY_ELEVATION_LOW_Y + GEOLOGY_ELEVATION_HIGH_Y),
            0.5,
        );
        assert!(
            (0.4..=0.6).contains(&middle),
            "the midlands are most of the visible terrain, so they must sit inside the ramp"
        );
        assert!(
            geology_elevation_blend(0.0, 1.0) < geology_elevation_blend(0.0, 0.0),
            "a warm climate has to lift its own treeline, or every region shares one contour"
        );
        let low = rgb("GEOLOGY_ELEVATION_LOW_HUE");
        let high = rgb("GEOLOGY_ELEVATION_HIGH_HUE");
        assert!(
            low[1] > low[2] && high[2] > high[0],
            "the ramp has to swing hue, not only lightness"
        );
        let brightest = rgb("GEOLOGY_ROCK_FROST");
        let clipped = (0..3).any(|channel| brightest[channel] * high[channel] >= 1.0);
        assert!(
            !clipped,
            "a hue that drives the albedo past one clips the crest colour"
        );
        assert!(
            function_body(GEOLOGY_SHADE, "geology_surface_shade").contains("GEOLOGY_ELEVATION_HIGH_HUE"),
            "the ramp must tint where the albedo is composed"
        );
    }

    #[test]
    fn the_strata_fold_is_gentler_than_its_own_bed_period() {
        let fold_radians = GEOLOGY_STRATA_WARP_GAIN;
        let carrier_radians = std::f32::consts::TAU;
        assert!(
            fold_radians < carrier_radians / 4.0,
            "a fold of more than a quarter period smears the beds into mush"
        );
    }

    #[test]
    fn the_shader_declares_each_constant_once() {
        let mut names: Vec<&str> = GEOLOGY_SHADE
            .lines()
            .filter_map(|line| line.strip_prefix("const "))
            .filter_map(|rest| rest.split(':').next())
            .collect();
        let declared = names.len();
        assert!(
            declared > 20,
            "the scan found {declared} constants, so it is not reading the shader at all"
        );
        names.sort_unstable();
        names.dedup();
        assert_eq!(
            names.len(),
            declared,
            "a repeated const compiles on the cpu and only dies at transpile"
        );
    }

    #[test]
    fn the_beds_bend_over_edges_instead_of_outlining_them() {
        let body = function_body(GEOLOGY_SHADE, "geology_strata");
        assert!(
            body.contains("normal_up"),
            "the bed coordinate must move with slope, or every flat at one elevation lights up as a stripe"
        );
        let bed_metres = std::f32::consts::TAU / GEOLOGY_STRATA_FREQUENCY;
        assert!(
            GEOLOGY_STRATA_SLOPE_BEND * 2.0 > bed_metres / 4.0,
            "a bend under a quarter bed period still prints each tread as an outline"
        );
        assert!(
            GEOLOGY_STRATA_SLOPE_BEND < bed_metres,
            "a bend past a whole bed period folds the strata back on itself"
        );
    }

    #[test]
    fn the_beds_vary_in_thickness_across_a_region() {
        let body = function_body(GEOLOGY_SHADE, "geology_strata");
        assert!(
            body.contains("pinch"),
            "the bed coordinate must be scaled, not only shifted, or every bed is the same width"
        );
        assert!(
            GEOLOGY_STRATA_PINCH_FREQUENCY < GEOLOGY_STRATA_WARP_FREQUENCY,
            "bed thickness must vary over a broader scale than the fold, or it is just more wiggle"
        );
        assert!(
            GEOLOGY_STRATA_PINCH_GAIN > 0.2,
            "a pinch this small leaves every bed identically spaced, which reads as a machine pattern"
        );
        assert!(
            GEOLOGY_STRATA_PINCH_GAIN < 1.0,
            "a pinch of one reaches zero and folds the bed order back on itself"
        );
    }

    #[test]
    fn the_fine_laminae_drop_out_once_a_pixel_spans_one_bed() {
        assert!(
            GEOLOGY_STRATA_FINE_RATIO > 1.0,
            "the laminae must be narrower than the beds they sit inside"
        );
        assert!(
            GEOLOGY_STRATA_FINE_GAIN > 0.6 && GEOLOGY_STRATA_FINE_GAIN < 1.0,
            "a parting that dims a bed only partway reads as a smudge, not a crack"
        );
        let fine_bed =
            std::f32::consts::TAU / (GEOLOGY_STRATA_FREQUENCY * GEOLOGY_STRATA_FINE_RATIO);
        assert!(
            (fine_bed - GEOLOGY_STRATA_FINE_METRES).abs() < 0.1,
            "the cut is keyed to a feature size, so it must be one fine bed"
        );
        let crest = std::f32::consts::FRAC_PI_6;
        let near = strata_lamination(crest, 0.0);
        assert!(near > 0.0, "close up the laminae must be present at all");
        assert!(
            near < geology_strata_band(1.0),
            "a parting may not carve deeper than the bed it sits in"
        );
        let span = GEOLOGY_STRATA_FINE_METRES * GEOLOGY_MIP_FAR_RATIO;
        assert!(
            same(strata_lamination(crest, span), 0.0),
            "once a pixel spans a whole lamina it can only alias"
        );
        let mut previous = f32::MAX;
        for step in 0..=40 {
            let footprint = step as f32 * span / 20.0;
            let lamination = strata_lamination(crest, footprint);
            assert!(
                lamination <= previous + 1.0e-6,
                "a bigger pixel never sharpens the laminae"
            );
            previous = lamination;
        }
        let body = function_body(GEOLOGY_SHADE, "geology_strata");
        assert!(
            body.contains("geology_mip_cut("),
            "the fine octave has to be band-limited where it is added"
        );
        assert!(
            body.contains("coarse - parting"),
            "partings must carve the bright beds, not brighten the rock between them"
        );
        let shade = function_body(GEOLOGY_SHADE, "geology_surface_shade");
        assert!(
            shade.contains("geology_strata(v1, world, normal.y, footprint)"),
            "the strata need the real footprint, or the laminae never drop out"
        );
    }

    #[test]
    fn the_lichen_crust_is_a_scheme_of_its_own_on_the_green_axis() {
        let lichen = rgb("GEOLOGY_ROCK_LICHEN");
        let sage = rgb("GEOLOGY_ROCK_SAGE");
        let bed = rgb("GEOLOGY_ROCK_BED");
        let umber = rgb("GEOLOGY_ROCK_UMBER");
        let mean = |colour: [f32; 3]| (colour[0] + colour[1] + colour[2]) / 3.0;
        assert!(
            lichen[1] > lichen[0] && lichen[1] > lichen[2],
            "the crust's dark end must be green, or it is just another shadow"
        );
        assert!(
            sage[1] > sage[0] && sage[1] > sage[2],
            "the crust's bright end must stay on the green axis, or the crust only darkens"
        );
        assert!(
            lichen[1] - lichen[0] > umber[1] - umber[0],
            "the crust must cross to the green side of the warm rock, not sit beside it"
        );
        assert!(
            mean(sage) < mean(bed),
            "crusted beds must weather darker than fresh ones"
        );
        assert!(
            mean(lichen) < mean(sage),
            "the crust's two ends are inverted"
        );
        assert!(
            GEOLOGY_CRUST_COVERAGE > 0.0 && GEOLOGY_CRUST_COVERAGE < 1.0,
            "a crust that fully replaces the scheme erases the strata under it"
        );
        assert!(same(geology_crust_coverage(-1.0), 0.0));
        assert!(same(geology_crust_coverage(1.0), GEOLOGY_CRUST_COVERAGE));
        let mid = geology_crust_coverage(0.0);
        assert!(
            mid > 0.05 && mid < 0.95 * GEOLOGY_CRUST_COVERAGE,
            "the threshold must sit inside the noise's own range, or the crust floods or vanishes"
        );
        let mut previous = -1.0;
        for step in 0..=40 {
            let noise = step as f32 / 20.0 - 1.0;
            let crust = geology_crust_coverage(noise);
            assert!(crust >= previous, "the crust must grow with its noise");
            previous = crust;
        }
        assert!(
            GEOLOGY_CRUST_FREQUENCY > GEOLOGY_CLIMATE_FREQUENCY * 4.0,
            "a crust as broad as the climate is a second climate, not a crust"
        );
        assert!(
            GEOLOGY_CRUST_FREQUENCY * 4.0 < GEOLOGY_GRAIN_FREQUENCY,
            "a crust near the grain frequency is stipple, not a colour scheme"
        );
        let body = function_body(GEOLOGY_SHADE, "geology_surface_shade");
        assert!(
            body.contains("geology_crust("),
            "the crust must tint the stone where the albedo is composed"
        );
        assert!(
            body.find("geology_crust(") < body.find("GEOLOGY_SILT_COVERAGE"),
            "lichen crusts rock, so it must be composed before the silt veils the flats"
        );
        assert!(
            function_body(GEOLOGY_SHADE, "geology_crust").contains("CRUST_ROT *"),
            "a crust sampled straight off the lattice prints the volume's own grid"
        );
    }

    #[test]
    fn the_crust_edge_is_ragged_at_metre_scale() {
        assert!(
            GEOLOGY_CRUST_RAGGED_GAIN > GEOLOGY_CRUST_EDGE,
            "a ragged shift inside the crust's own soft edge is invisible, so it must out-reach it"
        );
        assert!(
            GEOLOGY_CRUST_LEVEL + GEOLOGY_CRUST_RAGGED_GAIN + GEOLOGY_CRUST_EDGE < 1.0
                && GEOLOGY_CRUST_LEVEL - GEOLOGY_CRUST_RAGGED_GAIN > 0.0,
            "the shifted threshold must stay inside the crust noise's own range, or patches invert"
        );
        assert!(
            GEOLOGY_CRUST_RAGGED_FREQUENCY > GEOLOGY_CRUST_FREQUENCY,
            "raggedness at or below the crust frequency just moves the patches, not their edges"
        );
        assert!(
            GEOLOGY_CRUST_RAGGED_FREQUENCY * 4.0 < GEOLOGY_GRAIN_FREQUENCY,
            "raggedness near the grain frequency is stipple on the crust, not a ragged edge"
        );
        assert!(
            (1.0 / GEOLOGY_CRUST_RAGGED_FREQUENCY - GEOLOGY_CRUST_RAGGED_METRES).abs() < 0.1,
            "the mip gate must cut the ragged octave at its own period, or it aliases at distance"
        );
        assert!(
            function_body(GEOLOGY_SHADE, "geology_crust").contains("geology_mip_cut("),
            "an ungated metre-scale octave prints moire across the whole landscape"
        );
        let plain = geology_crust_coverage(0.0);
        assert!(
            geology_crust_coverage_at(0.0, 1.0) < plain,
            "a raised threshold must thin the crust, or the ragged octave is inert"
        );
        assert!(
            geology_crust_coverage_at(0.0, -1.0) > plain,
            "a lowered threshold must thicken the crust, or the ragged octave is one-sided"
        );
        assert!(same(
            geology_crust_coverage_at(1.0, 1.0),
            GEOLOGY_CRUST_COVERAGE
        ));
        assert!(same(geology_crust_coverage_at(-1.0, -1.0), 0.0));
    }

    #[test]
    fn the_flat_bands_are_keyed_to_the_plane_not_to_height() {
        let body = function_body(GEOLOGY_SHADE, "geology_band");
        assert!(
            body.contains("world.x, 0.0, world.z"),
            "the band warps must be sampled on a plane, or a bench at constant height gets one uniform band"
        );
        assert!(
            !body.contains("world.y"),
            "a band keyed to height cannot laminate a horizontal surface, which is where the soil collects"
        );
        assert!(
            body.contains("world.xz"),
            "the band carrier must run across the plane, not up it"
        );
        assert!(
            body.contains("geology_mip_cut("),
            "an ungated band prints moire across the far plain once a pixel spans one"
        );
        let shade = function_body(GEOLOGY_SHADE, "geology_surface_shade");
        assert!(
            shade.contains("geology_band(v2, world, footprint) * sediment"),
            "bands on a cliff face are vertical stripes, so the sediment mask has to gate them"
        );
    }

    #[test]
    fn the_band_carrier_is_a_scheme_and_not_a_stipple() {
        let band_metres = std::f32::consts::TAU / GEOLOGY_BAND_FREQUENCY;
        assert!(
            (band_metres - GEOLOGY_BAND_METRES).abs() < 0.2,
            "the mip gate is keyed to a feature size, so it must be one band"
        );
        assert!(
            band_metres > GEOLOGY_CRUST_RAGGED_METRES,
            "bands no broader than the crust's raggedness are texture, not a scheme"
        );
        assert!(
            band_metres > (1.0 / GEOLOGY_PATCH_FREQUENCY) * 1.4,
            "bands as narrow as the patch mottling beat with it into a wash, so they must read as regions"
        );
        assert!(
            GEOLOGY_BAND_SHARPNESS > 1.0,
            "a softness of one leaves the bands a ripple, not a parting in the soil"
        );
        let meander_period = 1.0 / GEOLOGY_BAND_WARP_FREQUENCY;
        let wiggle_period = 1.0 / GEOLOGY_BAND_WIGGLE_FREQUENCY;
        assert!(
            meander_period > band_metres * 4.0,
            "a meander as narrow as the band is a second band, not a meander"
        );
        assert!(
            wiggle_period > band_metres && wiggle_period < meander_period,
            "the wiggle must be narrower than the meander but never narrower than a band"
        );
        assert!(
            GEOLOGY_BAND_WARP_GAIN > GEOLOGY_BAND_WIGGLE_GAIN,
            "the broad meander must dominate the narrow wiggle, or the bands only jitter"
        );
        assert!(
            GEOLOGY_BAND_WARP_GAIN < std::f32::consts::PI,
            "a fold past half a carrier period inverts the band order and the bands cross"
        );
        assert!(
            GEOLOGY_BAND_WIGGLE_GAIN < std::f32::consts::FRAC_PI_2,
            "the wiggle alone must never fold the carrier"
        );
    }

    #[test]
    fn the_bands_are_thin_and_drop_out_once_a_pixel_spans_one() {
        assert!(same(geology_band_shape(-1.0), 0.0));
        assert!(same(geology_band_shape(0.0), 0.0));
        assert!(same(geology_band_shape(1.0), 1.0));
        let mut mean = 0.0;
        for step in 0..=64 {
            let phase = step as f32 * std::f32::consts::TAU / 64.0;
            mean += geology_band_shape(phase.sin());
        }
        assert!(
            mean / 65.0 < 0.35,
            "most of a flat must stay silt, or the flats are stripes with no ground between them"
        );
        let crest = std::f32::consts::FRAC_PI_2;
        assert!(
            geology_band_drift(0.0, crest, 0.0, 0.0) > 0.9,
            "close up a band crest must be present at all"
        );
        let half_band = std::f32::consts::PI / GEOLOGY_BAND_FREQUENCY;
        assert!(
            geology_band_drift(half_band, crest, 0.0, 0.0) < 0.05,
            "half a band period along the plane the same crest must have become a trough"
        );
        let span = GEOLOGY_BAND_METRES * GEOLOGY_MIP_FAR_RATIO;
        assert!(same(geology_band_drift(0.0, crest, 0.0, span), 0.0));
        let mut previous = f32::MAX;
        for step in 0..=40 {
            let footprint = step as f32 * span / 20.0;
            let band = geology_band_drift(0.0, crest, 0.0, footprint);
            assert!(
                band <= previous + 1.0e-6,
                "a bigger pixel never sharpens the bands"
            );
            previous = band;
        }
    }

    #[test]
    fn the_bands_stain_the_soil_in_a_hue_the_silt_cannot_mix_towards() {
        let band = rgb("GEOLOGY_SILT_BAND");
        let light = rgb("GEOLOGY_SILT_LIGHT");
        let dark = rgb("GEOLOGY_SILT_DARK");
        let mean = |colour: [f32; 3]| (colour[0] + colour[1] + colour[2]) / 3.0;
        let swing = |colour: [f32; 3]| colour[0] - colour[2];
        assert!(
            band[0] > band[1] && band[1] > band[2],
            "the bands must be a warm sediment, not a grey smear"
        );
        assert!(
            swing(band) > swing(light) && swing(band) > swing(dark),
            "a band inside the silt's own hue can only change brightness, which the flats already have"
        );
        assert!(
            mean(band) < mean(light),
            "the bands must sit darker than the pale flats they cross"
        );
        assert!(
            mean(band) > mean(dark),
            "a band darker than the silt's own floor reads as a shadow, not as sediment"
        );
        assert!(
            GEOLOGY_BAND_GAIN > 0.3 && GEOLOGY_BAND_GAIN < 0.9,
            "a band that barely shifts the silt is invisible, and one that replaces it erases the mottling"
        );
        let shade = function_body(GEOLOGY_SHADE, "geology_surface_shade");
        assert!(
            shade.find("GEOLOGY_SILT_BAND") < shade.find("GEOLOGY_SILT_COVERAGE"),
            "the bands belong to the soil, so they must be mixed before the soil veils the rock"
        );
    }

    #[test]
    fn soil_leaves_the_bedding_visible_through_it() {
        assert!(
            GEOLOGY_SILT_COVERAGE < 1.0,
            "soil that fully replaces the rock erases every bed on a flat"
        );
        assert!(
            GEOLOGY_SILT_COVERAGE > 0.4,
            "soil this thin leaves the flats looking like bare rock"
        );
        assert!(
            function_body(GEOLOGY_SHADE, "geology_surface_shade").contains("GEOLOGY_SILT_COVERAGE"),
            "the sediment mask must be scaled where the albedo is composed"
        );
    }

    #[test]
    fn a_grain_octave_drops_out_once_a_pixel_spans_its_cell() {
        let cell = 1.0 / GEOLOGY_GRAIN_FREQUENCY;
        assert!(same(geology_mip_cut(cell, 0.0), 1.0));
        assert!(same(geology_mip_cut(cell, cell * GEOLOGY_MIP_NEAR_RATIO), 1.0));
        assert!(same(geology_mip_cut(cell, cell * GEOLOGY_MIP_FAR_RATIO), 0.0));
        assert!(same(geology_mip_cut(cell, cell * 40.0), 0.0));
        let mut previous = f32::MAX;
        for step in 0..=40 {
            let footprint = step as f32 * cell / 20.0;
            let cut = geology_mip_cut(cell, footprint);
            assert!(cut <= previous + 1.0e-6, "a bigger pixel never sharpens the grain");
            previous = cut;
        }
        let fine = 1.0 / (GEOLOGY_GRAIN_FREQUENCY * GEOLOGY_GRAIN_OCTAVE_RATIO * GEOLOGY_GRAIN_OCTAVE_RATIO);
        let footprint = cell * 0.4;
        assert!(
            geology_mip_cut(fine, footprint) < geology_mip_cut(cell, footprint),
            "the narrowest octave must fade first, or grazing views shimmer"
        );
    }

    #[test]
    fn the_coarsest_grain_octave_reaches_across_a_grazing_plain() {
        let frequencies = geology_grain_octave_frequencies(GEOLOGY_GRAIN_OCTAVE_RATIO);
        let swell_cell = 1.0 / frequencies[0];
        let stipple_cell = 1.0 / frequencies[3];
        assert!(
            geology_mip_cut(swell_cell, 2.0) > 0.5,
            "pixels spanning two metres must keep half the coarse grain, or the treads read as plaster"
        );
        assert!(
            geology_mip_cut(swell_cell, 3.0) > 0.15,
            "the coarse grain must survive past three metres, or the far plain has no texture at all"
        );
        assert!(
            geology_mip_cut(stipple_cell, 2.0) < 0.05,
            "the stipple octave must drop out long before the coarse one, or grazing views shimmer"
        );
    }

    #[test]
    fn the_swell_octave_stays_under_the_stipple_octave() {
        let gains = geology_grain_octave_gains(GEOLOGY_GRAIN_OCTAVE_RATIO);
        assert!(
            gains[0] <= 1.0,
            "a coarse octave louder than the stipple octave prints its texel lattice as squares"
        );
        assert!(
            gains[1] >= gains[2] && gains[2] >= gains[3],
            "the ladder may not get louder as the octaves get narrower"
        );
    }

    #[test]
    fn weather_smooths_the_grain_on_flats() {
        assert!(
            GEOLOGY_GRAIN_FLAT_KEEP > 0.0 && GEOLOGY_GRAIN_FLAT_KEEP < 1.0,
            "flats still need some grain, or they read as moulded clay"
        );
        assert!(same(geology_grain_cover(0.0), 1.0));
        assert!(same(geology_grain_cover(1.0), GEOLOGY_GRAIN_FLAT_KEEP));
        assert!(
            geology_grain_cover(1.0) < geology_grain_cover(0.0),
            "a talus-covered flat must be smoother than the face it fell from"
        );
        let body = function_body(GEOLOGY_SHADE, "geology_surface_shade");
        assert!(
            body.contains("GEOLOGY_GRAIN_FLAT_KEEP"),
            "the grain has to be attenuated where the sediment mask is composed"
        );
        let sediment_at = body.find("let sediment").expect("the sediment mask");
        let grain_at = body.find("let grain").expect("the grain gradient");
        assert!(
            sediment_at < grain_at,
            "the grain is scaled by the sediment mask, so the mask must be computed first"
        );
    }

    #[test]
    fn the_grain_uses_four_octaves() {
        let body = function_body(GEOLOGY_SHADE, "geology_grain_gradient");
        assert_eq!(body.matches("geology_grain_octave_slope(").count(), 4);
        assert!(body.contains("1.0 / step, footprint)"));
        assert!(body.contains("1.0 / (step * step), footprint)"));
        assert!(
            !body.contains("0.5 * geology_cell("),
            "amplitudes that halve as the frequency doubles make the narrowest octave dominate the normal"
        );
    }

    #[test]
    fn the_slope_stencil_widens_with_the_octave() {
        assert!(
            GEOLOGY_GRAIN_SLOPE_CELLS >= 2.0,
            "a one-cell stencil differences two adjacent lattice nodes, which draws dashes along the noise's contour lines"
        );
        assert!(
            same(
                constant(GEOLOGY_SHADE, "GEOLOGY_GRAIN_SLOPE_CELLS"),
                GRADIENT_STEP_TEXELS as f32,
            ),
            "the shader differences the baked gradient at the step the cpu baked it with"
        );
        let body = function_body(GEOLOGY_SHADE, "geology_grain_octave_slope");
        assert!(
            body.contains("GEOLOGY_GRAIN_SLOPE_CELLS / cells_per_metre"),
            "a cell is one over the frequency, so the stencil has to widen with the octave"
        );
        assert_eq!(body.matches("sample_noise_gradient(").count(), 1);
        assert_eq!(body.matches("geology_mip_cut(").count(), 1);
    }

    #[test]
    fn each_grain_octave_bakes_a_different_noise_channel() {
        let pairs: std::collections::HashSet<(usize, usize)> =
            GRAIN_GRADIENT_CHANNELS.iter().copied().collect();
        assert_eq!(
            pairs.len(),
            GRAIN_GRADIENT_CHANNELS.len(),
            "two octaves baked from one channel would shade identically: {GRAIN_GRADIENT_CHANNELS:?}"
        );
        for (volume, channel) in GRAIN_GRADIENT_CHANNELS {
            assert!(volume < NOISE_VOLUME_COUNT && channel < NOISE_CHANNELS);
        }
    }

    #[test]
    fn the_grain_band_limit_is_measured_from_the_pixel_footprint() {
        let body = function_body(GEOLOGY_SHADE, "geology_surface_shade");
        assert!(
            body.contains("fwidth(world"),
            "the grain must be band-limited by the real screen footprint"
        );
    }

    #[test]
    fn the_patch_mask_is_a_coverage_between_zero_and_one() {
        let body = function_body(GEOLOGY_SHADE, "geology_surface_shade");
        assert!(
            body.contains("0.5 + 0.5 * geology_cell("),
            "the sediment mask must be a coverage, not a signed noise value"
        );
    }

    #[test]
    fn the_shade_carries_albedo_normal_and_two_scalars() {
        assert_eq!(
            struct_fields(GEOLOGY_SHADE, "GeologyShade"),
            ["albedo", "normal", "roughness", "occlusion"]
        );
    }

    #[test]
    fn flat_ground_is_silt_and_cliffs_are_stone() {
        assert!(same(geology_sediment(1.0, 0.5), 1.0));
        assert!(same(geology_sediment(0.0, 0.5), 0.0));
        assert!(geology_sediment(0.9, 0.5) > geology_sediment(0.7, 0.5));
    }

    #[test]
    fn the_silt_veils_flats_instead_of_staining_them() {
        let dark = rgb("GEOLOGY_SILT_DARK");
        let light = rgb("GEOLOGY_SILT_LIGHT");
        let deep = rgb("GEOLOGY_ROCK_DEEP");
        let mean = |colour: [f32; 3]| (colour[0] + colour[1] + colour[2]) / 3.0;
        assert!(
            mean(dark) > mean(deep),
            "talus lies lighter than the fresh rock it covers, so a darker silt reads as soot"
        );
        assert!(
            mean(light) / mean(dark) < 1.8,
            "a {:.2}x patch swing prints the flats as blotches",
            mean(light) / mean(dark)
        );
        for colour in [dark, light] {
            let high = colour.iter().fold(0.0f32, |best, c| best.max(*c));
            let low = colour.iter().fold(f32::MAX, |best, c| best.min(*c));
            assert!(high - low > 0.03, "{colour:?} must stay a warm dust, not a grey");
            assert!(
                colour[0] >= colour[1] && colour[1] >= colour[2],
                "{colour:?} must fall from warm to cool like the rock it veils"
            );
        }
    }

    #[test]
    fn the_patch_noise_blurs_the_sediment_boundary() {
        let sheer = 0.55f32;
        assert!(same(geology_sediment(sheer, 0.5), 0.0));
        assert!(geology_sediment(sheer, 1.0) > 0.0);
        assert!(geology_sediment(sheer, 0.0) < geology_sediment(sheer, 1.0));
    }

    #[test]
    fn roughness_stays_between_rock_and_sand() {
        assert!(same(geology_roughness(0.0), GEOLOGY_ROCK_ROUGHNESS));
        assert!(same(geology_roughness(1.0), GEOLOGY_SAND_ROUGHNESS));
        for step in 0..=10 {
            let sediment = step as f32 / 10.0;
            let rough = geology_roughness(sediment);
            assert!(
                (GEOLOGY_ROCK_ROUGHNESS..=GEOLOGY_SAND_ROUGHNESS).contains(&rough),
                "{sediment} gave {rough}"
            );
        }
    }
}
