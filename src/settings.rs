use crate::{
    browser::{self, Destination},
    menu,
    preferences::{Catalog, Preferences},
    ui::{self, Palette},
};
use gpui::{
    AppContext, Context, FocusHandle, FontWeight, Image, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Pixels, Render, Role, ScrollHandle, Size,
    StatefulInteractiveElement, Styled, Toggled, Window, div, img, px, rgb, size,
};
use std::{path::PathBuf, sync::Arc};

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

pub struct Settings {
    focus: FocusHandle,
    _catalog: gpui::Subscription,
    scroll: ScrollHandle,
    choices: Vec<Destination>,
    rows: Vec<Row>,
    selected: Option<usize>,
    mark: Option<PathBuf>,
    error: Option<&'static str>,
}

impl Settings {
    pub fn size(choices: &[Destination]) -> Size<Pixels> {
        let browsers = choices
            .chunk_by(|a, b| a.browser_name() == b.browser_name())
            .count();
        let profiles = choices.iter().filter(|d| d.profile_dir().is_some()).count();
        let height = BROWSER_HEIGHT * browsers as f32 + PROFILE_HEIGHT * profiles as f32;
        size(px(484.), px(142. + height.clamp(50., 380.)))
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let choices = cx.global::<Catalog>().choices.clone();
        Self {
            focus,
            _catalog: cx.observe_global_in::<Catalog>(window, Self::refresh),
            scroll: ScrollHandle::new(),
            rows: rows(&choices, |d| menu::browser_icon(d.app_path())),
            choices,
            selected: None,
            mark: ui::mark(),
            error: None,
        }
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let choices = &cx.global::<Catalog>().choices;
        if self.choices != *choices {
            window.resize(Self::size(choices));
            self.rows = rows(choices, |d| menu::browser_icon(d.app_path()));
            self.choices.clone_from(choices);
            self.selected = None;
            self.scroll = ScrollHandle::new();
        }
        cx.notify();
    }

    pub fn reopen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        window.activate_window();
        cx.notify();
    }

    fn toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        let prefs = &cx.global::<Catalog>().preferences;
        let Some(row) = self.rows.get(index).filter(|r| r.editable(prefs)) else {
            return;
        };
        self.selected = Some(index);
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
            "escape" if !event.is_held => window.remove_window(),
            "up" | "down" | "tab" => {
                let back = key == "up" || (key == "tab" && event.keystroke.modifiers.shift);
                let n = self.rows.len();
                let mut i = self
                    .selected
                    .unwrap_or(if back { 0 } else { n.saturating_sub(1) });
                for _ in 0..n {
                    i = (i + if back { n - 1 } else { 1 }) % n;
                    if self.rows[i].editable(&cx.global::<Catalog>().preferences) {
                        self.selected = Some(i);
                        self.scroll.scroll_to_item(i);
                        cx.notify();
                        break;
                    }
                }
            }
            "space" | "enter" | "return" if !event.is_held => {
                if let Some(i) = self.selected {
                    self.toggle(i, cx);
                }
            }
            _ => {}
        }
    }

    fn render_row(&self, i: usize, colors: Palette, cx: &Context<Self>) -> impl IntoElement {
        let row = &self.rows[i];
        let prefs = &cx.global::<Catalog>().preferences;
        let editable = row.editable(prefs);
        let on = editable && prefs.enabled(&row.key);
        let profile = row.directory.is_some();
        let selected = self.selected == Some(i);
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
        if i > 0 && !profile {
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
        let colors = Palette::new(window);
        let prefs = &cx.global::<Catalog>().preferences;
        let count = self.choices.iter().filter(|d| prefs.allows(d)).count();
        let mut header = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .h(px(64.))
            .flex_shrink_0();
        if let Some(mark) = &self.mark {
            header = header.child(img(mark.clone()).size(px(46.)));
        }
        header = header.child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .id("heading")
                        .role(Role::Heading)
                        .aria_label("リンクを開く候補")
                        .text_size(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("リンクを開く候補"),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(colors.sub))
                        .child("オンにしたブラウザとプロファイルを選択画面に表示します。"),
                ),
        );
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
        for i in 0..self.rows.len() {
            list = list.child(self.render_row(i, colors, cx));
        }
        if self.rows.is_empty() {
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
        let status = match message {
            Some(error) => error.to_owned(),
            None if count == 0 => "表示する候補がありません".into(),
            None => format!("選択画面に {count} 件表示"),
        };
        let footer = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .h(px(40.))
            .px(px(3.))
            .text_size(px(12.))
            .child(
                div()
                    .text_color(rgb(if message.is_some() {
                        colors.error
                    } else {
                        colors.sub
                    }))
                    .child(status),
            )
            .child(
                div()
                    .id("system-settings")
                    .role(Role::Button)
                    .aria_label(
                        "システム設定を開く。デスクトップと Dock で既定のブラウザを変更できます",
                    )
                    .text_color(rgb(colors.accent))
                    .cursor_pointer()
                    .hover(move |s| s.underline())
                    .child("システム設定を開く ↗")
                    .on_click(cx.listener(|this, _, window, cx| {
                        let task = cx.background_spawn(async { browser::open_settings() });
                        cx.spawn_in(window, async move |this, cx| {
                            let ok = task.await;
                            let _ = this.update_in(cx, |view, _, cx| {
                                if !ok {
                                    view.error = Some("システム設定を開けませんでした。");
                                }
                                cx.notify();
                            });
                        })
                        .detach();
                        this.error = None;
                    })),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .px(px(18.))
            .py(px(12.))
            .gap(px(6.))
            .bg(rgb(colors.base))
            .text_color(rgb(colors.fg))
            .text_size(px(14.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(header)
            .child(list)
            .child(footer)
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
