use crate::ThemeStyled as _;
use crate::actions::{Cancel, Confirm, SelectDown, SelectUp};
use crate::actions::{SelectLeft, SelectRight};
use crate::menu::menu_item::MenuItemElement;
use crate::scroll::ScrollableElement;
use crate::{ActiveTheme, ElementExt, Icon, IconName, Sizable as _, h_flex, v_flex};
use crate::{Side, Size, kbd::Kbd};
use gpui::{
    Action, Anchor, AnyElement, App, AppContext, Bounds, Context, DismissEvent, Edges, Entity,
    EntityId, EventEmitter, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyBinding,
    ParentElement, Pixels, Rems, Render, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, WeakEntity, Window, anchored, deferred, div,
    prelude::FluentBuilder, px, rems,
};
use gpui::{ClickEvent, Half, MouseDownEvent, OwnedMenuItem, Point, Subscription};
use gpui_base::{LayoutDirection, LogicalStyledExt as _, TestSupportExt as _};

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

const CONTEXT: &str = "PopupMenu";

/// How many frames a newly opened scrollable menu waits for its items to be
/// measured before it gives up scrolling to the checked item.
const SCROLL_TO_CHECKED_FRAMES: u8 = 4;

/// Bisim: a menu as Bisim's web app draws one (shadcn/ui on Tailwind CSS),
/// where the app floats GPUI Kit in its own glass (`styled::web_look`): the
/// rows inside `p-1` and touching, each `px-2.5`, a separator `mx-1 my-1
/// h-px` in the border colour, in CSS pixels. GPUI Kit's own rows stand
/// 0.125rem apart inside 0.25rem, 0.5rem from their sides, and its separator
/// is a 2px line across the whole menu.
const WEB_ITEMS_PADDING: Pixels = px(4.);
const WEB_ITEM_PADDING_X: Pixels = px(10.);
const WEB_SEPARATOR_INSET: Pixels = px(4.);
const WEB_SEPARATOR_HEIGHT: Pixels = px(1.);
/// Bisim: the web's `ContextMenu` (a right click's menu, and a button's)
/// keeps `p-1.5` round its rows; its server menu and `Select` list keep
/// `WEB_ITEMS_PADDING`.
const WEB_CONTEXT_MENU_PADDING: Pixels = px(6.);
/// Bisim: how far past the open row's edge the web's `ContextMenu` opens a
/// submenu (`row.right + 4`, `row.left - 4` right to left).
const WEB_SUBMENU_GAP: Pixels = px(4.);

/// Bisim: the padding round a menu's rows and its corners, as the web draws
/// the menu under an app's glass: its `ContextMenu`'s for a menu GPUI Kit's
/// `ContextMenu` opened and the submenus under it, its server menu's and
/// `Select`'s for any other (a dropdown's). The corners are the web's
/// Tailwind ones on the theme's radius, as the web's are on its `--radius`:
/// `rounded-xl` (the radius and 4px) for a `ContextMenu`, `rounded-lg` (the
/// radius) for the others, and `rounded-md` (the radius less 2px) for a row.
#[derive(Clone, Copy, Debug, PartialEq)]
struct WebFrame {
    padding: Pixels,
    radius: Pixels,
}

impl WebFrame {
    fn of(context_menu: bool, theme_radius: Pixels) -> Self {
        if context_menu {
            Self {
                padding: WEB_CONTEXT_MENU_PADDING,
                radius: theme_radius + px(4.),
            }
        } else {
            Self {
                padding: WEB_ITEMS_PADDING,
                radius: theme_radius,
            }
        }
    }

    /// A row's corners.
    fn row_radius(theme_radius: Pixels) -> Pixels {
        (theme_radius - px(2.)).max(Pixels::ZERO)
    }
}

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", Confirm { secondary: false }, Some(CONTEXT)),
        KeyBinding::new("escape", Cancel, Some(CONTEXT)),
        KeyBinding::new("up", SelectUp, Some(CONTEXT)),
        KeyBinding::new("down", SelectDown, Some(CONTEXT)),
        KeyBinding::new("left", SelectLeft, Some(CONTEXT)),
        KeyBinding::new("right", SelectRight, Some(CONTEXT)),
    ]);
}

/// An menu item in a popup menu.
pub enum PopupMenuItem {
    /// A menu separator item.
    Separator,
    /// A non-interactive label item.
    Label(SharedString),
    /// A standard menu item.
    Item {
        icon: Option<Icon>,
        label: SharedString,
        disabled: bool,
        checked: bool,
        is_link: bool,
        action: Option<Box<dyn Action>>,
        // For link item
        handler: Option<Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
    },
    /// A menu item with custom element render.
    ElementItem {
        icon: Option<Icon>,
        disabled: bool,
        checked: bool,
        action: Option<Box<dyn Action>>,
        render: Box<dyn Fn(&mut Window, &mut App) -> AnyElement + 'static>,
        handler: Option<Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
    },
    /// A submenu item that opens another popup menu.
    Submenu {
        icon: Option<Icon>,
        label: SharedString,
        disabled: bool,
        menu: Entity<PopupMenu>,
    },
}

impl FluentBuilder for PopupMenuItem {}
impl PopupMenuItem {
    /// Create a new menu item with the given label.
    #[inline]
    pub fn new(label: impl Into<SharedString>) -> Self {
        PopupMenuItem::Item {
            icon: None,
            label: label.into(),
            disabled: false,
            checked: false,
            action: None,
            is_link: false,
            handler: None,
        }
    }

    /// Create a new menu item with custom element render.
    #[inline]
    pub fn element<F, E>(builder: F) -> Self
    where
        F: Fn(&mut Window, &mut App) -> E + 'static,
        E: IntoElement,
    {
        PopupMenuItem::ElementItem {
            icon: None,
            disabled: false,
            checked: false,
            action: None,
            render: Box::new(move |window, cx| builder(window, cx).into_any_element()),
            handler: None,
        }
    }

    /// Create a new submenu item that opens another popup menu.
    #[inline]
    pub fn submenu(label: impl Into<SharedString>, menu: Entity<PopupMenu>) -> Self {
        PopupMenuItem::Submenu {
            icon: None,
            label: label.into(),
            disabled: false,
            menu,
        }
    }

    /// Create a separator menu item.
    #[inline]
    pub fn separator() -> Self {
        PopupMenuItem::Separator
    }

    /// Creates a label menu item.
    #[inline]
    pub fn label(label: impl Into<SharedString>) -> Self {
        PopupMenuItem::Label(label.into())
    }

    /// Set the icon for the menu item.
    ///
    /// Only works for [`PopupMenuItem::Item`], [`PopupMenuItem::ElementItem`] and [`PopupMenuItem::Submenu`].
    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        match &mut self {
            PopupMenuItem::Item { icon: i, .. } => {
                *i = Some(icon.into());
            }
            PopupMenuItem::ElementItem { icon: i, .. } => {
                *i = Some(icon.into());
            }
            PopupMenuItem::Submenu { icon: i, .. } => {
                *i = Some(icon.into());
            }
            _ => {}
        }
        self
    }

    /// Set the action for the menu item.
    ///
    /// Only works for [`PopupMenuItem::Item`] and [`PopupMenuItem::ElementItem`].
    pub fn action(mut self, action: Box<dyn Action>) -> Self {
        match &mut self {
            PopupMenuItem::Item { action: a, .. } => {
                *a = Some(action);
            }
            PopupMenuItem::ElementItem { action: a, .. } => {
                *a = Some(action);
            }
            _ => {}
        }
        self
    }

    /// Set the disabled state for the menu item.
    ///
    /// Only works for [`PopupMenuItem::Item`], [`PopupMenuItem::ElementItem`] and [`PopupMenuItem::Submenu`].
    pub fn disabled(mut self, disabled: bool) -> Self {
        match &mut self {
            PopupMenuItem::Item { disabled: d, .. } => {
                *d = disabled;
            }
            PopupMenuItem::ElementItem { disabled: d, .. } => {
                *d = disabled;
            }
            PopupMenuItem::Submenu { disabled: d, .. } => {
                *d = disabled;
            }
            _ => {}
        }
        self
    }

    /// Set checked state for the menu item.
    ///
    /// NOTE: If `check_side` is [`Side::Left`], the icon will replace with a check icon.
    pub fn checked(mut self, checked: bool) -> Self {
        match &mut self {
            PopupMenuItem::Item { checked: c, .. } => {
                *c = checked;
            }
            PopupMenuItem::ElementItem { checked: c, .. } => {
                *c = checked;
            }
            _ => {}
        }
        self
    }

    /// Add a click handler for the menu item.
    ///
    /// Only works for [`PopupMenuItem::Item`] and [`PopupMenuItem::ElementItem`].
    pub fn on_click<F>(mut self, handler: F) -> Self
    where
        F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    {
        match &mut self {
            PopupMenuItem::Item { handler: h, .. } => {
                *h = Some(Rc::new(handler));
            }
            PopupMenuItem::ElementItem { handler: h, .. } => {
                *h = Some(Rc::new(handler));
            }
            _ => {}
        }
        self
    }

    /// Create a link menu item.
    #[inline]
    pub fn link(label: impl Into<SharedString>, href: impl Into<String>) -> Self {
        let href = href.into();
        PopupMenuItem::Item {
            icon: None,
            label: label.into(),
            disabled: false,
            checked: false,
            action: None,
            is_link: true,
            handler: Some(Rc::new(move |_, _, cx| cx.open_url(&href))),
        }
    }

    #[inline]
    fn is_clickable(&self) -> bool {
        !matches!(self, PopupMenuItem::Separator)
            && matches!(
                self,
                PopupMenuItem::Item {
                    disabled: false,
                    ..
                } | PopupMenuItem::ElementItem {
                    disabled: false,
                    ..
                } | PopupMenuItem::Submenu {
                    disabled: false,
                    ..
                }
            )
    }

    #[inline]
    fn is_separator(&self) -> bool {
        matches!(self, PopupMenuItem::Separator)
    }

    fn has_left_icon(&self, check_side: Side) -> bool {
        match self {
            PopupMenuItem::Item { icon, checked, .. } => {
                icon.is_some() || (check_side.is_left() && *checked)
            }
            PopupMenuItem::ElementItem { icon, checked, .. } => {
                icon.is_some() || (check_side.is_left() && *checked)
            }
            PopupMenuItem::Submenu { icon, .. } => icon.is_some(),
            _ => false,
        }
    }

    #[inline]
    fn is_checked(&self) -> bool {
        match self {
            PopupMenuItem::Item { checked, .. } => *checked,
            PopupMenuItem::ElementItem { checked, .. } => *checked,
            _ => false,
        }
    }

    fn a11y_label(&self) -> Option<SharedString> {
        match self {
            PopupMenuItem::Item { label, .. }
            | PopupMenuItem::Label(label)
            | PopupMenuItem::Submenu { label, .. } => Some(label.clone()),
            PopupMenuItem::Separator | PopupMenuItem::ElementItem { .. } => None,
        }
    }
}

pub struct PopupMenu {
    pub(crate) focus_handle: FocusHandle,
    pub(crate) menu_items: Vec<PopupMenuItem>,
    /// The focus handle of Entity to handle actions.
    pub(crate) action_context: Option<FocusHandle>,
    /// The focus to restore on dismiss. Unlike `action_context`, this does not
    /// change where actions are dispatched: they still bubble from the menu's
    /// own focus path (through the trigger element's ancestors).
    pub(crate) previous_focus_handle: Option<FocusHandle>,
    /// A focus handle on the trigger's dispatch path, so shortcut hints can
    /// resolve against the key contexts the menu's actions bubble through on
    /// the very frame the menu opens. GPUI looks a handle up in the previously
    /// rendered frame, and the trigger was in it when the menu was not yet.
    pub(crate) trigger_focus_handle: Option<FocusHandle>,
    selected_index: Option<usize>,
    min_width: Option<Pixels>,
    max_width: Option<Pixels>,
    max_height: Option<Pixels>,
    bounds: Bounds<Pixels>,
    size: Size,
    check_side: Side,
    /// Indexes of the items added as options that can be checked, so an
    /// unchecked one reports its state rather than reading as a command.
    checkable: HashSet<usize>,

    /// The parent menu of this menu, if this is a submenu
    parent_menu: Option<WeakEntity<Self>>,
    scrollable: bool,
    /// Frames left to scroll the checked item into view on open. Zero once
    /// done, so the user's scrolling is not overridden afterwards.
    scroll_to_checked_frames: u8,
    external_link_icon: bool,
    scroll_handle: ScrollHandle,
    // This will update on render
    submenu_anchor: (Anchor, Pixels),
    /// Bisim: the anchor and left offset the submenu's `anchored` element
    /// gets. `submenu_anchor` keeps the side the submenu opens on, which the
    /// arrow keys read; under Bisim's GPUI fork a right-to-left window
    /// mirrors the element itself, so the two differ there.
    submenu_placement: (Anchor, Pixels),
    /// Bisim: rows an application draws itself for submenus added with
    /// [`PopupMenu::submenu_element`], by the submenu's entity.
    submenu_rows: HashMap<EntityId, Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>>,

    /// Paint priority for this menu layer. The top-level menu starts at 1 and
    /// each nested submenu increments it, so deeper levels are always drawn on
    /// top of shallower ones. This fixes background content (e.g. the
    /// underlying list) bleeding through multi-level submenus, which happens
    /// when nested `anchored` popovers share the same paint order.
    ///
    /// The top-level menu relies on its container (e.g. `Popover`,
    /// `ContextMenu`) to `deferred`-draw it, and each submenu is deferred once
    /// in `render_item` with `priority + 1`. Keeping a single deferred layer
    /// per level matters because GPUI caps nested deferred depth (see
    /// `prepaint_deferred_draws`).
    ///
    /// Deferring is also what lets a submenu open from a `scrollable` menu:
    /// GPUI paints a deferred draw at the window level with no inherited
    /// content mask, so the items container's `overflow_y_scroll` clip never
    /// reaches it, while the scroll offset is still baked into its anchor.
    priority: usize,

    /// Bisim: opened by [`super::ContextMenu`], or a submenu of a menu that
    /// was; under an app's glass it is then drawn as the web's
    /// `ContextMenu` (`WebFrame`).
    pub(crate) context_menu: bool,

    _subscriptions: Vec<Subscription>,
}

impl PopupMenu {
    pub(crate) fn new(cx: &mut App) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            action_context: None,
            previous_focus_handle: None,
            trigger_focus_handle: None,
            parent_menu: None,
            menu_items: Vec::new(),
            selected_index: None,
            min_width: None,
            max_width: None,
            max_height: None,
            check_side: Side::Left,
            checkable: HashSet::new(),
            bounds: Bounds::default(),
            scrollable: false,
            scroll_to_checked_frames: SCROLL_TO_CHECKED_FRAMES,
            scroll_handle: ScrollHandle::default(),
            external_link_icon: true,
            size: Size::default(),
            submenu_anchor: (Anchor::TopLeft, Pixels::ZERO),
            submenu_placement: (Anchor::TopLeft, Pixels::ZERO),
            submenu_rows: HashMap::default(),
            priority: gpui_base::POPUP_PRIORITY,
            context_menu: false,
            _subscriptions: vec![],
        }
    }

    pub fn build(
        window: &mut Window,
        cx: &mut App,
        f: impl FnOnce(Self, &mut Window, &mut Context<PopupMenu>) -> Self,
    ) -> Entity<Self> {
        cx.new(|cx| f(Self::new(cx), window, cx))
    }

    /// Set the focus handle of Entity to handle actions.
    ///
    /// When the menu is dismissed or before an action is triggered, the focus will be returned to this handle.
    ///
    /// Then the action will be dispatched to this handle.
    /// Submenus without their own action context use the nearest parent's
    /// explicit context for actions and shortcut hints.
    pub fn action_context(mut self, handle: FocusHandle) -> Self {
        self.action_context = Some(handle);
        self
    }

    pub(crate) fn set_action_context(
        &mut self,
        action_context: Option<FocusHandle>,
        cx: &mut Context<Self>,
    ) {
        self.action_context = action_context.clone();

        for item in &self.menu_items {
            if let PopupMenuItem::Submenu { menu, .. } = item {
                menu.update(cx, |menu, cx| {
                    menu.set_action_context(action_context.clone(), cx);
                });
            }
        }
    }

    /// Set the focus to restore when the menu is dismissed, without changing
    /// where actions are dispatched.
    pub(crate) fn set_previous_focus(
        &mut self,
        handle: Option<FocusHandle>,
        cx: &mut Context<Self>,
    ) {
        self.previous_focus_handle = handle.clone();

        for item in &self.menu_items {
            if let PopupMenuItem::Submenu { menu, .. } = item {
                menu.update(cx, |menu, cx| {
                    menu.set_previous_focus(handle.clone(), cx);
                });
            }
        }
    }

    /// Set the focus handle on the trigger's dispatch path that shortcut hints
    /// resolve against, without changing focus or where actions are dispatched.
    pub(crate) fn set_trigger_focus(
        &mut self,
        handle: Option<FocusHandle>,
        cx: &mut Context<Self>,
    ) {
        self.trigger_focus_handle = handle.clone();

        for item in &self.menu_items {
            if let PopupMenuItem::Submenu { menu, .. } = item {
                menu.update(cx, |menu, cx| {
                    menu.set_trigger_focus(handle.clone(), cx);
                });
            }
        }
    }

    /// Bisim: the height this menu was last drawn at, none before it was
    /// first drawn (where [`super::ContextMenu`] places it under an app's
    /// glass).
    pub(crate) fn drawn_height(&self) -> Option<Pixels> {
        Some(self.bounds.size.height).filter(|height| *height > Pixels::ZERO)
    }

    /// Bisim: note that [`super::ContextMenu`] opened this menu, for it and
    /// its submenus (`WebFrame`).
    pub(crate) fn set_context_menu(&mut self, context_menu: bool, cx: &mut Context<Self>) {
        self.context_menu = context_menu;

        for item in &self.menu_items {
            if let PopupMenuItem::Submenu { menu, .. } = item {
                menu.update(cx, |menu, cx| {
                    menu.set_context_menu(context_menu, cx);
                });
            }
        }
    }

    /// Set min width of the popup menu, default is 8rem
    pub fn min_w(mut self, width: impl Into<Pixels>) -> Self {
        self.min_width = Some(width.into());
        self
    }

    /// Set max width of the popup menu, default is 31.25rem (500px at the
    /// default 16px rem)
    pub fn max_w(mut self, width: impl Into<Pixels>) -> Self {
        self.max_width = Some(width.into());
        self
    }

    /// Set max height of the popup menu, default is half of the window height,
    /// at most 28.125rem (450px at the default 16px rem)
    pub fn max_h(mut self, height: impl Into<Pixels>) -> Self {
        self.max_height = Some(height.into());
        self
    }

    /// Set the menu to be scrollable to show vertical scrollbar.
    pub fn scrollable(mut self, scrollable: bool) -> Self {
        self.scrollable = scrollable;
        self
    }

    /// Bisim: under an app's glass (`SurfaceGlass`), draw this menu and its
    /// submenus with a context menu's frame though no [`super::ContextMenu`]
    /// opened it: a button's menu (a [`super::DropdownMenu`]), as Bisim's
    /// web app draws a button's menu with its `ContextMenu` (`p-1.5`,
    /// `rounded-xl`, its submenus as wide apart). Without it a dropdown
    /// keeps a select list's frame (`p-1`, `rounded-lg`); a menu a
    /// [`super::ContextMenu`] opens always has a context menu's. Without
    /// the glass nothing changes.
    pub fn context_menu_frame(mut self, context_menu: bool) -> Self {
        self.context_menu = context_menu;
        self
    }

    /// Set the side to show check icon, default is `Side::Left`.
    pub fn check_side(mut self, side: Side) -> Self {
        self.check_side = side;
        self
    }

    /// Set the menu to show external link icon, default is true.
    pub fn external_link_icon(mut self, visible: bool) -> Self {
        self.external_link_icon = visible;
        self
    }

    /// Add Menu Item
    pub fn menu(self, label: impl Into<SharedString>, action: Box<dyn Action>) -> Self {
        self.menu_with_disabled(label, action, false)
    }

    /// Add Menu Item with enable state
    pub fn menu_with_enable(
        mut self,
        label: impl Into<SharedString>,
        action: Box<dyn Action>,
        enable: bool,
    ) -> Self {
        self.add_menu_item(label, None, action, !enable, false);
        self
    }

    /// Add Menu Item with disabled state
    pub fn menu_with_disabled(
        mut self,
        label: impl Into<SharedString>,
        action: Box<dyn Action>,
        disabled: bool,
    ) -> Self {
        self.add_menu_item(label, None, action, disabled, false);
        self
    }

    /// Add label
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.menu_items.push(PopupMenuItem::label(label.into()));
        self
    }

    /// Add Menu to open link
    pub fn link(self, label: impl Into<SharedString>, href: impl Into<String>) -> Self {
        self.link_with_disabled(label, href, false)
    }

    /// Add Menu to open link with disabled state
    pub fn link_with_disabled(
        mut self,
        label: impl Into<SharedString>,
        href: impl Into<String>,
        disabled: bool,
    ) -> Self {
        let href = href.into();
        self.menu_items
            .push(PopupMenuItem::link(label, href).disabled(disabled));
        self
    }

    /// Add Menu to open link
    pub fn link_with_icon(
        self,
        label: impl Into<SharedString>,
        icon: impl Into<Icon>,
        href: impl Into<String>,
    ) -> Self {
        self.link_with_icon_and_disabled(label, icon, href, false)
    }

    /// Add Menu to open link with icon and disabled state
    fn link_with_icon_and_disabled(
        mut self,
        label: impl Into<SharedString>,
        icon: impl Into<Icon>,
        href: impl Into<String>,
        disabled: bool,
    ) -> Self {
        let href = href.into();
        self.menu_items.push(
            PopupMenuItem::link(label, href)
                .icon(icon)
                .disabled(disabled),
        );
        self
    }

    /// Add Menu Item with Icon.
    pub fn menu_with_icon(
        self,
        label: impl Into<SharedString>,
        icon: impl Into<Icon>,
        action: Box<dyn Action>,
    ) -> Self {
        self.menu_with_icon_and_disabled(label, icon, action, false)
    }

    /// Add Menu Item with Icon and disabled state
    pub fn menu_with_icon_and_disabled(
        mut self,
        label: impl Into<SharedString>,
        icon: impl Into<Icon>,
        action: Box<dyn Action>,
        disabled: bool,
    ) -> Self {
        self.add_menu_item(label, Some(icon.into()), action, disabled, false);
        self
    }

    /// Add Menu Item with check icon
    pub fn menu_with_check(
        self,
        label: impl Into<SharedString>,
        checked: bool,
        action: Box<dyn Action>,
    ) -> Self {
        self.menu_with_check_and_disabled(label, checked, action, false)
    }

    /// Add Menu Item with check icon and disabled state
    pub fn menu_with_check_and_disabled(
        mut self,
        label: impl Into<SharedString>,
        checked: bool,
        action: Box<dyn Action>,
        disabled: bool,
    ) -> Self {
        self.checkable.insert(self.menu_items.len());
        self.add_menu_item(label, None, action, disabled, checked);
        self
    }

    /// Add Menu Item with custom element render.
    pub fn menu_element<F, E>(self, action: Box<dyn Action>, builder: F) -> Self
    where
        F: Fn(&mut Window, &mut App) -> E + 'static,
        E: IntoElement,
    {
        self.menu_element_with_check(false, action, builder)
    }

    /// Add Menu Item with custom element render with disabled state.
    pub fn menu_element_with_disabled<F, E>(
        self,
        action: Box<dyn Action>,
        disabled: bool,
        builder: F,
    ) -> Self
    where
        F: Fn(&mut Window, &mut App) -> E + 'static,
        E: IntoElement,
    {
        self.menu_element_with_check_and_disabled(false, action, disabled, builder)
    }

    /// Add Menu Item with custom element render with icon.
    pub fn menu_element_with_icon<F, E>(
        self,
        icon: impl Into<Icon>,
        action: Box<dyn Action>,
        builder: F,
    ) -> Self
    where
        F: Fn(&mut Window, &mut App) -> E + 'static,
        E: IntoElement,
    {
        self.menu_element_with_icon_and_disabled(icon, action, false, builder)
    }

    /// Add Menu Item with custom element render with check state
    pub fn menu_element_with_check<F, E>(
        self,
        checked: bool,
        action: Box<dyn Action>,
        builder: F,
    ) -> Self
    where
        F: Fn(&mut Window, &mut App) -> E + 'static,
        E: IntoElement,
    {
        self.menu_element_with_check_and_disabled(checked, action, false, builder)
    }

    /// Add Menu Item with custom element render with icon and disabled state
    fn menu_element_with_icon_and_disabled<F, E>(
        mut self,
        icon: impl Into<Icon>,
        action: Box<dyn Action>,
        disabled: bool,
        builder: F,
    ) -> Self
    where
        F: Fn(&mut Window, &mut App) -> E + 'static,
        E: IntoElement,
    {
        self.menu_items.push(
            PopupMenuItem::element(builder)
                .action(action)
                .icon(icon)
                .disabled(disabled),
        );
        self
    }

    /// Add Menu Item with custom element render with check state and disabled state
    fn menu_element_with_check_and_disabled<F, E>(
        mut self,
        checked: bool,
        action: Box<dyn Action>,
        disabled: bool,
        builder: F,
    ) -> Self
    where
        F: Fn(&mut Window, &mut App) -> E + 'static,
        E: IntoElement,
    {
        self.checkable.insert(self.menu_items.len());
        self.menu_items.push(
            PopupMenuItem::element(builder)
                .action(action)
                .checked(checked)
                .disabled(disabled),
        );
        self
    }

    /// Add a separator Menu Item
    pub fn separator(mut self) -> Self {
        if self.menu_items.is_empty() {
            return self;
        }

        if let Some(PopupMenuItem::Separator) = self.menu_items.last() {
            return self;
        }

        self.menu_items.push(PopupMenuItem::separator());
        self
    }

    /// Add a Submenu
    pub fn submenu(
        self,
        label: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> Self {
        self.submenu_with_icon(None, label, window, cx, f)
    }

    /// Add a Submenu item with icon
    pub fn submenu_with_icon(
        mut self,
        icon: Option<Icon>,
        label: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> Self {
        let submenu = PopupMenu::build(window, cx, f);
        let parent_menu = cx.entity().downgrade();
        let parent_priority = self.priority;
        submenu.update(cx, |view, _| {
            view.parent_menu = Some(parent_menu);
            view.priority = parent_priority + 1;
        });

        self.menu_items.push(
            PopupMenuItem::submenu(label, submenu).when_some(icon, |this, icon| this.icon(icon)),
        );
        self
    }

    /// Bisim: add a Submenu whose row `render` draws whole, the chevron
    /// included, as [`PopupMenuItem::element`] draws an item's. `label` still
    /// names it for search and screen readers.
    pub fn submenu_element<E: IntoElement>(
        mut self,
        label: impl Into<SharedString>,
        render: impl Fn(&mut Window, &mut App) -> E + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> Self {
        self = self.submenu_with_icon(None, label, window, cx, f);
        if let Some(PopupMenuItem::Submenu { menu, .. }) = self.menu_items.last() {
            self.submenu_rows.insert(
                menu.entity_id(),
                Rc::new(move |window, cx| render(window, cx).into_any_element()),
            );
        }
        self
    }

    /// Add menu item.
    pub fn item(mut self, item: impl Into<PopupMenuItem>) -> Self {
        let item: PopupMenuItem = item.into();
        self.menu_items.push(item);
        self
    }

    /// Replace all menu items by re-running a builder on this menu, keeping its
    /// identity (focus, parent menu, layer priority).
    ///
    /// For menus whose content arrives asynchronously after the menu is shown,
    /// e.g. swapping a "loading…" placeholder for the loaded items:
    ///
    /// ```ignore
    /// cx.spawn_in(window, async move |menu, cx| {
    ///     let items = fetch_items().await;
    ///     _ = menu.update_in(cx, |menu, window, cx| {
    ///         menu.rebuild(window, cx, |menu, _, _| {
    ///             items.into_iter().fold(menu, |menu, item| {
    ///                 menu.menu(item.label, Box::new(item.action))
    ///             })
    ///         });
    ///     });
    /// })
    /// .detach();
    /// ```
    pub fn rebuild(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(Self, &mut Window, &mut Context<Self>) -> Self,
    ) {
        let mut menu = std::mem::replace(self, Self::new(cx));
        menu.menu_items.clear();
        menu.selected_index = None;
        *self = f(menu, window, cx);
        cx.notify();
    }

    fn add_menu_item(
        &mut self,
        label: impl Into<SharedString>,
        icon: Option<Icon>,
        action: Box<dyn Action>,
        disabled: bool,
        checked: bool,
    ) -> &mut Self {
        self.menu_items.push(
            PopupMenuItem::new(label)
                .when_some(icon, |item, icon| item.icon(icon))
                .disabled(disabled)
                .checked(checked)
                .action(action),
        );
        self
    }

    pub(super) fn with_menu_items<I>(
        mut self,
        items: impl IntoIterator<Item = I>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self
    where
        I: Into<OwnedMenuItem>,
    {
        for item in items {
            match item.into() {
                OwnedMenuItem::Action {
                    name,
                    action,
                    checked,
                    disabled,
                    ..
                } => {
                    // Every application menu action has a check state, so an
                    // unchecked one is not known to be an option.
                    self = self.item(
                        PopupMenuItem::new(name)
                            .action(action.boxed_clone())
                            .disabled(disabled)
                            .checked(checked),
                    )
                }
                OwnedMenuItem::Separator => {
                    self = self.separator();
                }
                OwnedMenuItem::Submenu(submenu) => {
                    self = self.submenu(submenu.name, window, cx, move |menu, window, cx| {
                        menu.with_menu_items(submenu.items.clone(), window, cx)
                    })
                }
                OwnedMenuItem::SystemMenu(_) => {}
            }
        }

        if self.menu_items.len() > 20 {
            self.scrollable = true;
        }

        self
    }

    pub(crate) fn active_submenu(&self) -> Option<Entity<PopupMenu>> {
        if let Some(ix) = self.selected_index {
            if let Some(item) = self.menu_items.get(ix) {
                return match item {
                    PopupMenuItem::Submenu { menu, .. } => Some(menu.clone()),
                    _ => None,
                };
            }
        }

        None
    }

    pub fn is_empty(&self) -> bool {
        self.menu_items.is_empty()
    }

    fn clickable_menu_items(&self) -> impl Iterator<Item = (usize, &PopupMenuItem)> {
        self.menu_items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.is_clickable())
    }

    fn on_click(
        &mut self,
        ix: usize,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        window.prevent_default();
        self.selected_index = Some(ix);
        self.activate(event, window, cx);
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(&ClickEvent::default(), window, cx);
    }

    fn activate(&mut self, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        match self.selected_index {
            Some(index) => {
                let item = self.menu_items.get(index);
                if !item.is_some_and(PopupMenuItem::is_clickable) {
                    return;
                }
                match item {
                    Some(PopupMenuItem::Item {
                        handler, action, ..
                    }) => {
                        if let Some(handler) = handler {
                            handler(event, window, cx);
                        } else if let Some(action) = action.as_ref() {
                            self.dispatch_confirm_action(action, window, cx);
                        }

                        self.dismiss(&Cancel, window, cx)
                    }
                    Some(PopupMenuItem::ElementItem {
                        handler, action, ..
                    }) => {
                        if let Some(handler) = handler {
                            handler(event, window, cx);
                        } else if let Some(action) = action.as_ref() {
                            self.dispatch_confirm_action(action, window, cx);
                        }
                        self.dismiss(&Cancel, window, cx)
                    }
                    Some(PopupMenuItem::Submenu {
                        disabled: false, ..
                    }) => {
                        self._select_submenu(window, cx);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn dispatch_confirm_action(
        &self,
        action: &Box<dyn Action>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(context) = self.resolved_action_context(cx) {
            context.focus(window, cx);
        }

        window.dispatch_action(action.boxed_clone(), cx);
    }

    fn resolved_action_context(&self, cx: &App) -> Option<FocusHandle> {
        self.action_context.clone().or_else(|| {
            let parent = self.parent_menu.as_ref()?.upgrade()?;
            parent.read(cx).resolved_action_context(cx)
        })
    }

    fn set_selected_index(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.selected_index != Some(ix) {
            self.selected_index = Some(ix);
            self.scroll_handle.scroll_to_item(ix);
            cx.notify();
        }
    }

    /// Scroll a scrollable menu once, as it opens, so its checked item is the
    /// first one in view, the way a native picker opens on its current value.
    ///
    /// `ScrollHandle::scroll_to_top_of_item` is not used: it measures the item
    /// against the container bounds recorded on the previous frame, which a
    /// just-opened `anchored` menu does not have at its final position yet, so
    /// it would land off by the distance the menu moved. The offset here is
    /// the distance between the first item and the checked one, measured in
    /// the same frame, so it does not depend on where the container is. Items
    /// are measured on the first prepaint, so until then this asks for another
    /// frame, up to `SCROLL_TO_CHECKED_FRAMES` times.
    fn scroll_to_checked_item(&mut self, cx: &mut Context<Self>) {
        if !self.scrollable || self.scroll_to_checked_frames == 0 {
            return;
        }

        // Only a trailing separator is not rendered, so an item's index is
        // also its index among the scroll container's children.
        let checked_ix = self.menu_items.iter().position(|item| item.is_checked());
        let Some(ix) = checked_ix.filter(|ix| *ix > 0) else {
            self.scroll_to_checked_frames = 0;
            return;
        };

        match (
            self.scroll_handle.bounds_for_item(0),
            self.scroll_handle.bounds_for_item(ix),
        ) {
            (Some(first), Some(checked)) => {
                self.scroll_to_checked_frames = 0;
                let mut offset = self.scroll_handle.offset();
                offset.y = first.top() - checked.top();
                self.scroll_handle.set_offset(offset);
            }
            _ => {
                self.scroll_to_checked_frames -= 1;
                cx.notify();
            }
        }
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let ix = self.selected_index.unwrap_or(0);

        if let Some((prev_ix, _)) = self
            .menu_items
            .iter()
            .enumerate()
            .rev()
            .find(|(i, item)| *i < ix && item.is_clickable())
        {
            self.set_selected_index(prev_ix, cx);
            return;
        }

        let last_clickable_ix = self.clickable_menu_items().last().map(|(ix, _)| ix);
        if let Some(ix) = last_clickable_ix {
            self.set_selected_index(ix, cx);
        }
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let Some(ix) = self.selected_index else {
            let first_clickable_ix = self.clickable_menu_items().next().map(|(ix, _)| ix);
            if let Some(ix) = first_clickable_ix {
                self.set_selected_index(ix, cx);
            }
            return;
        };

        if let Some((next_ix, _)) = self
            .menu_items
            .iter()
            .enumerate()
            .find(|(i, item)| *i > ix && item.is_clickable())
        {
            self.set_selected_index(next_ix, cx);
            return;
        }

        let first_clickable_ix = self.clickable_menu_items().next().map(|(ix, _)| ix);
        if let Some(ix) = first_clickable_ix {
            self.set_selected_index(ix, cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        let handled = if matches!(self.submenu_anchor.0, Anchor::TopLeft | Anchor::BottomLeft) {
            self._unselect_submenu(window, cx)
        } else {
            self._select_submenu(window, cx)
        };

        if self.parent_side(cx).is_left() {
            self._focus_parent_menu(window, cx);
        }

        if handled {
            return;
        }

        // For parent AppMenuBar to handle.
        if self.parent_menu.is_none() {
            cx.propagate();
        }
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        let handled = if matches!(self.submenu_anchor.0, Anchor::TopLeft | Anchor::BottomLeft) {
            self._select_submenu(window, cx)
        } else {
            self._unselect_submenu(window, cx)
        };

        if self.parent_side(cx).is_right() {
            self._focus_parent_menu(window, cx);
        }

        if handled {
            return;
        }

        // For parent AppMenuBar to handle.
        if self.parent_menu.is_none() {
            cx.propagate();
        }
    }

    fn _select_submenu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(active_submenu) = self.active_submenu() {
            // Focus the submenu, so that can be handle the action.
            active_submenu.update(cx, |view, cx| {
                let first_clickable_ix = view.clickable_menu_items().next().map(|(ix, _)| ix);
                if let Some(ix) = first_clickable_ix {
                    view.set_selected_index(ix, cx);
                } else {
                    view.selected_index = None;
                    cx.notify();
                }
                view.focus_handle.focus(window, cx);
            });
            cx.notify();
            return true;
        }

        return false;
    }

    fn _unselect_submenu(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(active_submenu) = self.active_submenu() {
            active_submenu.update(cx, |view, cx| {
                view.selected_index = None;
                cx.notify();
            });
            return true;
        }

        return false;
    }

    fn _focus_parent_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(parent) = self.parent_menu.as_ref() else {
            return;
        };
        let Some(parent) = parent.upgrade() else {
            return;
        };

        self.selected_index = None;
        parent.update(cx, |view, cx| {
            view.focus_handle.focus(window, cx);
            cx.notify();
        });
    }

    fn parent_side(&self, cx: &App) -> Side {
        let Some(parent) = self.parent_menu.as_ref() else {
            return Side::Left;
        };

        let Some(parent) = parent.upgrade() else {
            return Side::Left;
        };

        match parent.read(cx).submenu_anchor.0 {
            Anchor::TopLeft | Anchor::BottomLeft => Side::Left,
            Anchor::TopRight | Anchor::BottomRight => Side::Right,
            // Center anchors are not used for submenu positioning, but we must cover them.
            _ => Side::Left,
        }
    }

    /// Dismiss the menu and the entire parent chain.
    ///
    /// The submenu is closed together with its parent, same as macOS menus.
    fn dismiss(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_index = None;
        cx.emit(DismissEvent);

        // Focus back to the previous focused handle, unless the item's click
        // handler has already moved focus elsewhere (e.g. opened a dialog and
        // focused its input) -- stealing focus back would break that.
        let focus_moved_away =
            window.focused(cx).is_some() && !self.focus_handle.contains_focused(window, cx);
        if !focus_moved_away {
            if let Some(handle) = self
                .previous_focus_handle
                .as_ref()
                .or(self.action_context.as_ref())
            {
                window.focus(handle, cx);
            }
        }

        let Some(parent_menu) = self.parent_menu.clone() else {
            return;
        };

        // Dismiss parent menu, when this menu is dismissed
        _ = parent_menu.update(cx, |view, cx| {
            view.dismiss(&Cancel, window, cx);
        });
    }

    fn handle_dismiss(
        &mut self,
        position: &Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Do not dismiss, if click inside the parent menu
        if let Some(parent) = self.parent_menu.as_ref() {
            if let Some(parent) = parent.upgrade() {
                if parent.read(cx).bounds.contains(position) {
                    return;
                }
            }
        }

        // Do not dismiss, if there have an active submenu, the click may be
        // inside the submenu, let the submenu to handle it.
        //
        // Otherwise the submenu will be dismissed before its item's `on_click`.
        if self.active_submenu().is_some() {
            return;
        }

        self.dismiss(&Cancel, window, cx);
    }

    fn on_mouse_down_out(
        &mut self,
        e: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_dismiss(&e.position, window, cx);
    }

    fn render_key_binding(
        &self,
        action: Option<Box<dyn Action>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Kbd> {
        let action = action?;

        // Each handle names a dispatch path GPUI can resolve in the previously
        // rendered frame: the explicit action target, the trigger the menu
        // opened from (already rendered when the menu first draws), the focus
        // the menu interrupted, then the menu's own path once it has been
        // rendered. A binding registered without a key context applies on
        // every path, so it is the last resort rather than the window's
        // leftover context stack, which only holds the path of whatever
        // element happened to paint last.
        let action_context = self.resolved_action_context(cx);
        [
            action_context.as_ref(),
            self.trigger_focus_handle.as_ref(),
            self.previous_focus_handle.as_ref(),
            Some(&self.focus_handle),
        ]
        .into_iter()
        .flatten()
        .find_map(|handle| Kbd::binding_for_action_in(action.as_ref(), handle, window))
        .or_else(|| Kbd::global_binding_for_action(action.as_ref(), window))
        .map(|this| {
            this.p_0()
                .flex_nowrap()
                .border_0()
                .bg(gpui::transparent_white())
        })
    }

    fn render_icon(
        has_icon: bool,
        checked: bool,
        icon: Option<Icon>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if !has_icon {
            return None;
        }

        let icon = if let Some(icon) = icon {
            icon
        } else if checked {
            Icon::new(IconName::Check)
        } else {
            Icon::empty()
        };

        Some(icon.xsmall())
    }

    /// Calculate the anchor corner and left offset for child submenu
    fn update_submenu_menu_anchor(&mut self, window: &Window, cx: &App) {
        let bounds = self.bounds;
        // The submenu's width is the one it was last drawn at, or this
        // menu's own until it has been drawn.
        let submenu_width = self
            .selected_index
            .and_then(|ix| match self.menu_items.get(ix) {
                Some(PopupMenuItem::Submenu { menu, .. }) => Some(menu.read(cx).bounds.size.width),
                _ => None,
            })
            .filter(|width| *width > Pixels::ZERO)
            .unwrap_or(bounds.size.width);
        let rem_size = window.rem_size();
        // Bisim: a window Bisim's GPUI fork lays out right to left ends on
        // the left, as one with GPUI Kit's own direction right to left does.
        let mirrored = window_mirrors(window);
        // A submenu opens on the end side: right in LTR, left in RTL, and
        // flips only when it would run past the window on that side.
        let open_left = if mirrored || LayoutDirection::global(cx).is_rtl() {
            bounds.left() - submenu_width >= Pixels::ZERO
        } else {
            bounds.right() + submenu_width > window.viewport_size().width
        };
        // The offsets from where the submenu's `anchored` element is laid
        // out, the start of the open row's content: toward the end (its
        // left edge) and toward the start (its right edge).
        let (to_end, to_start) = match crate::styled::web_look(cx) {
            // Bisim: under an app's glass, `WEB_SUBMENU_GAP` past the row's
            // edge, as the web's `ContextMenu` opens one.
            true => web_submenu_offsets(
                bounds.size.width,
                WebFrame::of(self.context_menu, cx.theme().radius).padding,
            ),
            false => (
                bounds.size.width - rems(0.5).to_pixels(rem_size),
                -rems(1.).to_pixels(rem_size),
            ),
        };
        let (anchor, left) = if open_left {
            (Anchor::TopRight, to_start)
        } else {
            (Anchor::TopLeft, to_end)
        };

        let is_bottom_pos = bounds.origin.y + bounds.size.height > window.bounds().size.height;
        let vertical = |anchor: Anchor| {
            if is_bottom_pos {
                anchor.other_side_along(gpui::Axis::Vertical)
            } else {
                anchor
            }
        };
        self.submenu_anchor = (vertical(anchor), left);
        // Bisim: the fork mirrors where the `anchored` element sits (the
        // row's right end) and its child's left offset, but keeps an in-place
        // element's anchor. So the pair that opens a submenu on the right
        // left to right opens it on the left here, the mirror of it; the
        // right needs the element's own width and the gap left to right has
        // taken back.
        self.submenu_placement = if !mirrored {
            self.submenu_anchor
        } else if open_left {
            (vertical(Anchor::TopLeft), to_end)
        } else {
            (vertical(Anchor::TopLeft), to_start - submenu_width)
        };
    }

    fn render_item(
        &self,
        ix: usize,
        item: &PopupMenuItem,
        options: RenderOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> MenuItemElement {
        let has_left_icon = options.has_left_icon;
        let is_left_check = options.check_side.is_left() && item.is_checked();
        let right_check_icon = if options.check_side.is_right() && item.is_checked() {
            Some(Icon::new(IconName::Check).xsmall())
        } else {
            None
        };

        let selected = self.selected_index == Some(ix);
        const EDGE_PADDING: Pixels = px(4.);
        const INNER_PADDING: Rems = rems(0.5);

        let is_submenu = matches!(item, PopupMenuItem::Submenu { .. });

        let (item_height, radius) = match self.size {
            Size::Small => (rems(1.25), options.radius.half()),
            _ => (rems(1.625), options.radius),
        };

        let this = MenuItemElement::new(ix)
            .relative()
            .text_sm()
            .py_0()
            // Bisim: the web's sides under an app's glass.
            .map(|this| {
                if options.web_look {
                    this.px(WEB_ITEM_PADDING_X)
                } else {
                    this.px(INNER_PADDING)
                }
            })
            .rounded(radius)
            .items_center()
            .selected(selected)
            .on_hover(cx.listener(move |this, hovered, window, cx| {
                if *hovered {
                    // Pointing elsewhere closes the open submenu; take back
                    // the focus the keyboard may have moved into it.
                    if this.selected_index != Some(ix)
                        && this.active_submenu().is_some_and(|submenu| {
                            submenu.focus_handle(cx).contains_focused(window, cx)
                        })
                    {
                        this.focus_handle.focus(window, cx);
                    }
                    this.selected_index = Some(ix);
                } else if !is_submenu
                    && this.selected_index == Some(ix)
                    // A key press ends hover under a still pointer; keep the
                    // highlight so the next arrow key moves on from this item.
                    && !window.last_input_was_keyboard()
                {
                    // TODO: Better handle the submenu unselection when hover out
                    this.selected_index = None;
                }

                cx.notify();
            }))
            .when_some(item.a11y_label(), |this, label| this.aria_label(label))
            .checked(
                (item.is_checked() || self.checkable.contains(&ix)).then(|| item.is_checked()),
            );

        match item {
            // Bisim: the web's separator under an app's glass.
            PopupMenuItem::Separator if options.web_look => this
                .h(WEB_SEPARATOR_HEIGHT)
                .p_0()
                .my(WEB_SEPARATOR_INSET)
                .mx(WEB_SEPARATOR_INSET)
                .bg(cx.theme().border)
                .disabled(true),
            PopupMenuItem::Separator => this
                .h_auto()
                .p_0()
                .my_0p5()
                .mx_neg_1()
                .border_b(px(2.))
                .border_color(cx.theme().border)
                .disabled(true),
            PopupMenuItem::Label(label) => this.disabled(true).cursor_default().child(
                h_flex()
                    .flex_row_dir(cx)
                    .cursor_default()
                    .items_center()
                    .gap_x_1()
                    .children(Self::render_icon(has_left_icon, false, None, window, cx))
                    .child(div().flex_1().child(label.clone())),
            ),
            PopupMenuItem::ElementItem {
                render,
                icon,
                disabled,
                ..
            } => this
                .when(!disabled, |this| {
                    this.on_click(cx.listener(move |this, event, window, cx| {
                        this.on_click(ix, event, window, cx)
                    }))
                })
                .disabled(*disabled)
                .child(
                    h_flex()
                        .flex_row_dir(cx)
                        .flex_1()
                        .min_h(item_height)
                        .items_center()
                        .gap_x_1()
                        .children(Self::render_icon(
                            has_left_icon,
                            is_left_check,
                            icon.clone(),
                            window,
                            cx,
                        ))
                        .child((render)(window, cx))
                        .children(right_check_icon.map(|icon| icon.ms(rems(0.75), cx))),
                ),
            PopupMenuItem::Item {
                icon,
                label,
                action,
                disabled,
                is_link,
                ..
            } => {
                let show_link_icon = *is_link && self.external_link_icon;
                let action = action.as_ref().map(|action| action.boxed_clone());
                let key = self.render_key_binding(action, window, cx);

                this.when(!disabled, |this| {
                    this.on_click(cx.listener(move |this, event, window, cx| {
                        this.on_click(ix, event, window, cx)
                    }))
                })
                .disabled(*disabled)
                .h(item_height)
                .gap_x_1()
                .children(Self::render_icon(
                    has_left_icon,
                    is_left_check,
                    icon.clone(),
                    window,
                    cx,
                ))
                .child(
                    h_flex()
                        .flex_row_dir(cx)
                        .w_full()
                        .gap_3()
                        .items_center()
                        .justify_between()
                        .when(!show_link_icon, |this| this.child(label.clone()))
                        .children(right_check_icon)
                        .when(show_link_icon, |this| {
                            this.child(
                                h_flex()
                                    .flex_row_dir(cx)
                                    .w_full()
                                    .justify_between()
                                    .gap_1p5()
                                    .child(label.clone())
                                    .child(
                                        Icon::new(IconName::ExternalLink)
                                            .xsmall()
                                            .text_color(cx.theme().muted_foreground),
                                    ),
                            )
                        })
                        .children(key),
                )
            }
            PopupMenuItem::Submenu {
                icon,
                label,
                menu,
                disabled,
            } => this
                .when(!disabled, |this| {
                    this.on_click(cx.listener(move |this, event, window, cx| {
                        this.on_click(ix, event, window, cx)
                    }))
                })
                .selected(selected)
                .disabled(*disabled)
                .items_start()
                .child(
                    h_flex()
                        .flex_row_dir(cx)
                        .min_h(item_height)
                        .size_full()
                        .items_center()
                        .gap_x_1()
                        .map(|this| match self.submenu_rows.get(&menu.entity_id()) {
                            // Bisim: a row the application draws itself.
                            Some(render) => this.child(render(window, cx)),
                            None => this
                                .children(Self::render_icon(
                                    has_left_icon,
                                    false,
                                    icon.clone(),
                                    window,
                                    cx,
                                ))
                                .child(
                                    h_flex()
                                        .flex_row_dir(cx)
                                        .flex_1()
                                        .gap_2()
                                        .items_center()
                                        .justify_between()
                                        .child(label.clone())
                                        .child(
                                            Icon::new(if LayoutDirection::global(cx).is_rtl() {
                                                IconName::ChevronLeft
                                            } else {
                                                IconName::ChevronRight
                                            })
                                            .xsmall()
                                            .text_color(cx.theme().muted_foreground),
                                        ),
                                ),
                        }),
                )
                .when(selected, |this| {
                    this.child({
                        let (anchor, left) = self.submenu_placement;
                        let is_bottom_pos =
                            matches!(anchor, Anchor::BottomLeft | Anchor::BottomRight);
                        deferred(
                            anchored()
                                .anchor(anchor)
                                .child(
                                    div()
                                        .id("submenu")
                                        .test_support()
                                        .occlude()
                                        .when(is_bottom_pos, |this| this.bottom_0())
                                        .when(!is_bottom_pos, |this| {
                                            // Bisim: its first row level with
                                            // this one, past the web's padding.
                                            match options.web_frame {
                                                Some(frame) => this.top(-frame.padding),
                                                None => this.top_neg_1(),
                                            }
                                        })
                                        .left(left)
                                        .child(menu.clone()),
                                )
                                .snap_to_window_with_margin(Edges::all(EDGE_PADDING)),
                        )
                        .with_priority(self.priority + 1)
                    })
                }),
        }
    }
}

/// Bisim: where a submenu opens under an app's glass, from the start of the
/// open row's content, where its `anchored` element is laid out (the menu's
/// `padding`, then the row's own side): its left edge toward the end, and its
/// right edge toward the start, `WEB_SUBMENU_GAP` past the row's edge.
fn web_submenu_offsets(menu_width: Pixels, padding: Pixels) -> (Pixels, Pixels) {
    let content_start = padding + WEB_ITEM_PADDING_X;
    (
        menu_width - padding - content_start + WEB_SUBMENU_GAP,
        -(WEB_ITEM_PADDING_X + WEB_SUBMENU_GAP),
    )
}

/// Bisim: whether Bisim's GPUI fork lays this window out right to left,
/// mirroring what is drawn in it.
fn window_mirrors(window: &Window) -> bool {
    #[cfg(feature = "gpui-fast")]
    {
        window.layout_direction().is_rtl()
    }
    #[cfg(not(feature = "gpui-fast"))]
    {
        let _ = window;
        false
    }
}

impl FluentBuilder for PopupMenu {}
impl EventEmitter<DismissEvent> for PopupMenu {}
impl Focusable for PopupMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[derive(Clone, Copy)]
struct RenderOptions {
    has_left_icon: bool,
    check_side: Side,
    radius: Pixels,
    /// Bisim: rows and separators as the web's (`WEB_ITEMS_PADDING`).
    web_look: bool,
    /// Bisim: the web's padding and corners, under an app's glass.
    web_frame: Option<WebFrame>,
}

impl Render for PopupMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update_submenu_menu_anchor(window, cx);

        // Submenus attached via the public `item()` + `PopupMenuItem::submenu()`
        // path (from contexts that only have the menu value, e.g. a table
        // delegate's `context_menu`) have no parent wired at construction time.
        // Wire them here so the dismiss chain, click-outside checks and keyboard
        // navigation treat them the same as `submenu()`-built children.
        let parent = cx.entity().downgrade();
        let parent_priority = self.priority;
        let context_menu = self.context_menu;
        for item in &self.menu_items {
            if let PopupMenuItem::Submenu { menu, .. } = item {
                if menu.read(cx).parent_menu.is_none() {
                    menu.update(cx, |menu, _| {
                        menu.parent_menu = Some(parent.clone());
                        menu.priority = parent_priority + 1;
                    });
                }
                // Bisim: drawn as the menu it opens from (`WebFrame`).
                if menu.read(cx).context_menu != context_menu {
                    menu.update(cx, |menu, _| menu.context_menu = context_menu);
                }
            }
        }

        self.scroll_to_checked_item(cx);

        let view = cx.entity();
        let items_count = self.menu_items.len();

        let max_height = self.max_height.unwrap_or_else(|| {
            let window_half_height = window.window_bounds().get_bounds().size.height * 0.5;
            window_half_height.min(rems(28.125).to_pixels(window.rem_size()))
        });

        let has_left_icon = self
            .menu_items
            .iter()
            .any(|item| item.has_left_icon(self.check_side));

        let web_look = crate::styled::web_look(cx);
        let theme_radius = cx.theme().radius;
        let options = RenderOptions {
            has_left_icon,
            check_side: self.check_side,
            // Bisim: the web's row corners under an app's glass.
            radius: if web_look {
                WebFrame::row_radius(theme_radius)
            } else {
                theme_radius.min(px(8.))
            },
            web_look,
            web_frame: web_look.then(|| WebFrame::of(self.context_menu, theme_radius)),
        };

        v_flex()
            .id("popup-menu")
            .test_support()
            .role(Role::Menu)
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::dismiss))
            .on_mouse_down_out(cx.listener(Self::on_mouse_down_out))
            .popover_style(cx)
            // Bisim: the web's corners under an app's glass.
            .when_some(options.web_frame, |this, frame| this.rounded(frame.radius))
            .text_color(cx.theme().popover_foreground)
            .relative()
            .occlude()
            .child(
                v_flex()
                    .id("items")
                    // Bisim: rows that touch, inside the web's padding, under
                    // an app's glass.
                    .map(|this| match options.web_frame {
                        Some(frame) => this.p(frame.padding),
                        None => this.p_1().gap_y_0p5(),
                    })
                    .min_w(rems(8.))
                    .when_some(self.min_width, |this, min_width| this.min_w(min_width))
                    .map(|this| match self.max_width {
                        Some(max_width) => this.max_w(max_width),
                        None => this.max_w(rems(31.25)),
                    })
                    .when(self.scrollable, |this| {
                        this.max_h(max_height)
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                    })
                    .children(
                        self.menu_items
                            .iter()
                            .enumerate()
                            // Ignore last separator
                            .filter(|(ix, item)| !(*ix + 1 == items_count && item.is_separator()))
                            .map(|(ix, item)| self.render_item(ix, item, options, window, cx)),
                    ),
            )
            // Measure on this element, not on the scrolling `items` container:
            // the probe is a full-size absolute child, which would count as
            // scrollable content there and, with the container's padding added
            // on top, leave a menu that fits scrollable by that padding.
            .on_prepaint(move |bounds, _, cx| {
                view.update(cx, |menu, cx| {
                    let width_changed = menu.bounds.size.width != bounds.size.width;
                    menu.bounds = bounds;
                    if width_changed {
                        if let Some(parent) = menu
                            .parent_menu
                            .as_ref()
                            .and_then(|parent| parent.upgrade())
                        {
                            parent.update(cx, |_, cx| cx.notify());
                        }
                    }
                });
            })
            .when(self.scrollable, |this| {
                this.vertical_scrollbar(&self.scroll_handle)
            })
            // Bisim: animate the measured panel once per menu entity.
            // Submenus paint separately and keep their own opening time.
            .map(|surface| {
                if crate::popup_zoom::enabled(cx) {
                    let ring = crate::styled::popover_ring(cx);
                    crate::popup_zoom::popup(gpui::ElementId::View(cx.entity_id()), move |delta| {
                        surface
                            .shadow(crate::styled::popover_shadow(ring, delta * delta * delta))
                            .into_any_element()
                    })
                } else {
                    surface.into_any_element()
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn custom_menu_item_preserves_mouse_event(cx: &mut gpui::TestAppContext) {
        use gpui::{Modifiers, MouseButton, MouseUpEvent};
        use std::cell::RefCell;

        cx.update(crate::init);
        let events = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = cx.add_window_view({
            let events = events.clone();
            move |_, cx| {
                PopupMenu::new(cx).item(
                    PopupMenuItem::element(|_, _| {
                        div()
                            .debug_selector(|| "custom-menu-content".into())
                            .w(px(100.))
                            .h(px(20.))
                            .child("Custom")
                    })
                    .on_click(move |event, _, _| events.borrow_mut().push(event.clone())),
                )
            }
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let position = cx.debug_bounds("custom-menu-content").unwrap().center();
        let modifiers = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        cx.simulate_mouse_down(position, MouseButton::Left, modifiers);
        cx.simulate_event(MouseUpEvent {
            position,
            button: MouseButton::Left,
            modifiers,
            click_count: 2,
        });
        cx.run_until_parked();
        let events = events.borrow();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].mouse_position(), Some(position));
        assert_eq!(events[0].modifiers(), modifiers);
        let ClickEvent::Mouse(event) = &events[0] else {
            panic!("expected the original mouse click");
        };
        assert_eq!(event.up.click_count, 2);
    }

    #[gpui::test]
    fn popup_menu_item_a11y_label_uses_visible_label(cx: &mut gpui::TestAppContext) {
        let submenu = cx.update(|cx| cx.new(|cx| PopupMenu::new(cx)));

        assert_eq!(PopupMenuItem::new("Open").a11y_label(), Some("Open".into()));
        assert_eq!(
            PopupMenuItem::link("Docs", "https://example.com").a11y_label(),
            Some("Docs".into())
        );
        assert_eq!(
            PopupMenuItem::label("Recent files").a11y_label(),
            Some("Recent files".into())
        );
        assert_eq!(
            PopupMenuItem::submenu("More", submenu).a11y_label(),
            Some("More".into())
        );
        assert_eq!(PopupMenuItem::separator().a11y_label(), None);
        assert_eq!(PopupMenuItem::element(|_, _| div()).a11y_label(), None);
    }

    #[gpui::test]
    fn scrollable_menu_that_fits_has_nothing_to_scroll(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (menu, cx) = cx.add_window_view(|_, cx| {
            PopupMenu::new(cx)
                .scrollable(true)
                .item(PopupMenuItem::new("One"))
                .item(PopupMenuItem::new("Two"))
                .item(PopupMenuItem::new("Three"))
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));

        menu.read_with(cx, |menu, _| {
            assert_eq!(menu.scroll_handle.max_offset(), gpui::Point::default());
        });
    }

    /// Bisim: a menu of three rows of 32px with a separator after the
    /// second, rendered alone in a window; the rows' tops.
    fn row_tops(cx: &mut gpui::TestAppContext, glass: bool) -> [gpui::Bounds<Pixels>; 3] {
        menu_rows(cx, glass, false)
    }

    /// Bisim: [`row_tops`] for a menu GPUI Kit's `ContextMenu` opened, or
    /// any other.
    fn menu_rows(
        cx: &mut gpui::TestAppContext,
        glass: bool,
        context_menu: bool,
    ) -> [gpui::Bounds<Pixels>; 3] {
        cx.update(crate::init);
        if glass {
            cx.update(|cx| {
                cx.set_global(crate::SurfaceGlass {
                    glass: gpui::Glass::default(),
                    tint: gpui::transparent_black(),
                })
            });
        }
        let row = |name: &'static str| {
            PopupMenuItem::element(move |_, _| {
                div()
                    .debug_selector(move || name.into())
                    .w(px(100.))
                    .h(px(32.))
            })
        };
        let (_menu, cx) = cx.add_window_view(move |_, cx| {
            let mut menu = PopupMenu::new(cx)
                .item(row("row-one"))
                .item(row("row-two"))
                .separator()
                .item(row("row-three"));
            menu.context_menu = context_menu;
            menu
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        ["row-one", "row-two", "row-three"].map(|name| cx.debug_bounds(name).unwrap())
    }

    /// Bisim: under an app's glass the rows are the web's: they touch,
    /// inside 4px, each 10px from its sides, and a separator is a 1px line
    /// with 4px above and below it. GPUI Kit's own stand 2px apart.
    #[gpui::test]
    fn rows_and_separators_are_the_webs_under_an_apps_glass(cx: &mut gpui::TestAppContext) {
        let [one, two, three] = row_tops(cx, true);
        assert_eq!(one.origin, gpui::point(px(4. + 10.), px(4.)));
        assert_eq!(two.top() - one.bottom(), px(0.));
        assert_eq!(three.top() - two.bottom(), px(4. + 1. + 4.));
    }

    #[gpui::test]
    fn rows_keep_gpui_kits_own_look_without_an_apps_glass(cx: &mut gpui::TestAppContext) {
        let [one, two, three] = row_tops(cx, false);
        // 0.25rem round the rows, 0.5rem from their sides, 0.125rem between
        // them, and a 2px separator with 0.125rem above and below it.
        assert_eq!(one.origin, gpui::point(px(4. + 8.), px(4.)));
        assert_eq!(two.top() - one.bottom(), px(2.));
        assert_eq!(three.top() - two.bottom(), px(2. + 2. + 2. + 2. + 2.));
    }

    /// Bisim: a menu GPUI Kit's `ContextMenu` opened is the web's
    /// `ContextMenu` under an app's glass: its rows inside 6px, where a
    /// dropdown's (the web's server menu and `Select`) stay inside 4px; the
    /// rows and separators are the same in both.
    #[gpui::test]
    fn a_context_menus_rows_are_inside_the_webs_6px_under_an_apps_glass(
        cx: &mut gpui::TestAppContext,
    ) {
        let [one, two, three] = menu_rows(cx, true, true);
        assert_eq!(one.origin, gpui::point(px(6. + 10.), px(6.)));
        assert_eq!(two.top() - one.bottom(), px(0.));
        assert_eq!(three.top() - two.bottom(), px(4. + 1. + 4.));
    }

    #[gpui::test]
    fn a_context_menu_keeps_gpui_kits_own_look_without_an_apps_glass(
        cx: &mut gpui::TestAppContext,
    ) {
        let [one, two, _] = menu_rows(cx, false, true);
        assert_eq!(one.origin, gpui::point(px(4. + 8.), px(4.)));
        assert_eq!(two.top() - one.bottom(), px(2.));
    }

    /// Bisim: a button's menu asked for a context menu's frame
    /// (`context_menu_frame`, public) is drawn as one under an app's glass,
    /// its rows inside 6px, and so are the submenus it opens; one not asked
    /// stays inside a select list's 4px (below).
    #[gpui::test]
    fn a_menu_asked_for_a_context_menus_frame_is_drawn_as_one(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        cx.update(|cx| {
            cx.set_global(crate::SurfaceGlass {
                glass: gpui::Glass::default(),
                tint: gpui::transparent_black(),
            })
        });
        let row = |name: &'static str| {
            PopupMenuItem::element(move |_, _| {
                div()
                    .debug_selector(move || name.into())
                    .w(px(100.))
                    .h(px(32.))
            })
        };
        let (menu, cx) = cx.add_window_view(move |window, cx| {
            PopupMenu::new(cx)
                .context_menu_frame(true)
                .item(row("asked-row"))
                .submenu("More", window, cx, |menu, _, _| {
                    menu.item(PopupMenuItem::new("One"))
                })
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(
            cx.debug_bounds("asked-row").unwrap().origin,
            gpui::point(px(6. + 10.), px(6.))
        );
        let submenu = menu.read_with(cx, |menu, _| match &menu.menu_items[1] {
            PopupMenuItem::Submenu { menu, .. } => menu.clone(),
            _ => unreachable!(),
        });
        assert!(submenu.read_with(cx, |menu, _| menu.context_menu));
    }

    #[gpui::test]
    fn a_menu_not_asked_for_a_context_menus_frame_keeps_a_lists(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        cx.update(|cx| {
            cx.set_global(crate::SurfaceGlass {
                glass: gpui::Glass::default(),
                tint: gpui::transparent_black(),
            })
        });
        let (_, cx) = cx.add_window_view(move |_, cx| {
            PopupMenu::new(cx)
                .context_menu_frame(false)
                .item(PopupMenuItem::element(|_, _| {
                    div()
                        .debug_selector(|| "plain-row".into())
                        .w(px(100.))
                        .h(px(32.))
                }))
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(
            cx.debug_bounds("plain-row").unwrap().origin,
            gpui::point(px(4. + 10.), px(4.))
        );
    }

    /// Bisim: the corners are the web's Tailwind ones on the theme's radius
    /// (8px in Bisim's app): a `ContextMenu`'s `rounded-xl`, the server
    /// menu's and `Select`'s `rounded-lg`, a row's `rounded-md`.
    #[test]
    fn the_corners_are_the_webs_on_the_themes_radius() {
        assert_eq!(
            WebFrame::of(true, px(8.)),
            WebFrame {
                padding: px(6.),
                radius: px(12.)
            }
        );
        assert_eq!(
            WebFrame::of(false, px(8.)),
            WebFrame {
                padding: px(4.),
                radius: px(8.)
            }
        );
        assert_eq!(WebFrame::row_radius(px(8.)), px(6.));
        // The web's own `--radius` of 0.75rem gives its 16, 12 and 10.
        assert_eq!(WebFrame::of(true, px(12.)).radius, px(16.));
        assert_eq!(WebFrame::row_radius(px(12.)), px(10.));
        assert_eq!(WebFrame::row_radius(px(0.)), px(0.));
    }

    /// Bisim: a context menu's submenus are drawn as it is, the ones added
    /// with `submenu` when it is opened and any wired in as it draws.
    #[gpui::test]
    fn a_context_menus_submenus_are_drawn_as_it_is(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (menu, cx) = cx.add_window_view(|window, cx| {
            PopupMenu::new(cx).submenu("More", window, cx, |menu, _, _| {
                menu.item(PopupMenuItem::new("One"))
            })
        });
        let submenu = menu.read_with(cx, |menu, _| match &menu.menu_items[0] {
            PopupMenuItem::Submenu { menu, .. } => menu.clone(),
            _ => unreachable!(),
        });
        assert!(!submenu.read_with(cx, |menu, _| menu.context_menu));
        menu.update(cx, |menu, cx| menu.set_context_menu(true, cx));
        assert!(submenu.read_with(cx, |menu, _| menu.context_menu));
    }

    /// Bisim: one wired in as the menu draws, after it was opened.
    #[gpui::test]
    fn a_submenu_wired_in_at_render_is_drawn_as_its_context_menu(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(crate::init);
        let (late, cx) = cx.add_window_view(|_, cx| {
            let late = cx.new(|cx| PopupMenu::new(cx));
            let mut menu = PopupMenu::new(cx).item(PopupMenuItem::submenu("Late", late));
            menu.context_menu = true;
            menu
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let late = late.read_with(cx, |menu, _| match &menu.menu_items[0] {
            PopupMenuItem::Submenu { menu, .. } => menu.clone(),
            _ => unreachable!(),
        });
        assert!(late.read_with(cx, |menu, _| menu.context_menu));
    }

    /// Bisim: a 216px context menu's submenu opens 4px past the open row's
    /// end, the row standing 6px in and its content 10px further: 198px on
    /// from that content toward the end, or its right edge 14px back from it
    /// toward the start; a dropdown's (4px in) 202px on.
    #[test]
    fn a_submenu_opens_4px_past_its_row_under_an_apps_glass() {
        assert_eq!(web_submenu_offsets(px(216.), px(6.)), (px(198.), px(-14.)));
        assert_eq!(web_submenu_offsets(px(216.), px(4.)), (px(202.), px(-14.)));
        // The row's end edge: the content start, then the row's width.
        let (to_end, to_start) = web_submenu_offsets(px(216.), px(6.));
        let (content_start, row_end) = (px(6. + 10.), px(216. - 6.));
        assert_eq!(content_start + to_end - row_end, px(4.));
        assert_eq!(px(6.) - (content_start + to_start), px(4.));
    }
}
