pub(crate) const NOISE3D: &str = include_str!("shaders/voxel/noise3d.wesl");
pub(crate) const DENSITY: &str = include_str!("shaders/voxel/density.wesl");
pub(crate) const MC_TYPES: &str = include_str!("shaders/voxel/mc_types.wesl");
pub(crate) const MC_TABLES: &str = include_str!("shaders/voxel/mc_tables.wesl");
pub(crate) const BUILD_DENSITIES: &str = include_str!("shaders/voxel/build_densities.wesl");
pub(crate) const MC_CELLS: &str = include_str!("shaders/voxel/mc_cells.wesl");
pub(crate) const MC_PREP_INDIRECT: &str =
    include_str!("shaders/voxel/mc_prep_indirect.wesl");
pub(crate) const MC_VERTICES: &str = include_str!("shaders/voxel/mc_vertices.wesl");
pub(crate) const MC_INDICES: &str = include_str!("shaders/voxel/mc_indices.wesl");
pub(crate) const AO: &str = include_str!("shaders/voxel/ao.wesl");
pub(crate) const VOXEL_RENDER: &str = include_str!("shaders/voxel/voxel_render.wesl");
pub(crate) const TRIPLANAR: &str = include_str!("shaders/math/triplanar.wesl");
pub(crate) const ROCK_DETAIL: &str = include_str!("shaders/shading/rock_detail.wesl");
pub(crate) const CLIMATE_LUT: &str = include_str!("shaders/shading/climate_lut.wesl");

pub(crate) struct Octave {
    pub volume: usize,
    pub position: String,
    pub amplitude: f32,
    pub frequency: f32,
    pub channel: usize,
}

pub(crate) fn constant(source: &str, name: &str) -> f32 {
    source
        .lines()
        .find(|line| line.contains(name))
        .unwrap_or_else(|| panic!("{name} is missing from the shader"))
        .split('=')
        .nth(1)
        .expect("an assignment")
        .trim()
        .trim_end_matches(';')
        .parse()
        .expect("a numeric constant")
}

pub(crate) fn struct_fields<'a>(source: &'a str, name: &str) -> Vec<&'a str> {
    let declared = source
        .find(&format!("struct {name}"))
        .unwrap_or_else(|| panic!("{name} is missing from the shader"));
    let tail = &source[declared..];
    let body = &tail[..tail.find('}').expect("a closing brace")];
    body.lines()
        .skip(1)
        .filter_map(|line| line.split(':').next())
        .map(str::trim)
        .collect()
}

pub(crate) fn table_body<'a>(source: &'a str, name: &str) -> &'a str {
    let declared = source
        .find(&format!("const {name}"))
        .unwrap_or_else(|| panic!("{name} is missing from the shader"));
    let body = &source[declared..];
    &body[..body.find(");").expect("a closed table")]
}

pub(crate) fn vec_rows(source: &str, name: &str, arity: usize) -> Vec<Vec<i32>> {
    let mut rows = Vec::new();
    for line in table_body(source, name).lines().skip(1) {
        let line = line.trim();
        let (Some(open), Some(close)) = (line.find('('), line.rfind(')')) else {
            continue;
        };
        let values: Vec<i32> = line[open + 1..close]
            .split(',')
            .map(str::trim)
            .filter(|token| !token.is_empty())
            .map(|token| token.parse().expect("a table entry"))
            .collect();
        if values.is_empty() {
            continue;
        }
        assert_eq!(values.len(), arity, "{name} holds rows of {arity}");
        rows.push(values);
    }
    assert!(!rows.is_empty(), "{name} parsed no rows");
    rows
}

pub(crate) fn u32_list(source: &str, name: &str) -> Vec<u32> {
    let body = table_body(source, name);
    let tail = &body[body.find('(').expect("an opened table") + 1..];
    tail.split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(|token| token.trim_end_matches('u').parse().expect("an unsigned entry"))
        .collect()
}

pub(crate) fn bindings(source: &str) -> Vec<u32> {
    source
        .lines()
        .filter_map(|line| line.find("@binding(").map(|at| &line[at + "@binding(".len()..]))
        .map(|rest| {
            rest.split(')')
                .next()
                .expect("a binding number")
                .parse()
                .expect("a binding number")
        })
        .collect()
}

pub(crate) fn function_body(source: &str, name: &str) -> String {
    let start = source
        .lines()
        .position(|line| line.contains(&format!("fn {name}")))
        .unwrap_or_else(|| panic!("{name} is missing from the shader"));
    let mut body = Vec::new();
    for line in source.lines().skip(start) {
        if line.trim() == "}" {
            break;
        }
        body.push(line.to_string());
    }
    body.join("\n")
}

pub(crate) fn matrix(source: &str, name: &str) -> [[f32; 3]; 3] {
    let head = source
        .find(name)
        .unwrap_or_else(|| panic!("{name} is missing from the shader"));
    let open = source[head..]
        .find("mat3x3<f32>(")
        .expect("a matrix constructor")
        + head
        + "mat3x3<f32>(".len();
    let close = open + source[open..].find(')').expect("a closed matrix");
    let entries: Vec<f32> = source[open..close]
        .split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(|token| token.parse().expect("a matrix entry"))
        .collect();
    assert_eq!(entries.len(), 9, "{name} must hold nine scalars");
    [
        [entries[0], entries[1], entries[2]],
        [entries[3], entries[4], entries[5]],
        [entries[6], entries[7], entries[8]],
    ]
}

pub(crate) fn octaves(source: &str, function: &str) -> Vec<Octave> {
    let start = source
        .lines()
        .position(|line| line.contains(&format!("fn {function}")))
        .unwrap_or_else(|| panic!("{function} is missing from the shader"));
    let mut octaves = Vec::new();
    for line in source.lines().skip(start) {
        if line.trim() == "}" {
            break;
        }
        let Some((lead, call)) = line.split_once("fbm_octave(") else {
            continue;
        };
        let (args, _) = call.split_once(')').expect("a closed call");
        let mut parts = args.split(',').map(str::trim);
        octaves.push(Octave {
            volume: parts.next().expect("a volume")[1..].parse().unwrap(),
            position: parts.next().expect("a position").to_string(),
            amplitude: lead
                .split_whitespace()
                .rfind(|token| *token != "*")
                .expect("an amplitude")
                .trim_end_matches('*')
                .parse()
                .unwrap(),
            frequency: parts.next().expect("a frequency").parse().unwrap(),
            channel: parts.next().expect("a channel").parse().unwrap(),
        });
    }
    octaves
}
