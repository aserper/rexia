//! The tabs above the panes, when the sidebar down a side lists sessions only, as herdr
//! lays them out: the selected session's name, which opens Switch Session, its tabs across
//! one row that scrolls sideways, and New Tab. The tabs are the sidebar's own tab rows, so
//! they select, close, drag and open their menus and hover cards the same way.
use super::{SIDEBAR_HOVER, Workspace, overlay};
use crate::{
    rex::host::HostModel,
    ui::{components::small_icon_button, theme::Theme},
};
use gpui::{AnyElement, Context, Window, div, prelude::*, px};

impl Workspace {
    pub(super) fn render_tab_strip(
        &self,
        model: &HostModel,
        window: &Window,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (session_text, _, tab_height) = self.settings.interface.sidebar_text_size.metrics();
        let label = model
            .view()
            .map(|view| view.label.clone())
            .filter(|label| !label.is_empty())
            .unwrap_or_else(|| "No session".into());
        let tabs = match (&model.selected, model.view()) {
            (Some(session), Some(view)) => self.tab_rows(
                self.active,
                session,
                view,
                model,
                true,
                true,
                window,
                theme,
                cx,
            ),
            _ => Vec::new(),
        };
        let session = div()
            .id("tab-strip-session")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .max_w(px(200.))
            .h(px(tab_height))
            .px(px(8.))
            .rounded(theme.radius())
            .cursor_pointer()
            .hover(|d| d.bg(theme.overlay(SIDEBAR_HOVER)))
            .text_size(px(session_text))
            .font_weight(gpui::FontWeight::MEDIUM)
            .child(self.track_bounds("tab-strip-session".into(), cx))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(label),
            )
            .tooltip(self.tip("session.switch", None))
            .on_click(cx.listener(|ws, _, window, cx| {
                ws.open_list(overlay::ListKind::Sessions, window, cx)
            }));
        let new_tab = small_icon_button(
            "tab-strip-new-tab",
            "plus",
            theme.text_muted,
            theme,
            cx.listener(|ws, _, _, cx| ws.new_tab(cx)),
        )
        .flex_none()
        .relative()
        .child(self.track_bounds("tab-strip-new-tab".into(), cx))
        .tooltip(self.tip("client.tab.new", None));
        div()
            .id("tab-strip")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(self.sidebar_bar_height()))
            .px(px(10.))
            .child(self.track_bounds("tab-strip".into(), cx))
            .child(session)
            .child(
                div()
                    .id("tab-strip-tabs")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(2.))
                    .overflow_x_scroll()
                    .children(tabs)
                    .child(new_tab),
            )
            .into_any_element()
    }
}
