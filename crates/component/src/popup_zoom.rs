//! Bisim: one motion for floating panels. Positioners resolve the final
//! layout before this paint transform, so wrapping a panel leaves its
//! wrapping, anchor, scroll bounds and hit targets alone.

use crate::{ActiveTheme as _, animation::cubic_bezier};
use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, RenderOnce, Window,
};
use gpui_base::motion::{Presence, Transition};
use std::time::Duration;

pub(crate) const ENTER: Duration = Duration::from_millis(165);
pub(crate) const EXIT: Duration = Duration::from_millis(95);

pub(crate) fn enabled(cx: &App) -> bool {
    cfg!(feature = "gpui-fast") && crate::styled::web_look(cx)
}

// Keep the curve identical when reversing an interrupted dialog. Presence
// samples the outgoing motion with this curve before changing its target.
pub(crate) fn transition(closing: bool) -> Transition {
    Transition::new(if closing { EXIT } else { ENTER }).ease(cubic_bezier(0.2, 0.7, 0.25, 1.))
}

/// Fade a popup in with a subtle zoom around its resolved center on GPUI Fast.
/// Give each mounted panel a stable ID. Apply to its content inside the
/// positioner, leaving the full-window dismissal layer outside the animation.
/// Reduced motion shows the panel immediately.
pub fn soft_zoom(id: impl Into<ElementId>, child: impl IntoElement) -> AnyElement {
    let child = child.into_any_element();
    popup(id, move |_| child)
}

/// A dropdown additionally ramps its shadow as it fades.
pub(crate) fn popup(
    id: impl Into<ElementId>,
    panel: impl FnOnce(f32) -> AnyElement + 'static,
) -> AnyElement {
    Opening {
        id: id.into(),
        panel: Box::new(panel),
    }
    .into_any_element()
}

#[derive(IntoElement)]
struct Opening {
    id: ElementId,
    panel: Box<dyn FnOnce(f32) -> AnyElement>,
}

impl RenderOnce for Opening {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if !cfg!(feature = "gpui-fast") || cx.theme().motion_tokens().duration_normal.is_zero() {
            return (self.panel)(1.);
        }
        let progress = Presence::new(self.id, true)
            .transition(transition(false))
            .sample(window, cx)
            .progress;
        Surface {
            child: (self.panel)(progress),
            progress,
            fade: true,
        }
        .into_any_element()
    }
}

/// A mounted dialog already owns its fade, backdrop and reversible clock.
pub(crate) fn dialog(child: AnyElement, progress: f32) -> AnyElement {
    Surface {
        child,
        progress,
        fade: false,
    }
    .into_any_element()
}

struct Surface {
    child: AnyElement,
    progress: f32,
    fade: bool,
}

impl Element for Surface {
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
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        #[cfg(feature = "gpui-fast")]
        if self.progress < 1. {
            let factor = 0.978 + 0.022 * self.progress;
            window.with_element_opacity(self.fade.then_some(self.progress), |window| {
                window.with_center_scale(bounds, factor, |window| self.child.paint(window, cx));
            });
            return;
        }
        #[cfg(not(feature = "gpui-fast"))]
        let _ = (bounds, self.progress, self.fade);
        self.child.paint(window, cx);
    }
}
