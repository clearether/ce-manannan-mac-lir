use crate::{Bus, Event, setup};
use gpui::{Global, Image, ImageFormat};
use objc2::{
    AnyThread, DefinedClass, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::ProtocolObject, sel,
};
use objc2_app_kit::{
    NSApplication, NSApplicationDidFinishLaunchingNotification, NSBitmapImageRep, NSDragOperation,
    NSDraggingContext, NSDraggingSession, NSDraggingSource, NSEventType, NSImage, NSMenu,
    NSMenuItem, NSSquareStatusItemLength, NSStatusBar, NSStatusItem, NSWorkspace,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSNotification, NSNotificationCenter, NSObject, NSObjectProtocol,
    NSPoint, NSRect, NSSize, NSString, ns_string,
};
use std::{path::Path, rc::Rc, sync::Arc};

define_class!(
    // SAFETY: NSObject has no subclass requirements. AppKit calls menu actions on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Rc<Bus>]
    pub(crate) struct MenuTarget;

    // SAFETY: NSObject already implements this protocol. The app retains the
    // target throughout the session, even if settings close while dragging.
    unsafe impl NSObjectProtocol for MenuTarget {}
    unsafe impl NSDraggingSource for MenuTarget {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn drag_operations(&self, _: &NSDraggingSession, context: NSDraggingContext) -> NSDragOperation {
            drag_operations(context)
        }
    }

    impl MenuTarget {
        // Queue actions so a native callback never re-enters a borrowed GPUI app.
        #[unsafe(method(showSettings:))]
        fn settings(&self, _: &NSMenuItem) {
            self.ivars().user(Event::Settings);
        }

        #[unsafe(method(didLaunch:))]
        fn launched(&self, note: &NSNotification) {
            if setup::is_normal_launch(note) {
                self.ivars().post(Event::Launch);
            }
        }

        #[unsafe(method(quitApp:))]
        fn quit(&self, _: &NSMenuItem) {
            self.ivars().user(Event::Quit);
        }
    }
);

fn drag_operations(context: NSDraggingContext) -> NSDragOperation {
    if context == NSDraggingContext::OutsideApplication {
        NSDragOperation::Copy | NSDragOperation::Link | NSDragOperation::Generic
    } else {
        NSDragOperation::None
    }
}

// NSStatusBar and NSMenuItem do not keep the item and its action target alive.
pub struct Menu {
    _item: Retained<NSStatusItem>,
    target: Retained<MenuTarget>,
}

impl Global for Menu {}

impl Menu {
    pub fn observe_launch(bus: Rc<Bus>) -> Retained<MenuTarget> {
        let mtm = MainThreadMarker::new().expect("AppKit must run on the main thread");
        let this = MenuTarget::alloc(mtm).set_ivars(bus);
        // SAFETY: MenuTarget inherits NSObject's init.
        let target: Retained<MenuTarget> = unsafe { msg_send![super(this), init] };
        // SAFETY: didLaunch: receives exactly one NSNotification on the main thread.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &target,
                sel!(didLaunch:),
                Some(NSApplicationDidFinishLaunchingNotification),
                None,
            );
        }
        target
    }

    pub fn new(target: Retained<MenuTarget>) -> Self {
        let mtm = target.mtm();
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
                ns_string!("終了"),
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

    pub fn bus(&self) -> &Rc<Bus> {
        self.target.ivars()
    }

    pub fn show_settings(&self) {
        self.bus().user(Event::Settings);
    }

    // GPUI's directory drag would replace the sailboat with a folder icon.
    pub fn drag_app(&self, installation: &setup::Installation) -> Option<()> {
        let mtm = self.target.mtm();
        let event = NSApplication::sharedApplication(mtm).currentEvent()?;
        if event.r#type() != NSEventType::LeftMouseDragged {
            return None;
        }
        let view = event.window(mtm)?.contentView()?;
        let item = installation.drag_item()?;
        let point = view.convertPoint_fromView(event.locationInWindow(), None);
        set_drag_preview(&item, &crate::ui::mark()?, point)?;
        view.beginDraggingSessionWithItems_event_source(
            &NSArray::from_slice(&[&*item]),
            &event,
            ProtocolObject::from_ref(&*self.target),
        );
        Some(())
    }
}

// Decode the same PNG the settings panel displays. NSWorkspace's file icon
// can be a system-composited, multi-representation image.
fn set_drag_preview(
    item: &objc2_app_kit::NSDraggingItem,
    path: &Path,
    point: NSPoint,
) -> Option<()> {
    const SIDE: f64 = 64.;
    let image =
        NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(path.to_str()?))?;
    if !image.isValid() {
        return None;
    }
    let size = NSSize::new(SIDE, SIDE);
    image.setSize(size);
    let frame = NSRect::new(NSPoint::new(point.x - SIDE / 2., point.y - SIDE / 2.), size);
    // SAFETY: AppKit accepts an NSImage as the contents of the drag frame.
    unsafe { item.setDraggingFrame_contents(frame, Some(&image)) };
    Some(())
}

#[test]
fn dragging_the_app_never_offers_move_or_delete() {
    let outside = drag_operations(NSDraggingContext::OutsideApplication);
    assert!(outside.contains(NSDragOperation::Copy));
    assert!(!outside.intersects(NSDragOperation::Move | NSDragOperation::Delete));
    assert!(drag_operations(NSDraggingContext::WithinApplication).is_empty());
}

// Get the installed application's own icon without bundling browser artwork.
pub fn browser_icon(path: &Path) -> Option<Arc<Image>> {
    let path = NSString::from_str(path.to_str()?);
    let icon = NSWorkspace::sharedWorkspace().iconForFile(&path);
    // Select one Retina-sized representation instead of encoding every icon size.
    let mut rect = NSRect::new(NSPoint::new(0., 0.), NSSize::new(64., 64.));
    // SAFETY: rect is writable for the duration of this call. No hints are passed.
    let image = unsafe { icon.CGImageForProposedRect_context_hints(&mut rect, None, None) }?;
    let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image);
    // SAFETY: An empty properties dictionary uses the standard PNG encoder settings.
    let data = unsafe {
        rep.representationUsingType_properties(
            objc2_app_kit::NSBitmapImageFileType::PNG,
            &objc2_foundation::NSDictionary::new(),
        )
    }?;
    Some(Arc::new(Image::from_bytes(ImageFormat::Png, data.to_vec())))
}

#[test]
fn preview_is_one_square_image_centered_at_the_drag_point() {
    let url =
        objc2_foundation::NSURL::fileURLWithPath_isDirectory(ns_string!("/tmp/mock.app"), true);
    let item = objc2_app_kit::NSDraggingItem::initWithPasteboardWriter(
        objc2_app_kit::NSDraggingItem::alloc(),
        ProtocolObject::from_ref(&*url),
    );
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Resources/AppIcon.png");
    set_drag_preview(&item, &path, NSPoint::new(90., 120.)).unwrap();
    let frame = item.draggingFrame();
    assert_eq!(frame.origin, NSPoint::new(58., 88.));
    assert_eq!(frame.size, NSSize::new(64., 64.));
    let parts = item.imageComponents().unwrap();
    assert_eq!(parts.count(), 1);
    let contents = parts.objectAtIndex(0).contents().unwrap();
    let image = contents.downcast_ref::<NSImage>().unwrap();
    assert!(image.isValid());
    assert_eq!(image.size(), frame.size);
}
