import package::shaders::noise::fbm2d::scrolling_fbm_2d;

struct WakeNode {
    position: vec2<f32>,
    tangent: vec2<f32>,
    birth: f32,
    speed: f32,
    arc: f32,
    beam: f32,
}

struct WakeSet {
    count: u32,
    pad0: u32,
    pad1: u32,
    pad2: u32,
    hull: vec2<f32>,
    time: f32,
    strength: f32,
    lifetime: f32,
    arm_slope: f32,
    width: f32,
    chop: f32,
    nodes: array<WakeNode, 40>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(119)
var<uniform> wakes: WakeSet;

const WAKE_GRAVITY: f32 = 9.81;
const WAKE_FULL_SPEED: f32 = 6.0;
const WAKE_MARGIN: f32 = 8.0;
const WAKE_ARM_BAND: f32 = 2.0;
const WAKE_ARM_FOAM: f32 = 1.5;
const WAKE_ARM_FOAM_GAIN: f32 = 1.1;
const WAKE_FOAM_GAIN: f32 = 2.6;
const WAKE_BOW_LIFT: f32 = 0.22;
const WAKE_STERN_LIFT: f32 = 0.16;
const WAKE_ROLLER_LIFT: f32 = 0.16;
const WAKE_DIVER_LIFT: f32 = 0.22;
const WAKE_CHURN_SLOPE: f32 = 0.6;

fn wake_perp(dir: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(-dir.y, dir.x);
}

fn wake_unit(dir: vec2<f32>) -> vec2<f32> {
    let long = length(dir);
    if (long < 1.0e-4) {
        return vec2<f32>(0.0, 1.0);
    }
    return dir / long;
}

fn wake_bump(width: f32, centre: f32, along: f32, side: f32, beam: f32) -> vec3<f32> {
    let dx = (along - centre) / width;
    let dy = side / (beam * 0.5);
    let bell = exp(-dx * dx - dy * dy);
    return vec3<f32>(bell, bell * (-2.0 * dx / width), bell * (-2.0 * dy / (beam * 0.5)));
}

fn wake_roller(width: f32, along: f32, side: f32, k: f32) -> vec3<f32> {
    let bell = exp(-(side / width) * (side / width));
    return vec3<f32>(
        bell * cos(along * k),
        -bell * k * sin(along * k),
        bell * (-2.0 * side / (width * width)) * cos(along * k),
    );
}

fn wake_arm_band(width: f32, wedge: f32, arm: f32, along: f32, side: f32, k: f32) -> vec3<f32> {
    var sign = 1.0;
    if (side < 0.0) {
        sign = -1.0;
    }
    let edge = (abs(side) - wedge) / width;
    let bell = exp(-edge * edge);
    let phase = (along - abs(side) / arm) * k;
    return vec3<f32>(
        bell * cos(phase),
        bell * (2.0 * edge * arm / width * cos(phase) - k * sin(phase)),
        sign * bell * (-2.0 * edge / width * cos(phase) + k / arm * sin(phase)),
    );
}

fn wake_effects(p: vec2<f32>, time: f32) -> vec4<f32> {
    if (wakes.count == 0u || wakes.hull.y <= 0.0 || wakes.lifetime <= 0.0) {
        return vec4<f32>(0.0);
    }
    let beam = wakes.hull.y;
    let hull = wakes.hull.x;
    let arm = max(wakes.arm_slope, 0.05);
    let count = min(wakes.count, 40u);
    let stem = wakes.nodes[0];
    let stem_dir = wake_unit(stem.tangent);
    let stem_side = wake_perp(stem_dir);
    let stem_age = max(wakes.time - stem.birth, 0.0);
    let stem_glow = wakes.strength
        * clamp(stem.speed / WAKE_FULL_SPEED, 0.0, 1.0)
        * max(1.0 - stem_age / wakes.lifetime, 0.0);

    let off = p - stem.position;
    let ahead = dot(off, stem_dir);
    let athwart = dot(off, stem_side);
    let bow = wake_bump(hull * 0.16, hull * 0.5, ahead, athwart, beam);
    let stern = wake_bump(hull * 0.2, hull * -0.5, ahead, athwart, beam);
    let crest = stem_glow * (WAKE_BOW_LIFT * bow.x + WAKE_STERN_LIFT * stern.x);
    var height = crest;
    var slope = stem_dir * stem_glow * (WAKE_BOW_LIFT * bow.y + WAKE_STERN_LIFT * stern.y)
        + stem_side * stem_glow * (WAKE_BOW_LIFT * bow.z + WAKE_STERN_LIFT * stern.z);

    var along = 0.0;
    var side = 1.0e5;
    var age = 1.0e5;
    var pace = 0.0;
    var best = 1.0e10;
    var track = stem_dir;
    for (var i: u32 = 0u; i + 1u < count; i = i + 1u) {
        let head = wakes.nodes[i];
        let tail = wakes.nodes[i + 1u];
        let span = tail.position - head.position;
        let near = p - head.position;
        let t = clamp(dot(near, span) / max(dot(span, span), 1.0e-4), 0.0, 1.0);
        let offset = near - span * t;
        let distance = dot(offset, offset);
        let reach = head.beam * 0.5 + arm * head.arc + WAKE_MARGIN;
        if (distance < best && distance < reach * reach) {
            best = distance;
            track = span / max(length(span), 1.0e-3);
            along = mix(head.arc, tail.arc, t);
            side = dot(offset, wake_perp(track));
            age = mix(wakes.time - head.birth, wakes.time - tail.birth, t);
            pace = mix(head.speed, tail.speed, t);
        }
    }

    let fade = max(1.0 - age / wakes.lifetime, 0.0);
    let drive = clamp(pace / WAKE_FULL_SPEED, 0.0, 1.0);
    let swell = wakes.strength * drive * fade * fade;
    let glow = wakes.strength * drive * fade;
    let wedge = beam * 0.5 + arm * along;
    var foam = 0.0;
    if (swell > 0.0) {
        let k = WAKE_GRAVITY / max(pace * pace, 0.25);
        let roller = wake_roller(beam * 0.55, along, side, k);
        let diver = wake_arm_band(WAKE_ARM_BAND, wedge, arm, along, side, k * 3.0);
        let chop = swell * wakes.chop;
        height = height + swell * WAKE_ROLLER_LIFT * roller.x + chop * WAKE_DIVER_LIFT * diver.x;
        slope = slope
            + track * (swell * WAKE_ROLLER_LIFT * roller.y + chop * WAKE_DIVER_LIFT * diver.y)
            + wake_perp(track) * (swell * WAKE_ROLLER_LIFT * roller.z + chop * WAKE_DIVER_LIFT * diver.z);

        let band = beam * (0.4 + 0.05 * min(age, wakes.lifetime)) * wakes.width;
        let churn = scrolling_fbm_2d(vec2<f32>(along * 0.35, side * 0.9), time);
        let core = exp(-(side / band) * (side / band)) * (0.55 + churn);
        let arms = exp(-((abs(side) - wedge) / WAKE_ARM_FOAM) * ((abs(side) - wedge) / WAKE_ARM_FOAM));
        foam = clamp((core + arms * WAKE_ARM_FOAM_GAIN) * glow * WAKE_FOAM_GAIN, 0.0, 1.0);

        let along_churn = scrolling_fbm_2d(vec2<f32>(along * 0.35 + 0.5, side * 0.9), time);
        let side_churn = scrolling_fbm_2d(vec2<f32>(along * 0.35, side * 0.9 + 0.5), time);
        let chaos = (0.35 + churn) * glow * WAKE_CHURN_SLOPE;
        slope = slope + track * (along_churn - churn) * 0.35 * chaos
            + wake_perp(track) * (side_churn - churn) * 0.9 * chaos;
    }
    return vec4<f32>(height, slope.x, slope.y, foam);
}
