import package::shaders::noise::fbm2d::scrolling_fbm_2d;

struct WakeNode {
    position: vec2<f32>,
    tangent: vec2<f32>,
    birth: f32,
    speed: f32,
    arc: f32,
    beam: f32,
}

struct WakeRun {
    origin: vec2<f32>,
    dir: vec2<f32>,
    back: f32,
    birth: f32,
    end_birth: f32,
    start_arc: f32,
    speed: f32,
    pad0: f32,
    pad1: f32,
}

struct WakeHead {
    runs: array<WakeRun, 4>,
    first: u32,
    count: u32,
    run_count: u32,
    pad0: u32,
    beam: f32,
    length: f32,
    lifetime: f32,
    arm_slope: f32,
    width: f32,
    chop: f32,
    gain: f32,
    full_speed: f32,
    reach: f32,
    pad1: f32,
    pad2: f32,
    pad3: f32,
}

struct WakeSet {
    time: f32,
    pad0: f32,
    pad1: f32,
    pad2: f32,
    heads: array<WakeHead, 4>,
    nodes: array<WakeNode, 192>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(119)
var<uniform> wakes: WakeSet;

const WAKE_GRAVITY: f32 = 9.81;
const WAKE_MARGIN: f32 = 8.0;
const WAKE_ARM_BAND: f32 = 2.0;
const WAKE_ARM_FOAM: f32 = 1.5;
const WAKE_ARM_FOAM_GAIN: f32 = 1.1;
const WAKE_FOAM_GAIN: f32 = 1.7;
const WAKE_CHANNEL: f32 = 2.5;
const WAKE_BOW_LIFT: f32 = 0.22;
const WAKE_STERN_LIFT: f32 = 0.16;
const WAKE_ROLLER_LIFT: f32 = 0.16;
const WAKE_DIVER_LIFT: f32 = 0.22;
const WAKE_CHURN_SLOPE: f32 = 0.6;
const WAKE_HEADS: u32 = 4u;
const WAKE_NODES_PER_HEAD: u32 = 48u;
const WAKE_RUNS: u32 = 4u;
const WAKE_MAX_K: f32 = 1.2;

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

fn wake_head_effects(head: WakeHead, p: vec2<f32>, time: f32) -> vec4<f32> {
    if (head.count < 2u || head.beam <= 0.0 || head.lifetime <= 0.0) {
        return vec4<f32>(0.0);
    }
    let stem = wakes.nodes[head.first];
    let off = p - stem.position;
    if (head.reach > 0.0 && dot(off, off) > head.reach * head.reach) {
        return vec4<f32>(0.0);
    }

    let beam = head.beam;
    let arm = max(head.arm_slope, 0.05);
    let stem_dir = wake_unit(stem.tangent);
    let stem_side = wake_perp(stem_dir);
    let stem_pace = max(stem.speed, 0.1);
    let stem_drive = clamp(stem.speed / max(head.full_speed, 0.1), 0.0, 1.0);
    let stem_glow = head.gain * stem_drive * max(1.0 - (time - stem.birth) / head.lifetime, 0.0);

    let ahead = dot(off, stem_dir);
    let athwart = dot(off, stem_side);
    let bow = wake_bump(head.length * 0.16, head.length * 0.5, ahead, athwart, beam);
    let stern = wake_bump(head.length * 0.2, head.length * -0.5, ahead, athwart, beam);
    var height = stem_glow * (WAKE_BOW_LIFT * bow.x + WAKE_STERN_LIFT * stern.x);
    var slope = stem_dir * stem_glow * (WAKE_BOW_LIFT * bow.y + WAKE_STERN_LIFT * stern.y)
        + stem_side * stem_glow * (WAKE_BOW_LIFT * bow.z + WAKE_STERN_LIFT * stern.z);
    var foam = 0.0;

    for (var run_index: u32 = 0u; run_index < head.run_count; run_index = run_index + 1u) {
        let run = head.runs[run_index];
        let local = p - run.origin;
        let dir = wake_unit(run.dir);
        let roll = dot(local, dir);
        let behind = run.start_arc + head.length * 0.5 - roll;
        if (-roll > run.back || behind < 0.0) {
            continue;
        }
        let nose = select(0.0, head.length * 0.5, run_index == 0u);
        if (roll > nose + head.length * 0.5) {
            continue;
        }
        let nose_fade = 1.0 - smoothstep(nose, nose + head.length * 0.5, roll);
        let run_pace = max(run.speed, 0.1);
        let run_drive = clamp(run.speed / max(head.full_speed, 0.1), 0.0, 1.0);
        let run_k = min(WAKE_GRAVITY / max(run_pace * run_pace, 0.25), WAKE_MAX_K);
        let span = clamp(-roll / max(run.back, 1.0e-3), 0.0, 1.0);
        let age = time - mix(run.birth, run.end_birth, span);
        let fade = max(1.0 - age / head.lifetime, 0.0);
        let glow = head.gain
            * run_drive
            * head.chop
            * WAKE_DIVER_LIFT
            * fade
            * nose_fade
            * (1.0 - smoothstep(0.7, 1.0, span));
        let side_dir = wake_perp(dir);
        let cross = dot(local, side_dir);
        let wedge = beam * 0.5 + arm * behind;
        let feather = wake_arm_band(WAKE_ARM_BAND, wedge, arm, behind, cross, min(run_k * 3.0, WAKE_MAX_K));
        height = height + glow * feather.x;
        slope = slope - dir * (glow * feather.y) + side_dir * (glow * feather.z);
        let skirt = exp(-((abs(cross) - wedge) / WAKE_ARM_FOAM) * ((abs(cross) - wedge) / WAKE_ARM_FOAM));
        foam = foam + skirt * glow * WAKE_ARM_FOAM_GAIN * WAKE_FOAM_GAIN;
    }

    let last = head.first + min(head.count, WAKE_NODES_PER_HEAD) - 1u;
    var along = 0.0;
    var side = 1.0e5;
    var age = 1.0e5;
    var pace = stem_pace;
    var best = 1.0e10;
    var track = stem_dir;
    for (var i: u32 = head.first; i + 1u <= last; i = i + 1u) {
        let node = wakes.nodes[i];
        let next = wakes.nodes[i + 1u];
        let span = next.position - node.position;
        let near = p - node.position;
        let t = clamp(dot(near, span) / max(dot(span, span), 1.0e-4), 0.0, 1.0);
        let offset = near - span * t;
        let distance = dot(offset, offset);
        if (distance < best) {
            best = distance;
            track = wake_unit(mix(node.tangent, next.tangent, t));
            along = mix(node.arc, next.arc, t);
            side = dot(offset, wake_perp(track));
            age = mix(time - node.birth, time - next.birth, t);
            pace = max(mix(node.speed, next.speed, t), 0.1);
        }
    }

    let reach = beam * 0.5 + arm * along + WAKE_MARGIN;
    let edge = 1.0 - smoothstep(0.65, 1.0, sqrt(min(best, reach * reach)) / reach);
    let fade = max(1.0 - age / head.lifetime, 0.0);
    let sternward = smoothstep(0.0, beam, along);
    let drive = clamp(pace / max(head.full_speed, 0.1), 0.0, 1.0);
    let k = min(WAKE_GRAVITY / max(pace * pace, 0.25), WAKE_MAX_K);
    let glow = head.gain * drive * fade * sternward;
    let swell = glow * fade;

    if (swell > 0.0 && best < reach * reach) {
        let channel = min(beam * 0.5 + arm * along, beam * WAKE_CHANNEL);
        let roller = wake_roller(channel, along, side, k);
        height = height + swell * edge * WAKE_ROLLER_LIFT * roller.x;
        slope = slope
            - track * (swell * edge * WAKE_ROLLER_LIFT * roller.y)
            + wake_perp(track) * (swell * edge * WAKE_ROLLER_LIFT * roller.z);

        let band = beam * (0.3 + 0.03 * min(age, head.lifetime)) * head.width;
        let churn = scrolling_fbm_2d(vec2<f32>(along * 0.35, side * 0.9), time);
        let core = exp(-(side / band) * (side / band)) * (0.55 + churn);
        foam = foam + clamp(core * glow * edge * WAKE_FOAM_GAIN, 0.0, 1.0);

        let along_churn = scrolling_fbm_2d(vec2<f32>(along * 0.35 + 0.5, side * 0.9), time);
        let side_churn = scrolling_fbm_2d(vec2<f32>(along * 0.35, side * 0.9 + 0.5), time);
        let chaos = (0.35 + churn) * glow * edge * WAKE_CHURN_SLOPE;
        slope = slope + track * (along_churn - churn) * 0.35 * chaos
            + wake_perp(track) * (side_churn - churn) * 0.9 * chaos;
    }
    return vec4<f32>(height, slope.x, slope.y, min(foam, 1.0));
}

fn wake_effects(p: vec2<f32>, time: f32) -> vec4<f32> {
    var total = vec4<f32>(0.0);
    for (var head: u32 = 0u; head < WAKE_HEADS; head = head + 1u) {
        total = total + wake_head_effects(wakes.heads[head], p, time);
    }
    return total;
}
