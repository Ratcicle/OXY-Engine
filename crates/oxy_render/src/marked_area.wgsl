// The faces of the piece with an area marked on its texture, drawn with the `vs_main` of
// shader.wgsl: what its own fs_main shows, and darker past the area. Only an editor view asks for
// it, so the game's shader knows nothing of areas.
struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) lit: f32,
};
struct Area {
    first: vec2<u32>, // the top-left pixel
    last: vec2<u32>, // the bottom-right one, in the area too
};
@group(1) @binding(0) var surface_texture: texture_2d<f32>;
@group(1) @binding(1) var surface_sampler: sampler;
@group(2) @binding(0) var<uniform> area: Area;

@fragment fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    // As in shader.wgsl, line by line: a test compares them.
    let sample_color = textureSample(surface_texture, surface_sampler, input.uv) * input.color;
    if sample_color.a < 0.01 { discard; }
    let normal = normalize(input.normal);
    let diffuse = max(dot(normal, normalize(vec3<f32>(0.45, 0.8, 0.55))), 0.0);
    let light = mix(1.0, 0.35 + 0.65 * diffuse, input.lit);
    // The pixel of the image here, as `PaintImage::uv_pixel` finds it. A smooth texture mixes the
    // colours of its neighbours and not this, so the border is as sharp with either filter.
    let size = textureDimensions(surface_texture);
    let place = clamp(input.uv, vec2<f32>(0.0), vec2<f32>(1.0)) * vec2<f32>(size);
    let pixel = min(vec2<u32>(place), size - vec2<u32>(1u));
    let inside = all(pixel >= area.first) && all(pixel <= area.last);
    let shade = select(0.65, 1.0, inside);
    return vec4<f32>(sample_color.rgb * light * shade, sample_color.a);
}
