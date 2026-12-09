//! The glow on the edge a hover sidebar lies along. Nothing shows until the pointer comes
//! near; then a faint glow runs the whole edge, tapering toward its ends, and swells near
//! the pointer like a water surface drawn toward a particle. Both grow as the pointer
//! closes in. The swell follows the pointer on springs, so it lags and settles with a
//! little wobble; it narrows and reaches further in as the pointer comes closer; and moving
//! along the edge, it stretches out behind the pointer and tightens ahead of it. Once the
//! sidebar floats in, the glow dissipates slowly under it. Under the swell, the panes bend
//! toward the edge too, through the renderer's backdrop warp (see `vendor/gpui-wgpu`).
use crate::{settings::SidebarEdge, ui::theme::Theme};
use gpui::{
    AnyElement, BorderStyle, Corners, Edges, canvas, div, linear_color_stop, linear_gradient,
    prelude::*, px, quad,
};
use std::time::Instant;

/// How brightly the edge glows away from the pointer, with the pointer at the reveal
/// distance, before tapering.
const AMBIENT: f32 = 0.16;
/// The share of the edge at each end over which the ambient glow tapers off.
const TAPER: f32 = 0.22;
/// How wide the swell is, either side, when the pointer is just noticed and when it's at
/// the edge: surface tension draws it to a point as the pointer closes in.
const WIDE: f32 = 240.;
const NARROW: f32 = 70.;
/// How fast along the edge the pointer must move to stretch the swell fully.
const STRETCH_SPEED: f32 = 1200.;
/// The deepest the glow reaches into the window, at the swell's peak, and the least.
const DEEPEST: f32 = 80.;
const SHALLOWEST: f32 = 8.;
/// The glow is drawn as slices this long along the edge.
const SLICE: f32 = 4.;
/// How strong the glow is at its brightest.
const OPACITY: f32 = 0.6;

/// The swell's position follows the pointer a little loosely, so it overshoots and
/// wobbles; its strength follows more firmly.
const CENTER_STIFFNESS: f32 = 140.;
const CENTER_DAMPING: f32 = 0.55;
const STRENGTH_STIFFNESS: f32 = 90.;
const STRENGTH_DAMPING: f32 = 0.85;
/// How long the glow takes to mostly dissipate once the sidebar floats in, and to come
/// back once it's gone: about a time constant's worth of fading.
const DISSIPATE: f32 = 0.45;
const RETURN: f32 = 0.2;
/// Springs advance in steps no longer than this, however long a frame takes.
const STEP: f32 = 1. / 240.;
/// A frame longer than this, such as after the window was idle, counts as this long.
const LONGEST_FRAME: f32 = 1. / 20.;

/// A value pulled toward a target with a spring and slowed by damping.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Spring {
    value: f32,
    velocity: f32,
}

impl Spring {
    /// Advance by `dt` seconds toward `target`. `damping` is the damping ratio: below 1
    /// it overshoots and wobbles before settling.
    fn step(&mut self, target: f32, stiffness: f32, damping: f32, dt: f32) {
        let friction = 2. * damping * stiffness.sqrt();
        let force = stiffness * (target - self.value) - friction * self.velocity;
        self.velocity += force * dt;
        self.value += self.velocity * dt;
    }

    fn settled(&self, target: f32, near: f32, still: f32) -> bool {
        (self.value - target).abs() < near && self.velocity.abs() < still
    }
}

/// The glow's motion: where its swell is and how strong, chasing where the pointer is.
#[derive(Debug, Default)]
pub struct EdgeGlow {
    center: Spring,
    strength: Spring,
    target_center: f32,
    target_strength: f32,
    /// How far the whole glow has faded away, from 0 to 1, and where it's headed.
    faded: f32,
    target_faded: f32,
    last: Option<Instant>,
}

impl EdgeGlow {
    /// Follow the pointer, `along` the edge, with the swell `strength` its nearness earns.
    pub fn aim(&mut self, along: f32, strength: f32) {
        // A swell rising from nothing starts at the pointer rather than sliding over.
        if self.strength.value < 0.02 && self.target_strength <= 0. {
            self.center = Spring {
                value: along,
                velocity: 0.,
            };
        }
        self.target_center = along;
        self.target_strength = strength;
    }

    /// How strong the swell is right now, from 0 to 1.
    pub fn swell(&self) -> f32 {
        self.strength.value
    }

    /// The sidebar floated in over the glow: it all fades slowly away, the swell sinking
    /// as it goes.
    pub fn dissipate(&mut self) {
        self.target_faded = 1.;
        self.target_strength = 0.;
    }

    /// The sidebar went away: the faint glow comes back, without a swell, and a new swell
    /// rises from wherever the pointer next comes near.
    pub fn restore(&mut self) {
        self.target_faded = 0.;
        self.target_strength = 0.;
    }

    /// Nothing of the glow is showing, or about to.
    pub fn gone(&self) -> bool {
        self.faded >= 0.999 && self.target_faded >= 1.
    }

    /// How much of the glow shows, from 0 to 1.
    fn presence(&self) -> f32 {
        1. - self.faded.clamp(0., 1.)
    }

    /// Advance to `now`; with `instant`, jump straight to the targets. Returns whether
    /// it's still moving, so another frame should be drawn.
    pub fn advance(&mut self, now: Instant, instant: bool) -> bool {
        let last = self.last.replace(now);
        if instant {
            self.center = Spring {
                value: self.target_center,
                velocity: 0.,
            };
            self.strength = Spring {
                value: self.target_strength,
                velocity: 0.,
            };
            self.faded = self.target_faded;
            return false;
        }
        let mut left = last.map_or(0., |last| {
            now.duration_since(last).as_secs_f32().min(LONGEST_FRAME)
        });
        while left > 0. {
            let dt = left.min(STEP);
            self.center
                .step(self.target_center, CENTER_STIFFNESS, CENTER_DAMPING, dt);
            self.strength.step(
                self.target_strength,
                STRENGTH_STIFFNESS,
                STRENGTH_DAMPING,
                dt,
            );
            // Fading eases toward its target, slowly away and quicker back.
            let time = if self.target_faded > self.faded {
                DISSIPATE
            } else {
                RETURN
            };
            self.faded += (self.target_faded - self.faded) * (1. - (-dt / time).exp());
            left -= dt;
        }
        if (self.faded - self.target_faded).abs() < 0.003 {
            self.faded = self.target_faded;
        }
        let settled = self.center.settled(self.target_center, 0.3, 2.)
            && self.strength.settled(self.target_strength, 0.002, 0.01)
            && self.faded == self.target_faded;
        if settled {
            self.last = None;
        }
        !settled
    }

    /// The swell's width either side of its center, before any stretch.
    fn width(&self) -> f32 {
        WIDE + (NARROW - WIDE) * self.strength.value.clamp(0., 1.)
    }

    /// The glow `at` a point along an edge `length` long: how bright, from 0 to 1, and how
    /// far into the window it reaches, as a share of the deepest.
    fn profile(&self, at: f32, length: f32) -> (f32, f32) {
        let strength = self.strength.value.clamp(0., 1.);
        let offset = at - self.center.value;
        let velocity = self.center.velocity;
        let stretch = (velocity.abs() / STRETCH_SPEED).min(1.);
        let behind = offset * velocity < 0.;
        let width = self.width()
            * if behind {
                1. + 1.5 * stretch
            } else {
                1. - 0.35 * stretch
            };
        let swell = strength * (-(offset / width).powi(2)).exp();
        let ends = TAPER * length;
        let taper = smoothstep(at / ends) * smoothstep((length - at) / ends);
        // The faint glow along the edge comes on with the swell, as the pointer nears.
        let ambient = AMBIENT * taper * strength;
        let level = (ambient + swell * (1. - ambient)) * self.presence();
        let depth = (0.15 * taper + 0.85 * swell).min(1.);
        (level, depth)
    }

    /// The glow along `edge`, `length` long, drawn as slices that each fade into the
    /// window; GPUI draws only linear gradients. With `bend`, the panes under it bend too.
    pub fn render(&self, edge: SidebarEdge, length: f32, bend: bool, theme: &Theme) -> AnyElement {
        let angle = match edge {
            SidebarEdge::Left => 90.,
            SidebarEdge::Right => 270.,
            SidebarEdge::Top => 180.,
            SidebarEdge::Bottom => 0.,
        };
        let count = (length / SLICE).ceil() as usize;
        let slices = (0..count).filter_map(|index| {
            let start = index as f32 * SLICE;
            let (level, depth) = self.profile(start + SLICE / 2., length);
            if level < 0.01 {
                return None;
            }
            let color = theme.primary.opacity(OPACITY * level);
            let depth = px(SHALLOWEST + (DEEPEST - SHALLOWEST) * depth);
            let (start, slice) = (px(start), px(SLICE));
            Some(
                div()
                    .absolute()
                    .map(|d| match edge {
                        SidebarEdge::Left => d.left_0().top(start).h(slice).w(depth),
                        SidebarEdge::Right => d.right_0().top(start).h(slice).w(depth),
                        SidebarEdge::Top => d.top_0().left(start).w(slice).h(depth),
                        SidebarEdge::Bottom => d.bottom_0().left(start).w(slice).h(depth),
                    })
                    .bg(linear_gradient(
                        angle,
                        linear_color_stop(color, 0.),
                        linear_color_stop(color.opacity(0.), 1.),
                    )),
            )
        });
        div()
            .absolute()
            .inset_0()
            .children(bend.then(|| self.render_warp(edge)).flatten())
            .children(slices)
            .into_any_element()
    }

    /// The strip under the swell, which the renderer redraws bent toward the edge. It's
    /// asked for with a marked quad, painted before the glow so the glow lies over it.
    fn render_warp(&self, edge: SidebarEdge) -> Option<AnyElement> {
        let strength = self.strength.value.clamp(0., 1.) * self.presence();
        if strength < 0.01 {
            return None;
        }
        let code = match edge {
            SidebarEdge::Left => 0,
            SidebarEdge::Right => 1,
            SidebarEdge::Top => 2,
            SidebarEdge::Bottom => 3,
        };
        let (center, width) = (self.center.value, self.width());
        let depth = px(DEEPEST);
        Some(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    window.paint_quad(quad(
                        bounds,
                        Corners {
                            top_left: px(center),
                            top_right: px(width),
                            bottom_right: px(0.),
                            bottom_left: px(0.),
                        },
                        gpui::black(),
                        Edges::default(),
                        gpui_wgpu::backdrop_warp_marker(code, strength),
                        BorderStyle::Solid,
                    ));
                },
            )
            .absolute()
            .map(|d| match edge {
                SidebarEdge::Left => d.left_0().top_0().bottom_0().w(depth),
                SidebarEdge::Right => d.right_0().top_0().bottom_0().w(depth),
                SidebarEdge::Top => d.top_0().left_0().right_0().h(depth),
                SidebarEdge::Bottom => d.bottom_0().left_0().right_0().h(depth),
            })
            .into_any_element(),
        )
    }
}

/// 0 below 0, 1 above 1, and an S-curve between.
fn smoothstep(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Advance `glow` frame by frame at 60 Hz for `seconds`.
    fn run(glow: &mut EdgeGlow, start: Instant, seconds: f32) -> Instant {
        let frames = (seconds * 60.) as u32;
        let mut now = start;
        for _ in 0..frames {
            now += Duration::from_secs_f32(1. / 60.);
            glow.advance(now, false);
        }
        now
    }

    #[test]
    fn the_swell_follows_with_inertia_and_settles() {
        let mut glow = EdgeGlow::default();
        let start = Instant::now();
        glow.aim(400., 1.);
        glow.advance(start, false);
        assert_eq!(glow.center.value, 400., "a new swell starts at the pointer");
        glow.aim(600., 1.);
        let now = run(&mut glow, start, 0.05);
        let center = glow.center.value;
        assert!(center > 400. && center < 600., "it lags behind: {center}");
        let mut furthest: f32 = 0.;
        let mut now = now;
        for _ in 0..120 {
            now += Duration::from_secs_f32(1. / 60.);
            glow.advance(now, false);
            furthest = furthest.max(glow.center.value);
        }
        assert!(
            furthest > 600.,
            "it overshoots a little, like water: {furthest}"
        );
        assert!(furthest < 680., "but not much: {furthest}");
        let now = run(&mut glow, now, 2.);
        assert!(
            !glow.advance(now + Duration::from_secs_f32(1. / 60.), false),
            "and settles"
        );
        assert!((glow.center.value - 600.).abs() < 1., "at the pointer");
    }

    #[test]
    fn it_dissipates_slowly_under_the_sidebar_and_comes_back_empty() {
        let mut glow = EdgeGlow::default();
        let start = Instant::now();
        glow.aim(400., 1.);
        glow.advance(start, true);
        let full = glow.profile(400., 800.).0;
        assert!(full > 0.9);
        glow.dissipate();
        glow.advance(start, false);
        let now = run(&mut glow, start, 0.1);
        let early = glow.profile(400., 800.).0;
        assert!(early > 0.5 * full, "slowly, not at once: {early}");
        let now = run(&mut glow, now, 3.);
        assert!(glow.gone());
        assert_eq!(glow.profile(400., 800.).0, 0.);
        glow.restore();
        run(&mut glow, now, 2.);
        assert!(!glow.gone());
        assert!(glow.swell() < 0.01, "no swell left behind");
        assert!(
            glow.profile(400., 800.).0 < 0.01,
            "nothing, the pointer being away"
        );
    }

    #[test]
    fn instant_motion_jumps_to_the_pointer() {
        let mut glow = EdgeGlow::default();
        glow.aim(100., 0.5);
        glow.aim(500., 0.8);
        assert!(!glow.advance(Instant::now(), true));
        assert_eq!(glow.center.value, 500.);
        assert_eq!(glow.strength.value, 0.8);
    }

    #[test]
    fn a_faint_glow_runs_the_edge_as_the_pointer_nears_and_tapers_at_its_ends() {
        let mut glow = EdgeGlow::default();
        assert_eq!(
            glow.profile(400., 800.).0,
            0.,
            "nothing until the pointer comes near"
        );
        // The pointer near the far end, so the middle shows only the faint glow.
        glow.aim(790., 0.5);
        glow.advance(Instant::now(), true);
        let (ends, _) = glow.profile(0., 800.);
        let (middle, _) = glow.profile(300., 800.);
        let (near_end, _) = glow.profile(60., 800.);
        assert!(ends < 1e-6, "{ends}");
        assert!((middle - AMBIENT * 0.5).abs() < 1e-4, "{middle}");
        assert!(near_end > 0. && near_end < middle);
        glow.aim(790., 1.);
        glow.advance(Instant::now(), true);
        assert!(glow.profile(300., 800.).0 > middle, "and grows as it nears");
    }

    #[test]
    fn the_swell_narrows_as_the_pointer_closes_in() {
        let mut glow = EdgeGlow::default();
        glow.aim(400., 0.3);
        glow.advance(Instant::now(), true);
        let far = glow.profile(500., 800.).0 / glow.profile(400., 800.).0;
        glow.aim(400., 1.);
        glow.advance(Instant::now(), true);
        let near = glow.profile(500., 800.).0 / glow.profile(400., 800.).0;
        assert!(near < far, "closer, it gathers to a point: {near} < {far}");
        assert!(glow.profile(400., 800.).1 > 0.9, "and reaches deep in");
    }

    #[test]
    fn moving_stretches_the_swell_out_behind() {
        let mut glow = EdgeGlow::default();
        glow.aim(400., 1.);
        glow.advance(Instant::now(), true);
        glow.center.velocity = STRETCH_SPEED;
        let behind = glow.profile(340., 800.).0;
        let ahead = glow.profile(460., 800.).0;
        assert!(behind > ahead, "{behind} trails behind, {ahead} ahead");
    }
}
