//! System integration controls in Settings.
use super::{Selection, Settings};
use crate::{
    Event, PickerFailed, browser,
    menu::Menu,
    setup::{self, Installation, Login, Status},
    ui::{self, Palette},
};
use gpui::{
    AppContext, Context, Empty, FontWeight, InteractiveElement, IntoElement, ParentElement, Role,
    ScrollHandle, StatefulInteractiveElement, Styled, Window, div, img, px, rgb,
};
use objc2_foundation::MainThreadMarker;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    ProfileAccess,
    ReloadProfiles,
    DefaultBrowser,
    Desktop,
    Login,
    Retry,
}

pub(super) struct Panel {
    pub installed: Option<Installation>,
    pub scroll: ScrollHandle,
    mark: Option<PathBuf>,
    status: Option<Status>,
    changing: bool,
    link_error: Option<&'static str>,
    drag_failed: bool,
}

impl Panel {
    pub fn new(installed: Option<Installation>) -> Self {
        Self {
            installed,
            scroll: ScrollHandle::new(),
            mark: ui::mark(),
            status: None,
            changing: false,
            link_error: None,
            drag_failed: false,
        }
    }

    fn validate(&mut self) -> bool {
        if self.installed.as_ref().is_some_and(Installation::valid) {
            true
        } else {
            self.installed = None;
            false
        }
    }

    fn receives_links(&self) -> bool {
        self.status.is_some_and(|s| s.receives_links())
    }
}

impl Settings {
    pub(super) fn check(&mut self, cx: &mut Context<Self>) {
        if self.panel.validate() {
            cx.global::<Menu>().bus().request();
        }
    }

    pub fn checked(&mut self, status: Status, cx: &mut Context<Self>) {
        self.panel.status = Some(status);
        if status.receives_links() {
            self.panel.link_error = None;
        }
        cx.notify();
    }

    pub(super) fn actions(&self, cx: &Context<Self>) -> Vec<Action> {
        let mut actions = Vec::new();
        if self.needs_profile_access() {
            actions.push(Action::ProfileAccess);
        }
        if !self.notices.is_empty() {
            actions.push(Action::ReloadProfiles);
        }
        if cx.global::<PickerFailed>().0 {
            actions.push(Action::Retry);
        }
        if self.panel.installed.is_some() && !self.panel.receives_links() && !self.panel.changing {
            actions.push(Action::DefaultBrowser);
        }
        actions.extend([Action::Desktop, Action::Login]);
        actions
    }

    pub(super) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        match action {
            Action::ReloadProfiles => {
                cx.set_global(crate::preferences::Catalog::load());
            }
            Action::Retry => cx.global::<Menu>().bus().user(Event::Retry),
            Action::Login => {
                setup::open_login_items(MainThreadMarker::new().expect("AppKit thread"))
            }
            Action::Desktop | Action::ProfileAccess => {
                let pane = if action == Action::ProfileAccess {
                    self.access_link_failed = false;
                    browser::SettingsPane::FilesAndFolders
                } else {
                    self.panel.link_error = None;
                    browser::SettingsPane::Desktop
                };
                let task = cx.background_spawn(async move { browser::open_settings(pane) });
                cx.spawn_in(window, async move |this, cx| {
                    if !task.await {
                        let _ = this.update_in(cx, |v, _, cx| {
                            if action == Action::ProfileAccess {
                                v.access_link_failed = v.needs_profile_access();
                            } else {
                                v.panel.link_error = Some("システム設定を開けませんでした。");
                            }
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            Action::DefaultBrowser => {
                if self.panel.validate()
                    && let Some(app) = self.panel.installed.clone()
                {
                    self.panel.changing = true;
                    self.panel.link_error = None;
                    let status = self.panel.status.unwrap_or_default();
                    cx.spawn_in(window, async move |this, cx| {
                        let accepted = app
                            .request_browser(
                                MainThreadMarker::new().expect("AppKit thread"),
                                status,
                            )
                            .await;
                        let _ = this.update_in(cx, |v, _, cx| {
                            v.panel.changing = false;
                            if !accepted {
                                v.panel.link_error =
                                    Some("変更されませんでした。システム設定でも選択できます。");
                            }
                            v.check(cx);
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
        }
        cx.notify();
    }

    pub(super) fn heading(title: &'static str) -> impl IntoElement {
        div()
            .id(title)
            .role(Role::Heading)
            .aria_label(title)
            .flex_shrink_0()
            .text_size(px(17.))
            .line_height(px(24.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(title)
    }

    pub(super) fn button(
        &self,
        action: Action,
        title: &'static str,
        c: Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let primary = matches!(action, Action::DefaultBrowser | Action::ProfileAccess);
        let selected = self.selected == Some(Selection::Action(action));
        let mut button = div()
            .id(("setup", action as usize))
            .role(Role::Button)
            .aria_label(title)
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .rounded(px(8.))
            .px(px(if action == Action::ReloadProfiles {
                8.
            } else {
                0.
            }))
            .py(px(6.))
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(rgb(if primary { c.base } else { c.accent }))
            .font_weight(FontWeight::SEMIBOLD)
            .border_1()
            .border_color(rgb(if selected {
                c.fg
            } else if primary {
                c.accent
            } else {
                c.border
            }))
            .bg(rgb(if primary { c.accent } else { c.card }))
            .cursor_pointer()
            .hover(move |style| {
                if primary {
                    style.opacity(0.88)
                } else {
                    style.bg(rgb(c.hover))
                }
            })
            .on_click(cx.listener(move |view, event: &gpui::ClickEvent, w, cx| {
                if event.click_count() == 1 {
                    view.selected = None;
                    view.act(action, w, cx);
                }
            }))
            .child(title);
        if selected {
            button = button.aria_active_descendant();
        }
        button
    }

    fn icon(&self, cx: &Context<Self>) -> impl IntoElement {
        let mut icon = div()
            .id("drag-application")
            .role(Role::Image)
            .aria_label("ce-manannan")
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(3.))
            .font_weight(FontWeight::SEMIBOLD)
            .children(self.panel.mark.clone().map(|p| img(p).size(px(84.))))
            .child("ce-manannan");
        if let Some(app) = self.panel.installed.clone() {
            let settings = cx.weak_entity();
            icon = icon
                .cursor_grab()
                .aria_label("ce-manannan を「ログイン時に開く」へドラッグ")
                .on_drag(app, move |app, _, w, cx| {
                    let settings = settings.clone();
                    let app = app.clone();
                    w.defer(cx, move |w, cx| {
                        if cx.stop_active_drag(w) {
                            let failed = cx.global::<Menu>().drag_app(&app).is_none();
                            let _ = settings.update(cx, |v, cx| {
                                v.panel.drag_failed = failed;
                                if failed {
                                    v.panel.validate();
                                }
                                cx.notify();
                            });
                        }
                    });
                    cx.new(|_| Empty)
                });
        }
        icon
    }

    pub(super) fn setup_panel(&self, c: Palette, cx: &Context<Self>) -> impl IntoElement {
        let panel = &self.panel;
        let installed = panel.installed.is_some();
        let mut links = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(px(9.))
            .child(Self::heading("リンクを受け取る"));
        let status = if !installed {
            "アプリケーションに移動してから開いてください。"
        } else if panel.changing {
            "macOS に変更を依頼しています…"
        } else if let Some(error) = panel.link_error {
            error
        } else if let Some(s) = panel.status {
            s.links_label()
        } else {
            "既定のブラウザを確認中…"
        };
        links = links
            .child(div().text_color(rgb(c.sub)).child(
                "既定のブラウザにすると、メールやチャットの\nリンクを開くたびに候補を選べます。",
            ))
            .child(
                div()
                    .text_color(rgb(if panel.link_error.is_some() {
                        c.error
                    } else if panel.receives_links() {
                        c.accent
                    } else {
                        c.fg
                    }))
                    .child(status),
            );
        if installed && !panel.receives_links() && !panel.changing {
            links = links.child(self.button(Action::DefaultBrowser, "既定のブラウザに設定", c, cx));
        }
        links = links.child(self.button(Action::Desktop, "デスクトップと Dock を開く ↗", c, cx));
        let instruction = if !installed {
            "アプリケーションへの移動後に登録できます。"
        } else if panel.drag_failed {
            "ドラッグを開始できませんでした。"
        } else {
            panel
                .status
                .and_then(|s| s.login)
                .unwrap_or(Login::Check)
                .instruction()
        };
        let login = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(px(9.))
            .child(Self::heading("ログイン時に起動"))
            .child(
                div()
                    .text_color(rgb(if panel.drag_failed { c.error } else { c.sub }))
                    .child(instruction),
            )
            .child(div().flex().justify_center().child(self.icon(cx)))
            .child(self.button(Action::Login, "ログイン項目と機能拡張を開く ↗", c, cx));
        div()
            .id("system-settings")
            .flex()
            .flex_col()
            .gap(px(16.))
            .flex_shrink_0()
            .w(px(336.))
            .overflow_y_scroll()
            .track_scroll(&panel.scroll)
            .text_size(px(13.))
            .line_height(px(20.))
            .child(links)
            .child(div().h(px(1.)).flex_shrink_0().bg(rgb(c.border)))
            .child(login)
    }
}
