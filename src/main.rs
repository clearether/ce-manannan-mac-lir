mod browser;
mod menu;
mod picker;
mod preferences;
mod settings;
mod ui;

use gpui::{
    App, AppContext, Bounds, Pixels, QuitMode, Size, TitlebarOptions, WindowBounds, WindowHandle,
    WindowOptions, WindowingRequest,
};
use menu::Menu;
use picker::{Pending, Picker};
use preferences::Catalog;
use settings::Settings;

enum Event {
    Urls(Vec<String>),
    Settings,
    Quit,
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

fn activate(app: &mut App) {
    app.set_global(Catalog::load());
    app.activate(true);
}

fn main() {
    // Accessory activation keeps the menu bar app out of the Dock.
    let app = gpui_platform::application()
        .with_windowing(WindowingRequest::Headless)
        .with_quit_mode(QuitMode::Explicit);
    // Launch Services may deliver URLs before the first window exists.
    let (tx, rx) = async_channel::unbounded();
    let urls = tx.clone();
    app.on_open_urls(move |items| {
        let _ = urls.try_send(Event::Urls(items));
    });
    let reopen = tx.clone();
    app.on_reopen(move |_| {
        let _ = reopen.try_send(Event::Settings);
    });

    app.run(move |cx: &mut App| {
        if rx.is_empty() {
            let _ = tx.try_send(Event::Settings);
        }
        cx.set_global(Menu::new(tx));
        // Serialize window creation: a second event can arrive while open_window is pending.
        cx.spawn(async move |cx| {
            let mut picker: Option<WindowHandle<Picker>> = None;
            let mut settings: Option<WindowHandle<Settings>> = None;
            while let Ok(event) = rx.recv().await {
                match event {
                    Event::Quit => {
                        cx.update(|app| app.quit());
                        break;
                    }
                    Event::Settings => {
                        cx.update(activate);
                        if settings
                            .is_some_and(|handle| handle.update(cx, Settings::reopen).is_ok())
                        {
                            continue;
                        }
                        let opts = cx.update(|app| {
                            options(
                                "ce-manannan の設定",
                                Settings::size(&app.global::<Catalog>().choices),
                                app,
                            )
                        });
                        settings = cx
                            .open_window(opts, move |window, cx| {
                                cx.new(|cx| Settings::new(window, cx))
                            })
                            .await
                            .map_err(|_| eprintln!("設定画面を開けませんでした。"))
                            .ok();
                    }
                    Event::Urls(mut urls) => {
                        cx.update(activate);
                        if picker.is_some_and(|handle| {
                            handle
                                .update(cx, |picker, window, cx| {
                                    picker.receive(std::mem::take(&mut urls), window, cx)
                                })
                                .is_ok()
                        }) {
                            continue;
                        }
                        let mut pending = Pending::default();
                        pending.receive(urls);
                        let choices = cx.update(|app| pending.destinations(app.global()));
                        let opts = cx
                            .update(|app| options("ce-manannan", pending.size(choices.len()), app));
                        picker = cx
                            .open_window(opts, move |window, cx| {
                                cx.new(|cx| Picker::new(choices, pending, window, cx))
                            })
                            .await
                            .map_err(|_| eprintln!("選択画面を開けませんでした。"))
                            .ok();
                    }
                }
            }
        })
        .detach();
    });
}
