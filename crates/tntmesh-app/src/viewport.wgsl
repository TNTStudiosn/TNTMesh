struct Draw {
    mvp: mat4x4<f32>,
    model: mat4x4<f32>,
    tint: vec4<f32>,
}

@group(0) @binding(0) var<uniform> draw: Draw;

struct Varyings {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
}

@vertex
fn vertex(@location(0) position: vec3<f32>) -> Varyings {
    var output: Varyings;
    output.clip = draw.mvp * vec4(position, 1.0);
    output.world = (draw.model * vec4(position, 1.0)).xyz;
    return output;
}

@fragment
fn fragment(input: Varyings) -> @location(0) vec4<f32> {
    let normal = normalize(cross(dpdy(input.world), dpdx(input.world)));
    let key = normalize(vec3(0.28, -0.55, 0.78));
    let fill = normalize(vec3(-0.75, 0.25, 0.22));
    let light = 0.45 + 0.47 * max(dot(normal, key), 0.0) + 0.15 * max(dot(normal, fill), 0.0);
    return vec4(draw.tint.rgb * light, 1.0);
}
