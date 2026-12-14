use crate::{
    PickerFailed,
    browser::Destination,
    menu,
    preferences::{Catalog, Preferences},
    setup::Installation,
    ui::{self, Palette},
};
use gpui::{
    App, Context, FocusHandle, FontWeight, Image, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Pixels, Render, Role, ScrollHandle, Size, StatefulInteractiveElement, Styled,
    Toggled, Window, div, img, px, rgb, size,
};
use std::sync::Arc;
#[path = "guide.rs"]
mod guide;
use guide::{Action, Panel};
#[path = "profile_help.rs"]
mod profile_help;
use profile_help::Notice;

const BROWSER_HEIGHT: f32 = 50.;
const PROFILE_HEIGHT: f32 = 42.;

struct Row {
    browser: &'static str,
    key: String,
    name: String,
    directory: Option<String>,
    browser_only: bool,
    icon: Option<Arc<Image>>,
}

impl Row {
    fn editable(&self, prefs: &Preferences) -> bool {
        prefs.readable() && (self.directory.is_none() || prefs.enabled(self.browser))
    }
}

// Discovery keeps each browser's destinations together. A browser without profiles
// needs only its master switch, never a duplicate "no profile" row.
fn rows(choices: &[Destination], icon: impl Fn(&Destination) -> Option<Arc<Image>>) -> Vec<Row> {
    let mut result = Vec::new();
    for group in choices.chunk_by(|a, b| a.browser_name() == b.browser_name()) {
        let first = &group[0];
        let browser = first.browser_name();
        result.push(Row {
            browser,
            key: browser.into(),
            name: browser.into(),
            directory: None,
            browser_only: first.profile_dir().is_none(),
            icon: icon(first),
        });
        for choice in group {
            if let Some(dir) = choice.profile_dir() {
                result.push(Row {
                    browser,
                    key: choice.key(),
                    name: choice.labels().0,
                    directory: Some(dir.to_owned()),
                    browser_only: false,
                    icon: None,
                });
            }
        }
    }
    result
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Selection {
    Row(usize),
    Action(Action),
}

pub struct Settings {
    focus: FocusHandle,
    _catalog: gpui::Subscription,
    _activation: gpui::Subscription,
    _visibility: gpui::Subscription,
    _failure: gpui::Subscription,
    scroll: ScrollHandle,
    choices: Vec<Destination>,
    rows: Vec<Row>,
    notices: Vec<Notice>,
    access_link_failed: bool,
    selected: Option<Selection>,
    panel: Panel,
    error: Option<&'static str>,
}

impl Settings {
    pub fn size(cx: &App) -> Size<Pixels> {
        cx.primary_display().map_or(size(px(824.), px(490.)), |d| {
            let bounds = d.visible_bounds().size;
            size(
                (bounds.width - px(48.)).clamp(px(702.), px(824.)),
                (bounds.height - px(80.)).clamp(px(386.), px(490.)),
            )
        })
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let discovery = &cx.global::<Catalog>().discovery;
        let choices = discovery.choices.clone();
        let notices = Notice::list(&discovery.issues);
        let bus = cx.global::<menu::Menu>().bus().clone();
        let installed = bus.installation.clone().filter(Installation::valid);
        cx.on_release(move |_, _| bus.settings_open.set(false))
            .detach();
        Self {
            focus,
            _catalog: cx.observe_global_in::<Catalog>(window, Self::refresh),
            _activation: cx.observe_window_activation(window, |v, w, cx| {
                if w.is_window_active() {
                    if !cx.global::<Catalog>().discovery.issues.is_empty() {
                        cx.set_global(Catalog::load());
                    }
                    v.check(cx);
                }
                cx.notify();
            }),
            _visibility: cx.observe_window_visibility(window, |_, _, _, cx| cx.notify()),
            _failure: cx.observe_global_in::<PickerFailed>(window, |_, _, cx| cx.notify()),
            scroll: ScrollHandle::new(),
            rows: rows(&choices, |d| menu::browser_icon(d.app_path())),
            choices,
            notices,
            access_link_failed: false,
            selected: None,
            panel: Panel::new(installed),
            error: None,
        }
    }

    fn refresh(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let discovery = &cx.global::<Catalog>().discovery;
        let changed = !self.notices.iter().map(|n| &n.issue).eq(&discovery.issues);
        if changed {
            self.notices = Notice::list(&discovery.issues);
            self.access_link_failed = false;
        }
        if changed || self.choices != discovery.choices {
            self.rows = rows(&discovery.choices, |d| menu::browser_icon(d.app_path()));
            self.choices.clone_from(&discovery.choices);
            self.selected = None;
            self.scroll = ScrollHandle::new();
        }
        cx.notify();
    }

    pub fn reopen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.check(cx);
        window.activate_window();
        cx.notify();
    }

    fn toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        let prefs = &cx.global::<Catalog>().preferences;
        let Some(row) = self.rows.get(index).filter(|r| r.editable(prefs)) else {
            return;
        };
        self.selected = Some(Selection::Row(index));
        match prefs.toggled(&row.key) {
            Ok(updated) => {
                self.error = None;
                cx.global_mut::<Catalog>().preferences = updated;
            }
            Err(_) => {
                self.error = Some("保存できませんでした。設定を再読込しました。");
                cx.set_global(Catalog::load());
            }
        }
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if ui::shortcut(event, window, cx) {
            return;
        }
        let key = event.keystroke.key.as_str();
        match key {
            "escape" if !event.is_held => {
                if !cx.stop_active_drag(window) {
                    window.remove_window();
                }
            }
            "up" | "down" | "tab" => {
                let back = key == "up" || (key == "tab" && event.keystroke.modifiers.shift);
                let prefs = &cx.global::<Catalog>().preferences;
                let mut items: Vec<_> = self
                    .rows
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| row.editable(prefs))
                    .map(|(i, _)| Selection::Row(i))
                    .collect();
                if key == "tab" {
                    for action in self.actions(cx) {
                        if matches!(action, Action::ProfileAccess | Action::ReloadProfiles) {
                            items.insert(0, Selection::Action(action));
                        } else {
                            items.push(Selection::Action(action));
                        }
                    }
                }
                let n = items.len();
                if n == 0 {
                    return;
                }
                let i = items
                    .iter()
                    .position(|item| Some(*item) == self.selected)
                    .map_or(if back { n - 1 } else { 0 }, |i| {
                        (i + if back { n - 1 } else { 1 }) % n
                    });
                self.selected = Some(items[i]);
                match items[i] {
                    Selection::Row(i) => self
                        .scroll
                        .scroll_to_item(i + usize::from(!self.notices.is_empty())),
                    Selection::Action(Action::ProfileAccess | Action::ReloadProfiles) => {
                        self.scroll.set_offset(Default::default())
                    }
                    Selection::Action(Action::Login) => self.panel.scroll.scroll_to_bottom(),
                    Selection::Action(_) => self.panel.scroll.set_offset(Default::default()),
                }
                cx.notify();
            }
            "space" | "enter" | "return" if !event.is_held => match self.selected {
                Some(Selection::Row(i)) => self.toggle(i, cx),
                Some(Selection::Action(action)) if self.actions(cx).contains(&action) => {
                    self.act(action, window, cx)
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn render_row(&self, i: usize, colors: Palette, cx: &Context<Self>) -> impl IntoElement {
        let row = &self.rows[i];
        let prefs = &cx.global::<Catalog>().preferences;
        let editable = row.editable(prefs);
        let on = editable && prefs.enabled(&row.key);
        let profile = row.directory.is_some();
        let selected = self.selected == Some(Selection::Row(i));
        let label = match &row.directory {
            Some(dir) => format!("{}、{}、{dir}", row.browser, row.name),
            None => row.name.clone(),
        };
        let mut line = div()
            .id(("preference", i))
            .role(Role::Switch)
            .aria_label(label)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(10.))
            .h(px(if profile {
                PROFILE_HEIGHT
            } else {
                BROWSER_HEIGHT
            }))
            .pl(px(if profile { 52. } else { 12. }))
            .pr(px(14.))
            .bg(rgb(if selected { colors.picked } else { colors.card }));
        if (i > 0 || !self.notices.is_empty()) && !profile {
            line = line.border_t_1().border_color(rgb(colors.border));
        }
        if editable {
            let key = row.key.clone();
            line = line
                .cursor_pointer()
                .hover(move |s| {
                    s.bg(rgb(if selected {
                        colors.picked
                    } else {
                        colors.hover
                    }))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.rows.get(i).is_some_and(|current| current.key == key) {
                        this.toggle(i, cx);
                    }
                }));
        } else {
            line = line.opacity(0.5);
        }
        if let Some(icon) = &row.icon {
            line = line.child(img(icon.clone()).size(px(30.)));
        }
        let mut name = div()
            .flex_1()
            .min_w(px(0.))
            .truncate()
            .child(row.name.clone());
        if !profile {
            name = name.font_weight(FontWeight::SEMIBOLD).text_size(px(15.));
        }
        line = line.child(name);
        if row.browser_only && prefs.has_hidden_profiles(row.browser) {
            line = line.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(colors.error))
                    .child("プロファイルを確認できません"),
            );
        }
        if let Some(dir) = &row.directory {
            line = line.child(
                div()
                    .flex_shrink_0()
                    .text_size(px(12.))
                    .text_color(rgb(colors.sub))
                    .child(dir.clone()),
            );
        }
        let mut switch = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .w(px(34.))
            .h(px(20.))
            .p(px(2.))
            .rounded_full()
            .bg(rgb(if on { colors.on } else { colors.off }));
        if on {
            switch = switch.justify_end();
        }
        line.child(switch.child(div().size(px(16.)).rounded_full().bg(rgb(0xffffff))))
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.panel.installed.is_some() && window.is_window_active() && window.is_visible() {
            let bus = cx.global::<menu::Menu>().bus();
            if !bus.seen.replace(true) {
                crate::setup::mark_presented();
            }
        }
        let colors = Palette::new(window);
        let prefs = &cx.global::<Catalog>().preferences;
        let count = self.choices.iter().filter(|d| prefs.allows(d)).count();
        let mut header = div()
            .flex()
            .items_center()
            .justify_between()
            .flex_shrink_0()
            .child(Self::heading("リンクを開く候補"))
            .child(
                div()
                    .text_color(rgb(colors.sub))
                    .text_size(px(12.))
                    .child(format!("{count} 件表示")),
            );
        if !self.notices.is_empty() {
            header = header.child(self.button(Action::ReloadProfiles, "再読み込み", colors, cx));
        }
        let mut list = div()
            .id("browsers")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .rounded(px(12.))
            .border_1()
            .border_color(rgb(colors.border))
            .bg(rgb(colors.card));
        if !self.notices.is_empty() {
            list = list.child(self.profile_help(colors, cx));
        }
        for i in 0..self.rows.len() {
            list = list.child(self.render_row(i, colors, cx));
        }
        if self.rows.is_empty() && self.notices.is_empty() {
            list = list.child(
                div()
                    .flex()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(colors.sub))
                    .child("対応ブラウザが見つかりません。"),
            );
        }
        let message = if !prefs.readable() {
            Some("設定を読み込めません。再度開いてください。")
        } else {
            self.error
        };
        let mut left = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .gap(px(12.))
            .child(header)
            .child(
                div()
                    .text_color(rgb(colors.sub))
                    .text_size(px(13.))
                    .child("オンにしたブラウザとプロファイルを表示します。"),
            )
            .child(list);
        if let Some(message) =
            message.or_else(|| (count == 0).then_some("表示する候補がありません"))
        {
            left = left.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(colors.error))
                    .child(message),
            );
        }
        if cx.global::<PickerFailed>().0 {
            left = left.child(self.button(Action::Retry, "保留中のリンクを再表示", colors, cx));
        }
        div()
            .size_full()
            .flex()
            .p(px(20.))
            .gap(px(20.))
            .bg(rgb(colors.base))
            .text_color(rgb(colors.fg))
            .text_size(px(14.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(left)
            .child(div().flex_shrink_0().w(px(1.)).bg(rgb(colors.border)))
            .child(self.setup_panel(colors, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::tests::Fixture;

    #[test]
    fn one_master_per_browser_and_only_real_profiles_get_child_switches() {
        let f = Fixture::with_profiles();
        let rows = rows(&f.choices(), |_| None);
        let keys: Vec<_> = rows.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "Google Chrome",
                "Google Chrome/Default",
                "Google Chrome/Profile 1",
                "Safari"
            ]
        );
        assert_eq!(rows[1].name, rows[2].name);
        assert_eq!(rows[1].directory.as_deref(), Some("Default"));
        assert_eq!(rows[2].directory.as_deref(), Some("Profile 1"));
        let prefs = f.preferences().toggled("Google Chrome").unwrap();
        assert!(rows[0].editable(&prefs));
        assert!(!rows[1].editable(&prefs));
        assert!(!rows[2].editable(&prefs));
        assert!(rows[3].editable(&prefs));
    }
}
