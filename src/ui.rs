use crate::menu::Menu;
use gpui::{App, KeyDownEvent, Window, WindowAppearance};
use std::{env, path::PathBuf};

pub fn mark() -> Option<PathBuf> {
    let exe = env::current_exe().ok()?;
    let path = exe.parent()?.parent()?.join("Resources/Mark.png");
    path.is_file().then_some(path)
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub base: u32,
    pub fg: u32,
    pub sub: u32,
    pub hover: u32,
    pub picked: u32,
    pub accent: u32,
    pub card: u32,
    pub border: u32,
    pub on: u32,
    pub off: u32,
    pub error: u32,
}

impl Palette {
    pub fn new(window: &Window) -> Self {
        if matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ) {
            Self {
                base: 0x171c24,
                fg: 0xf6f8fc,
                sub: 0xb5c1cf,
                hover: 0x2c3746,
                picked: 0x163f49,
                accent: 0x77eee0,
                card: 0x202832,
                border: 0x36414f,
                on: 0x078b85,
                off: 0x636f80,
                error: 0xffaca3,
            }
        } else {
            Self {
                base: 0xf6f8fb,
                fg: 0x132132,
                sub: 0x4c6074,
                hover: 0xe7eef5,
                picked: 0xd6f2f3,
                accent: 0x006167,
                card: 0xffffff,
                border: 0xdce3eb,
                on: 0x007f78,
                off: 0x9ba7b6,
                error: 0xab352e,
            }
        }
    }
}

pub fn shortcut(event: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
    let mods = &event.keystroke.modifiers;
    if mods.platform && !event.is_held {
        match event.keystroke.key.as_str() {
            "q" => cx.quit(),
            "w" => window.remove_window(),
            "," => cx.global::<Menu>().show_settings(),
            _ => {}
        }
    }
    mods.platform || mods.control || mods.alt
}
