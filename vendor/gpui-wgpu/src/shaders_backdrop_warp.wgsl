// Backdrop warp: redraws a strip along a window edge from a copy of what was drawn there,
// with each pixel sampled from further into the window near the swell's center, so the
// content bulges toward the edge like water drawn toward a particle.

struct Warp {
    // The strip, in device pixels: x, y, width, height.
    rect: vec4<f32>,
    // The size of the copied frame, in device pixels.
    frame: vec2<f32>,
    // The swell's center along the strip, from its start, and its width, in device pixels.
    center: f32,
    width: f32,
    // How strong the swell is, from 0 to 1.
    strength: f32,
    // The edge: 0 left, 1 right, 2 top, 3 bottom.
    edge: u32,
    _pad: vec2<u32>,
}

@group(0) @binding(0) var<uniform> warp: Warp;
@group(0) @binding(1) var backdrop: texture_2d<f32>;
@group(0) @binding(2) var backdrop_sampler: sampler;

@vertex
fn vs_warp(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
    let pixel = warp.rect.xy + corner * warp.rect.zw;
    let clip = pixel / warp.frame * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    return vec4<f32>(clip, 0.0, 1.0);
}

@fragment
fn fs_warp(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let p = position.xy;
    let start = warp.rect.xy;
    let end = warp.rect.xy + warp.rect.zw;
    // Along the edge, how far in from it, and the directions of both.
    var along = 0.0;
    var inward = 0.0;
    var into = vec2<f32>(0.0, 0.0);
    var across = vec2<f32>(0.0, 0.0);
    var depth = warp.rect.z;
    switch warp.edge {
        case 0u: {
            along = p.y - start.y; inward = p.x - start.x;
            into = vec2<f32>(1.0, 0.0); across = vec2<f32>(0.0, 1.0);
        }
        case 1u: {
            along = p.y - start.y; inward = end.x - p.x;
            into = vec2<f32>(-1.0, 0.0); across = vec2<f32>(0.0, 1.0);
        }
        case 2u: {
            along = p.x - start.x; inward = p.y - start.y; depth = warp.rect.w;
            into = vec2<f32>(0.0, 1.0); across = vec2<f32>(1.0, 0.0);
        }
        default: {
            along = p.x - start.x; inward = end.y - p.y; depth = warp.rect.w;
            into = vec2<f32>(0.0, -1.0); across = vec2<f32>(1.0, 0.0);
        }
    }
    let offset = along - warp.center;
    // The swell's tail is cut off, so pixels well away from it are copied back exactly.
    let curve = exp(-pow(offset / max(warp.width, 1.0), 2.0));
    let swell = warp.strength * max(curve - 0.01, 0.0) / 0.99;
    // Strongest at the edge, gone at the strip's inner side, so the seam doesn't show.
    let t = clamp(inward / max(depth, 1.0), 0.0, 1.0);
    let fade = (1.0 - t) * (1.0 - t);
    // Sampling from further in pulls content out toward the edge; sampling a little toward
    // the center gathers it there, as a surface drawn up to a point.
    let pull = 0.45 * depth * swell * fade;
    let gather = -offset * 0.18 * swell * fade;
    let source = clamp(p + into * pull + across * gather, start + vec2<f32>(0.5), end - vec2<f32>(0.5));
    return textureSampleLevel(backdrop, backdrop_sampler, source / warp.frame, 0.0);
}
