mod browser;
mod checks;
mod menu;
mod phi;
mod picker;
mod preferences;
mod settings;
mod setup;
mod ui;

use gpui::{
    App, AppContext, AsyncApp, Bounds, Pixels, QuitMode, Size, TitlebarOptions, WindowBounds,
    WindowHandle, WindowOptions, WindowingRequest,
};
use menu::Menu;
use picker::{Pending, Picker};
use preferences::Catalog;
use settings::Settings;
use setup::Installation;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

enum Event {
    Urls(Vec<String>, bool),
    Settings,
    Reopen,
    Launch,
    Retry,
    Check(checks::Update),
    Quit,
}

// All callbacks run on the main thread. Record intent *before* queueing events:
// settings can close or a window can finish opening before the receiver runs.
pub(crate) struct Bus {
    tx: async_channel::Sender<Event>,
    seen: Cell<bool>,
    startup: Cell<bool>,
    settings_open: Cell<bool>,
    picker_front: Cell<bool>,
    last_check: Cell<u64>,
    installation: Option<Installation>,
}

impl Bus {
    fn post(&self, event: Event) {
        let _ = self.tx.try_send(event);
    }
    fn user(&self, event: Event) {
        self.startup.set(false);
        self.post(event);
    }
    fn protect(&self) -> bool {
        self.settings_open.get() && !self.picker_front.get()
    }
    fn urls(&self, urls: Vec<String>) {
        self.user(Event::Urls(urls, self.protect()));
    }
    fn request(&self) {
        let number = self.last_check.get() + 1;
        self.last_check.set(number);
        self.post(Event::Check(checks::Update::Begin(number)));
    }

    fn first_launch(&self) -> bool {
        self.startup.get() && !self.seen.get()
    }
}

fn options(title: &'static str, size: Size<Pixels>, cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            ..Default::default()
        }),
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    }
}

#[derive(Default)]
struct PickerFailed(bool);
impl gpui::Global for PickerFailed {}

#[derive(Default)]
struct Windows {
    picker: Option<WindowHandle<Picker>>,
    settings: Option<WindowHandle<Settings>>,
    waiting: Rc<RefCell<Pending>>,
}

impl Windows {
    async fn links(&mut self, mut urls: Vec<String>, protected: bool, cx: &mut AsyncApp) {
        cx.update(|app| {
            app.set_global(Catalog::load());
            app.activate(true);
        });
        if self.picker.is_some_and(|handle| {
            handle
                .update(cx, |picker, window, cx| {
                    picker.receive(std::mem::take(&mut urls), protected, window, cx)
                })
                .is_ok()
        }) {
            return;
        }
        {
            let mut waiting = self.waiting.borrow_mut();
            waiting.receive(urls);
            if protected {
                waiting.protect();
            }
        }
        let waiting = self.waiting.clone();
        let choices = cx.update(|app| waiting.borrow().destinations(app.global()));
        let opts =
            cx.update(|app| options("ce-manannan", waiting.borrow().size(choices.len()), app));
        // GPUI only calls the constructor after native window creation succeeds.
        self.picker = cx
            .open_window(opts, move |window, cx| {
                cx.new(|cx| Picker::new(choices, waiting.take(), window, cx))
            })
            .await
            .ok();
        let failed = self.picker.is_none();
        cx.update(|app| app.set_global(PickerFailed(failed)));
    }

    async fn settings(&mut self, auto: bool, bus: &Bus, cx: &mut AsyncApp) {
        if auto && !bus.first_launch() {
            return;
        }
        if let Some(picker) = self.picker {
            let _ = picker.update(cx, |picker, _, cx| picker.protect(cx));
        }
        cx.update(|app| app.set_global(Catalog::load()));
        if self
            .settings
            .is_some_and(|handle| handle.update(cx, Settings::reopen).is_ok())
        {
            cx.update(|app| app.activate(true));
            return;
        }
        let mut opts = cx.update(|app| options(setup::SETTINGS_TITLE, Settings::size(app), app));
        opts.is_resizable = true;
        opts.is_minimizable = true;
        opts.window_min_size = Some(gpui::size(gpui::px(702.), gpui::px(386.)));
        opts.show = !auto;
        opts.focus = !auto;
        if let Ok(handle) = cx
            .open_window(opts, |w, cx| cx.new(|cx| Settings::new(w, cx)))
            .await
        {
            if reveal(handle, auto, bus, cx) {
                self.settings = Some(handle);
                bus.settings_open.set(true);
                if bus.installation.is_some() {
                    bus.request();
                }
            }
        } else {
            eprintln!("設定画面を開けませんでした。");
        }
    }
}

fn reveal<T: gpui::Render + 'static>(
    handle: WindowHandle<T>,
    auto: bool,
    bus: &Bus,
    cx: &mut AsyncApp,
) -> bool {
    if auto && !bus.startup.replace(false) {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
        return false;
    }
    handle
        .update(cx, |_, window, cx| {
            cx.activate(true);
            window.activate_window();
        })
        .is_ok()
}

fn main() {
    let app = gpui_platform::application()
        .with_windowing(WindowingRequest::Headless)
        .with_quit_mode(QuitMode::Explicit);
    let (tx, rx) = async_channel::unbounded();
    let bus = Rc::new(Bus {
        tx,
        seen: Cell::new(setup::presented()),
        startup: Cell::new(true),
        picker_front: Cell::new(false),
        settings_open: Cell::new(false),
        last_check: Cell::new(0),
        installation: Installation::current(),
    });
    let target = Menu::observe_launch(bus.clone());
    let urls = bus.clone();
    app.on_open_urls(move |items| urls.urls(items));
    let reopen = bus.clone();
    app.on_reopen(move |cx| {
        if cx.has_global::<Menu>() {
            reopen.user(Event::Reopen);
        }
    });
    app.run(move |cx| {
        cx.set_global(PickerFailed::default());
        cx.set_global(Menu::new(target));
        cx.spawn(async move |cx| {
            let mut windows = Windows::default();
            let mut checks = checks::Checks::default();
            while let Ok(event) = rx.recv().await {
                match event {
                    Event::Quit => {
                        cx.update(|app| app.quit());
                        break;
                    }
                    Event::Urls(items, protected) => {
                        windows.links(items, protected || bus.protect(), cx).await
                    }
                    Event::Retry => {
                        if cx.update(|app| app.global::<PickerFailed>().0) {
                            windows.links(Vec::new(), true, cx).await;
                        }
                    }
                    Event::Settings | Event::Reopen => windows.settings(false, &bus, cx).await,
                    Event::Launch => windows.settings(true, &bus, cx).await,
                    Event::Check(update) => {
                        if let Some((_, status)) = checks.handle(update, &bus, cx)
                            && let Some(handle) = windows.settings
                        {
                            let _ =
                                handle.update(cx, |settings, _, cx| settings.checked(status, cx));
                        }
                    }
                }
            }
        })
        .detach();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bus() -> (Bus, async_channel::Receiver<Event>) {
        let (tx, rx) = async_channel::unbounded();
        (
            Bus {
                tx,
                seen: Cell::new(false),
                startup: Cell::new(true),
                settings_open: Cell::new(false),
                picker_front: Cell::new(false),
                last_check: Cell::new(0),
                installation: None,
            },
            rx,
        )
    }

    #[test]
    fn only_the_first_normal_launch_opens_settings() {
        let (bus, _rx) = bus();
        assert!(bus.first_launch());
        bus.seen.set(true);
        assert!(!bus.first_launch());
        bus.seen.set(false);
        bus.urls(vec!["https://example.invalid/".into()]);
        assert!(!bus.first_launch());
    }

    #[test]
    fn closing_the_settings_before_dispatch_cannot_remove_input_protection() {
        let (bus, rx) = bus();
        bus.settings_open.set(true);
        bus.urls(vec!["https://first.test".into()]);
        bus.settings_open.set(false);
        bus.urls(vec!["https://second.test".into()]);
        assert!(!bus.startup.get());
        assert!(matches!(rx.try_recv(),Ok(Event::Urls(a,true)) if a[0]=="https://first.test"));
        assert!(matches!(rx.try_recv(),Ok(Event::Urls(b,false)) if b[0]=="https://second.test"));
    }

    #[test]
    fn explicit_actions_cancel_automatic_setup_even_before_dispatch() {
        for action in [Event::Settings, Event::Reopen, Event::Quit] {
            let (bus, _rx) = bus();
            bus.request();
            bus.user(action);
            assert!(!bus.startup.get());
        }
    }

    #[test]
    fn background_settings_does_not_interrupt_a_picker_already_in_front() {
        let (bus, rx) = bus();
        bus.settings_open.set(true);
        bus.picker_front.set(true);
        bus.urls(vec!["https://example.test".into()]);
        assert!(matches!(rx.try_recv(), Ok(Event::Urls(_, false))));
    }
}
