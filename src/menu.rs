use crate::Event;
use async_channel::Sender;
use gpui::{Global, Image, ImageFormat};
use objc2::{AnyThread, DefinedClass, MainThreadOnly, define_class, msg_send, rc::Retained, sel};
use objc2_app_kit::{
    NSBitmapImageRep, NSImage, NSMenu, NSMenuItem, NSSquareStatusItemLength, NSStatusBar,
    NSStatusItem, NSWorkspace,
};
use objc2_foundation::{MainThreadMarker, NSObject, NSPoint, NSRect, NSSize, NSString, ns_string};
use std::{path::Path, sync::Arc};

define_class!(
    // SAFETY: NSObject has no subclass requirements. AppKit calls menu actions on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Sender<Event>]
    struct MenuTarget;

    impl MenuTarget {
        // Queue actions so a native callback never re-enters a borrowed GPUI app.
        #[unsafe(method(showSettings:))]
        fn settings(&self, _: &NSMenuItem) {
            let _ = self.ivars().try_send(Event::Settings);
        }

        #[unsafe(method(quitApp:))]
        fn quit(&self, _: &NSMenuItem) {
            let _ = self.ivars().try_send(Event::Quit);
        }
    }
);

// NSStatusBar and NSMenuItem do not keep the item and its action target alive.
pub struct Menu {
    _item: Retained<NSStatusItem>,
    target: Retained<MenuTarget>,
}

impl Global for Menu {}

impl Menu {
    pub fn new(sender: Sender<Event>) -> Self {
        let mtm = MainThreadMarker::new().expect("AppKit must run on the main thread");
        let this = MenuTarget::alloc(mtm).set_ivars(sender);
        // SAFETY: MenuTarget inherits NSObject's init.
        let target: Retained<MenuTarget> = unsafe { msg_send![super(this), init] };
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSSquareStatusItemLength);
        if let Some(button) = item.button(mtm) {
            let name = ns_string!("ce-manannan");
            if let Some(icon) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                ns_string!("sailboat.fill"),
                Some(name),
            ) {
                icon.setTemplate(true);
                button.setImage(Some(&icon));
            } else {
                button.setTitle(ns_string!("M"));
            }
            button.setToolTip(Some(name));
        }

        let menu = NSMenu::new(mtm);
        // SAFETY: Both selectors refer to one-argument actions on the retained target above.
        unsafe {
            let settings = menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("設定…"),
                Some(sel!(showSettings:)),
                ns_string!(","),
            );
            settings.setTarget(Some(&target));
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            let quit = menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("ce-manannan を終了"),
                Some(sel!(quitApp:)),
                ns_string!("q"),
            );
            quit.setTarget(Some(&target));
        }
        item.setMenu(Some(&menu));
        Self {
            _item: item,
            target,
        }
    }

    pub fn show_settings(&self) {
        let _ = self.target.ivars().try_send(Event::Settings);
    }
}

// Get the installed application's own icon without bundling browser artwork.
pub fn browser_icon(path: &Path) -> Option<Arc<Image>> {
    let path = NSString::from_str(path.to_str()?);
    let icon = NSWorkspace::sharedWorkspace().iconForFile(&path);
    // Select one Retina-sized representation instead of encoding every icon size.
    let mut rect = NSRect::new(NSPoint::new(0., 0.), NSSize::new(64., 64.));
    // SAFETY: rect is writable for the duration of this call. No hints are passed.
    let image = unsafe { icon.CGImageForProposedRect_context_hints(&mut rect, None, None) }?;
    let data = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image)
        .TIFFRepresentation()?;
    Some(Arc::new(Image::from_bytes(
        ImageFormat::Tiff,
        data.to_vec(),
    )))
}
