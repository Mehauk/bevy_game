use bevy::{prelude::*, render::render_resource::ShaderType};

pub const MAX_PARAM_SLOTS: usize = 16;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType, Reflect)]
pub struct DynamicParamBuffer {
    pub slots: [Vec4; MAX_PARAM_SLOTS],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamType {
    F32,
    Vec2,
    Vec3,
    Vec4,
    Color,
}

impl ParamType {
    pub fn lanes(self) -> usize {
        match self {
            ParamType::F32 => 1,
            ParamType::Vec2 => 2,
            ParamType::Vec3 | ParamType::Vec4 | ParamType::Color => 4,
        }
    }

    pub fn accessor_lanes(self) -> usize {
        match self {
            ParamType::Vec3 => 3,
            other => other.lanes(),
        }
    }

    pub fn aligned(self) -> bool {
        !matches!(self, ParamType::F32 | ParamType::Vec2)
    }

    pub fn wesl_type(self) -> &'static str {
        match self {
            ParamType::F32 => "f32",
            ParamType::Vec2 => "vec2<f32>",
            ParamType::Vec3 => "vec3<f32>",
            ParamType::Vec4 | ParamType::Color => "vec4<f32>",
        }
    }

    pub fn parse(self, text: &str) -> Option<ParamValue> {
        let parts: Vec<f32> = text
            .split([' ', ','])
            .filter(|part| !part.is_empty())
            .filter_map(|part| part.parse::<f32>().ok())
            .collect();
        match self {
            ParamType::F32 if parts.len() == 1 => Some(ParamValue::F32(parts[0])),
            ParamType::Vec2 if parts.len() == 2 => {
                Some(ParamValue::Vec2(Vec2::new(parts[0], parts[1])))
            }
            ParamType::Vec3 if parts.len() == 3 => {
                Some(ParamValue::Vec3(Vec3::new(parts[0], parts[1], parts[2])))
            }
            ParamType::Vec4 if parts.len() == 4 => Some(ParamValue::Vec4(Vec4::new(
                parts[0], parts[1], parts[2], parts[3],
            ))),
            ParamType::Color if parts.len() == 3 => Some(ParamValue::Color(LinearRgba::rgb(
                parts[0], parts[1], parts[2],
            ))),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamValue {
    F32(f32),
    Vec2(Vec2),
    Vec3(Vec3),
    Vec4(Vec4),
    Color(LinearRgba),
}

impl ParamValue {
    pub fn kind(&self) -> ParamType {
        match self {
            ParamValue::F32(_) => ParamType::F32,
            ParamValue::Vec2(_) => ParamType::Vec2,
            ParamValue::Vec3(_) => ParamType::Vec3,
            ParamValue::Vec4(_) => ParamType::Vec4,
            ParamValue::Color(_) => ParamType::Color,
        }
    }

    pub fn text(&self) -> String {
        match self {
            ParamValue::F32(value) => format!("{value}"),
            ParamValue::Vec2(value) => format!("{} {}", value.x, value.y),
            ParamValue::Vec3(value) => format!("{} {} {}", value.x, value.y, value.z),
            ParamValue::Vec4(value) => format!("{} {} {} {}", value.x, value.y, value.z, value.w),
            ParamValue::Color(color) => format!("{} {} {}", color.red, color.green, color.blue),
        }
    }

    pub fn lanes(&self) -> Vec4 {
        match self {
            ParamValue::F32(value) => Vec4::new(*value, 0.0, 0.0, 0.0),
            ParamValue::Vec2(value) => Vec4::new(value.x, value.y, 0.0, 0.0),
            ParamValue::Vec3(value) => Vec4::new(value.x, value.y, value.z, 0.0),
            ParamValue::Vec4(value) => *value,
            ParamValue::Color(color) => Vec4::new(color.red, color.green, color.blue, color.alpha),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParamError {
    OutOfSlots,
    Duplicate(String),
}

#[derive(Clone, Debug)]
struct ParamSlot {
    name: String,
    value: ParamValue,
    slot: usize,
    lane: usize,
}

#[derive(Clone, Debug, Default)]
pub struct DynamicParamSchema {
    entries: Vec<ParamSlot>,
    next_slot: usize,
    next_lane: usize,
}

fn swizzle(lane: usize, lanes: usize) -> &'static str {
    match (lane, lanes) {
        (0, 1) => ".x",
        (1, 1) => ".y",
        (2, 1) => ".z",
        (3, 1) => ".w",
        (0, 2) => ".xy",
        (2, 2) => ".zw",
        (0, 3) => ".xyz",
        (0, 4) => "",
        _ => ".x",
    }
}

impl DynamicParamSchema {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|entry| entry.name.as_str())
    }

    pub fn declare(&mut self, name: &str, value: ParamValue) -> Result<(), ParamError> {
        if self.entries.iter().any(|entry| entry.name == name) {
            return Err(ParamError::Duplicate(name.to_string()));
        }
        let kind = value.kind();
        let lanes = kind.lanes();
        let stride = if kind == ParamType::Vec2 { 2 } else { 1 };
        let needs_slot =
            kind.aligned() || self.next_lane % stride != 0 || self.next_lane + lanes > 4;
        if needs_slot && self.next_lane > 0 {
            self.next_slot += 1;
            self.next_lane = 0;
        }
        if self.next_slot >= MAX_PARAM_SLOTS {
            return Err(ParamError::OutOfSlots);
        }
        let lane = self.next_lane;
        self.entries.push(ParamSlot {
            name: name.to_string(),
            value,
            slot: self.next_slot,
            lane,
        });
        self.next_lane = lane + lanes;
        if self.next_lane >= 4 {
            self.next_slot += 1;
            self.next_lane = 0;
        }
        Ok(())
    }

    pub fn set(&mut self, name: &str, value: ParamValue) -> bool {
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.name == name) else {
            return false;
        };
        if entry.value.kind() != value.kind() {
            return false;
        }
        entry.value = value;
        true
    }

    pub fn set_f32(&mut self, name: &str, value: f32) -> bool {
        self.set(name, ParamValue::F32(value))
    }

    pub fn set_vec2(&mut self, name: &str, value: Vec2) -> bool {
        self.set(name, ParamValue::Vec2(value))
    }

    pub fn set_vec3(&mut self, name: &str, value: Vec3) -> bool {
        self.set(name, ParamValue::Vec3(value))
    }

    pub fn set_vec4(&mut self, name: &str, value: Vec4) -> bool {
        self.set(name, ParamValue::Vec4(value))
    }

    pub fn set_color(&mut self, name: &str, value: LinearRgba) -> bool {
        self.set(name, ParamValue::Color(value))
    }

    pub fn value(&self, name: &str) -> Option<ParamValue> {
        self.entries
            .iter()
            .find(|entry| entry.name == name)
            .map(|entry| entry.value)
    }

    pub fn kind_of(&self, name: &str) -> Option<ParamType> {
        self.entries
            .iter()
            .find(|entry| entry.name == name)
            .map(|entry| entry.value.kind())
    }

    pub fn set_from_text(&mut self, name: &str, text: &str) -> bool {
        let Some(kind) = self.kind_of(name) else {
            return false;
        };
        match kind.parse(text) {
            Some(value) => self.set(name, value),
            None => false,
        }
    }

    pub fn write_to_buffer(&self, buffer: &mut DynamicParamBuffer) {
        for entry in &self.entries {
            let lanes = entry.value.lanes();
            let target = &mut buffer.slots[entry.slot];
            for lane in 0..entry.value.kind().lanes() {
                let value = lanes[lane];
                match entry.lane + lane {
                    0 => target.x = value,
                    1 => target.y = value,
                    2 => target.z = value,
                    _ => target.w = value,
                }
            }
        }
    }

    pub fn buffer(&self) -> DynamicParamBuffer {
        let mut buffer = DynamicParamBuffer::default();
        self.write_to_buffer(&mut buffer);
        buffer
    }

    pub fn accessors(&self) -> String {
        let mut out = String::new();
        for entry in &self.entries {
            let kind = entry.value.kind();
            out.push_str(&format!(
                "fn param_{}() -> {} {{ return dynamic_params.slots[{}]{}; }}\n",
                entry.name,
                kind.wesl_type(),
                entry.slot,
                swizzle(entry.lane, kind.accessor_lanes())
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalars_pack_into_consecutive_lanes_of_one_slot() {
        let mut schema = DynamicParamSchema::new();
        schema.declare("a", ParamValue::F32(1.0)).unwrap();
        schema.declare("b", ParamValue::F32(2.0)).unwrap();
        let buffer = schema.buffer();
        assert_eq!(buffer.slots[0], Vec4::new(1.0, 2.0, 0.0, 0.0));
        assert_eq!(buffer.slots[1], Vec4::ZERO);
    }

    #[test]
    fn a_vec2_starts_on_an_even_lane_and_never_crosses_a_slot() {
        let mut schema = DynamicParamSchema::new();
        schema.declare("a", ParamValue::F32(1.0)).unwrap();
        schema
            .declare("drift", ParamValue::Vec2(Vec2::new(2.0, 3.0)))
            .unwrap();
        schema
            .declare("flow", ParamValue::Vec2(Vec2::new(4.0, 5.0)))
            .unwrap();
        let buffer = schema.buffer();
        assert_eq!(buffer.slots[0], Vec4::new(1.0, 0.0, 0.0, 0.0));
        assert_eq!(buffer.slots[1], Vec4::new(2.0, 3.0, 4.0, 5.0));
        let accessors = schema.accessors();
        assert!(
            accessors
                .contains("fn param_drift() -> vec2<f32> { return dynamic_params.slots[1].xy; }")
        );
        assert!(
            accessors
                .contains("fn param_flow() -> vec2<f32> { return dynamic_params.slots[1].zw; }")
        );
    }

    #[test]
    fn aligned_kinds_take_a_whole_slot_and_scalars_fill_the_rest() {
        let mut schema = DynamicParamSchema::new();
        schema.declare("a", ParamValue::F32(1.0)).unwrap();
        schema
            .declare("tint", ParamValue::Color(LinearRgba::rgb(0.2, 0.4, 0.6)))
            .unwrap();
        schema.declare("c", ParamValue::F32(9.0)).unwrap();
        let buffer = schema.buffer();
        assert_eq!(buffer.slots[0], Vec4::new(1.0, 0.0, 0.0, 0.0));
        assert_eq!(buffer.slots[1], Vec4::new(0.2, 0.4, 0.6, 1.0));
        assert_eq!(buffer.slots[2].x, 9.0);
        assert!(
            schema
                .accessors()
                .contains("fn param_tint() -> vec4<f32> { return dynamic_params.slots[1]; }")
        );
    }

    #[test]
    fn declaring_past_the_buffer_or_twice_is_refused() {
        let mut schema = DynamicParamSchema::new();
        for index in 0..MAX_PARAM_SLOTS {
            let name = format!("v{index}");
            schema.declare(&name, ParamValue::Vec4(Vec4::ONE)).unwrap();
        }
        assert_eq!(schema.len(), MAX_PARAM_SLOTS);
        assert_eq!(
            schema.declare("overflow", ParamValue::F32(1.0)),
            Err(ParamError::OutOfSlots)
        );
        assert_eq!(
            schema.declare("v0", ParamValue::F32(1.0)),
            Err(ParamError::Duplicate("v0".to_string()))
        );
    }

    #[test]
    fn values_only_change_for_their_declared_kind() {
        let mut schema = DynamicParamSchema::new();
        schema.declare("strength", ParamValue::F32(0.25)).unwrap();
        let mut buffer = DynamicParamBuffer::default();
        schema.write_to_buffer(&mut buffer);
        assert_eq!(buffer.slots[0].x, 0.25);
        assert!(schema.set_f32("strength", 0.75));
        assert!(!schema.set_f32("missing", 1.0));
        assert!(!schema.set("strength", ParamValue::Vec2(Vec2::ONE)));
        schema.write_to_buffer(&mut buffer);
        assert_eq!(buffer.slots[0].x, 0.75);
    }

    #[test]
    fn text_parses_back_into_the_declared_type() {
        let mut schema = DynamicParamSchema::new();
        schema
            .declare("tint", ParamValue::Color(LinearRgba::rgb(0.2, 0.4, 0.6)))
            .unwrap();
        schema.declare("strength", ParamValue::F32(0.1)).unwrap();
        assert!(schema.set_from_text("tint", "0.8 0.9 1.0"));
        assert_eq!(
            schema.value("tint"),
            Some(ParamValue::Color(LinearRgba::rgb(0.8, 0.9, 1.0)))
        );
        assert!(!schema.set_from_text("tint", "0.1 0.2"));
        assert!(!schema.set_from_text("missing", "1.0"));
        assert_eq!(schema.kind_of("strength"), Some(ParamType::F32));
        assert_eq!(ParamValue::F32(0.5).text(), "0.5");
    }
}
