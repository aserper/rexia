# GPUI wgpu backdrop warp patch

Source: the `gpui-pre-wgpu` 0.3.12 crates.io package. Its Apache license is
preserved in `LICENSE-APACHE`.

`src/backdrop_warp.rs` and `src/shaders_backdrop_warp.wgsl` add a backdrop warp:
a quad whose border color is `backdrop_warp_marker(edge, strength)` asks the
renderer to copy the strip already drawn under it and draw it back bent by a
swell toward that edge. rexia's hover sidebar uses it under its edge glow. GPUI
has no primitive for this, and adding one would mean patching `gpui-pre` too, so
the request rides on an ordinary quad; `backdrop_warp.rs` documents the
encoding. The quad itself is never drawn.

`src/wgpu_renderer.rs` changes:

- The window surface is configured with `COPY_SRC` when the driver supports it.
  Without it, warps are left out and the quad still isn't drawn.
- `render_frame` and `record_frame` take the target texture, and a quads batch
  breaks the main pass at a warp quad, as path batches already do.
- `WgpuResources` owns the warp's pipeline, so device recovery rebuilds it.

Keep the remaining upstream code unchanged. The crate's own tests need Zed's
repository and don't run here; `tests/live_sidebar_edges.rs` checks the warp by
comparing the panes' pixels under the glow with and without it.
