use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gpui::{
    Anchor, AnyElement, App, Axis, Bounds, Context, DismissEvent, Element, ElementId, Entity,
    FocusHandle, Focusable, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId,
    InteractiveElement, IntoElement, LayoutId, LongPressEvent, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Point, Position, Style, StyleRefinement, Styled, Subscription,
    TouchPhase, Window, anchored, deferred, div, px,
};

use crate::{input::AnyInputState, menu::PopupMenu, root::WindowState};

/// A extension trait for adding a context menu to an element.
pub trait ContextMenuExt: InteractiveElement + ParentElement + Styled {
    /// Add a context menu to the element.
    ///
    /// This will changed the element to be `relative` positioned, and add a child `ContextMenu` element.
    /// Because the `ContextMenu` element is positioned `absolute`, it will not affect the layout of the parent element.
    #[track_caller]
    fn context_menu(
        mut self,
        f: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> ContextMenu<Self>
    where
        Self: Sized,
    {
        // The ID must be stable across renders, otherwise the element state
        // (open menu) is lost on every re-render.
        let caller = std::panic::Location::caller();
        let id = self
            .interactivity()
            .element_id
            .clone()
            .map(|id| ElementId::Name(format!("context-menu-{:?}", id).into()))
            .unwrap_or_else(|| ElementId::CodeLocation(*caller));
        ContextMenu::new(id, self).menu(f)
    }
}

impl<E: InteractiveElement + ParentElement + Styled> ContextMenuExt for E {}

/// A context menu that can be shown on right-click.
pub struct ContextMenu<E: ParentElement + Styled + Sized> {
    id: ElementId,
    element: Option<E>,
    menu: Option<Rc<MenuBuilder>>,
    // This is not in use, just for style refinement forwarding.
    _ignore_style: StyleRefinement,
    anchor: Anchor,
}

impl<E: ParentElement + Styled> ContextMenu<E> {
    /// Create a new context menu with the given ID.
    pub fn new(id: impl Into<ElementId>, element: E) -> Self {
        Self {
            id: id.into(),
            element: Some(element),
            menu: None,
            anchor: Anchor::TopLeft,
            _ignore_style: StyleRefinement::default(),
        }
    }

    /// Build the context menu using the given builder function.
    #[must_use]
    fn menu<F>(mut self, builder: F) -> Self
    where
        F: Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    {
        self.menu = Some(Rc::new(builder));
        self
    }

    fn with_element_state<R>(
        &mut self,
        id: &GlobalElementId,
        window: &mut Window,
        cx: &mut App,
        f: impl FnOnce(&mut Self, &mut ContextMenuState, &mut Window, &mut App) -> R,
    ) -> R {
        window.with_optional_element_state::<ContextMenuState, _>(
            Some(id),
            |element_state, window| {
                let mut element_state = element_state.unwrap().unwrap_or_default();
                let result = f(self, &mut element_state, window, cx);
                (result, Some(element_state))
            },
        )
    }
}

impl<E: ParentElement + Styled> ParentElement for ContextMenu<E> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        if let Some(element) = &mut self.element {
            element.extend(elements);
        }
    }
}

impl<E: ParentElement + Styled> Styled for ContextMenu<E> {
    fn style(&mut self) -> &mut StyleRefinement {
        if let Some(element) = &mut self.element {
            element.style()
        } else {
            &mut self._ignore_style
        }
    }
}

struct ContextMenuSharedState {
    menu_view: Option<Entity<PopupMenu>>,
    /// Kept while open so replacing the menu preserves its input's selection
    /// after the input has left the focused-input registry.
    selection_input: Option<AnyInputState>,
    open: bool,
    position: Point<Pixels>,
    /// Registered on this element's dispatch node every frame and never
    /// focused, so the menu can resolve its shortcut hints against the
    /// trigger's key contexts on the frame it opens: GPUI looks a handle up in
    /// the previously rendered frame, where the menu's own element is not yet.
    trigger_focus_handle: Option<FocusHandle>,
    _subscription: Option<Subscription>,
}

pub struct ContextMenuState {
    element: Option<AnyElement>,
    /// Whether this trigger draws the open menu this frame.
    ///
    /// Triggers without an `ElementId` fall back to their code location, so
    /// rows rendered from one call site share the element state and all see
    /// the menu as open. Only the trigger that was pressed draws it: stacked
    /// copies of one `PopupMenu` share an item's pending-click state, and the
    /// covered copies clear it on mouse up before the visible one fires.
    draws_menu: Rc<Cell<bool>>,
    shared_state: Rc<RefCell<ContextMenuSharedState>>,
}

impl Default for ContextMenuState {
    fn default() -> Self {
        Self {
            element: None,
            draws_menu: Rc::default(),
            shared_state: Rc::new(RefCell::new(ContextMenuSharedState {
                menu_view: None,
                selection_input: None,
                open: false,
                position: Default::default(),
                trigger_focus_handle: None,
                _subscription: None,
            })),
        }
    }
}

/// The deferred menu layer of one trigger.
///
/// Every trigger that shares the open state carries one, but only the trigger
/// whose bounds contain the press builds and lays out the menu, so an open
/// menu is rendered once per frame rather than once per row.
struct DeferredMenu {
    draws: Rc<Cell<bool>>,
    menu_view: Entity<PopupMenu>,
    position: Point<Pixels>,
    anchor: Anchor,
    /// Bisim: placed as the web's `ContextMenu` places one, under an app's
    /// glass (`crate::styled::web_look`).
    web_look: bool,
    menu: Option<AnyElement>,
}

/// Bisim: how far inside the window the web's `ContextMenu` keeps a menu.
const WEB_WINDOW_MARGIN: Pixels = px(8.);

/// Bisim: where the web's `ContextMenu` puts the top of a menu `height` tall
/// opened at a pointer `y` down a window `window_height` tall: under the
/// pointer where it fits 8px inside the window, else above it where that
/// fits, else at the window's foot, 8px inside it and over the pointer; never
/// nearer the window's top than 8px.
fn web_menu_top(y: Pixels, height: Pixels, window_height: Pixels) -> Pixels {
    let top = if y + height <= window_height - WEB_WINDOW_MARGIN {
        y
    } else if y - height >= WEB_WINDOW_MARGIN {
        y - height
    } else {
        window_height - height - WEB_WINDOW_MARGIN
    };
    top.max(WEB_WINDOW_MARGIN)
}

impl DeferredMenu {
    fn build_menu(&self, window: &mut Window, cx: &mut App) -> AnyElement {
        // Bisim: under an app's glass, where the menu goes up and down is
        // worked out from its height, as the web's `ContextMenu` works it
        // out, and that is known once it has been drawn: on the frame it
        // opens on it is laid out unseen, and shown on the next.
        let drawn_height = self.menu_view.read(cx).drawn_height();
        let unseen = self.web_look && drawn_height.is_none();
        if unseen {
            // Drawn again as soon as this frame is done, now measured.
            let view = window.current_view();
            cx.defer(move |cx| cx.notify(view));
        }
        let mut surface = div()
            .w(window.bounds().size.width)
            .h(window.bounds().size.height);
        if unseen {
            surface = surface.opacity(0.);
        }
        deferred(
            anchored().child(
                surface
                    .on_scroll(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child({
                        let menu = anchored();
                        // Bisim: under an app's glass, as the web's
                        // `ContextMenu` places one: its top where
                        // `web_menu_top` puts it (above the pointer near the
                        // window's foot, at the foot where neither side has
                        // room), and hung from the pointer's far side across,
                        // so that it turns to the pointer's other side where
                        // its own has no room (toward the end near the start
                        // edge in Persian). GPUI Kit's own slides it along
                        // the window's edge, over the pointer.
                        let menu = if self.web_look {
                            let top = web_menu_top(
                                self.position.y,
                                drawn_height.unwrap_or_default(),
                                window.viewport_size().height,
                            );
                            menu.attach(
                                Bounds::new(
                                    gpui::point(self.position.x, top),
                                    gpui::Size::default(),
                                ),
                                // The same side up and down as the anchor,
                                // so the menu is never turned that way again.
                                self.anchor.other_side_along(Axis::Horizontal),
                            )
                        } else {
                            menu.position(self.position)
                        };
                        menu.snap_to_window_with_margin(px(8.))
                            .anchor(self.anchor)
                            .child(self.menu_view.clone())
                    }),
            ),
        )
        .with_priority(gpui_base::POPUP_PRIORITY)
        .into_any()
    }
}

impl Element for DeferredMenu {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        // An empty absolute placeholder, where the menu's `anchored` root used
        // to sit, so the trigger's own layout is unchanged.
        let style = Style {
            position: Position::Absolute,
            ..Style::default()
        };
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if !self.draws.get() {
            return;
        }
        let mut menu = self.build_menu(window, cx);
        menu.prepaint_as_root(bounds.origin, window.viewport_size().into(), window, cx);
        self.menu = Some(menu);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(menu) = &mut self.menu {
            menu.paint(window, cx);
        }
    }
}

impl<E: ParentElement + Styled + IntoElement + 'static> Element for ContextMenu<E> {
    type RequestLayoutState = ContextMenuState;
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, Self::RequestLayoutState) {
        // At the pointer, the menu opens toward the end edge.
        let anchor = gpui_base::logical_anchor(self.anchor, gpui_base::LayoutDirection::global(cx));

        self.with_element_state(
            id.unwrap(),
            window,
            cx,
            |this, state: &mut ContextMenuState, window, cx| {
                let (position, open) = {
                    let shared_state = state.shared_state.borrow();
                    (shared_state.position, shared_state.open)
                };
                state
                    .shared_state
                    .borrow_mut()
                    .trigger_focus_handle
                    .get_or_insert_with(|| cx.focus_handle());
                let menu_view = state.shared_state.borrow().menu_view.clone();
                let draws_menu = Rc::new(Cell::new(false));
                let menu_element = menu_view
                    .filter(|menu| open && !menu.read(cx).is_empty())
                    .map(|menu_view| DeferredMenu {
                        draws: draws_menu.clone(),
                        menu_view,
                        position,
                        anchor,
                        web_look: crate::styled::web_look(cx),
                        menu: None,
                    });

                let mut element = this
                    .element
                    .take()
                    .expect("Element should exists.")
                    .children(menu_element)
                    .into_any_element();

                let layout_id = element.request_layout(window, cx);

                (
                    layout_id,
                    ContextMenuState {
                        element: Some(element),
                        draws_menu,
                        shared_state: state.shared_state.clone(),
                    },
                )
            },
        )
    }

    fn prepaint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: gpui::Bounds<gpui::Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        if let Some(trigger_focus) = request_layout
            .shared_state
            .borrow()
            .trigger_focus_handle
            .as_ref()
        {
            window.set_focus_handle(trigger_focus, cx);
        }
        let position = request_layout.shared_state.borrow().position;
        request_layout.draws_menu.set(bounds.contains(&position));
        if let Some(element) = &mut request_layout.element {
            element.prepaint(window, cx);
        }
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: gpui::Bounds<gpui::Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let builder = self.menu.clone();
        let shared_state = request_layout.shared_state.clone();

        // A finger has no right button, so a long press opens the menu. This
        // listener goes in before the children paint, so an input inside the
        // trigger claims its long press first. Rich-text selection is handled
        // by the window layer, which runs later; yield over its text geometry.
        window.on_mouse_event({
            let shared_state = shared_state.clone();
            let builder = builder.clone();
            let hitbox = hitbox.clone();
            move |event: &LongPressEvent, phase, window, cx| {
                if phase.bubble()
                    && event.phase == TouchPhase::Started
                    && !window.default_prevented()
                    && hitbox.is_hovered(window)
                    && !gpui_base::TextSelection::is_selectable_at(event.start_position, window, cx)
                {
                    window.prevent_default();
                    open_menu(&shared_state, &builder, event.start_position, window, cx);
                }
            }
        });

        // Bisim: register on the trigger's dispatch node. Only the focused
        // branch gets this event, with a nested row before its list.
        if crate::styled::web_look(cx) && builder.is_some() {
            let shared_state = shared_state.clone();
            let builder = builder.clone();
            window.on_key_event(move |event: &gpui::KeyDownEvent, phase, window, cx| {
                if !phase.bubble() || event.is_held || !menu_key(&event.keystroke) {
                    return;
                }
                let state = shared_state.borrow();
                if state.open
                    || !state
                        .trigger_focus_handle
                        .as_ref()
                        .is_some_and(|trigger| trigger.contains_focused(window, cx))
                {
                    return;
                }
                drop(state);
                let caret =
                    WindowState::try_update(window, cx, |state, _, _| state.focused_input.clone())
                        .flatten()
                        .filter(|input| input.focus_handle(cx).is_focused(window))
                        .and_then(|input| menu_caret(&input, cx));
                let rtl = gpui_base::LayoutDirection::global(cx).is_rtl();
                if let Some(position) = menu_position(bounds, caret, rtl) {
                    cx.stop_propagation();
                    open_menu(&shared_state, &builder, position, window, cx);
                }
            });
        }

        // Register before child paint so bubbling reaches the innermost
        // trigger first, after its input has had a chance to take focus.
        let hitbox = hitbox.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase.bubble() && event.button == MouseButton::Right && hitbox.is_hovered(window) {
                cx.stop_propagation();
                open_menu(&shared_state, &builder, event.position, window, cx);
            }
        });

        if let Some(element) = &mut request_layout.element {
            element.paint(window, cx);
        }
    }
}

fn menu_key(key: &gpui::Keystroke) -> bool {
    (key.key == "menu" && !key.modifiers.modified())
        || (key.key == "f10" && key.modifiers == gpui::Modifiers::shift())
}

fn menu_caret(input: &AnyInputState, cx: &App) -> Option<Point<Pixels>> {
    let caret = match input {
        AnyInputState::Input(state) => state.read(cx).prepaint_caret_geometry(),
        AnyInputState::Textarea(state) => state.read(cx).prepaint_caret_geometry(),
        AnyInputState::Editor(state) => state.read(cx).prepaint_caret_geometry(),
        AnyInputState::Otp(_) => None,
    }?;
    let bounds = caret.cursor_bounds();
    Some(gpui::point(
        bounds.left(),
        bounds.bottom() + caret.scroll_offset().y,
    ))
}

// The bottom and right edges are exclusive. Stay inside the trigger so
// rows sharing a call site only paint the menu at its owner.
fn menu_position(
    bounds: Bounds<Pixels>,
    caret: Option<Point<Pixels>>,
    rtl: bool,
) -> Option<Point<Pixels>> {
    if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
        return None;
    }
    let right = (bounds.right() - px(1.)).max(bounds.left());
    let bottom = (bounds.bottom() - px(1.)).max(bounds.top());
    let start = if rtl { right } else { bounds.left() };
    Some(match caret {
        Some(point) => gpui::point(
            point.x.clamp(bounds.left(), right),
            point.y.clamp(bounds.top(), bottom),
        ),
        None => gpui::point(start, bottom),
    })
}

type MenuBuilder = dyn Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu;

/// Builds the menu and shows it at `position`.
fn open_menu(
    shared_state: &Rc<RefCell<ContextMenuSharedState>>,
    builder: &Option<Rc<MenuBuilder>>,
    position: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    // Capture the focused element to restore focus to on dismiss.
    // If focus is still on the previous menu, keep its captured focus.
    let previous_focus_handle = window.focused(cx).and_then(|focused| {
        let shared_state = shared_state.borrow();
        match shared_state.menu_view.as_ref() {
            Some(menu) if menu.read(cx).focus_handle == focused => {
                menu.read(cx).previous_focus_handle.clone()
            }
            _ => Some(focused),
        }
    });

    // Retain the old menu's owner before clearing replacement state.
    let previous_selection_input = {
        let state = shared_state.borrow();
        let menu_focused = state.menu_view.as_ref().is_some_and(|menu| {
            let focus = menu.focus_handle(cx);
            focus.is_focused(window) || focus.contains_focused(window, cx)
        });
        state
            .selection_input
            .as_ref()
            .filter(|input| menu_focused || input.focus_handle(cx).is_focused(window))
            .cloned()
    };
    {
        let mut shared_state = shared_state.borrow_mut();
        // Clear any existing menu view to allow immediate replacement
        // Set the new position and open the menu
        shared_state.menu_view = None;
        shared_state.selection_input = None;
        shared_state._subscription = None;
        shared_state.position = position;
        shared_state.open = true;
    }

    // Use defer to build the menu in the next frame, avoiding race conditions
    window.defer(cx, {
        let shared_state = shared_state.clone();
        let builder = builder.clone();
        move |window, cx| {
            // Resolve after pointer dispatch: the inner input has
            // now taken focus and published its state, even if it
            // was unfocused in the last rendered frame.
            let selection_input =
                WindowState::try_update(window, cx, |state, _, _| state.focused_input.clone())
                    .flatten()
                    .filter(|input| input.focus_handle(cx).is_focused(window))
                    .or(previous_selection_input);
            let menu = PopupMenu::build(window, cx, move |menu, window, cx| {
                let Some(build) = &builder else {
                    return menu;
                };
                build(menu, window, cx)
            });
            let trigger_focus_handle = shared_state.borrow().trigger_focus_handle.clone();
            menu.update(cx, |menu, cx| {
                menu.set_trigger_focus(trigger_focus_handle, cx);
                menu.set_previous_focus(previous_focus_handle, cx);
                // Bisim: drawn as the web's `ContextMenu` under an app's glass.
                menu.set_context_menu(true, cx);
            });

            // A menu on another element must not keep the last
            // focused input highlighted. An explicit action target
            // takes precedence over where the press landed.
            let selection_input = selection_input.filter(|input| {
                let Some(bounds) = input.input_bounds(cx) else {
                    return false;
                };
                match menu.read(cx).action_context.as_ref() {
                    Some(target) => target == &input.focus_handle(cx),
                    None => bounds.contains(&position),
                }
            });
            if let Some(input) = selection_input.as_ref() {
                input.set_selection_focus(Some(menu.focus_handle(cx)), cx);
            }

            // Focus before the menu's first frame, not while prepainting it:
            // a frame reports one focused accessibility node, and the element
            // that held focus may already have claimed it by then.
            menu.focus_handle(cx).focus(window, cx);

            // Set up the subscription for dismiss handling.
            // Hold a Weak here, not a strong clone: the closure
            // would otherwise close the cycle
            // `shared_state -> _subscription -> closure ->
            // shared_state`, so a menu left open when the window
            // closes leaks its PopupMenu entity.
            let _subscription = window.subscribe(&menu, cx, {
                let shared_state = Rc::downgrade(&shared_state);
                move |_, _: &DismissEvent, window, _cx| {
                    if let Some(shared_state) = shared_state.upgrade() {
                        let mut state = shared_state.borrow_mut();
                        state.open = false;
                        state.selection_input = None;
                        window.refresh();
                    }
                }
            });

            // Update the shared state with the built menu and subscription
            {
                let mut state = shared_state.borrow_mut();
                state.menu_view = Some(menu.clone());
                state.selection_input = selection_input;
                state._subscription = Some(_subscription);
                window.refresh();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::PopupMenuItem;
    use crate::theme::Theme;
    use gpui::{
        Context, FocusHandle, IntoElement, KeyBinding, Render, TestAppContext, VisualTestContext,
        actions, point, px,
    };
    use std::cell::Cell;

    actions!(context_menu_test, [RemoveTab, CopyText]);

    /// The regression shape: the action handler lives on the trigger's
    /// ancestor (like an action bar), which is NOT on the focus path while
    /// focus is in the content area.
    struct TestRoot {
        content_focus: FocusHandle,
        received: Rc<Cell<bool>>,
    }

    impl Render for TestRoot {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let received = self.received.clone();
            div()
                .size_full()
                .child(
                    div()
                        .id("content")
                        .h(px(40.))
                        .track_focus(&self.content_focus),
                )
                .child(
                    div()
                        .id("action-bar")
                        .h(px(60.))
                        .on_action(move |_: &RemoveTab, _, _| received.set(true))
                        .child(
                            div()
                                .id("tab")
                                .size_full()
                                .context_menu(|menu, _, _| menu.menu("Close", Box::new(RemoveTab))),
                        ),
                )
        }
    }

    #[gpui::test]
    fn action_bubbles_from_trigger_and_focus_restores_on_dismiss(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(Theme::default());
            super::super::popup_menu::init(cx);
        });

        let received = Rc::new(Cell::new(false));
        let (root, cx) = cx.add_window_view({
            let received = received.clone();
            move |window, cx| {
                let content_focus = cx.focus_handle();
                content_focus.focus(window, cx);
                TestRoot {
                    content_focus,
                    received,
                }
            }
        });
        let content_focus = root.read_with(cx, |root, _| root.content_focus.clone());
        let cx: &mut VisualTestContext = cx;
        cx.run_until_parked();
        cx.update(|window, cx| {
            _ = window.draw(cx);
        });

        // Right-click inside the tab to open the context menu.
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Right,
            position: point(px(50.), px(70.)),
            modifiers: Default::default(),
            click_count: 1,
            first_mouse: false,
        });
        // The menu entity is built and focused in a deferred callback, then
        // rendered on the next draw.
        cx.run_until_parked();
        cx.update(|window, cx| {
            _ = window.draw(cx);
        });

        // Select "Close" and confirm. Keyboard confirm and mouse click share
        // the same `confirm` path in `PopupMenu`.
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();

        // The action must reach the handler on the trigger's ancestor chain,
        // even though the action bar was never on the focus path.
        assert!(received.get());
        // And dismiss must restore focus to where it was before the menu
        // opened, keeping the dangling-focus fix (#2614).
        cx.update(|window, cx| {
            assert_eq!(window.focused(cx).as_ref(), Some(&content_focus));
        });
    }

    #[test]
    fn keyboard_menu_position_follows_start_or_the_visible_caret() {
        let bounds = Bounds::new(point(px(10.), px(20.)), gpui::size(px(80.), px(40.)));
        let caret = point(px(38.), px(45.));
        assert_eq!(
            menu_position(bounds, None, false),
            Some(point(px(10.), px(59.)))
        );
        assert_eq!(
            menu_position(bounds, None, true),
            Some(point(px(89.), px(59.)))
        );
        for rtl in [true, false] {
            assert_eq!(menu_position(bounds, Some(caret), rtl), Some(caret));
            let offscreen = point(px(130.), px(80.));
            assert!(bounds.contains(&menu_position(bounds, Some(offscreen), rtl).unwrap()));
        }
    }

    struct KeyboardRoot {
        focus: FocusHandle,
        opened: Rc<Cell<usize>>,
    }

    impl Render for KeyboardRoot {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let opened = self.opened.clone();
            let outer = self.opened.clone();
            div()
                .id("outer")
                .size_full()
                .child(
                    div()
                        .id("row")
                        .size_full()
                        .track_focus(&self.focus)
                        .context_menu(move |menu, _, _| {
                            opened.set(opened.get() + 1);
                            menu.menu("Copy", Box::new(CopyText))
                        }),
                )
                .context_menu(move |menu, _, _| {
                    outer.set(outer.get() + 10);
                    menu.menu("Close", Box::new(RemoveTab))
                })
        }
    }

    #[gpui::test]
    fn keyboard_menu_opens_only_the_innermost_trigger_and_restores_focus(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(crate::SurfaceGlass {
                glass: gpui::Glass::default(),
                tint: gpui::transparent_black(),
            });
            cx.set_global(Theme::default());
            super::super::popup_menu::init(cx);
        });
        let opened = Rc::new(Cell::new(0));
        let (root, cx) = cx.add_window_view({
            let opened = opened.clone();
            move |window, cx| {
                let focus = cx.focus_handle();
                focus.focus(window, cx);
                KeyboardRoot { focus, opened }
            }
        });
        let focus = root.read_with(cx, |root, _| root.focus.clone());
        cx.run_until_parked();
        cx.simulate_keystrokes("f10 ctrl-shift-f10");
        cx.run_until_parked();
        assert_eq!(opened.get(), 0);
        for (count, key) in [(1, "menu"), (2, "shift-f10")] {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            cx.update(|window, cx| {
                _ = window.draw(cx);
                assert_eq!(opened.get(), count);
                assert!(!focus.is_focused(window));
            });
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
            cx.update(|window, cx| {
                _ = window.draw(cx);
                assert_eq!(window.focused(cx), Some(focus.clone()));
            });
        }
    }

    const CONTEXT: &str = "context_menu_test";

    /// The story shape: nothing is focused, the key binding lives in the key
    /// context of the trigger's ancestor, and other content outside that
    /// context paints after the trigger.
    struct UnfocusedRoot {
        frames: Rc<Cell<usize>>,
    }

    impl Render for UnfocusedRoot {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.frames.set(self.frames.get() + 1);
            div()
                .size_full()
                .child(
                    div()
                        .key_context(CONTEXT)
                        .on_action(|_: &CopyText, _, _| {})
                        .child(
                            div()
                                .id("tab")
                                .w(px(100.))
                                .h(px(30.))
                                .context_menu(|menu, _, _| menu.menu("Copy", Box::new(CopyText))),
                        ),
                )
                .child(div().child("Status"))
        }
    }

    /// The issue shape (#3134): rows rendered from one call site without an
    /// `ElementId` share the context menu's element state.
    struct RowsRoot {
        clicked: Rc<Cell<usize>>,
    }

    impl Render for RowsRoot {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().children((0..3).map(|_| {
                let clicked = self.clicked.clone();
                div()
                    .w(px(100.))
                    .h(px(30.))
                    .context_menu(move |menu, _, _| {
                        let clicked = clicked.clone();
                        menu.item(
                            PopupMenuItem::new("Favorite")
                                .on_click(move |_, _, _| clicked.set(clicked.get() + 1)),
                        )
                    })
            }))
        }
    }

    #[gpui::test]
    fn item_click_fires_once_from_rows_without_an_id(cx: &mut TestAppContext) {
        cx.update(|cx| crate::init(cx));
        let clicked = Rc::new(Cell::new(0));
        let (_, cx) = cx.add_window_view({
            let clicked = clicked.clone();
            move |_, _| RowsRoot { clicked }
        });
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });

        // Right-click the second row; the menu opens at the press position.
        let press = point(px(10.), px(40.));
        cx.simulate_mouse_down(press, MouseButton::Right, Default::default());
        cx.simulate_mouse_up(press, MouseButton::Right, Default::default());
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });

        // Click the first item, which sits inside the menu's content padding.
        let item = point(press.x + px(30.), press.y + px(17.));
        cx.simulate_mouse_move(item, None, Default::default());
        cx.simulate_click(item, Default::default());
        cx.run_until_parked();

        assert_eq!(
            clicked.get(),
            1,
            "the item's on_click must fire exactly once"
        );
    }

    /// Opening a context menu and closing the window without dismissing the
    /// menu must release the `PopupMenu` entity (#3223): the dismiss
    /// subscription used to capture a strong `Rc` clone of `shared_state`,
    /// and the app-global listener registry kept that clone alive even after
    /// the window (and its element state) was gone, so the menu entity
    /// survived the window. The subscription now holds a `Weak` instead.
    #[gpui::test]
    fn open_without_dismiss_releases_the_menu_entity(cx: &mut TestAppContext) {
        cx.update(|cx| crate::init(cx));
        let before = cx.update(|cx| cx.leak_detector_snapshot());

        {
            let (_, cx) = cx.add_window_view(|_, _| RowsRoot {
                clicked: Rc::new(Cell::new(0)),
            });
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
            });

            // Right-click the first row; the menu opens and is left open.
            let press = point(px(10.), px(10.));
            cx.simulate_mouse_down(press, MouseButton::Right, Default::default());
            cx.simulate_mouse_up(press, MouseButton::Right, Default::default());
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
            });

            // Close the window without dismissing the menu.
            cx.update(|window, _| window.remove_window());
            cx.run_until_parked();
        }

        // The app itself is still alive here, so the global listener registry
        // (which held the subscription's strong `Rc` clone) is too: any entity
        // leaked by the old cycle is still reachable and detected.
        cx.update(|cx| cx.assert_no_new_leaks(&before));
    }

    /// Records whether the content held focus as each frame began.
    struct FocusRecordingRoot {
        content_focus: FocusHandle,
        content_focused_at_render: Rc<Cell<bool>>,
    }

    impl Render for FocusRecordingRoot {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.content_focused_at_render
                .set(self.content_focus.is_focused(window));
            div()
                .size_full()
                .child(
                    div()
                        .id("content")
                        .h(px(40.))
                        .track_focus(&self.content_focus),
                )
                .child(
                    div()
                        .id("tab")
                        .h(px(60.))
                        .context_menu(|menu, _, _| menu.menu("Close", Box::new(RemoveTab))),
                )
        }
    }

    /// The issue shape (#3364): a frame reports one focused accessibility
    /// node, claimed in prepaint by whichever focused element comes first.
    /// Moving focus to the menu while prepainting it let the previous focus
    /// claim the frame first, which aborts debug builds.
    #[gpui::test]
    fn menu_takes_focus_before_its_first_frame(cx: &mut TestAppContext) {
        cx.update(|cx| crate::init(cx));
        let content_focused_at_render = Rc::new(Cell::new(false));
        let (root, cx) = cx.add_window_view({
            let content_focused_at_render = content_focused_at_render.clone();
            move |window, cx| {
                let content_focus = cx.focus_handle();
                content_focus.focus(window, cx);
                FocusRecordingRoot {
                    content_focus,
                    content_focused_at_render,
                }
            }
        });
        let content_focus = root.read_with(cx, |root, _| root.content_focus.clone());
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        assert!(content_focused_at_render.get());

        cx.simulate_mouse_down(
            point(px(50.), px(70.)),
            MouseButton::Right,
            Default::default(),
        );

        assert!(
            !content_focused_at_render.get(),
            "focus must leave the content before the frame that draws the menu"
        );
        cx.update(|window, cx| {
            let focused = window.focused(cx);
            assert!(focused.is_some() && focused.as_ref() != Some(&content_focus));
        });
    }

    #[gpui::test]
    fn shortcut_hint_is_painted_on_the_frame_the_menu_opens(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init(cx);
            cx.bind_keys([KeyBinding::new("ctrl-c", CopyText, Some(CONTEXT))]);
        });
        let frames = Rc::new(Cell::new(0));
        let (_, cx) = cx.add_window_view({
            let frames = frames.clone();
            move |_, _| UnfocusedRoot { frames }
        });
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            assert!(window.focused(cx).is_none());
        });
        let frames_before_open = frames.get();

        // Right-click inside the tab; the menu is built in a deferred callback
        // and drawn on the frame that follows.
        cx.simulate_mouse_down(
            point(px(10.), px(10.)),
            MouseButton::Right,
            Default::default(),
        );

        assert_eq!(
            frames.get(),
            frames_before_open + 1,
            "the press must be followed by exactly one frame for this to test the first one"
        );
        assert!(
            cx.debug_bounds("kbd:ctrl-c").is_some(),
            "the shortcut hint must be painted on the same frame as its item"
        );
    }

    /// Bisim: a window wide menu target, its menu one 100px wide row, 32px
    /// tall or, `tall`, six tenths of the window's height.
    struct EdgeRoot {
        tall: bool,
    }

    impl Render for EdgeRoot {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let tall = self.tall;
            div().id("target").size_full().context_menu(move |menu, _, _| {
                menu.item(PopupMenuItem::element(move |window, _| {
                    div().debug_selector(|| "edge-row".into()).w(px(100.)).h(
                        if tall {
                            window.viewport_size().height * 0.6
                        } else {
                            px(32.)
                        },
                    )
                }))
            })
        }
    }

    /// Bisim: the row of a menu opened at the pointer `at` gives for the
    /// window's size, the pointer and the window's size.
    fn menu_at(
        cx: &mut TestAppContext,
        glass: bool,
        tall: bool,
        at: impl FnOnce(gpui::Size<Pixels>) -> Point<Pixels>,
    ) -> (gpui::Bounds<Pixels>, Point<Pixels>, gpui::Size<Pixels>) {
        cx.update(|cx| {
            cx.set_global(Theme::default());
            super::super::popup_menu::init(cx);
            if glass {
                cx.set_global(crate::SurfaceGlass {
                    glass: gpui::Glass::default(),
                    tint: gpui::transparent_black(),
                });
            }
        });
        let (_root, cx) = cx.add_window_view(|_, _| EdgeRoot { tall });
        let cx: &mut VisualTestContext = cx;
        cx.run_until_parked();
        cx.update(|window, cx| {
            _ = window.draw(cx);
        });
        let viewport = cx.update(|window, _| window.viewport_size());
        let pointer = at(viewport);
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Right,
            position: pointer,
            modifiers: Default::default(),
            click_count: 1,
            first_mouse: false,
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            _ = window.draw(cx);
        });
        (
            cx.debug_bounds("edge-row").expect("the menu is open"),
            pointer,
            viewport,
        )
    }

    /// Bisim: the row of a menu opened 20px from the window's bottom right
    /// corner, and the pointer.
    fn menu_by_the_corner(
        cx: &mut TestAppContext,
        glass: bool,
    ) -> (gpui::Bounds<Pixels>, Point<Pixels>) {
        let (row, pointer, _) = menu_at(cx, glass, false, |viewport| {
            point(viewport.width - px(20.), viewport.height - px(20.))
        });
        (row, pointer)
    }

    /// Bisim: under an app's glass a menu with no room beyond the pointer
    /// opens on its other side, above it and toward the start, as the web's
    /// `ContextMenu` does.
    #[gpui::test]
    fn a_menu_turns_to_the_pointers_other_side_under_an_apps_glass(cx: &mut TestAppContext) {
        let (row, pointer) = menu_by_the_corner(cx, true);
        assert!(row.bottom() <= pointer.y, "{row:?} under {pointer:?}");
        assert!(row.right() <= pointer.x, "{row:?} right of {pointer:?}");
    }

    /// Bisim: GPUI Kit's own slides it back inside the window, over the
    /// pointer.
    #[gpui::test]
    fn a_menu_slides_inside_the_window_without_an_apps_glass(cx: &mut TestAppContext) {
        let (row, pointer) = menu_by_the_corner(cx, false);
        assert!(row.bottom() > pointer.y, "{row:?} above {pointer:?}");
    }

    /// Bisim: one with room on neither side of the pointer up and down stays
    /// at the window's foot, 8px inside it and over the pointer, as the web's
    /// does, rather than turning up to the window's top.
    #[gpui::test]
    fn a_menu_with_no_room_above_or_below_stays_at_the_windows_foot_under_an_apps_glass(
        cx: &mut TestAppContext,
    ) {
        // A little under the middle, where the side above has the less to
        // spare: it is still too short for the menu.
        let (row, pointer, viewport) = menu_at(cx, true, true, |viewport| {
            point(viewport.width / 2., viewport.height * 0.55)
        });
        assert!(row.top() < pointer.y && row.bottom() > pointer.y, "{row:?} off {pointer:?}");
        // The row, then the menu's 6px padding, then 8px to the foot.
        assert_eq!(row.bottom(), viewport.height - px(8. + 6.), "{row:?} in {viewport:?}");
    }

    #[test]
    fn a_menus_top_is_the_webs() {
        let window = px(800.);
        // Room under the pointer, 8px inside the window.
        assert_eq!(web_menu_top(px(100.), px(300.), window), px(100.));
        assert_eq!(web_menu_top(px(492.), px(300.), window), px(492.));
        // None under it, 8px inside: above it.
        assert_eq!(web_menu_top(px(493.), px(300.), window), px(193.));
        assert_eq!(web_menu_top(px(700.), px(300.), window), px(400.));
        // Room on neither side: at the foot, 8px inside, over the pointer.
        assert_eq!(web_menu_top(px(400.), px(443.), window), px(349.));
        // Never nearer the top than 8px, even taller than the window.
        assert_eq!(web_menu_top(px(4.), px(100.), window), px(8.));
        assert_eq!(web_menu_top(px(400.), px(900.), window), px(8.));
    }
}
