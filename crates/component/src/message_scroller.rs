use std::{ops::Range, time::Duration};

use gpui::{
    AnyElement, App, Context, ElementId, Entity, FollowMode, Hsla, InteractiveElement as _,
    IntoElement, ListAlignment, ListOffset, ListState, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    linear_color_stop, linear_gradient, list, prelude::FluentBuilder as _, px, rems,
};
use gpui_base::motion::{Transition, transition};

use crate::scroll::{Scrollbar, ScrollbarPlacement};
use crate::{ActiveTheme as _, Disableable as _, IconName, StyledExt as _, button::Button};
use crate::{button::ButtonVariants as _, scroll::ScrollableElement as _};

const LIST_OVERDRAW: gpui::Pixels = px(400.);
const JUMP_BUTTON_TRANSITION: Duration = Duration::from_millis(200);
const BOTTOM_FADE_TRANSITION: Duration = Duration::from_millis(200);

// Bisim: whether the list glides this scroller's wheel. The app asked for
// the fork's smooth wheel, Bisim Glide (`gpui::WheelScrolling::Smooth`,
// Bisim's GPUI fork), where `ScrollBounce` does not bounce, as on Windows:
// the list's own wheel listener, the fork's, then takes a notch and glides
// it. Where the bounce bounces, it keeps the wheel and nothing glides.
fn list_glides(cx: &App) -> bool {
    matches!(
        cx.try_global::<gpui::WheelScrolling>(),
        Some(gpui::WheelScrolling::Smooth)
    ) && !gpui_base::ScrollBounce::enabled_by_default()
}

// Bisim: the frames after a scroll of a gliding list in which its layout can
// resume following the tail: the next one for a glide's step, taken before
// its frame's layout, and the one after for a scroll dispatched between
// frames (a touchpad's), whose next frame starts before that layout.
const LAYOUT_RECHECK_FRAMES: usize = 2;

/// The entity-owned scrolling state for a [`MessageScroller`].
///
/// The state owns only GPUI's virtual-list bookkeeping. Message data remains
/// with the caller and is read by the row renderer passed to
/// [`MessageScroller::new`].
pub struct MessageScrollerState {
    list_state: ListState,
    // Bisim: the rows from the start within which a scroll of a gliding
    // list notifies the state (`set_notify_near_start`).
    notify_near_start: Option<usize>,
    // Bisim: `is_scrolled_up` as the scroller last showed it, or as a scroll
    // last notified it (`scroll_notifies`).
    shown_scrolled_up: std::cell::Cell<bool>,
}

impl MessageScrollerState {
    /// Create a state for `item_count` rows and enable tail following.
    ///
    /// The constructor receives the entity context so the list's scroll
    /// handler can safely defer its entity update until GPUI has released the
    /// list's internal borrow.
    pub fn new(item_count: usize, cx: &mut Context<Self>) -> Self {
        let list_state = ListState::new(item_count, ListAlignment::Top, LIST_OVERDRAW);
        list_state.set_follow_mode(FollowMode::Tail);

        let weak_state = cx.weak_entity();
        // Bisim: the handler takes the window, to look again after layout.
        list_state.set_scroll_handler(move |_, window, cx| {
            let weak_state = weak_state.clone();
            // Bisim: a gliding list's scroll that reaches its end leaves it
            // scrolled up until the list lays out again and resumes
            // following, after this scroll is told: look again then.
            if list_glides(cx) {
                Self::recheck_after_layout(weak_state.clone(), LAYOUT_RECHECK_FRAMES, window);
            }

            cx.defer(move |cx| {
                // Bisim: a glide scrolls the list on every frame, and a
                // notified state renders the view that reads it again, its
                // rows included. While the list glides, a scroll notifies
                // only what that view shows of it.
                if list_glides(cx)
                    && let Some(state) = weak_state.upgrade()
                    && !state.read(cx).scroll_notifies()
                {
                    return;
                }
                let _ = weak_state.update(cx, |_, cx| cx.notify());
            });
        });

        Self {
            list_state,
            notify_near_start: None,
            shown_scrolled_up: std::cell::Cell::new(false),
        }
    }

    // Bisim: the band a gliding list still notifies the state in.
    /// Set how near the start a scroll still notifies the state while the
    /// list glides.
    ///
    /// Under the fork's smooth wheel, Bisim Glide
    /// (`gpui::WheelScrolling::Smooth` in an app on Bisim's GPUI fork, where
    /// `ScrollBounce` does not bounce), a notch scrolls the list on every
    /// frame of its glide, so a scroll notifies the state only when
    /// [`Self::is_scrolled_up`] changes, or while the index of the row at the
    /// top of the viewport ([`Self::logical_scroll_top`]) is at most `rows`.
    /// `None`, the default, notifies on the change alone: an app that loads
    /// older rows when it observes the state near the start passes the
    /// distance it loads at. Otherwise every scroll notifies the state.
    pub fn set_notify_near_start(&mut self, rows: Option<usize>) {
        self.notify_near_start = rows;
    }

    // Bisim: whether a scroll of a gliding list is to notify the state: what
    // the scroller shows of `is_scrolled_up` changed, or the top row is
    // within the band. It only reads the state, so the state is not updated.
    fn scroll_notifies(&self) -> bool {
        let scrolled_up = self.is_scrolled_up();
        self.shown_scrolled_up.replace(scrolled_up) != scrolled_up
            || self
                .notify_near_start
                .is_some_and(|rows| self.list_state.logical_scroll_top().item_ix <= rows)
    }

    // Bisim: a scroll of a gliding list only stops following the tail; the
    // list resumes it when it next lays out, back within a pixel of its end,
    // and no scroll tells the state then. Look at the start of each of the
    // next `frames` frames, after the layout before it, and notify the state
    // once `is_scrolled_up` differs from what the scroller shows, or a jump
    // pill would stay up at the live end.
    fn recheck_after_layout(state: gpui::WeakEntity<Self>, frames: usize, window: &Window) {
        window.on_next_frame(move |window, cx| {
            let Some(entity) = state.upgrade() else {
                return;
            };
            let this = entity.read(cx);
            let scrolled_up = this.is_scrolled_up();
            if this.shown_scrolled_up.replace(scrolled_up) != scrolled_up {
                entity.update(cx, |_, cx| cx.notify());
            } else if frames > 1 {
                Self::recheck_after_layout(state, frames - 1, window);
            }
        });
    }

    /// Return the current number of rows known by the virtual list.
    pub fn item_count(&self) -> usize {
        self.list_state.item_count()
    }

    /// Return whether the user has scrolled away from the latest content.
    pub fn is_scrolled_up(&self) -> bool {
        self.list_state.max_offset_for_scrollbar().y > px(0.)
            && !self.list_state.is_following_tail()
            && !self.list_state.is_scrolled_to_end().unwrap_or(false)
    }

    /// Return whether the list is actively following its tail.
    pub fn is_following_tail(&self) -> bool {
        self.list_state.is_following_tail()
    }

    /// Return the row at the top of the viewport and how far into it the list
    /// is scrolled.
    ///
    /// Wheel, trackpad, and scrollbar scrolls, [`Self::scroll_to_item`] and
    /// [`Self::scroll_to_offset`] update it at once. [`Self::scroll_to_end`]
    /// and tail following settle it when the list next lays out; right after
    /// `scroll_to_end`, `item_ix` is [`Self::item_count`] until then.
    pub fn logical_scroll_top(&self) -> ListOffset {
        self.list_state.logical_scroll_top()
    }

    /// Reset the list to `item_count` rows.
    pub fn reset(&mut self, item_count: usize, cx: &mut Context<Self>) {
        self.list_state.reset(item_count);
        self.list_state.set_follow_mode(FollowMode::Tail);
        cx.notify();
    }

    /// Replace `old_range` with `count` new rows.
    ///
    /// Returns `false` when the range is outside the current list and leaves
    /// the state unchanged.
    pub fn splice(
        &mut self,
        old_range: Range<usize>,
        count: usize,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.valid_range(&old_range) {
            return false;
        }

        let neighbor = old_range.start.checked_sub(1);
        let touches_start = old_range.start == 0;
        self.list_state.splice(old_range, count);

        // The default row wrapper pads every row except the last, so a row
        // whose "last" status may have flipped carries a stale measured
        // height. Remeasure the new last row and the survivor next to the
        // splice.
        if let Some(last) = self.list_state.item_count().checked_sub(1) {
            self.list_state.remeasure_items(last..last + 1);
            if let Some(neighbor) = neighbor.filter(|neighbor| *neighbor != last) {
                self.list_state.remeasure_items(neighbor..neighbor + 1);
            }
        }

        // A surviving former first row may have lost its list inset, or a
        // surviving row may have become the first after a removal.
        if touches_start {
            for index in [0, count] {
                if index < self.list_state.item_count() {
                    self.list_state.remeasure_items(index..index + 1);
                }
            }
        }

        cx.notify();
        true
    }

    /// Append `count` rows to the end of the list.
    pub fn append(&mut self, count: usize, cx: &mut Context<Self>) -> bool {
        let item_count = self.list_state.item_count();
        self.splice(item_count..item_count, count, cx)
    }

    /// Prepend `count` rows while preserving the current scroll anchor.
    pub fn prepend(&mut self, count: usize, cx: &mut Context<Self>) -> bool {
        self.splice(0..0, count, cx)
    }

    /// Mark all rows for remeasurement while preserving a proportional anchor.
    pub fn remeasure(&mut self, cx: &mut Context<Self>) {
        self.list_state.remeasure();
        cx.notify();
    }

    /// Mark rows in `range` for remeasurement while preserving an item anchor.
    ///
    /// Returns `false` when the range is outside the current list.
    pub fn remeasure_items(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> bool {
        if !self.valid_range(&range) {
            return false;
        }

        self.list_state.remeasure_items(range);
        cx.notify();
        true
    }

    /// Scroll to the row at `index`, if it exists.
    pub fn scroll_to_item(&mut self, index: usize, cx: &mut Context<Self>) -> bool {
        self.scroll_to_offset(
            ListOffset {
                item_ix: index,
                offset_in_item: px(0.),
            },
            cx,
        )
    }

    /// Scroll to a position [`Self::logical_scroll_top`] returned, if its row exists:
    /// the row at the top of the viewport and how far into it the list is scrolled.
    ///
    /// Restores a saved reading position to the pixel, where [`Self::scroll_to_item`]
    /// puts the top of the row at the top of the viewport.
    pub fn scroll_to_offset(&mut self, offset: ListOffset, cx: &mut Context<Self>) -> bool {
        if offset.item_ix >= self.list_state.item_count() {
            return false;
        }

        self.list_state.scroll_to(offset);
        cx.notify();
        true
    }

    /// Resume tail following and scroll to the latest row.
    pub fn scroll_to_end(&mut self, cx: &mut Context<Self>) {
        self.list_state.set_follow_mode(FollowMode::Tail);
        self.list_state.scroll_to_end();
        cx.notify();
    }

    fn valid_range(&self, range: &Range<usize>) -> bool {
        range.start <= range.end && range.end <= self.list_state.item_count()
    }
}

/// A virtualized message list with optional scrollbar and jump-to-latest UI.
#[derive(IntoElement)]
pub struct MessageScroller {
    id: ElementId,
    state: Entity<MessageScrollerState>,
    renderer: Box<dyn FnMut(usize, &mut Window, &mut App) -> AnyElement + 'static>,
    style: StyleRefinement,
    content_style: StyleRefinement,
    list_style: StyleRefinement,
    row_style: StyleRefinement,
    jump_button_style: StyleRefinement,
    jump_button_renderer: Option<Box<dyn FnOnce(Button) -> Button>>,
    jump_button_transition: Duration,
    bottom_fade: Option<Hsla>,
    scrollbar: bool,
    // Bisim: `None` takes the theme's (`ScrollbarTheme::placement`).
    scrollbar_placement: Option<ScrollbarPlacement>,
    jump_button: bool,
    jump_button_label: SharedString,
}

impl MessageScroller {
    /// Create a message scroller with a renderer for each row.
    pub fn new<E>(
        id: impl Into<ElementId>,
        state: Entity<MessageScrollerState>,
        renderer: impl FnMut(usize, &mut Window, &mut App) -> E + 'static,
    ) -> Self
    where
        E: IntoElement,
    {
        let mut renderer = renderer;
        Self {
            id: id.into(),
            state,
            renderer: Box::new(move |index, window, cx| {
                renderer(index, window, cx).into_any_element()
            }),
            style: StyleRefinement::default(),
            content_style: StyleRefinement::default(),
            list_style: StyleRefinement::default(),
            row_style: StyleRefinement::default(),
            jump_button_style: StyleRefinement::default(),
            jump_button_renderer: None,
            jump_button_transition: JUMP_BUTTON_TRANSITION,
            bottom_fade: None,
            scrollbar: true,
            scrollbar_placement: None,
            jump_button: true,
            jump_button_label: "Jump to latest".into(),
        }
    }

    /// Enable or disable the virtual-list scrollbar.
    pub fn scrollbar(mut self, scrollbar: bool) -> Self {
        self.scrollbar = scrollbar;
        self
    }

    // Bisim: a placement for this scroller's scrollbar.
    /// Place the scrollbar, the theme's placement by default: on the left
    /// (`ScrollbarPlacement::BottomLeft`) for a transcript that reads right to
    /// left, as a browser puts it for `dir="rtl"`.
    pub fn scrollbar_placement(mut self, placement: ScrollbarPlacement) -> Self {
        self.scrollbar_placement = Some(placement);
        self
    }

    /// Enable or disable the built-in jump-to-latest button.
    pub fn jump_button(mut self, jump_button: bool) -> Self {
        self.jump_button = jump_button;
        self
    }

    /// Set the label used by the built-in jump-to-latest button.
    pub fn with_jump_button_label(mut self, label: impl Into<SharedString>) -> Self {
        self.jump_button_label = label.into();
        self
    }

    /// Refine the viewport that contains the list and scrollbar.
    pub fn with_content_style(mut self, style: StyleRefinement) -> Self {
        self.content_style = style;
        self
    }

    /// Refine the GPUI list element used to render rows.
    pub fn with_list_style(mut self, style: StyleRefinement) -> Self {
        self.list_style = style;
        self
    }

    /// Refine the full-width wrapper around every rendered row.
    pub fn with_row_style(mut self, style: StyleRefinement) -> Self {
        self.row_style = style;
        self
    }

    /// Refine the built-in jump-to-latest button after its defaults.
    pub fn with_jump_button_style(mut self, style: StyleRefinement) -> Self {
        self.jump_button_style = style;
        self
    }

    /// Customize the built-in jump button without replacing its scroll action.
    ///
    /// The callback receives the fully configured Button, so its variant,
    /// semantic size, icon, tooltip, or instance styling may be adjusted.
    pub fn with_jump_button_renderer(
        mut self,
        renderer: impl FnOnce(Button) -> Button + 'static,
    ) -> Self {
        self.jump_button_renderer = Some(Box::new(renderer));
        self
    }

    /// Set how long the built-in jump button takes to enter or leave.
    ///
    /// A zero duration disables its transition. Reduced-motion preferences
    /// always adopt the final state immediately.
    pub fn with_jump_button_transition(mut self, duration: Duration) -> Self {
        self.jump_button_transition = duration;
        self
    }

    /// Fade the transcript's bottom edge into `color`.
    ///
    /// A partially visible row melts into the surface behind the scroller
    /// instead of clipping mid-line. The fade shows only while the reader is
    /// away from the live edge — at the bottom nothing is clipped. Pass the
    /// color of that surface; the fade is off by default and sits under the
    /// jump button.
    pub fn with_bottom_fade(mut self, color: impl Into<Hsla>) -> Self {
        self.bottom_fade = Some(color.into());
        self
    }
}

impl Styled for MessageScroller {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for MessageScroller {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let root_id = self.id.clone();
        let (list_state, scrolled_up) = {
            let state = self.state.read(cx);
            let scrolled_up = state.is_scrolled_up();
            // Bisim: what is shown, which a gliding list's scroll compares.
            state.shown_scrolled_up.set(scrolled_up);
            (state.list_state.clone(), scrolled_up)
        };
        let show_jump_button = self.jump_button && scrolled_up;
        let jump_button_visibility = if self.jump_button {
            transition(
                (root_id.clone(), "jump-button-visibility"),
                if show_jump_button { 1. } else { 0. },
                Transition::new(self.jump_button_transition),
                window,
                cx,
            )
        } else {
            0.
        };
        // At the live edge nothing is clipped below, so a visible fade would
        // suggest more content than there is.
        let bottom_fade_visibility = if self.bottom_fade.is_some() {
            transition(
                (root_id.clone(), "bottom-fade-visibility"),
                if scrolled_up { 1. } else { 0. },
                Transition::new(BOTTOM_FADE_TRANSITION),
                window,
                cx,
            )
        } else {
            0.
        };
        let tokens = cx.theme().semantic_tokens();
        let row_style = self.row_style;
        let jump_button_style = self.jump_button_style;
        let jump_button_renderer = self.jump_button_renderer;
        let mut renderer = self.renderer;

        // GPUI's `list` lays rows out at the full list width and offsets them
        // only by vertical padding, so the horizontal component of the list
        // style must be carried by every row wrapper instead.
        //
        // The vertical padding rides on the rows as well. A list measures its
        // scroll extent from its items alone, so a list that carries padding
        // of its own reports a scroll range that stops short of its end: the
        // scrollbar thumb can never reach the last row, the tail never
        // resumes, and the list never reports itself as scrolled to the end.
        // Padding on the rows is part of the content, so the extent covers
        // it.
        let mut list_style = self.list_style;
        let row_inset_left = list_style.padding.left.take();
        let row_inset_right = list_style.padding.right.take();
        let row_inset_top = list_style.padding.top.take();
        let row_inset_bottom = list_style.padding.bottom.take();

        // Read the count outside the row closure: the list holds a mutable
        // borrow of its state while rendering rows, so the closure must not
        // borrow it again. The count is stable within one render pass.
        let item_count = list_state.item_count();
        let list = list(list_state.clone(), move |index, window, cx| {
            div()
                .w_full()
                .when(index == 0, |this| match row_inset_top {
                    Some(top) => this.pt(top),
                    None => this.pt_2(),
                })
                .when(index + 1 == item_count, |this| match row_inset_bottom {
                    Some(bottom) => this.pb(bottom),
                    None => this.pb_2(),
                })
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .px_3()
                        .when(index + 1 < item_count, |this| this.pb_8())
                        .when_some(row_inset_left, |this, left| this.pl(left))
                        .when_some(row_inset_right, |this, right| this.pr(right))
                        .refine_style(&row_style)
                        .child(renderer(index, window, cx)),
                )
                .into_any_element()
        })
        .size_full()
        .min_h_0()
        .refine_style(&list_style);

        let viewport = div()
            .id((root_id.clone(), "viewport"))
            // Announce appended rows as a log region, like shadcn's
            // `role="log"` transcript content.
            .role(Role::Log)
            .size_full()
            .min_h_0()
            .min_w_0()
            .child(
                // The bounce scrolls the list itself, past the list's own
                // scroll handler; tell the state, as that handler would.
                gpui_base::ScrollBounce::new((root_id.clone(), "bounce"), &list_state, list)
                    // Bisim: where the list glides, the wheel is the list's
                    // own; the bounce, off there, then takes no part in it.
                    .scroll_wheel(!list_glides(cx))
                    .on_scroll({
                        let state = self.state.downgrade();
                        move |_, cx| {
                            let _ = state.update(cx, |_, cx| cx.notify());
                        }
                    }),
            )
            // The fade sits above the rows but below the scrollbar and the
            // jump button, so neither control is washed out by it.
            .when_some(
                self.bottom_fade.filter(|_| bottom_fade_visibility > 0.),
                |this, color| {
                    this.child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .h(rems(3.))
                            .opacity(bottom_fade_visibility)
                            .bg(linear_gradient(
                                180.,
                                linear_color_stop(color.opacity(0.), 0.),
                                linear_color_stop(color, 1.),
                            )),
                    )
                },
            )
            // Bisim: a scrollbar placed by the caller, else the theme's.
            .when(self.scrollbar, |this| match self.scrollbar_placement {
                Some(placement) => this.child(
                    div().absolute().inset_0().child(
                        Scrollbar::vertical(&list_state)
                            .id((root_id.clone(), "scrollbar"))
                            .placement(placement)
                            .viewport_from_layout(),
                    ),
                ),
                None => this.vertical_scrollbar(&list_state),
            })
            .refine_style(&self.content_style);

        div()
            .id(root_id.clone())
            .relative()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .child(viewport)
            .when(self.jump_button && jump_button_visibility > 0., |this| {
                let state = self.state.clone();

                this.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(rems(0.5 + jump_button_visibility * 0.5))
                        .flex()
                        .justify_center()
                        .opacity(jump_button_visibility)
                        .child(
                            // No explicit width or height: Button sizes an
                            // icon-only button as a square on its own, and a
                            // renderer that adds a label or another semantic
                            // size must be able to change the layout.
                            Button::new((root_id, "jump-to-latest"))
                                .secondary()
                                .icon(IconName::ArrowDown)
                                .tooltip(self.jump_button_label)
                                .rounded(cx.theme().radius_full())
                                .border_1()
                                .border_color(tokens.colors.border)
                                .bg(tokens.colors.background)
                                .text_color(tokens.colors.foreground)
                                .refine_style(&jump_button_style)
                                .on_click(move |_, _, cx| {
                                    state.update(cx, |state, cx| state.scroll_to_end(cx));
                                })
                                .when_some(jump_button_renderer, |button, renderer| {
                                    renderer(button)
                                })
                                .when(!show_jump_button, |button| button.disabled(true)),
                        ),
                )
            })
            .refine_style(&self.style)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Sizable as _;
    use gpui::AppContext as _;
    // Bisim: for the tests of the smooth wheel below.
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    #[gpui::test]
    fn test_message_scroller_state_builder(cx: &mut gpui::TestAppContext) {
        let state = cx.new(|cx| MessageScrollerState::new(3, cx));

        cx.update(|cx| {
            assert_eq!(state.read(cx).item_count(), 3);
            assert!(!state.read(cx).is_scrolled_up());
            assert!(state.read(cx).is_following_tail());

            state.update(cx, |state, cx| {
                assert!(!state.scroll_to_item(3, cx));
                assert!(state.append(2, cx));
                assert_eq!(state.item_count(), 5);
                assert!(state.prepend(1, cx));
                assert_eq!(state.item_count(), 6);
                assert!(!state.splice(5..7, 0, cx));
                assert!(state.remeasure_items(0..6, cx));
                assert!(!state.remeasure_items(6..7, cx));
                assert!(state.scroll_to_item(2, cx));
                assert!(!state.is_scrolled_up());
                assert!(!state.is_following_tail());
                state.scroll_to_end(cx);
                assert!(state.is_following_tail());
                state.reset(2, cx);
                assert_eq!(state.item_count(), 2);
                assert!(state.is_following_tail());
            });
        });
    }

    struct ScrollerHarness {
        state: Entity<MessageScrollerState>,
    }

    impl gpui::Render for ScrollerHarness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size(px(400.)).child(
                MessageScroller::new("messages", self.state.clone(), |_, _, _| div().h(px(40.)))
                    .scrollbar(false)
                    .jump_button(false),
            )
        }
    }

    #[gpui::test]
    fn test_logical_scroll_top_reports_the_row_at_the_top(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let state = cx.new(|cx| MessageScrollerState::new(30, cx));
        let (_, cx) = cx.add_window_view({
            let state = state.clone();
            move |_, _| ScrollerHarness { state }
        });
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| {
                _ = window.draw(cx);
            });
        };
        let top = |cx: &mut gpui::VisualTestContext| {
            cx.update(|_, cx| state.read(cx).logical_scroll_top())
        };
        draw(cx);

        // Following the tail, layout settles on the row the tail starts on.
        let tail = top(cx);
        assert!(
            tail.item_ix > 0 && tail.item_ix < 30,
            "the row at the top while following the tail: {tail:?}"
        );

        cx.update(|_, cx| state.update(cx, |state, cx| state.scroll_to_item(10, cx)));
        draw(cx);
        assert_eq!(top(cx).item_ix, 10);

        // A wheel scroll by one row: its 40px and the 32px gap after it.
        cx.simulate_event(gpui::ScrollEvent {
            position: gpui::point(px(200.), px(200.)),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-72.))),
            ..Default::default()
        });
        let after_wheel = top(cx);
        assert_eq!(
            (after_wheel.item_ix, after_wheel.offset_in_item),
            (11, px(0.))
        );
    }

    #[gpui::test]
    fn test_scroll_to_offset_restores_a_saved_position(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let state = cx.new(|cx| MessageScrollerState::new(30, cx));
        let (_, cx) = cx.add_window_view({
            let state = state.clone();
            move |_, _| ScrollerHarness { state }
        });
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| {
                _ = window.draw(cx);
            });
        };
        draw(cx);

        let saved = ListOffset {
            item_ix: 10,
            offset_in_item: px(17.),
        };
        cx.update(|_, cx| {
            state.update(cx, |state, cx| {
                let past_the_end = ListOffset {
                    item_ix: 30,
                    offset_in_item: px(0.),
                };
                assert!(!state.scroll_to_offset(past_the_end, cx));

                // As an application does when a person comes back to a chat.
                state.reset(30, cx);
                assert!(state.scroll_to_offset(saved, cx));
                assert!(!state.is_following_tail());
            })
        });
        draw(cx);
        let top = cx.update(|_, cx| state.read(cx).logical_scroll_top());
        assert_eq!((top.item_ix, top.offset_in_item), (10, px(17.)));
    }

    /// A scrollbar drag to the bottom of the track must reach the end of the
    /// content: the thumb's range is the list's scroll extent, and an extent
    /// that stops short of the end leaves the reader above the last row,
    /// with the tail-follow off and the jump button showing.
    #[gpui::test]
    fn the_scrollbar_drag_range_reaches_the_end_of_the_content(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let state = cx.new(|cx| MessageScrollerState::new(10, cx));
        let (_, cx) = cx.add_window_view({
            let state = state.clone();
            move |_, _| ScrollerHarness { state }
        });
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| {
                _ = window.draw(cx);
            });
        };
        draw(cx);

        // Drag the thumb to the bottom of the track: the scrollbar maps that
        // to the largest offset it reports for the list.
        cx.update(|_, cx| {
            let list_state = state.read(cx).list_state.clone();
            list_state.scrollbar_drag_started();
            let max = list_state.max_offset_for_scrollbar().y;
            list_state.set_offset_from_scrollbar(gpui::point(px(0.), -max));
            list_state.scrollbar_drag_ended();
        });

        cx.update(|_, cx| {
            let list_state = state.read(cx).list_state.clone();
            assert_eq!(
                list_state.is_scrolled_to_end(),
                Some(true),
                "the drag must land on the end of the content"
            );
            assert!(
                list_state.is_following_tail(),
                "the drag to the end must resume the tail"
            );
            assert!(
                !state.read(cx).is_scrolled_up(),
                "the jump-to-latest button must hide at the end of the content"
            );
        });
    }

    struct PaddedScrollerHarness {
        state: Entity<MessageScrollerState>,
        list_style: StyleRefinement,
    }

    impl gpui::Render for PaddedScrollerHarness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size(px(400.)).child(
                MessageScroller::new("messages", self.state.clone(), |_, _, _| div().h(px(40.)))
                    .scrollbar(false)
                    .jump_button(false)
                    .with_list_style(self.list_style.clone())
                    .with_row_style(StyleRefinement::default().pt(px(6.)).pb(px(6.))),
            )
        }
    }

    /// A custom list padding must ride on the first and the last row, the
    /// way the list's own padding does. Carried by every row it would give
    /// every message the list's padding instead of giving it to the list.
    #[gpui::test]
    fn a_custom_list_padding_rides_on_the_first_and_the_last_row(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);

        let first = cx.new(|cx| MessageScrollerState::new(10, cx));
        let second = cx.new(|cx| MessageScrollerState::new(10, cx));
        let third = cx.new(|cx| MessageScrollerState::new(10, cx));

        let extent = |cx: &mut gpui::TestAppContext,
                      state: Entity<MessageScrollerState>,
                      list_style: StyleRefinement| {
            let (_, context) = cx.add_window_view({
                let state = state.clone();
                move |_, _| PaddedScrollerHarness { state, list_style }
            });
            context.run_until_parked();
            context.update(|window, cx| {
                _ = window.draw(cx);
                state.read(cx).list_state.max_offset_for_scrollbar().y
            })
        };

        let first_extent = extent(
            cx,
            first,
            StyleRefinement::default().pt(px(20.)).pb(px(40.)),
        );
        let second_extent = extent(
            cx,
            second,
            StyleRefinement::default().pt(px(20.)).pb(px(20.)),
        );
        let third_extent = extent(
            cx,
            third,
            StyleRefinement::default().pt(px(40.)).pb(px(20.)),
        );

        // The bottom inset rides on the last row only, so the content grows
        // by the difference between the two bottom insets, not once per row.
        assert_eq!(
            first_extent - second_extent,
            px(20.),
            "the bottom inset must ride on the last row only"
        );
        // The top inset rides on the first row only.
        assert_eq!(
            third_extent - second_extent,
            px(20.),
            "the top inset must ride on the first row only"
        );
    }

    #[gpui::test]
    fn test_message_scroller_builder(cx: &mut gpui::TestAppContext) {
        let state = cx.new(|cx| MessageScrollerState::new(0, cx));
        let scroller = MessageScroller::new("message-scroller", state, |_, _, _| div())
            .scrollbar(false)
            .jump_button(false)
            .with_jump_button_label("Latest")
            .with_content_style(StyleRefinement::default())
            .with_list_style(StyleRefinement::default())
            .with_row_style(StyleRefinement::default())
            .with_jump_button_style(StyleRefinement::default())
            .with_jump_button_renderer(|button| button.large())
            .with_jump_button_transition(Duration::from_millis(300))
            .with_bottom_fade(gpui::white());

        assert!(!scroller.scrollbar);
        assert!(!scroller.jump_button);
        assert_eq!(scroller.jump_button_label, "Latest");
        assert!(scroller.jump_button_renderer.is_some());
        assert_eq!(scroller.jump_button_transition, Duration::from_millis(300));
        assert_eq!(scroller.bottom_fade, Some(gpui::white()));
    }

    // Bisim: the transcript under the fork's smooth wheel, Bisim Glide
    // (`gpui::WheelScrolling`, Bisim's GPUI fork). The tests pin no shape of
    // the glide, only where it starts, that it moves over frames, and where
    // it lands.

    /// A frame at 60 Hz.
    const FRAME: Duration = Duration::from_micros(16_667);
    /// Frames enough at 60 Hz for a notch's glide from rest to land (the
    /// fork lands one within twelve), and two more: the scroller looks at
    /// the list again in the frame after its last step.
    const GLIDE_FRAMES: usize = 14;

    fn draw_window(cx: &mut gpui::VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| {
            _ = window.draw(cx);
        });
    }

    /// Lets a frame's time pass and delivers the frame, as the platform
    /// does: a glide steps the list, then the window is drawn.
    fn next_frame(cx: &mut gpui::VisualTestContext) {
        cx.executor().advance_clock(FRAME);
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
        });
        draw_window(cx);
    }

    /// A wheel notch of `lines` over the transcript, up when positive.
    fn notch(cx: &mut gpui::VisualTestContext, lines: f32) {
        cx.simulate_event(gpui::ScrollEvent {
            position: gpui::point(px(200.), px(200.)),
            delta: gpui::ScrollDelta::Lines(gpui::point(0., lines)),
            ..Default::default()
        });
    }

    fn glide(cx: &mut gpui::VisualTestContext, lines: f32) {
        notch(cx, lines);
        for _ in 0..GLIDE_FRAMES {
            next_frame(cx);
        }
    }

    /// How far the harness's transcript is scrolled, by its rows: the first
    /// is 80 px (its 8 px inset, 40 px and the 32 px gap), the others but
    /// the last 72 px.
    fn scrolled(state: &Entity<MessageScrollerState>, cx: &mut gpui::VisualTestContext) -> f32 {
        let top = cx.update(|_, cx| state.read(cx).logical_scroll_top());
        let above = match top.item_ix {
            0 => 0.,
            row => 80. + (row - 1) as f32 * 72.,
        };
        above + top.offset_in_item.as_f32()
    }

    /// Where `ScrollBounce` does not bounce (Windows), the smooth wheel
    /// leaves the wheel to the list, whose listener glides a notch: nothing
    /// moves as it is dispatched, the first frame moves part of the notch,
    /// and the transcript lands 100 px on, with no notification of the
    /// state on the way. Without it the bounce moves the transcript at once
    /// and tells the state, as upstream does.
    #[gpui::test]
    fn a_notch_glides_the_transcript_under_the_smooth_wheel(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let state = cx.new(|cx| MessageScrollerState::new(30, cx));
        let (_, cx) = cx.add_window_view({
            let state = state.clone();
            move |_, _| ScrollerHarness { state }
        });
        let notified = Rc::new(Cell::new(0));
        let _observer = cx.update(|_, cx| {
            let notified = notified.clone();
            cx.observe(&state, move |_, _| notified.set(notified.get() + 1))
        });
        draw_window(cx);
        let from_row_10 = |cx: &mut gpui::VisualTestContext| {
            cx.update(|_, cx| state.update(cx, |state, cx| state.scroll_to_item(10, cx)));
            draw_window(cx);
            assert_eq!(scrolled(&state, cx), 728.);
            notified.set(0);
        };

        from_row_10(cx);
        notch(cx, -3.);
        assert!(
            scrolled(&state, cx) > 728.,
            "upstream's notch moves at once"
        );
        assert!(notified.get() > 0, "upstream's notch tells the state");

        cx.update(|window, cx| {
            cx.set_global(gpui::WheelScrolling::Smooth);
            window.refresh();
        });
        from_row_10(cx);
        notch(cx, -3.);
        if gpui_base::ScrollBounce::enabled_by_default() {
            assert!(
                scrolled(&state, cx) > 728.,
                "a bouncing platform keeps the bounce's wheel"
            );
            return;
        }
        assert_eq!(
            scrolled(&state, cx),
            728.,
            "nothing moves as the notch is dispatched"
        );
        next_frame(cx);
        let first = scrolled(&state, cx);
        assert!(
            first > 728. && first < 828.,
            "the first frame moves part of the notch: {first}"
        );
        for _ in 1..GLIDE_FRAMES {
            next_frame(cx);
        }
        let landed = scrolled(&state, cx);
        assert!(
            (landed - 828.).abs() < 0.01,
            "a notch glides 100 px: {landed}"
        );
        assert_eq!(notified.get(), 0, "a glide mid-list changes nothing shown");
    }

    /// While the transcript glides, a scroll notifies the state only when
    /// whether it is scrolled up changes from what the scroller shows, or
    /// near the start where the app asked: the frames of a glide do not each
    /// render the view that reads the state again.
    #[gpui::test]
    fn a_glide_notifies_the_state_only_when_what_it_shows_changes(cx: &mut gpui::TestAppContext) {
        if gpui_base::ScrollBounce::enabled_by_default() {
            return;
        }
        cx.update(|cx| {
            crate::init(cx);
            cx.set_global(gpui::WheelScrolling::Smooth);
        });
        let state = cx.new(|cx| MessageScrollerState::new(30, cx));
        let (_, cx) = cx.add_window_view({
            let state = state.clone();
            move |_, _| ScrollerHarness { state }
        });
        // Each notification, with whether the state was scrolled up then and
        // the row at the top.
        let notified = Rc::new(RefCell::new(Vec::<(bool, usize)>::new()));
        let _observer = cx.update(|_, cx| {
            let notified = notified.clone();
            cx.observe(&state, move |state, cx| {
                let state = state.read(cx);
                notified
                    .borrow_mut()
                    .push((state.is_scrolled_up(), state.logical_scroll_top().item_ix));
            })
        });
        let scrolled_up =
            |cx: &mut gpui::VisualTestContext| cx.update(|_, cx| state.read(cx).is_scrolled_up());
        let shown = || -> Vec<bool> {
            notified
                .take()
                .into_iter()
                .map(|(scrolled_up, _)| scrolled_up)
                .collect()
        };
        let scroll_to_item = |cx: &mut gpui::VisualTestContext, row: usize| {
            cx.update(|_, cx| state.update(cx, |state, cx| state.scroll_to_item(row, cx)));
            draw_window(cx);
            notified.take();
        };
        draw_window(cx);

        // From the live end, a notch up: once, as it leaves the end.
        assert!(!scrolled_up(cx));
        glide(cx, 3.);
        assert!(scrolled_up(cx));
        assert_eq!(shown(), [true], "a notch up from the live end");

        // Back down: once, as it reaches the end again.
        glide(cx, -3.);
        assert!(!scrolled_up(cx));
        assert_eq!(shown(), [false], "a notch back down to the live end");

        // A touchpad's scroll back down to half a pixel short of the end,
        // dispatched between frames: the list resumes following in the next
        // frame's layout, and the scroller sees it at the start of the frame
        // after. (A list with rows above it still unmeasured, as a long
        // transcript has, is never told it is at its end before that layout.)
        glide(cx, 3.);
        assert_eq!(shown(), [true]);
        let to_end = cx.update(|_, cx| {
            let list_state = &state.read(cx).list_state;
            list_state.max_offset_for_scrollbar().y + list_state.scroll_px_offset_for_scrollbar().y
        });
        assert!(to_end > px(1.), "{to_end:?} above the end");
        // Dispatched, and the next frame started, within one update: a test
        // window lays out as soon as an update's effects are flushed, a real
        // one only after the next frame's callbacks have run.
        cx.update(|window, cx| {
            window.dispatch_event(
                gpui::PlatformInput::Scroll(gpui::ScrollEvent {
                    position: gpui::point(px(200.), px(200.)),
                    delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), -(to_end - px(0.5)))),
                    ..Default::default()
                }),
                cx,
            );
            window.simulate_next_frame(cx);
        });
        // Neither the scroll nor the first look came after the list's
        // layout, so neither tells anything; the second look does.
        assert!(!scrolled_up(cx));
        assert_eq!(shown(), [] as [bool; 0], "the scroll and the first look");
        next_frame(cx);
        assert_eq!(shown(), [false], "a touchpad's scroll back to the live end");

        // Up, jump to the latest row (which notifies the state itself), and
        // up again: the second notch is told as the first was.
        glide(cx, 3.);
        assert_eq!(shown(), [true]);
        cx.update(|_, cx| state.update(cx, |state, cx| state.scroll_to_end(cx)));
        draw_window(cx);
        assert!(!scrolled_up(cx));
        notified.take();
        glide(cx, 3.);
        assert_eq!(
            shown(),
            [true],
            "a notch up after jumping to the latest row"
        );

        // Mid-list nothing shown changes.
        scroll_to_item(cx, 10);
        glide(cx, -3.);
        glide(cx, 3.);
        assert_eq!(shown(), [] as [bool; 0], "glides mid-list");

        // Near the start, where the app asked: every frame that scrolls
        // within the band, and none before it.
        cx.update(|_, cx| state.update(cx, |state, _| state.set_notify_near_start(Some(3))));
        scroll_to_item(cx, 5);
        notch(cx, 3.);
        let mut within = 0;
        for _ in 0..GLIDE_FRAMES {
            let before = scrolled(&state, cx);
            next_frame(cx);
            let top = cx.update(|_, cx| state.read(cx).logical_scroll_top().item_ix);
            if scrolled(&state, cx) != before && top <= 3 {
                within += 1;
            }
        }
        let notes = notified.take();
        assert!(
            within > 0 && within < GLIDE_FRAMES,
            "{within} frames in the band"
        );
        assert_eq!(notes.len(), within, "one notification a frame in the band");
        assert!(notes.iter().all(|(_, row)| *row <= 3), "{notes:?}");

        // With no band, as by default, a glide there is not told either.
        cx.update(|_, cx| state.update(cx, |state, _| state.set_notify_near_start(None)));
        scroll_to_item(cx, 5);
        glide(cx, 3.);
        assert_eq!(shown(), [] as [bool; 0], "no band");
    }
}
