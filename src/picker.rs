use crate::{
    browser::{Destination, Link},
    menu::Menu,
    preferences::Catalog,
    ui::{self, Palette},
};
use gpui::{
    AppContext, ClickEvent, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Pixels, Render, Role, Size, StatefulInteractiveElement, Styled,
    Window, div, img, px, rgb, size,
};
use std::{collections::VecDeque, path::PathBuf};

const PAGE: usize = 6;

struct OriginTooltip(String);

impl Render for OriginTooltip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let colors = Palette::new(window);
        div()
            .id("full-origin")
            .max_w(px(380.))
            .max_h(px(144.))
            .overflow_y_scroll()
            .p(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(colors.border))
            .bg(rgb(colors.card))
            .text_color(rgb(colors.fg))
            .text_size(px(13.))
            .child(self.0.clone())
    }
}

fn origin_heading(title: String) -> impl IntoElement + Styled {
    let full = title.clone();
    div()
        .id("heading")
        .role(Role::Heading)
        .aria_label(title.clone())
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis_middle()
        .text_size(px(17.))
        .font_weight(FontWeight::SEMIBOLD)
        .hoverable_tooltip(move |_, cx| cx.new(|_| OriginTooltip(full.clone())).into())
        .child(title)
}

#[derive(Default)]
pub struct Pending {
    links: VecDeque<Link>,
    selected: usize,
    sequence: u64,
    guarded: bool,
    confirmed: bool,
}

impl Pending {
    pub fn protect(&mut self) {
        self.guarded = true;
        self.confirmed = false;
    }

    fn needs_choice(&self) -> bool {
        self.guarded && !self.confirmed
    }

    fn number(&mut self, index: usize, count: usize) -> bool {
        if !self.guarded {
            return true;
        }
        if index < count {
            self.selected = index;
            self.confirmed = true;
        }
        false
    }

    pub fn receive(&mut self, urls: Vec<String>) {
        self.links.extend(urls.into_iter().filter_map(Link::parse));
    }

    pub fn destinations(&self, catalog: &Catalog) -> Vec<Destination> {
        if self.links.is_empty() {
            return vec![];
        }
        catalog
            .preferences
            .filter(catalog.discovery.choices.clone())
    }

    pub fn size(&self, count: usize) -> Size<Pixels> {
        size(px(436.), px(132. + 60. * count.clamp(1, PAGE) as f32))
    }

    fn step(&mut self, count: usize, backwards: bool) {
        if count > 0 {
            if self.needs_choice() {
                self.confirmed = true;
                if backwards {
                    self.selected = count - 1;
                }
            } else {
                self.selected = (self.selected + if backwards { count - 1 } else { 1 }) % count;
            }
        }
    }

    fn reselect(&mut self, old: &[Destination], new: &[Destination]) {
        let before = old.get(self.selected);
        self.selected = old
            .get(self.selected)
            .and_then(|selected| {
                let key = selected.key();
                new.iter().position(|d| d.key() == key)
            })
            .unwrap_or(0);
        if before != new.get(self.selected) {
            self.protect();
        }
    }

    fn advance(&mut self) {
        self.links.pop_front();
        self.selected = 0;
        self.sequence += 1;
        self.confirmed = false;
        if self.links.is_empty() {
            self.guarded = false;
        }
    }

    // A second click can arrive after the first link has already been processed.
    fn accepts_click(&self, sequence: u64, event: &ClickEvent) -> bool {
        sequence == self.sequence && event.click_count() == 1
    }
}

pub struct Picker {
    focus: FocusHandle,
    _catalog: gpui::Subscription,
    _activation: gpui::Subscription,
    pressed: Option<(u64, usize)>,
    choices: Vec<Destination>,
    pending: Pending,
    busy: bool,
    notice: Option<&'static str>,
    icon: Option<PathBuf>,
}

impl Picker {
    pub fn new(
        choices: Vec<Destination>,
        pending: Pending,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let bus = cx.global::<Menu>().bus().clone();
        bus.picker_front.set(window.is_window_active());
        let on_close = bus.clone();
        cx.on_release(move |_, _| on_close.picker_front.set(false))
            .detach();
        window.focus(&focus, cx);
        Self {
            focus,
            _catalog: cx.observe_global_in::<Catalog>(window, Self::refresh),
            _activation: cx.observe_window_activation(window, move |picker, window, cx| {
                bus.picker_front.set(window.is_window_active());
                picker.pressed = None;
                if window.is_window_active() && bus.settings_open.get() {
                    picker.protect(cx);
                }
            }),
            pressed: None,
            choices,
            pending,
            busy: false,
            notice: None,
            icon: ui::mark(),
        }
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let choices = self.pending.destinations(cx.global());
        if choices != self.choices {
            self.pressed = None;
        }
        self.pending.reselect(&self.choices, &choices);
        if self.choices.len() != choices.len() {
            window.resize(self.pending.size(choices.len()));
        }
        self.choices = choices;
        cx.notify();
    }

    pub fn protect(&mut self, cx: &mut Context<Self>) {
        self.pending.protect();
        self.pressed = None;
        cx.notify();
    }

    pub fn receive(
        &mut self,
        urls: Vec<String>,
        protected: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if protected {
            self.protect(cx);
        }
        let first = self.pending.links.is_empty();
        self.pending.receive(urls);
        if first {
            self.refresh(window, cx);
        }
        window.activate_window();
        cx.notify();
    }

    fn advance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pending.advance();
        self.notice = None;
        if self.pending.links.is_empty() {
            window.remove_window();
        } else {
            cx.activate(true);
            window.activate_window();
            cx.notify();
        }
    }

    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(link) = self.pending.links.front().cloned() else {
            return;
        };
        if self.choices.is_empty() && index == 0 {
            cx.global::<Menu>().show_settings();
            return;
        }
        let Some(choice) = self.choices.get(index).cloned() else {
            return;
        };
        let prefs = &cx.global::<Catalog>().preferences;
        if let Some(updated) = prefs.changed_on_disk() {
            cx.global_mut::<Catalog>().preferences = updated;
            self.notice = Some("設定が変更されました。選び直してください");
            self.refresh(window, cx);
            return;
        }
        if !prefs.allows(&choice) {
            self.refresh(window, cx);
            return;
        }
        self.busy = true;
        self.notice = None;
        cx.notify();
        let task = cx.background_spawn(async move { choice.open(&link) });
        cx.spawn_in(window, async move |this, cx| {
            let ok = task.await;
            let _ = this.update_in(cx, |picker, window, cx| {
                picker.busy = false;
                if ok {
                    picker.advance(window, cx);
                } else {
                    picker.notice = Some("起動できませんでした。選び直してください");
                    cx.set_global(Catalog::load());
                    picker.refresh(window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if ui::shortcut(event, window, cx) || self.busy {
            return;
        }
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;
        let count = self.choices.len();
        match key {
            "escape" if !event.is_held => self.advance(window, cx),
            "up" | "down" | "tab" if !self.pending.guarded || !event.is_held => {
                self.pending
                    .step(count, key == "up" || (key == "tab" && mods.shift));
                cx.notify();
            }
            "enter" | "return"
                if !event.is_held && (!self.pending.needs_choice() || count == 0) =>
            {
                self.choose(self.pending.selected, window, cx)
            }
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" if !event.is_held => {
                let index = usize::from(key.as_bytes()[0] - b'1');
                if self.pending.number(index, count) {
                    self.choose(index, window, cx);
                } else {
                    cx.notify();
                }
            }
            _ => {}
        }
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Palette {
            base,
            fg,
            sub,
            hover,
            picked,
            accent,
            ..
        } = Palette::new(window);
        let setup = !self.pending.links.is_empty() && self.choices.is_empty();
        let links = &self.pending.links;
        let title = match links.front() {
            Some(link) => link.origin.clone(),
            None => "このリンクは開けません".into(),
        };
        let sequence = self.pending.sequence;
        let label = if setup && !cx.global::<Catalog>().preferences.readable() {
            "設定を読み込めないため、リンクを保留しています".to_string()
        } else if let Some(notice) = self.notice {
            notice.to_string()
        } else if self.busy {
            "開いています…".into()
        } else if setup {
            "開ける候補がありません".into()
        } else if links.is_empty() {
            "リンクの形式を確認してください".into()
        } else if self.pending.needs_choice() {
            "候補を選択してください".into()
        } else if links.len() > 1 {
            format!("開くブラウザを選択   ·   残り {} 件", links.len())
        } else {
            "開くブラウザを選択".into()
        };

        let mut header = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(4.))
            .h(px(62.));
        if let Some(path) = self.icon.clone() {
            header = header.child(img(path).size(px(44.)));
        }
        header = header.child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(origin_heading(title))
                .child(div().text_size(px(12.)).text_color(rgb(sub)).child(label)),
        );

        let mut body = div()
            .size_full()
            .flex()
            .flex_col()
            .p(px(14.))
            .bg(rgb(base))
            .text_color(rgb(fg))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(header);

        let count = self.choices.len() + usize::from(setup);
        if links.is_empty() {
            body = body.child(
                div()
                    .h(px(60.))
                    .flex()
                    .items_center()
                    .child("HTTP と HTTPS のリンクに対応しています。"),
            );
        }
        let start = self.pending.selected / PAGE * PAGE;
        for i in start..(start + PAGE).min(count) {
            let (name, detail) = if setup {
                let catalog = cx.global::<Catalog>();
                let detail = if !catalog.preferences.readable() {
                    "設定ファイルの状態を確認してください"
                } else if !catalog.discovery.issues.is_empty() {
                    "プロファイルの状態と利用できる候補を確認してください"
                } else {
                    "ブラウザまたはプロファイルをオンにしてください"
                };
                ("設定を開く".into(), detail.into())
            } else {
                self.choices[i].labels()
            };
            let rendered = self.choices.get(i).cloned();
            let active = self.pending.selected == i && !self.pending.needs_choice();
            let badge = if i < 9 {
                (i + 1).to_string()
            } else {
                "·".into()
            };
            let row = div()
                .id(("choice", i))
                .role(Role::Button)
                .aria_label(format!("{name}、{detail}"))
                .flex()
                .items_center()
                .gap(px(12.))
                .h(px(56.))
                .mb(px(4.))
                .px(px(12.))
                .rounded(px(10.))
                .bg(rgb(if active { picked } else { base }))
                .cursor_pointer()
                .hover(move |s| s.bg(rgb(if active { picked } else { hover })))
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, window, _| {
                        this.pressed =
                            (window.is_window_active() && !event.first_mouse && !this.busy)
                                .then_some((sequence, i));
                    }),
                )
                .on_click(cx.listener(move |this, event, window, cx| {
                    let pressed = this.pressed.take();
                    if this.pending.accepts_click(sequence, event)
                        && this.choices.get(i) == rendered.as_ref()
                        && (!this.pending.guarded
                            || (window.is_window_active() && pressed == Some((sequence, i))))
                    {
                        this.choose(i, window, cx);
                    }
                }))
                .child(
                    div()
                        .size(px(26.))
                        .flex()
                        .justify_center()
                        .items_center()
                        .rounded(px(7.))
                        .bg(rgb(if active { accent } else { hover }))
                        .text_color(rgb(if active { base } else { sub }))
                        .text_size(px(13.))
                        .child(badge),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(15.))
                                .child(name),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_color(rgb(sub))
                                .text_size(px(12.))
                                .child(detail),
                        ),
                )
                .child(
                    div()
                        .text_color(rgb(accent))
                        .child(if active { "↵" } else { "" }),
                );
            body = body.child(row);
        }
        let mut footer = div()
            .flex()
            .flex_1()
            .items_center()
            .justify_between()
            .px(px(6.))
            .text_color(rgb(sub))
            .text_size(px(12.))
            .child(if count == 0 {
                ""
            } else if self.pending.guarded && !setup {
                "↑ ↓ 数字で選択  ↵ 開く"
            } else {
                "↑ ↓  選択     ↵  開く"
            });
        if count > PAGE {
            let next = if start + PAGE < count {
                start + PAGE
            } else {
                0
            };
            footer = footer.child(
                div()
                    .id("next")
                    .role(Role::Button)
                    .aria_label("次の候補を表示")
                    .cursor_pointer()
                    .child(format!(
                        "{} / {}   次へ ›",
                        start / PAGE + 1,
                        count.div_ceil(PAGE)
                    ))
                    .on_click(cx.listener(move |this, event, _, cx| {
                        if this.pending.accepts_click(sequence, event) && next < this.choices.len()
                        {
                            this.pending.selected = next;
                            this.pending.confirmed = false;
                            cx.notify();
                        }
                    })),
            );
        }
        body.child(
            footer.child(
                div()
                    .id("cancel")
                    .role(Role::Button)
                    .aria_label("キャンセル")
                    .cursor_pointer()
                    .hover(move |s| s.text_color(rgb(fg)))
                    .child("Esc  キャンセル")
                    .on_click(cx.listener(move |this, event, window, cx| {
                        if !this.busy && this.pending.accepts_click(sequence, event) {
                            this.advance(window, cx);
                        }
                    })),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_click_and_stale_input_cannot_process_the_next_link() {
        let click = |click_count| {
            ClickEvent::Mouse(gpui::MouseClickEvent {
                up: gpui::MouseUpEvent {
                    click_count,
                    ..Default::default()
                },
                ..Default::default()
            })
        };
        let mut pending = Pending::default();
        pending.receive(vec![
            "https://first.test/".into(),
            "https://next.test/".into(),
        ]);
        let first = pending.sequence;
        assert!(pending.accepts_click(first, &click(1)));
        // Cancel and a successful launch both advance the queue before the second click.
        pending.advance();
        assert!(!pending.accepts_click(first, &click(1)));
        for count in [2, 3] {
            assert!(!pending.accepts_click(first, &click(count)));
            assert!(!pending.accepts_click(pending.sequence, &click(count)));
        }
        assert_eq!(pending.links.front().unwrap().origin, "https://next.test");
        assert!(pending.accepts_click(pending.sequence, &click(1)));
    }

    #[test]
    fn long_origins_keep_both_ends_and_never_include_the_query() {
        let prefix = "abcdefghij.".repeat(6);
        for suffix in ["work.test:8443", "home.test:8444"] {
            let link = Link::parse(format!(
                "https://{prefix}{suffix}/private?secret=1#fragment"
            ))
            .unwrap();
            assert_eq!(link.origin, format!("https://{prefix}{suffix}"));
            let mut heading = origin_heading(link.origin);
            assert!(matches!(
                heading.text_style().text_overflow,
                Some(gpui::TextOverflow::TruncateMiddle(_))
            ));
        }
    }

    #[test]
    fn rediscovery_updates_a_renamed_profile_without_consuming_the_link() {
        let f = crate::browser::tests::Fixture::with_profiles();
        let snapshot = || Catalog {
            discovery: f.discover(),
            preferences: f.preferences(),
        };
        let mut pending = Pending::default();
        pending.receive(vec!["https://waiting.test/".into()]);
        let old = pending.destinations(&snapshot());
        pending.step(old.len(), false);
        f.state(r#"{"profile":{"info_cache":{"Profile 1":{"name":"変更後"}}}}"#);
        let refreshed = snapshot();
        let new = pending.destinations(&refreshed);
        pending.reselect(&old, &new);
        assert_eq!(pending.selected, 0);
        assert_eq!(new[0].key(), old[1].key());
        assert_eq!(new[0].labels(), refreshed.discovery.choices[0].labels());
        assert_eq!(new[0].labels().0, "変更後");
        assert_eq!(
            pending.links.front().unwrap().origin,
            "https://waiting.test"
        );
    }

    #[test]
    fn live_settings_changes_preserve_selection_and_pending_links() {
        let f = crate::browser::tests::Fixture::with_profiles();
        let mut pending = Pending::default();
        pending.receive(vec![
            "https://first.test/".into(),
            "https://next.test/".into(),
        ]);
        let all = f.choices();
        pending.step(all.len(), true);
        let prefs = f.preferences().toggled(&all[0].key()).unwrap();
        let filtered = prefs.filter(f.choices());
        pending.reselect(&all, &filtered);
        assert_eq!(pending.selected, 1);
        assert_eq!(filtered[pending.selected].browser_name(), "Safari");
        let none = prefs
            .toggled("Safari")
            .unwrap()
            .toggled("Google Chrome")
            .unwrap()
            .filter(f.choices());
        pending.reselect(&filtered, &none);
        assert!(none.is_empty());
        assert_eq!(pending.selected, 0);
        pending.reselect(&none, &all);
        assert_eq!(pending.links.len(), 2);
        assert_eq!(pending.links.front().unwrap().origin, "https://first.test");
    }

    #[test]
    fn additional_links_do_not_replace_the_active_link_or_choice() {
        let mut pending = Pending::default();
        assert!(pending.links.is_empty());
        pending.receive(vec!["https://a.test/".into(), "file:///invalid".into()]);
        pending.step(3, true);
        pending.receive(vec!["https://b.test/".into()]);
        assert_eq!(pending.selected, 2);
        assert_eq!(pending.links[0].origin, "https://a.test");
        pending.advance();
        assert_eq!(pending.selected, 0);
        assert_eq!(pending.links[0].origin, "https://b.test");
        pending.advance();
        assert!(pending.links.is_empty());
    }

    #[test]
    fn invalid_input_never_enqueues_a_link() {
        let mut pending = Pending::default();
        pending.receive(vec!["file:///x".into()]);
        assert!(pending.links.is_empty());
        pending.step(0, false);
        assert_eq!(pending.selected, 0);
    }

    #[test]
    fn navigation_reaches_the_next_page_and_wraps_both_ways() {
        let mut pending = Pending::default();
        pending.receive(vec!["https://a.test/".into()]);
        for _ in 0..PAGE {
            pending.step(PAGE + 1, false);
        }
        assert_eq!(pending.selected, PAGE);
        pending.step(PAGE + 1, false);
        assert_eq!(pending.selected, 0);
        pending.step(PAGE + 1, true);
        assert_eq!(pending.selected, PAGE);
    }

    #[test]
    fn a_later_valid_link_recovers_from_invalid_input() {
        let mut pending = Pending::default();
        pending.receive(vec!["file:///x".into()]);
        pending.receive(vec!["https://example.test/a".into()]);
        assert_eq!(pending.links.len(), 1);
        assert_eq!(pending.links[0].origin, "https://example.test");
    }
}

#[cfg(test)]
mod guard_tests {
    use super::*;

    #[test]
    fn losing_chrome_requires_a_new_selection_before_return_can_open_safari() {
        let f = crate::browser::tests::Fixture::with_profiles();
        let catalog = || Catalog {
            discovery: f.discover(),
            preferences: f.preferences(),
        };
        let mut p = Pending::default();
        p.receive(vec!["https://waiting.test/".into()]);
        let old = p.destinations(&catalog());
        assert!(!p.needs_choice());
        f.state("{");
        let new = p.destinations(&catalog());
        assert_eq!(new.len(), 1);
        assert_eq!(new[0].browser_name(), "Safari");
        p.reselect(&old, &new);
        assert!(p.needs_choice());
        assert_eq!(p.links.len(), 1);
        p.step(1, false);
        assert!(!p.needs_choice());
    }

    #[test]
    fn recovering_from_zero_choices_cannot_consume_or_confirm_pending_links() {
        let f = crate::browser::tests::Fixture::with_profiles();
        f.preferences().toggled("Safari").unwrap();
        let mut pending = Pending::default();
        pending.receive(vec!["https://one.test/".into(), "https://two.test/".into()]);
        let visible = |p: &Pending| {
            p.destinations(&Catalog {
                discovery: f.discover(),
                preferences: f.preferences(),
            })
        };
        let old = visible(&pending);
        f.state("{}");
        let empty = visible(&pending);
        assert!(empty.is_empty());
        pending.reselect(&old, &empty);
        f.state(r#"{"profile":{"info_cache":{"Default":{"name":"変更後"}}}}"#);
        let restored = visible(&pending);
        assert_eq!(restored.len(), 1);
        pending.reselect(&empty, &restored);
        assert!(pending.needs_choice());
        assert_eq!(pending.links.len(), 2);
        assert_eq!(pending.links[0].origin, "https://one.test");
        assert_eq!(pending.links[1].origin, "https://two.test");
    }

    #[test]
    fn late_events_and_completion_never_confirm_a_different_link() {
        let mut p = Pending::default();
        p.receive(vec!["https://one.test/".into()]);
        assert!(p.number(0, 2));
        p.protect();
        assert!(p.needs_choice());
        assert!(!p.number(7, 2));
        assert!(p.needs_choice());
        p.receive(vec!["https://two.test/".into()]);
        assert!(p.needs_choice());
        assert!(!p.number(1, 2));
        assert_eq!(p.selected, 1);
        assert!(!p.needs_choice());
        p.advance();
        assert!(p.needs_choice());
        p.step(2, false);
        assert_eq!(p.selected, 0);
        assert!(!p.needs_choice());
        p.advance();
        assert!(!p.guarded);
    }

    #[test]
    fn previously_confirmed_choice_cannot_switch_profiles_on_refresh() {
        let f = crate::browser::tests::Fixture::with_profiles();
        let choices = f.choices();
        let mut p = Pending::default();
        p.protect();
        p.step(choices.len(), false);
        assert!(!p.needs_choice());
        p.reselect(&choices, &choices[1..]);
        assert!(p.needs_choice());
        p.step(0, false);
        assert!(p.needs_choice());
    }
}
