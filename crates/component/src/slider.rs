use std::sync::Arc;

use crate::{ActiveTheme, AxisExt, StyledExt, ThemeStyled as _};
pub use gpui_base::slider::{SliderEvent, SliderScale, SliderState, SliderValue};
use gpui_base::{
    LogicalStyledExt as _, Slider as BaseSlider, SliderIndicator, SliderThumb, SliderTrack, spring,
};

use gpui::{
    App, Axis, Background, Corners, ElementId, Entity, EntityId, Hsla, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Pixels, RenderOnce, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _, px, relative,
};

/// Width of the translucent ring that grows outside a hovered thumb.
const THUMB_RING_WIDTH: Pixels = px(3.);
/// Opacity of the fully grown thumb ring.
const THUMB_RING_OPACITY: f32 = 0.5;

/// Bisim: a slider as Bisim's web app draws one (shadcn/ui's `Slider` on
/// Tailwind CSS, Radix underneath), where the app floats GPUI Kit in its own
/// glass (`styled::web_look`), in CSS pixels: an 18px box (`py-1.5`) round a
/// 6px track in the web's `overlay-5` with the filled part in the slider's
/// colour, a 16px thumb on the page's colour inside a 2px ring of the
/// slider's colour with Tailwind's `shadow-sm`, kept inside the track as
/// Radix keeps it, a 4px ring round it at 20% of the theme's ring under the
/// pointer and 40% while it has the keyboard, and all of it at half opacity
/// while disabled. GPUI Kit's own track is the slider's colour at 20%, its
/// thumb ring 1px at half that colour, centred on the value.
const WEB_BOX: Pixels = px(18.);
const WEB_TRACK: Pixels = px(6.);
const WEB_THUMB: Pixels = px(16.);
const WEB_THUMB_RING: Pixels = px(2.);
const WEB_HOVER_RING: Pixels = px(4.);
const WEB_HOVER_RING_OPACITY: f32 = 0.2;
const WEB_FOCUS_RING_OPACITY: f32 = 0.4;
const WEB_DISABLED_OPACITY: f32 = 0.5;
/// Bisim: the web's `overlay-5`, white at 16% on a dark theme and black on a
/// light one.
const WEB_TRACK_ALPHA: f32 = 0.16;

/// Bisim: the web's track colour in a dark or a light theme, as faint as the
/// slider's own colour is (an app that hides a slider's colour to draw its
/// own bar under it hides the track too).
fn web_track(dark: bool, bar_alpha: f32) -> Hsla {
    let ink = if dark { gpui::white() } else { gpui::black() };
    ink.opacity(WEB_TRACK_ALPHA * bar_alpha)
}

/// Bisim: how far the web's thumb stands from the track's minimum end at
/// `fraction` of the way, its start edge: Radix keeps the whole thumb inside
/// the track (`getThumbInBoundsOffset`), so its centre runs from half a thumb
/// in at the minimum to half a thumb short of the maximum. GPUI Kit centres
/// it on the value, half outside the track at either end. As a share of the
/// track plus a length in pixels, since the track's own length is not known
/// here.
fn web_thumb_offset(fraction: f32) -> (f32, Pixels) {
    (fraction, -WEB_THUMB * fraction)
}

/// Bisim: where the web thumb at `fraction` meets the track, from the
/// track's minimum end, as `web_thumb_offset` gives a place: its start edge
/// and its end edge.
fn web_thumb_edges(fraction: f32) -> ((f32, Pixels), (f32, Pixels)) {
    let (share, back) = web_thumb_offset(fraction);
    ((share, back), (share, back + WEB_THUMB))
}

/// Bisim: Tailwind's `shadow-sm` (`0 1px 3px 0` and `0 1px 2px -1px`, black
/// at 10%), as faint as the thumb is. GPUI blurs by the radius where CSS
/// blurs by twice it.
fn web_thumb_shadow(alpha: f32) -> Vec<gpui::BoxShadow> {
    let ink = gpui::black().opacity(0.1 * alpha);
    vec![
        gpui::BoxShadow {
            color: ink,
            offset: gpui::point(px(0.), px(1.)),
            blur_radius: px(1.5),
            spread_radius: px(0.),
            inset: false,
        },
        gpui::BoxShadow {
            color: ink,
            offset: gpui::point(px(0.), px(1.)),
            blur_radius: px(1.),
            spread_radius: px(-1.),
            inset: false,
        },
    ]
}
/// The animated hover ring of one thumb.
struct ThumbRing {
    interaction: Entity<ThumbInteraction>,
    width: Pixels,
    color: Hsla,
}

/// Pointer state of one thumb, written by its own listeners and read on the
/// next frame to size the ring.
#[derive(Default)]
struct ThumbInteraction {
    hovered: bool,
    pressed: bool,
}

impl ThumbInteraction {
    /// The ring shows while the pointer is over the thumb, and stays while the
    /// thumb is dragged: dragging moves the thumb under the pointer, so hover
    /// alone drops out for a frame on every move and the ring would flicker.
    fn is_active(&self) -> bool {
        self.hovered || self.pressed
    }
}

impl ThumbRing {
    /// Samples the ring for the `start` or end thumb of the slider `id`. The ring
    /// also shows while the thumb is `focused`: the one the keys move.
    fn new(
        id: EntityId,
        start: bool,
        focused: bool,
        color: Hsla,
        web_look: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let channel = if start { "start" } else { "end" };
        let interaction = window.use_keyed_state(
            ElementId::NamedChild(Arc::new(("slider-thumb-ring", id).into()), channel.into()),
            cx,
            |_, _| ThumbInteraction::default(),
        );
        let progress = spring(
            (("slider-thumb-ring", id), channel),
            if focused || interaction.read(cx).is_active() {
                1.
            } else {
                0.
            },
            cx.theme().motion_tokens().spring_control,
            window,
            cx,
        );

        // Bisim: the web's ring under an app's glass.
        let (width, opacity) = if web_look {
            let opacity = if focused {
                WEB_FOCUS_RING_OPACITY
            } else {
                WEB_HOVER_RING_OPACITY
            };
            (WEB_HOVER_RING, opacity)
        } else {
            (THUMB_RING_WIDTH, THUMB_RING_OPACITY)
        };
        Self {
            interaction,
            width: width * progress,
            color: color.alpha(opacity * progress),
        }
    }

    /// Returns a listener that records whether the thumb is being pressed.
    fn press_listener<E>(&self, pressed: bool) -> impl Fn(&E, &mut Window, &mut App) + use<E> {
        let interaction = self.interaction.clone();
        move |_, _, cx| {
            interaction.update(cx, |interaction, cx| {
                if interaction.pressed != pressed {
                    interaction.pressed = pressed;
                    cx.notify();
                }
            });
        }
    }
}

/// A Slider element.
#[derive(IntoElement)]
pub struct Slider {
    state: Entity<SliderState>,
    axis: Axis,
    style: StyleRefinement,
    disabled: bool,
    accessibility_label: Option<SharedString>,
    reverse: bool,
    tab_stop: bool,
    tab_index: isize,
}

impl Slider {
    /// Create a new [`Slider`] element bind to the [`SliderState`].
    pub fn new(state: &Entity<SliderState>) -> Self {
        Self {
            axis: Axis::Horizontal,
            state: state.clone(),
            style: StyleRefinement::default(),
            disabled: false,
            accessibility_label: None,
            reverse: false,
            tab_stop: true,
            tab_index: 0,
        }
    }

    /// As a horizontal slider.
    pub fn horizontal(mut self) -> Self {
        self.axis = Axis::Horizontal;
        self
    }

    /// As a vertical slider.
    pub fn vertical(mut self) -> Self {
        self.axis = Axis::Vertical;
        self
    }

    /// Set the disabled state of the slider, default: false
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Sets the label exposed to accessibility clients.
    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }

    /// Set the tab stop for the slider, default is true.
    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_stop = tab_stop;
        self
    }

    /// Set the tab index for the slider, default is 0.
    pub fn tab_index(mut self, tab_index: isize) -> Self {
        self.tab_index = tab_index;
        self
    }

    /// Reverse the filled (highlighted) side of the track, default: false.
    ///
    /// By default the track is filled from the min end to the thumb. With
    /// `reverse`, the fill goes from the thumb to the max end instead — useful
    /// when the slider represents a remaining amount (e.g. time left).
    ///
    /// This only changes the visual fill; values, events and interactions are
    /// unaffected. It applies to single-value sliders and is ignored for
    /// range sliders.
    pub fn reverse(mut self) -> Self {
        self.reverse = true;
        self
    }
}

impl Styled for Slider {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let axis = self.axis;
        let state = self.state.read(cx);
        let is_range = state.value().is_range();
        let percentage = state.percentage();
        let (bar_start, bar_end) = if self.reverse && !is_range {
            // Fill from the thumb to the max end (remaining side).
            (relative(percentage.end), relative(0.))
        } else {
            (relative(percentage.start), relative(1. - percentage.end))
        };
        let rem_size = window.rem_size();

        let bar_color = self
            .style
            .background
            .clone()
            .and_then(|bg| bg.color())
            .unwrap_or(cx.theme().tokens.slider_bar.into());
        let thumb_bg: Background = self
            .style
            .text
            .color
            .map(Into::into)
            .unwrap_or_else(|| cx.theme().tokens.slider_thumb.into());
        let corner_radii = self.style.corner_radii.clone();
        // The track is a pill by default, and square when the theme squares its
        // corners. A caller's own corner radii still win.
        let default_radius = cx.theme().radius_full();
        let radius = Corners {
            top_left: corner_radii
                .top_left
                .map(|v| v.to_pixels(rem_size))
                .unwrap_or(default_radius),
            top_right: corner_radii
                .top_right
                .map(|v| v.to_pixels(rem_size))
                .unwrap_or(default_radius),
            bottom_left: corner_radii
                .bottom_left
                .map(|v| v.to_pixels(rem_size))
                .unwrap_or(default_radius),
            bottom_right: corner_radii
                .bottom_right
                .map(|v| v.to_pixels(rem_size))
                .unwrap_or(default_radius),
        };

        let ring_color = cx.theme().ring;
        // Bisim: the web's slider under an app's glass.
        let web = crate::styled::web_look(cx);
        let dark = cx.theme().mode.is_dark();
        let bar_alpha = bar_color.as_solid().map_or(1., |color| color.a);
        let entity_id = self.state.entity_id();
        let focus_handle = window
            .use_keyed_state(("slider-focus", entity_id), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let is_focused = focus_handle.is_focused(window);
        // Bisim: the web rings a focused thumb only after the keys
        // (`focus-visible`): Radix focuses it from the pointer too, with
        // `focusVisible` off, so after a press or a drag no ring stays.
        let ring_focused = is_focused && (!web || window.last_input_was_keyboard());
        let start_ring =
            is_range.then(|| ThumbRing::new(entity_id, true, false, ring_color, web, window, cx));
        // The keys move the end thumb, so it carries the focus ring.
        let end_ring = ThumbRing::new(entity_id, false, ring_focused, ring_color, web, window, cx);

        // Bisim: a disabled slider of the web's is faded as one picture, its
        // thumb hiding what lies under it. GPUI fades each thing drawn on its
        // own (as does any fade the app puts round the slider), so the fill
        // and the track showed through a half thumb. A single value's fill
        // and track are drawn up to the thumb's edges instead, nothing under
        // it.
        let web_cut = web && self.disabled && !is_range && !self.reverse;
        let ((_, fill_back), (track_share, track_on)) = web_thumb_edges(percentage.end);
        let pill = cx.theme().radius_full();

        // Bisim: the web thumb's ring, in the slider's colour.
        let bar_line = bar_color.as_solid().unwrap_or(cx.theme().slider_bar);
        let ring_past = if web { WEB_THUMB_RING } else { px(0.) };
        let thumb = |fraction: f32, start: bool, ring: ThumbRing| {
            // Bisim: inside the track, as the web's, under an app's glass.
            let (position, back) = if web {
                let (share, back) = web_thumb_offset(fraction);
                (relative(share), back)
            } else {
                (relative(fraction), -px(8.))
            };
            SliderThumb::new(&self.state)
                .axis(axis)
                .start(start)
                .disabled(self.disabled)
                // Bisim: the web draws a disabled thumb, dimmed with the rest.
                .when(!self.disabled || web, |this| {
                    this.absolute()
                        .when(axis.is_horizontal(), |this| {
                            this.top(px(-5.)).inset_s(position, cx).ms(back, cx)
                        })
                        .when(axis.is_vertical(), |this| {
                            this.bottom(position).left(px(-5.)).mb(back)
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .rounded_full_style(cx)
                        .map(|this| {
                            if web {
                                // One disc with its ring as a border, not a
                                // disc in a disc: dimmed, GPUI fades each
                                // thing drawn on its own, and the inner disc
                                // took the ring's colour from under it.
                                let thumb_alpha = thumb_bg.as_solid().map_or(1., |color| color.a);
                                this.bg(thumb_bg)
                                    .size(WEB_THUMB)
                                    .border(WEB_THUMB_RING)
                                    .border_color(bar_line)
                                    .shadow(web_thumb_shadow(thumb_alpha))
                            } else {
                                this.bg(bar_color.opacity(0.5)).size_4().p(px(1.))
                            }
                        })
                        .on_hover({
                            let interaction = ring.interaction.clone();
                            move |entered, _, cx| {
                                let entered = *entered;
                                interaction.update(cx, |interaction, cx| {
                                    if interaction.hovered != entered {
                                        interaction.hovered = entered;
                                        cx.notify();
                                    }
                                });
                            }
                        })
                        // The base thumb stops propagation on mouse down to own
                        // the drag, so the press is read in the capture phase.
                        .capture_any_mouse_down(ring.press_listener(true))
                        .capture_any_mouse_up(ring.press_listener(false))
                        .on_mouse_up_out(MouseButton::Left, ring.press_listener(false))
                        // The ring grows outward from the thumb's edge: inset by
                        // its own width so its inner edge sits flush against it.
                        // Bisim: and by the web thumb's border, which an
                        // absolute child is placed inside.
                        .child(
                            div()
                                .debug_selector(move || {
                                    if start { "slider-start-ring" } else { "slider-end-ring" }.into()
                                })
                                .flex_none()
                                .absolute()
                                .top(-ring.width - ring_past)
                                .left(-ring.width - ring_past)
                                .right(-ring.width - ring_past)
                                .bottom(-ring.width - ring_past)
                                .rounded_full_style(cx)
                                .border(ring.width)
                                .border_color(ring.color),
                        )
                        .when(!web, |this| {
                            this.child(
                                div()
                                    .flex_shrink_0()
                                    .size_full()
                                    .rounded_full_style(cx)
                                    .bg(thumb_bg),
                            )
                        })
                })
        };

        BaseSlider::new(&self.state)
            .axis(axis)
            .disabled(self.disabled)
            // Keep the current focus in the dispatch tree when the slider is
            // disabled while focused, so Tab can still leave in either direction.
            .when(!self.disabled || is_focused, |this| {
                this.track_focus(
                    &focus_handle
                        .tab_index(self.tab_index)
                        .tab_stop(self.tab_stop && !self.disabled),
                )
            })
            .when_some(self.accessibility_label, |this, label| {
                this.accessibility_label(label)
            })
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .when(axis.is_vertical(), |this| this.h(px(120.)))
            .when(axis.is_horizontal(), |this| this.w_full())
            .refine_style(&self.style)
            .bg(cx.theme().transparent)
            .text_color(cx.theme().foreground)
            .when(web && self.disabled, |this| {
                this.opacity(WEB_DISABLED_OPACITY)
            })
            .child(
                SliderTrack::new(&self.state)
                    .axis(axis)
                    .disabled(self.disabled)
                    .flex()
                    // Bisim: the web's box under an app's glass.
                    .when(axis.is_horizontal(), |this| {
                        this.items_center()
                            .map(|this| if web { this.h(WEB_BOX) } else { this.h_6() })
                            .w_full()
                    })
                    .when(axis.is_vertical(), |this| {
                        this.justify_center()
                            .map(|this| if web { this.w(WEB_BOX) } else { this.w_6() })
                            .h_full()
                    })
                    .flex_shrink_0()
                    .child(
                        SliderIndicator::new(&self.state)
                            .relative()
                            // Bisim: the web's track under an app's glass.
                            .map(|this| {
                                if web {
                                    this.when(axis.is_horizontal(), |this| {
                                        this.w_full().h(WEB_TRACK)
                                    })
                                    .when(axis.is_vertical(), |this| this.h_full().w(WEB_TRACK))
                                    // Bisim: drawn after the thumb when cut.
                                    .when(!web_cut, |this| this.bg(web_track(dark, bar_alpha)))
                                } else {
                                    this.when(axis.is_horizontal(), |this| this.w_full().h_1p5())
                                        .when(axis.is_vertical(), |this| this.h_full().w_1p5())
                                        .bg(bar_color.opacity(0.2))
                                        .active(|this| this.bg(bar_color.opacity(0.4)))
                                }
                            })
                            .corner_radii(radius)
                            .child(
                                div()
                                    .absolute()
                                    .debug_selector(|| "slider-fill".into())
                                    .when(axis.is_horizontal(), |this| {
                                        // The fill runs from the start edge: the right in RTL.
                                        this.h_full().inset_s(bar_start, cx).inset_e(bar_end, cx)
                                    })
                                    .when(axis.is_vertical(), |this| {
                                        this.w_full().bottom(bar_start).top(bar_end)
                                    })
                                    .bg(bar_color)
                                    .map(|this| {
                                        if !web_cut {
                                            return this.rounded_full_style(cx);
                                        }
                                        // Bisim: up to the thumb's start edge.
                                        if axis.is_horizontal() {
                                            this.me(-fill_back, cx).rounded_s(pill, cx)
                                        } else {
                                            this.mt(-fill_back).rounded_b(pill)
                                        }
                                    }),
                            )
                            // Bisim: the track from the thumb's end edge on.
                            .when(web_cut, |this| {
                                this.child(
                                    div()
                                        .absolute()
                                        .debug_selector(|| "slider-track-after".into())
                                        .when(axis.is_horizontal(), |this| {
                                            this.h_full()
                                                .inset_s(relative(track_share), cx)
                                                .ms(track_on, cx)
                                                .inset_e(px(0.), cx)
                                                .rounded_e(pill, cx)
                                        })
                                        .when(axis.is_vertical(), |this| {
                                            this.w_full()
                                                .bottom(relative(track_share))
                                                .mb(track_on)
                                                .top_0()
                                                .rounded_t(pill)
                                        })
                                        .bg(web_track(dark, bar_alpha)),
                                )
                            })
                            .when_some(start_ring, |this, ring| {
                                this.child(thumb(percentage.start, true, ring))
                            })
                            .child(thumb(percentage.end, false, end_ring)),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext as _, Context, Modifiers, Render, TestAppContext, point};

    use super::*;

    struct Harness {
        state: Entity<SliderState>,
        disabled: bool,
    }

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(100.))
                .h(px(24.))
                .child(Slider::new(&self.state).disabled(self.disabled))
        }
    }

    fn harness(
        cx: &mut TestAppContext,
        disabled: bool,
    ) -> (&mut gpui::VisualTestContext, Entity<SliderState>) {
        cx.update(crate::theme::init);
        let state = cx.new(|_| SliderState::new());
        let result = state.clone();
        let (_, cx) = cx.add_window_view(move |_, _| Harness { state, disabled });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        (cx, result)
    }

    #[gpui::test]
    fn pointer_updates_the_migrated_state(cx: &mut TestAppContext) {
        let (cx, state) = harness(cx, false);
        cx.simulate_click(point(px(50.), px(12.)), Modifiers::default());
        cx.update(|_, cx| assert!((state.read(cx).value().end() - 50.).abs() < 1.));
    }

    /// Moves focus as Tab does, then presses `keys`.
    fn tab_then_press(cx: &mut gpui::VisualTestContext, keys: &str) {
        cx.update(|window, cx| {
            window.focus_next(cx);
            window.draw(cx).clear(cx);
        });
        cx.simulate_keystrokes(keys);
    }

    #[gpui::test]
    fn tab_reaches_the_slider_and_keys_step_it(cx: &mut TestAppContext) {
        let (cx, state) = harness(cx, false);
        tab_then_press(cx, "right right");
        cx.update(|_, cx| assert_eq!(state.read(cx).value(), SliderValue::Single(2.)));
        cx.simulate_keystrokes("end");
        cx.update(|_, cx| assert_eq!(state.read(cx).value(), SliderValue::Single(100.)));
    }

    #[gpui::test]
    fn tab_skips_a_disabled_slider(cx: &mut TestAppContext) {
        let (cx, state) = harness(cx, true);
        tab_then_press(cx, "right end");
        cx.update(|_, cx| assert_eq!(state.read(cx).value(), SliderValue::Single(0.)));
    }

    #[gpui::test]
    fn disabled_slider_is_inert(cx: &mut TestAppContext) {
        let (cx, state) = harness(cx, true);
        cx.simulate_click(point(px(50.), px(12.)), Modifiers::default());
        cx.update(|_, cx| assert_eq!(state.read(cx).value(), SliderValue::Single(0.)));
    }

    /// Bisim: the thumb's bounds in a 100px slider at `value`, with or
    /// without an app's glass.
    fn thumb_at(cx: &mut TestAppContext, value: f32) -> gpui::Bounds<Pixels> {
        let state = cx.new(|_| SliderState::new().default_value(value));
        let (_, cx) = cx.add_window_view(move |_, _| Harness {
            state,
            disabled: false,
        });
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let id = ElementId::from(("slider-thumb", 0u32));
            gpui_base::test_support::find_all(window, &[], &id)
                .first()
                .unwrap_or_else(|| panic!("{}", gpui_base::test_support::registered_paths(window)))
                .bounds()
        })
    }

    /// Bisim: under an app's glass the thumb is the web's: 16px, and kept
    /// inside the track as Radix keeps it, its start edge on the track's at
    /// the minimum and its end edge on the track's at the maximum. GPUI
    /// Kit's own is centred on the value.
    #[gpui::test]
    fn the_thumb_stays_inside_the_track_under_an_apps_glass(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        for (value, kit_left) in [(0., -8.), (50., 42.), (100., 92.)] {
            let thumb = thumb_at(cx, value);
            assert_eq!(thumb.origin.x, px(kit_left), "GPUI Kit's own at {value}");
        }
        cx.update(|cx| {
            cx.set_global(crate::SurfaceGlass {
                glass: gpui::Glass::default(),
                tint: gpui::transparent_black(),
            })
        });
        for (value, left) in [(0., 0.), (50., 42.), (100., 84.)] {
            let thumb = thumb_at(cx, value);
            assert_eq!(thumb.origin.x, px(left), "the web's at {value}");
            assert_eq!(thumb.size, gpui::size(px(16.), px(16.)));
        }
    }

    /// Bisim: the web's track is `overlay-5`, white or black at 16% by the
    /// theme, and as faint as the slider's own colour, so a slider whose
    /// colour an app hides shows no track either.
    #[test]
    fn the_webs_track_is_overlay_5_as_faint_as_the_sliders_colour() {
        assert_eq!(web_track(true, 1.), gpui::white().opacity(0.16));
        assert_eq!(web_track(false, 1.), gpui::black().opacity(0.16));
        assert_eq!(web_track(true, 0.).a, 0.);
        assert_eq!(web_thumb_offset(0.), (0., px(0.)));
        assert_eq!(web_thumb_offset(1.), (1., px(-16.)));
    }

    /// Bisim: under an app's glass the end thumb's ring is the web's: none
    /// after a press on the track once the pointer is off the thumb (Radix
    /// focuses the thumb from the pointer without `focus-visible`), and the
    /// focus ring, 4px at 40%, once the keys move it. GPUI Kit's own rings
    /// a focused thumb however it was focused.
    #[gpui::test]
    fn the_focus_ring_comes_from_the_keys_not_a_press_under_an_apps_glass(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            crate::theme::init(cx);
            cx.set_reduce_motion(true);
        });
        let ring = |cx: &mut gpui::VisualTestContext| {
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
            });
            cx.debug_bounds("slider-end-ring").expect("the end ring")
        };
        for web in [false, true] {
            if web {
                cx.update(|cx| {
                    cx.set_global(crate::SurfaceGlass {
                        glass: gpui::Glass::default(),
                        tint: gpui::transparent_black(),
                    })
                });
            }
            let state = cx.new(|_| SliderState::new().default_value(20.));
            let (_, cx) = cx.add_window_view(move |_, _| Harness {
                state,
                disabled: false,
            });
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let resting = ring(cx);
            // A press on the track away from the thumb moves it there and
            // focuses the slider; the pointer stays off the thumb.
            cx.simulate_click(point(px(80.), px(12.)), Modifiers::default());
            cx.simulate_mouse_move(point(px(10.), px(40.)), None, Modifiers::default());
            let after_press = ring(cx);
            if web {
                assert_eq!(after_press.size, resting.size, "no ring after a press");
            } else {
                assert!(after_press.size.width > resting.size.width, "GPUI Kit's own rings it");
            }
            // A key moves it: the focus ring.
            cx.simulate_keystrokes("right");
            let after_key = ring(cx);
            assert!(
                after_key.size.width > resting.size.width,
                "the keys ring it: {after_key:?} against {resting:?}"
            );
            if web {
                assert_eq!(after_key.size.width - resting.size.width, px(8.), "4px a side");
            }
        }
    }

    /// Bisim: a disabled slider under an app's glass draws nothing under its
    /// thumb, the fill up to the thumb's start edge and the track from its
    /// end edge on: the web fades the slider as one picture, GPUI each
    /// thing on its own, and the fill and the track showed through the half
    /// thumb. An enabled one draws its fill to the value, under the thumb.
    #[gpui::test]
    fn a_disabled_slider_draws_nothing_under_its_thumb_under_an_apps_glass(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            crate::theme::init(cx);
            cx.set_global(crate::SurfaceGlass {
                glass: gpui::Glass::default(),
                tint: gpui::transparent_black(),
            });
        });
        let near = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() < 0.01;
        for disabled in [true, false] {
            let state = cx.new(|_| SliderState::new().default_value(60.));
            let (_, cx) = cx.add_window_view(move |_, _| Harness { state, disabled });
            let thumb = cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                let id = ElementId::from(("slider-thumb", 0u32));
                gpui_base::test_support::find_all(window, &[], &id)
                    .first()
                    .expect("the thumb")
                    .bounds()
            });
            let fill = cx.debug_bounds("slider-fill").expect("the fill");
            let after = cx.debug_bounds("slider-track-after");
            assert!(near(fill.left(), px(0.)), "{fill:?}");
            if disabled {
                assert!(near(fill.right(), thumb.left()), "{fill:?} {thumb:?}");
                let after = after.expect("the track after the thumb");
                assert!(near(after.left(), thumb.right()), "{after:?} {thumb:?}");
                assert!(near(after.right(), px(100.)), "{after:?}");
            } else {
                assert!(near(fill.right(), px(60.)), "{fill:?}");
                assert!(thumb.left() < fill.right());
                assert_eq!(after, None);
            }
        }
    }
}
