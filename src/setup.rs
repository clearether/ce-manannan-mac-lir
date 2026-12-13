//! AppKit launch detection, setup status and explicit user actions.
use crate::browser::bundle_identifier;
use objc2::{
    AnyThread, class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::ProtocolObject,
};
use objc2_app_kit::{
    NSApplication, NSApplicationLaunchIsDefaultLaunchKey, NSDraggingItem, NSWindowStyleMask,
    NSWorkspace,
};
use objc2_foundation::{
    MainThreadMarker, NSAppleEventDescriptor, NSAppleEventManager, NSBundle, NSError,
    NSNotification, NSNumber, NSPoint, NSString, NSURL, NSURLVolumeIsLocalKey, NSUserDefaults,
    ns_string,
};
use std::{
    env, fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}

const BUNDLE_ID: &str = "com.github.clearether.ce-manannan";
pub const SETTINGS_TITLE: &str = "ce-manannan の設定";

pub fn presented() -> bool {
    NSUserDefaults::standardUserDefaults().boolForKey(ns_string!("didPresentSetupGuide"))
}

pub fn mark_presented() {
    NSUserDefaults::standardUserDefaults().setBool_forKey(true, ns_string!("didPresentSetupGuide"));
}

// Launch Services can relay a normal launch, so the sender's PID is not a
// reliable indicator of a user opening the application.
fn normal_launch(default: bool, event: Option<(u32, u32)>, special: bool) -> bool {
    default
        && !special
        && event.is_none_or(|(class, id)| {
            class == u32::from_be_bytes(*b"aevt") && id == u32::from_be_bytes(*b"oapp")
        })
}

pub fn is_normal_launch(notification: &NSNotification) -> bool {
    // SAFETY: The notification key is an AppKit constant. AERegistry.h defines
    // these event codes and keywords as 32-bit values. Inspect the event now,
    // while the launch notification is being delivered.
    unsafe {
        let default = notification
            .userInfo()
            .and_then(|d| d.objectForKey(NSApplicationLaunchIsDefaultLaunchKey))
            .is_some_and(|v| {
                v.downcast_ref::<NSNumber>()
                    .is_some_and(NSNumber::boolValue)
            });
        let Some(event) = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent() else {
            return normal_launch(default, None, false);
        };
        let class: u32 = msg_send![&*event, eventClass];
        let id: u32 = msg_send![&*event, eventID];
        let special = [*b"prdt", *b"lgit", *b"svit"].into_iter().any(|key| {
            let param: *const NSAppleEventDescriptor =
                msg_send![&*event, paramDescriptorForKeyword: u32::from_be_bytes(key)];
            !param.is_null()
        });
        normal_launch(default, Some((class, id)), special)
    }
}

pub fn open_login_items(mtm: MainThreadMarker) {
    // Keep the source accessible when System Settings opens in the center.
    let app = NSApplication::sharedApplication(mtm);
    if let Some(settings) = app
        .currentEvent()
        .and_then(|event| event.window(mtm))
        .or_else(|| app.keyWindow())
        && settings.title().to_string() == SETTINGS_TITLE
        && !settings.styleMask().contains(NSWindowStyleMask::FullScreen)
        && let Some(screen) = settings.screen()
    {
        let bounds = screen.visibleFrame();
        let frame = settings.frame();
        let right = bounds.origin.x + bounds.size.width - frame.size.width - 16.;
        if frame.size.width + 32. < bounds.size.width && frame.origin.x < right {
            settings.setFrameOrigin(NSPoint::new(right, frame.origin.y));
        }
    }
    // SAFETY: Public no-argument class method since macOS 13, returning void.
    unsafe {
        let _: () = msg_send![class!(SMAppService), openSystemSettingsLoginItems];
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Login {
    Enabled,
    Approval,
    Check,
}

impl Login {
    fn from_status(status: isize) -> Self {
        // A manually added login item need not be reported as registered.
        match status {
            1 => Self::Enabled,
            2 => Self::Approval,
            _ => Self::Check,
        }
    }

    pub fn instruction(self) -> &'static str {
        match self {
            Self::Enabled => "ログイン時の起動は許可されています。",
            Self::Approval => "システム設定で起動を許可してください。",
            Self::Check => "帆船を「ログイン時に開く」へドラッグします。",
        }
    }
}

pub fn login_status() -> Login {
    autoreleasepool(|_| {
        // SAFETY: SMAppService.h declares mainAppService as a nonnull class
        // property and status as SMAppServiceStatus (NSInteger).
        unsafe {
            let service: *const objc2::runtime::AnyObject =
                msg_send![class!(SMAppService), mainAppService];
            service.as_ref().map_or(Login::Check, |service| {
                Login::from_status(msg_send![service, status])
            })
        }
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installation {
    pub path: PathBuf,
    bundle: (u64, u64),
    executable: (u64, u64),
}

fn identity(path: &Path) -> Option<(u64, u64)> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.dev(), meta.ino()))
}

impl Installation {
    pub fn current() -> Option<Self> {
        let bundle = NSBundle::mainBundle();
        let url = bundle.bundleURL();
        let mut local = None;
        // SAFETY: Foundation writes an NSNumber to this valid object out parameter.
        unsafe {
            url.getResourceValue_forKey_error(&mut local, NSURLVolumeIsLocalKey)
                .ok()?;
        }
        if !local?.downcast_ref::<NSNumber>()?.boolValue() {
            return None;
        }
        let path = PathBuf::from(url.path()?.to_string());
        let directory = path.parent()?;
        if directory != Path::new("/Applications")
            && directory != env::home_dir()?.join("Applications")
        {
            return None;
        }
        let exe = env::current_exe().ok()?;
        if Path::new(&bundle.executableURL()?.path()?.to_string()) != exe {
            return None;
        }
        Self::inspect(&path, &exe)
    }

    fn inspect(path: &Path, exe: &Path) -> Option<Self> {
        if path.file_name()? != "ce-manannan.app"
            || path.canonicalize().ok()? != path
            || exe != path.join("Contents/MacOS/ce-manannan")
            || exe.canonicalize().ok()? != exe
            || !exe.is_file()
            || id_at(path)? != BUNDLE_ID
        {
            return None;
        }
        Some(Self {
            path: path.to_owned(),
            bundle: identity(path)?,
            executable: identity(exe)?,
        })
    }

    pub fn valid(&self) -> bool {
        Self::inspect(&self.path, &self.path.join("Contents/MacOS/ce-manannan")).as_ref()
            == Some(self)
    }

    pub fn drag_item(&self) -> Option<Retained<NSDraggingItem>> {
        if !self.valid() {
            return None;
        }
        // The pasteboard contains the running .app, never the image or executable.
        let path = NSString::from_str(self.path.to_str()?);
        let url = NSURL::fileURLWithPath_isDirectory(&path, true);
        Some(NSDraggingItem::initWithPasteboardWriter(
            NSDraggingItem::alloc(),
            ProtocolObject::from_ref(&*url),
        ))
    }

    // macOS handles the browser consent dialog. Only invoke this from a button
    // action. Treat the OS lookup after completion as the source of truth.
    pub async fn request_browser(&self, _: MainThreadMarker, status: Status) -> bool {
        if !self.valid() {
            return false;
        }
        let (tx, rx) = async_channel::bounded(1);
        let completion = block2::RcBlock::new(move |error: *mut NSError| {
            let _ = tx.try_send(error.is_null());
        });
        NSWorkspace::sharedWorkspace()
            .setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
                &NSBundle::mainBundle().bundleURL(),
                status.browser_scheme(),
                Some(&completion),
            );
        rx.recv().await.unwrap_or(false)
    }

    fn handler(&self, url: &str) -> Handler {
        let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) else {
            return Handler::Unknown;
        };
        let app = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&url);
        let path = app.filter(|a| a.isFileURL()).and_then(|a| a.path());
        path.map_or(Handler::Unknown, |p| {
            self.classify(Path::new(&p.to_string()))
        })
    }

    fn classify(&self, path: &Path) -> Handler {
        if path == self.path {
            return if self.valid() {
                Handler::This
            } else {
                Handler::Unknown
            };
        }
        match id_at(path).as_deref() {
            Some(BUNDLE_ID) | None => Handler::Unknown,
            Some(_) => Handler::Other,
        }
    }

    pub fn handlers(&self) -> [Handler; 2] {
        autoreleasepool(|_| {
            [
                self.handler("http://example.invalid/"),
                self.handler("https://example.invalid/"),
            ]
        })
    }
}

fn id_at(path: &Path) -> Option<String> {
    bundle_identifier(&fs::read(path.join("Contents/Info.plist")).ok()?)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handler {
    This,
    Other,
    Unknown,
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Status {
    pub links: Option<[Handler; 2]>,
    pub login: Option<Login>,
}

impl Status {
    // Start with macOS's web-browser scheme. If a previous selection changed
    // only HTTP, let the next explicit request target the outstanding scheme.
    fn browser_scheme(&self) -> &'static NSString {
        if self.links == Some([Handler::This, Handler::Other]) {
            ns_string!("https")
        } else {
            ns_string!("http")
        }
    }

    pub fn links_label(&self) -> &'static str {
        use Handler::*;
        match self.links {
            Some([This, This]) => "ce-manannan で受け取ります",
            Some([Other, Other]) => "ほかのブラウザが既定です",
            Some([This, Other]) => "HTTP のみこのアプリで受け取ります",
            Some([Other, This]) => "HTTPS のみこのアプリで受け取ります",
            Some(_) => "システム設定で確認してください",
            None => "状態を確認できません",
        }
    }

    pub fn receives_links(&self) -> bool {
        self.links == Some([Handler::This; 2])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn only_normal_application_launch_can_show_settings_automatically() {
        let open = (u32::from_be_bytes(*b"aevt"), u32::from_be_bytes(*b"oapp"));
        assert!(normal_launch(true, Some(open), false));
        assert!(normal_launch(true, None, false));
        assert!(!normal_launch(false, None, false));
        assert!(!normal_launch(false, Some(open), false));
        assert!(!normal_launch(true, Some(open), true));
        assert!(!normal_launch(
            true,
            Some((u32::from_be_bytes(*b"GURL"), u32::from_be_bytes(*b"GURL"))),
            false
        ));
    }

    #[test]
    fn both_web_schemes_must_point_at_the_running_copy() {
        use Handler::*;
        assert!(!Status::default().receives_links());
        for http in [This, Other, Unknown] {
            for https in [This, Other, Unknown] {
                let status = Status {
                    links: Some([http, https]),
                    login: None,
                };
                assert_eq!(status.receives_links(), http == This && https == This);
                assert_eq!(
                    status.browser_scheme().to_string() == "https",
                    http == This && https == Other
                );
            }
        }
    }
    #[test]
    fn login_items_settings_can_be_opened_by_the_system_service() {
        assert!(
            class!(SMAppService)
                .class_method(objc2::sel!(openSystemSettingsLoginItems))
                .is_some()
        );
    }

    #[test]
    fn login_instructions_respect_permission_and_unknown_statuses() {
        for raw in [0, 3, 4, -1, isize::MAX] {
            assert_eq!(Login::from_status(raw), Login::Check);
        }
        assert_eq!(Login::from_status(1), Login::Enabled);
        assert_eq!(Login::from_status(2), Login::Approval);
        assert!(Login::Check.instruction().contains("ログイン時に開く"));
        for login in [Login::Enabled, Login::Approval] {
            assert!(!login.instruction().contains("ドラッグ"));
        }
    }

    #[test]
    fn drags_only_the_original_app_bundle_even_with_other_copies_present() {
        let root = env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("ce-guide-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let build = |name: &str| {
            let path = root.join(name).join("ce-manannan.app");
            fs::create_dir_all(path.join("Contents/MacOS")).unwrap();
            let exe = path.join("Contents/MacOS/ce-manannan");
            fs::write(&exe, b"fixture").unwrap();
            fs::write(
                path.join("Contents/Info.plist"),
                include_bytes!("../Resources/Info.plist"),
            )
            .unwrap();
            (path, exe)
        };
        let (path, exe) = build("テスト Apps");
        let installation = Installation::inspect(&path, &exe).unwrap();
        assert!(installation.valid());
        let item = installation.drag_item().unwrap().item();
        let url = item.downcast_ref::<NSURL>().unwrap();
        assert!(url.isFileURL() && url.hasDirectoryPath());
        assert_eq!(Path::new(&url.path().unwrap().to_string()), path);
        assert_eq!(installation.classify(&path), Handler::This);
        let (other, _) = build("build");
        assert_eq!(installation.classify(&other), Handler::Unknown);
        let alias = root.join("ce-manannan.app");
        symlink(&path, &alias).unwrap();
        assert!(Installation::inspect(&alias, &alias.join("Contents/MacOS/ce-manannan")).is_none());
        fs::rename(&exe, exe.with_extension("old")).unwrap();
        fs::write(&exe, b"new").unwrap();
        assert!(!installation.valid());
        assert!(installation.drag_item().is_none());
        fs::rename(&path, root.join("moved")).unwrap();
        assert!(installation.drag_item().is_none());
        assert_eq!(installation.classify(&path), Handler::Unknown);
        fs::remove_dir_all(root).unwrap();
    }
}
