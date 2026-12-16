use std::{ops::Range, time::Duration};
// Bisim: for the chrome's views below.
use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, App, Context, ElementId, Entity, FollowMode, Hsla, InteractiveElement as _,
    IntoElement, ListAlignment, ListOffset, ListState, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    linear_color_stop, linear_gradient, list, prelude::FluentBuilder as _, px, rems,
};
// Bisim: for the chrome's views below.
use gpui::{
    AppContext as _, Bounds, Div, EntityId, Pixels, Point, Render, Size, Subscription, WeakEntity,
};
use gpui_base::motion::{Transition, transition};

use crate::scroll::{Scrollbar, ScrollbarHandle, ScrollbarPlacement};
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
    // last notified it (`scroll_notifies`). What shows it is the view the
    // jump button is drawn in (`MessageScrollerChrome`), or the scroller
    // where an app's renderer draws the button.
    shown_scrolled_up: std::cell::Cell<bool>,
    // Bisim: the views the scroller's chrome is drawn in, the bottom fade
    // and the scrollbar over the viewport first, then the jump button; and
    // what the scroller last asked them to draw.
    chrome: [Entity<MessageScrollerChrome>; 2],
    chrome_spec: Option<Rc<ChromeSpec>>,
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

        // Bisim: the chrome's views, which hold the state weakly.
        let chrome = [ChromePart::Viewport, ChromePart::JumpButton].map(|part| {
            let state = cx.weak_entity();
            cx.new(|cx| MessageScrollerChrome::new(part, state, &list_state, cx))
        });

        Self {
            list_state,
            notify_near_start: None,
            shown_scrolled_up: std::cell::Cell::new(false),
            chrome,
            chrome_spec: None,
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

    /// Scroll by a distance in pixels, positive toward later messages.
    ///
    /// The list stops following the tail on a step up. A step down that
    /// reaches the end can resume following only after the next layout.
    pub fn scroll_by(&mut self, distance: Pixels, window: &Window, cx: &mut Context<Self>) {
        if distance == px(0.) || self.item_count() == 0 {
            return;
        }

        self.list_state.scroll_by(distance);
        cx.notify();
        // Bisim: as for a glide that lands at the end, update the jump
        // button and the reader's state after layout settles the anchor.
        Self::recheck_after_layout(cx.weak_entity(), LAYOUT_RECHECK_FRAMES, window);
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

// Bisim: the scroller's chrome, its bottom fade, scrollbar and jump button,
// drawn in views of their own. The scrollbar fading in and the jump button
// and the bottom fade coming in ask for animation frames, and a frame asked
// for renders the view that asked again. Drawn in the view holding the
// scroller, they rendered that view on each such frame, and Bisim's GPUI
// fork takes a list off its scroll layer when the view holding it asks for
// frames from outside it: a glide leaving the live end was drawn without its
// layer while they came in. Drawn here, such a frame renders their view
// alone, and the view holding the list is drawn from last frame around it.

/// What a [`MessageScroller`] asks its chrome to draw: what it was built
/// with, and the view that holds it.
#[derive(Clone, PartialEq)]
struct ChromeSpec {
    root_id: ElementId,
    owner: EntityId,
    scrollbar: bool,
    scrollbar_placement: Option<ScrollbarPlacement>,
    bottom_fade: Option<Hsla>,
    /// Whether the chrome draws the jump button: off, or drawn by the
    /// scroller for an app's renderer, it does not.
    jump_button: bool,
    jump_button_label: SharedString,
    jump_button_style: StyleRefinement,
    jump_button_transition: Duration,
}

/// Which of the chrome a [`MessageScrollerChrome`] draws.
#[derive(Clone, Copy, PartialEq)]
enum ChromePart {
    /// The bottom fade and the scrollbar, over the viewport.
    Viewport,
    /// The jump button, over the scroller.
    JumpButton,
}

/// A view a [`MessageScroller`]'s chrome is drawn in, owned by its
/// [`MessageScrollerState`].
struct MessageScrollerChrome {
    part: ChromePart,
    state: WeakEntity<MessageScrollerState>,
    scrollbar_handle: ChromeScrollbarHandle,
    _forward_scrollbar_offsets: Subscription,
}

impl MessageScrollerChrome {
    fn new(
        part: ChromePart,
        state: WeakEntity<MessageScrollerState>,
        list_state: &ListState,
        cx: &mut Context<Self>,
    ) -> Self {
        let scrollbar_handle = ChromeScrollbarHandle {
            list_state: list_state.clone(),
            offset_set: Rc::default(),
        };
        // A scrollbar that sets the list's offset (a thumb dragged, a click
        // on the track) notifies the view it is drawn in, this one. The GPUI
        // fork takes the offset set for a scroll of the list from the view
        // holding the list alone, and draws that view from last frame
        // around this one: tell that view, as the scrollbar told it when it
        // was drawn there.
        let forward = cx.observe_self(|this, cx| {
            if !this.scrollbar_handle.offset_set.take() {
                return;
            }
            let owner = this.state.upgrade().and_then(|state| {
                let state = state.read(cx);
                state.chrome_spec.as_ref().map(|spec| spec.owner)
            });
            if let Some(owner) = owner {
                App::notify(cx, owner);
            }
        });
        Self {
            part,
            state,
            scrollbar_handle,
            _forward_scrollbar_offsets: forward,
        }
    }

    /// The bottom fade and the scrollbar, over the viewport.
    fn render_viewport(
        &self,
        spec: &ChromeSpec,
        scrolled_up: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Div {
        let root_id = &spec.root_id;
        // At the live edge nothing is clipped below, so a visible fade would
        // suggest more content than there is.
        let bottom_fade_visibility = if spec.bottom_fade.is_some() {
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
        div()
            .absolute()
            .inset_0()
            // The fade sits above the rows but below the scrollbar and the
            // jump button, so neither control is washed out by it.
            .when_some(
                spec.bottom_fade.filter(|_| bottom_fade_visibility > 0.),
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
            // A scrollbar placed by the caller, else the theme's.
            .when(spec.scrollbar, |this| match spec.scrollbar_placement {
                Some(placement) => this.child(
                    div().absolute().inset_0().child(
                        Scrollbar::vertical(&self.scrollbar_handle)
                            .id((root_id.clone(), "scrollbar"))
                            .placement(placement)
                            .viewport_from_layout(),
                    ),
                ),
                None => this.vertical_scrollbar(&self.scrollbar_handle),
            })
    }

    /// The jump button, over the scroller, as it comes in or leaves.
    fn render_jump_button(
        &self,
        spec: &ChromeSpec,
        scrolled_up: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Div {
        if !spec.jump_button {
            return div().absolute();
        }
        let visibility = transition(
            (spec.root_id.clone(), "jump-button-visibility"),
            if scrolled_up { 1. } else { 0. },
            Transition::new(spec.jump_button_transition),
            window,
            cx,
        );
        if visibility <= 0. {
            return div().absolute();
        }
        jump_button(
            &spec.root_id,
            visibility,
            scrolled_up,
            spec.jump_button_label.clone(),
            &spec.jump_button_style,
            None,
            self.state.clone(),
            cx,
        )
    }
}

impl Render for MessageScrollerChrome {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(state) = self.state.upgrade() else {
            return div().absolute();
        };
        let (spec, scrolled_up) = {
            let state = state.read(cx);
            let scrolled_up = state.is_scrolled_up();
            if self.part == ChromePart::JumpButton {
                // What is shown, which a gliding list's scroll compares
                // (patch K2).
                state.shown_scrolled_up.set(scrolled_up);
            }
            (state.chrome_spec.clone(), scrolled_up)
        };
        let Some(spec) = spec else {
            return div().absolute();
        };
        match self.part {
            ChromePart::Viewport => self.render_viewport(&spec, scrolled_up, window, cx),
            ChromePart::JumpButton => self.render_jump_button(&spec, scrolled_up, window, cx),
        }
    }
}

/// The list as its scrollbar in a [`MessageScrollerChrome`] scrolls it,
/// noting when the scrollbar set the offset.
#[derive(Clone)]
struct ChromeScrollbarHandle {
    list_state: ListState,
    offset_set: Rc<Cell<bool>>,
}

impl ScrollbarHandle for ChromeScrollbarHandle {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        <ListState as ScrollbarHandle>::viewport_bounds(&self.list_state)
    }

    fn offset(&self) -> Point<Pixels> {
        <ListState as ScrollbarHandle>::offset(&self.list_state)
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.offset_set.set(true);
        <ListState as ScrollbarHandle>::set_offset(&self.list_state, offset);
    }

    fn content_size(&self) -> Size<Pixels> {
        <ListState as ScrollbarHandle>::content_size(&self.list_state)
    }

    fn start_drag(&self) {
        <ListState as ScrollbarHandle>::start_drag(&self.list_state);
    }

    fn end_drag(&self) {
        <ListState as ScrollbarHandle>::end_drag(&self.list_state);
    }
}

// Bisim: the jump button, `visibility` of the way in, as the chrome draws it
// and as the scroller draws it for an app's renderer.
#[allow(clippy::too_many_arguments)]
fn jump_button(
    root_id: &ElementId,
    visibility: f32,
    show: bool,
    label: SharedString,
    style: &StyleRefinement,
    renderer: Option<Box<dyn FnOnce(Button) -> Button>>,
    state: WeakEntity<MessageScrollerState>,
    cx: &App,
) -> Div {
    let tokens = cx.theme().semantic_tokens();
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom(rems(0.5 + visibility * 0.5))
        .flex()
        .justify_center()
        .opacity(visibility)
        .child(
            // No explicit width or height: Button sizes an icon-only button
            // as a square on its own, and a renderer that adds a label or
            // another semantic size must be able to change the layout.
            Button::new((root_id.clone(), "jump-to-latest"))
                .secondary()
                .icon(IconName::ArrowDown)
                .tooltip(label)
                .rounded(cx.theme().radius_full())
                .border_1()
                .border_color(tokens.colors.border)
                .bg(tokens.colors.background)
                .text_color(tokens.colors.foreground)
                .refine_style(style)
                .on_click(move |_, _, cx| {
                    let _ = state.update(cx, |state, cx| state.scroll_to_end(cx));
                })
                .when_some(renderer, |button, renderer| renderer(button))
                .when(!show, |button| button.disabled(true)),
        )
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
    // Bisim: where a renderer's button is drawn.
    ///
    /// The callback is called once, so a button it adjusts is drawn in the
    /// view holding the scroller, and that view renders again on each frame
    /// the button comes in or leaves; the built-in button is drawn in a view
    /// of its own.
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
        // Bisim: the chrome is drawn in views of its own
        // (`MessageScrollerChrome`), and this render reads nothing of the
        // list's scroll for it. An app's jump button renderer is called
        // once, so the button it draws is drawn here, where it is built,
        // as before.
        let draws_jump_button = self.jump_button && self.jump_button_renderer.is_some();
        let spec = ChromeSpec {
            root_id: root_id.clone(),
            owner: window.current_view(),
            scrollbar: self.scrollbar,
            scrollbar_placement: self.scrollbar_placement,
            bottom_fade: self.bottom_fade,
            jump_button: self.jump_button && !draws_jump_button,
            jump_button_label: self.jump_button_label.clone(),
            jump_button_style: self.jump_button_style.clone(),
            jump_button_transition: self.jump_button_transition,
        };
        let (list_state, [viewport_chrome, jump_button_chrome], spec_changed) = {
            let state = self.state.read(cx);
            (
                state.list_state.clone(),
                state.chrome.clone(),
                state.chrome_spec.as_deref() != Some(&spec),
            )
        };
        // Written only when it changed: the chrome reads it.
        if spec_changed {
            let spec = Rc::new(spec);
            self.state
                .update(cx, |state, _| state.chrome_spec = Some(spec));
        }
        // Bisim: an app's jump button, drawn here: whether it shows, and how
        // far in it is.
        let jump_button_shown = draws_jump_button.then(|| {
            let scrolled_up = {
                let state = self.state.read(cx);
                let scrolled_up = state.is_scrolled_up();
                // What is shown, which a gliding list's scroll compares.
                state.shown_scrolled_up.set(scrolled_up);
                scrolled_up
            };
            let visibility = transition(
                (root_id.clone(), "jump-button-visibility"),
                if scrolled_up { 1. } else { 0. },
                Transition::new(self.jump_button_transition),
                window,
                cx,
            );
            (scrolled_up, visibility)
        });
        let row_style = self.row_style;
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
            // Bisim: the bottom fade and the scrollbar, a scrollbar placed by
            // the caller, else the theme's, are drawn in a view of their own
            // over the rows (`ChromePart::Viewport`).
            .when(self.scrollbar || self.bottom_fade.is_some(), |this| {
                this.child(viewport_chrome)
            })
            .refine_style(&self.content_style);

        div()
            .id(root_id.clone())
            .relative()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .child(viewport)
            // Bisim: the jump button, drawn in a view of its own, which also
            // keeps what is shown when the button is off; or an app's, drawn
            // here.
            .map(|this| match jump_button_shown {
                None => this.child(jump_button_chrome),
                Some((_, visibility)) if visibility <= 0. => this,
                Some((scrolled_up, visibility)) => this.child(jump_button(
                    &root_id,
                    visibility,
                    scrolled_up,
                    self.jump_button_label,
                    &self.jump_button_style,
                    self.jump_button_renderer,
                    self.state.downgrade(),
                    cx,
                )),
            })
            .refine_style(&self.style)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Sizable as _;
    // Bisim: for the tests of the smooth wheel below.
    use std::cell::RefCell;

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
    fn a_pixel_step_leaves_the_tail_and_a_page_back_to_the_end_follows_it_again(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(crate::init);
        let state = cx.new(|cx| MessageScrollerState::new(30, cx));
        let (_, cx) = cx.add_window_view({
            let state = state.clone();
            move |_, _| ScrollerHarness { state }
        });
        draw_window(cx);
        let tail = scrolled(&state, cx);
        let step = |distance, cx: &mut gpui::VisualTestContext| {
            cx.update(|window, cx| {
                state.update(cx, |state, cx| state.scroll_by(px(distance), window, cx))
            });
            draw_window(cx);
            next_frame(cx);
        };

        step(-40., cx);
        assert_eq!(scrolled(&state, cx), tail - 40.);
        assert!(cx.update(|_, cx| state.read(cx).is_scrolled_up()));
        step(-240., cx);
        step(72., cx);
        assert_eq!(scrolled(&state, cx), tail - 208.);
        step(240., cx);
        assert_eq!(scrolled(&state, cx), tail);
        assert!(cx.update(|_, cx| state.read(cx).is_following_tail()));
        assert!(!cx.update(|_, cx| state.read(cx).is_scrolled_up()));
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

    // Bisim: the scroller's chrome (its scrollbar, jump button and bottom
    // fade) drawn in views of its own.

    /// A transcript as the chrome tests draw it: rows of 40 px, each in a
    /// colour of its own, over an opaque background, as a scroll layer
    /// needs, with the scrollbar, the jump button and the bottom fade. It
    /// counts its renders and keeps the rows it rendered.
    struct ChromeHarness {
        state: Entity<MessageScrollerState>,
        placement: Option<ScrollbarPlacement>,
        jump_button_renderer: bool,
        renders: Rc<Cell<usize>>,
        rows: Rc<RefCell<Vec<usize>>>,
    }

    impl gpui::Render for ChromeHarness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            let rows = self.rows.clone();
            div().size(px(400.)).bg(gpui::white()).child(
                MessageScroller::new("messages", self.state.clone(), move |ix, _, _| {
                    rows.borrow_mut().push(ix);
                    div().h(px(40.)).bg(gpui::rgb(0x100000 + ix as u32 * 0x10))
                })
                .with_bottom_fade(gpui::white())
                .when_some(self.placement, |this, placement| {
                    this.scrollbar_placement(placement)
                })
                .when(self.jump_button_renderer, |this| {
                    this.with_jump_button_renderer(|button| button.large())
                }),
            )
        }
    }

    /// A [`ChromeHarness`], its state and counts.
    struct ChromeScroller {
        harness: Entity<ChromeHarness>,
        state: Entity<MessageScrollerState>,
        renders: Rc<Cell<usize>>,
        rows: Rc<RefCell<Vec<usize>>>,
    }

    impl ChromeScroller {
        /// The highest row rendered since the `from`th row rendered.
        fn highest_row_since(&self, from: usize) -> Option<usize> {
            self.rows.borrow()[from..].iter().copied().max()
        }
    }

    /// GPUI Kit with the smooth wheel and scrollbars shown as `mode` says.
    fn chrome_setup(cx: &mut gpui::TestAppContext, mode: crate::scroll::ScrollbarMode) {
        cx.update(|cx| {
            crate::init(cx);
            cx.set_global(gpui::WheelScrolling::Smooth);
            crate::Theme::set_scrollbar_mode(mode, cx);
        });
    }

    /// Opens a window with a [`ChromeHarness`] of 30 rows, at the live end.
    fn open_chrome(
        cx: &mut gpui::TestAppContext,
        placement: Option<ScrollbarPlacement>,
        jump_button_renderer: bool,
    ) -> (ChromeScroller, &mut gpui::VisualTestContext) {
        let state = cx.new(|cx| MessageScrollerState::new(30, cx));
        let renders = Rc::new(Cell::new(0));
        let rows = Rc::new(RefCell::new(Vec::new()));
        let (harness, cx) = cx.add_window_view({
            let (state, renders, rows) = (state.clone(), renders.clone(), rows.clone());
            move |_, _| ChromeHarness {
                state,
                placement,
                jump_button_renderer,
                renders,
                rows,
            }
        });
        draw_window(cx);
        (
            ChromeScroller {
                harness,
                state,
                renders,
                rows,
            },
            cx,
        )
    }

    /// What a frame [`chrome_frame`] delivered did.
    #[derive(Debug, Clone, Copy)]
    struct ChromeFrame {
        /// The callbacks that waited for the frame.
        waited: usize,
        /// Whether the window was drawn, and how many scroll layers it
        /// composited.
        drawn: u64,
        composited: u64,
        /// The renders of the view holding the transcript, and of its rows.
        renders: usize,
        rows: usize,
        /// How far the transcript is scrolled after it.
        scrolled: f32,
    }

    /// Lets a frame's time pass and delivers the frame as the platform does:
    /// what waits for it runs, then the window is drawn if anything changed,
    /// and is not drawn again on top.
    fn chrome_frame(scroller: &ChromeScroller, cx: &mut gpui::VisualTestContext) -> ChromeFrame {
        let stats = |cx: &mut gpui::VisualTestContext| cx.update(|window, _| window.layout_stats());
        let before = stats(cx);
        let (renders, rows) = (scroller.renders.get(), scroller.rows.borrow().len());
        cx.executor().advance_clock(FRAME);
        let waited = cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        let after = stats(cx);
        ChromeFrame {
            waited,
            drawn: after.frames - before.frames,
            composited: after.layer_frames_composited - before.layer_frames_composited,
            renders: scroller.renders.get() - renders,
            rows: scroller.rows.borrow().len() - rows,
            scrolled: scrolled(&scroller.state, cx),
        }
    }

    /// The quads the last frame painted, in the harness's pixels: from the
    /// top left of its 400 px background, wherever a mirrored window put it.
    fn painted(cx: &mut gpui::VisualTestContext) -> Vec<gpui::Bounds<gpui::Pixels>> {
        let origin = harness_origin(cx);
        painted_in_window(cx)
            .into_iter()
            .map(|bounds| gpui::Bounds::new(bounds.origin - origin, bounds.size))
            .collect()
    }

    /// The quads the last frame painted, in the window's pixels.
    fn painted_in_window(cx: &mut gpui::VisualTestContext) -> Vec<gpui::Bounds<gpui::Pixels>> {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .map(|quad| {
                    let bounds = quad.bounds;
                    gpui::Bounds::new(
                        gpui::point(
                            px(bounds.origin.x.as_f32() / scale),
                            px(bounds.origin.y.as_f32() / scale),
                        ),
                        gpui::size(
                            px(bounds.size.width.as_f32() / scale),
                            px(bounds.size.height.as_f32() / scale),
                        ),
                    )
                })
                .collect()
        })
    }

    /// Where the harness's background stands in the window: a mirrored
    /// window puts it on its right.
    fn harness_origin(cx: &mut gpui::VisualTestContext) -> gpui::Point<gpui::Pixels> {
        painted_in_window(cx)
            .into_iter()
            .find(|bounds| bounds.size == gpui::size(px(400.), px(400.)))
            .expect("the harness's background")
            .origin
    }

    /// The scrollbar's thumb as the last frame painted it: narrow, and
    /// shorter than its track.
    fn thumb(cx: &mut gpui::VisualTestContext) -> Option<gpui::Bounds<gpui::Pixels>> {
        painted(cx).into_iter().rfind(|bounds| {
            bounds.size.width < px(20.)
                && bounds.size.height > px(20.)
                && bounds.size.height < px(380.)
        })
    }

    /// The jump button as the last frame painted it: about as wide as high,
    /// in the middle of the 400 px transcript.
    fn jump_button_bounds(cx: &mut gpui::VisualTestContext) -> Option<gpui::Bounds<gpui::Pixels>> {
        painted(cx).into_iter().rfind(|bounds| {
            let (width, height) = (bounds.size.width, bounds.size.height);
            width > px(16.)
                && width < px(64.)
                && height > px(16.)
                && height < px(64.)
                && (bounds.center().x - px(200.)).abs() < px(1.)
        })
    }

    /// The scrollbar fading in, and the jump button and the bottom fade
    /// coming in, ask for animation frames as a glide leaves the live end.
    /// Drawn in views of their own, their frames do not render the view
    /// holding the transcript again: the list stays on its scroll layer
    /// through the glide (each frame after the two that promote it
    /// composites it), and a frame in which only they move renders neither
    /// that view nor a row.
    #[gpui::test]
    fn the_chrome_animates_in_views_of_its_own(cx: &mut gpui::TestAppContext) {
        if gpui_base::ScrollBounce::enabled_by_default() {
            return;
        }
        chrome_setup(cx, crate::scroll::ScrollbarMode::Hover);
        let (scroller, cx) = open_chrome(cx, None, false);
        for _ in 0..3 {
            chrome_frame(&scroller, cx);
        }
        assert!(!cx.update(|_, cx| scroller.state.read(cx).is_scrolled_up()));

        let start = scrolled(&scroller.state, cx);
        notch(cx, 3.);
        let frames: Vec<ChromeFrame> = (0..16).map(|_| chrome_frame(&scroller, cx)).collect();
        let mut last = start;
        let moving: Vec<usize> = (0..frames.len())
            .filter(|ix| {
                let moved = frames[*ix].scrolled != last;
                last = frames[*ix].scrolled;
                moved
            })
            .collect();
        assert!(
            (frames[frames.len() - 1].scrolled - (start - 100.)).abs() < 0.01,
            "a notch up glides 100 px: {frames:?}"
        );
        assert!(moving.len() >= 8, "{moving:?}");
        for ix in &moving[2..] {
            assert_eq!(
                frames[*ix].composited, 1,
                "glide frame {ix} composites the list: {frames:?}"
            );
        }
        assert!(cx.update(|_, cx| scroller.state.read(cx).is_scrolled_up()));

        // The frames after the glide, before hover is drawn again 110 ms
        // after it (the GPUI fork's hover freeze): the chrome still moves.
        let settled = moving[moving.len() - 1];
        let chrome_only: Vec<&ChromeFrame> = frames[settled + 1..]
            .iter()
            .take(5)
            .filter(|frame| frame.waited > 0 && frame.drawn > 0)
            .collect();
        assert!(!chrome_only.is_empty(), "the chrome moves on: {frames:?}");
        for frame in chrome_only {
            assert_eq!(
                (frame.renders, frame.rows),
                (0, 0),
                "a frame of the chrome alone renders nothing else: {frames:?}"
            );
        }
    }

    /// The scrollbar stands where patch D puts it, in a window the GPUI fork
    /// mirrors as in one it does not: on the theme's side, or on the side
    /// the scroller was given.
    #[gpui::test]
    fn the_scrollbar_stands_on_its_placements_side_in_a_mirrored_window(
        cx: &mut gpui::TestAppContext,
    ) {
        chrome_setup(cx, crate::scroll::ScrollbarMode::Always);
        for (direction, theme, own, left) in [
            (
                gpui::LayoutDirection::Ltr,
                ScrollbarPlacement::BottomRight,
                None,
                false,
            ),
            (
                gpui::LayoutDirection::Rtl,
                ScrollbarPlacement::BottomLeft,
                None,
                true,
            ),
            (
                gpui::LayoutDirection::Rtl,
                ScrollbarPlacement::BottomLeft,
                Some(ScrollbarPlacement::BottomRight),
                false,
            ),
            (
                gpui::LayoutDirection::Ltr,
                ScrollbarPlacement::BottomRight,
                Some(ScrollbarPlacement::BottomLeft),
                true,
            ),
        ] {
            cx.update(|cx| crate::Theme::update(cx, |t| t.scrollbar_placement = theme));
            let (scroller, cx) = open_chrome(cx, own, false);
            cx.update(|window, _| window.set_layout_direction(direction));
            chrome_frame(&scroller, cx);
            let thumb = thumb(cx).expect("a thumb");
            let case = format!("{direction:?}, theme {theme:?}, own {own:?}: {thumb:?}");
            if left {
                assert!(thumb.left() < px(10.), "on the left: {case}");
            } else {
                assert!(thumb.right() > px(390.), "on the right: {case}");
            }
        }

        // A scroller built again with another placement moves its scrollbar.
        let (scroller, cx) = open_chrome(cx, Some(ScrollbarPlacement::BottomLeft), false);
        chrome_frame(&scroller, cx);
        assert!(thumb(cx).expect("a thumb").left() < px(10.));
        cx.update(|_, cx| {
            scroller.harness.update(cx, |harness, cx| {
                harness.placement = Some(ScrollbarPlacement::BottomRight);
                cx.notify();
            })
        });
        chrome_frame(&scroller, cx);
        let thumb = thumb(cx).expect("a thumb");
        assert!(thumb.right() > px(390.), "moved to the right: {thumb:?}");
    }

    /// The jump button still jumps to the latest row, drawn by the chrome or,
    /// with a renderer of the app's, by the scroller itself.
    #[gpui::test]
    fn the_jump_button_jumps_to_the_latest_row(cx: &mut gpui::TestAppContext) {
        chrome_setup(cx, crate::scroll::ScrollbarMode::Hover);
        for renderer in [false, true] {
            let (scroller, cx) = open_chrome(cx, None, renderer);
            cx.update(|_, cx| {
                scroller
                    .state
                    .update(cx, |state, cx| state.scroll_to_item(10, cx))
            });
            // Long enough for the button to come in.
            for _ in 0..16 {
                chrome_frame(&scroller, cx);
            }
            assert!(cx.update(|_, cx| scroller.state.read(cx).is_scrolled_up()));
            let button = jump_button_bounds(cx).expect("the jump button");
            let at = harness_origin(cx) + button.center();
            cx.simulate_click(at, gpui::Modifiers::none());
            for _ in 0..3 {
                chrome_frame(&scroller, cx);
            }
            let (scrolled_up, following) = cx.update(|_, cx| {
                let state = scroller.state.read(cx);
                (state.is_scrolled_up(), state.is_following_tail())
            });
            assert!(
                !scrolled_up && following,
                "renderer {renderer}: at the latest row"
            );
        }
    }

    /// The rows the last frame painted, by where their tops stand: 40 px
    /// high and about as wide as the transcript.
    fn painted_rows(cx: &mut gpui::VisualTestContext) -> Vec<gpui::Pixels> {
        let mut tops: Vec<gpui::Pixels> = painted(cx)
            .into_iter()
            .filter(|bounds| bounds.size.height == px(40.) && bounds.size.width > px(300.))
            .map(|bounds| bounds.top())
            .collect();
        tops.sort_by(|a, b| a.partial_cmp(b).unwrap());
        tops
    }

    /// Where the rows painted stand within the distance from one row to the
    /// next, given how far the transcript is scrolled: the same on every
    /// frame that draws the transcript where its offset puts it.
    fn row_phase(tops: &[gpui::Pixels], scrolled: f32) -> f32 {
        let pitch = (tops[1] - tops[0]).as_f32();
        (tops[0].as_f32() + scrolled).rem_euclid(pitch)
    }

    /// Under the smooth wheel the thumb moves on each frame of a glide, and
    /// dragging it during one ends the glide and moves the transcript: on
    /// each frame of the drag, drawn on its own, the rows stand where the
    /// thumb put them, the list shows rows it had not shown, and stays where
    /// the thumb left it.
    #[gpui::test]
    fn a_thumb_drag_moves_the_rows_and_ends_a_glide(cx: &mut gpui::TestAppContext) {
        if gpui_base::ScrollBounce::enabled_by_default() {
            return;
        }
        chrome_setup(cx, crate::scroll::ScrollbarMode::Always);
        let (scroller, cx) = open_chrome(cx, None, false);
        let at_row_five = scroller.rows.borrow().len();
        cx.update(|_, cx| {
            scroller
                .state
                .update(cx, |state, cx| state.scroll_to_item(5, cx))
        });
        for _ in 0..16 {
            chrome_frame(&scroller, cx);
        }
        let shown = scroller
            .highest_row_since(at_row_five)
            .expect("the rows from row 5");
        let phase = row_phase(&painted_rows(cx), scrolled(&scroller.state, cx));

        notch(cx, 3.);
        let mut thumb_top = thumb(cx).expect("a thumb").top();
        for frame in 0..3 {
            let moved = chrome_frame(&scroller, cx);
            let top = thumb(cx).expect("a thumb").top();
            assert!(
                top < thumb_top,
                "frame {frame}: the thumb follows the glide up: {top:?}, {moved:?}"
            );
            thumb_top = top;
        }

        let grab = harness_origin(cx) + thumb(cx).expect("a thumb").center();
        let from = scrolled(&scroller.state, cx);
        let before_drag = scroller.rows.borrow().len();
        cx.simulate_mouse_move(grab, None, gpui::Modifiers::none());
        cx.simulate_mouse_down(grab, gpui::MouseButton::Left, gpui::Modifiers::none());
        // The thumb dragged 30 px a frame, each frame drawn on its own.
        let mut to = grab;
        for step in 0..5 {
            to = to + gpui::point(px(0.), px(30.));
            cx.executor().advance_clock(FRAME);
            cx.simulate_mouse_move(to, gpui::MouseButton::Left, gpui::Modifiers::none());
            let frame = chrome_frame(&scroller, cx);
            let tops = painted_rows(cx);
            let now = row_phase(&tops, frame.scrolled);
            assert!(
                (now - phase).abs() < 0.5,
                "step {step}: the rows where the thumb put them: {tops:?}, {frame:?}"
            );
        }
        cx.simulate_mouse_up(to, gpui::MouseButton::Left, gpui::Modifiers::none());
        let dragged = scrolled(&scroller.state, cx);
        assert!(dragged > from + 300., "dragged down: {from} to {dragged}");
        let rows = scroller.highest_row_since(before_drag);
        assert!(
            rows.is_some_and(|row| row > shown + 3),
            "the rows it shows now: {rows:?}, before {shown}"
        );
        let dropped = harness_origin(cx) + thumb(cx).expect("a thumb").center();
        assert!(
            dropped.y > grab.y + px(100.),
            "the thumb where it was dragged: {grab:?} to {dropped:?}"
        );
        for _ in 0..16 {
            let frame = chrome_frame(&scroller, cx);
            assert_eq!(frame.scrolled, dragged, "the glide ended: {frame:?}");
        }
    }
}
