struct DynamicParamBuffer {
    slots: array<vec4<f32>, 16>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(118)
var<uniform> dynamic_params: DynamicParamBuffer;
