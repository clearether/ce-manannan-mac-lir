use objc2_foundation::{
    NSData, NSDictionary, NSPropertyListReadOptions, NSPropertyListSerialization, NSString,
    ns_string,
};
use serde_json::Value;
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use url::Url;

#[derive(Clone)]
pub struct Link {
    raw: String,
    pub origin: String,
}

impl Link {
    pub fn parse(raw: String) -> Option<Self> {
        let (scheme, rest) = raw.split_once("://")?;
        if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
            || rest.starts_with(['/', '?', '#'])
            || raw.contains('\\')
            || raw.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return None;
        }
        let url = Url::parse(&raw).ok()?;
        if !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port() == Some(0)
        {
            return None;
        }
        // Retain the original query encoding for signed links. Display only the origin.
        Some(Self {
            raw,
            origin: url.origin().ascii_serialization(),
        })
    }
}

#[derive(PartialEq, Eq)]
struct Browser {
    bundle_id: &'static str,
    name: &'static str,
    data: Option<&'static str>,
}

impl Browser {
    fn matches_app(&self, app: &Path) -> bool {
        // Read the plist directly each time. NSBundle may cache metadata for a replaced app.
        let path = app.join("Contents/Info.plist");
        path.is_file()
            && fs::read(path)
                .ok()
                .and_then(|bytes| bundle_identifier(&bytes))
                .is_some_and(|id| id.eq_ignore_ascii_case(self.bundle_id))
    }
}

pub(crate) fn bundle_identifier(bytes: &[u8]) -> Option<String> {
    let data = NSData::with_bytes(bytes);
    // SAFETY: the optional out parameter for the detected plist format is null.
    let plist = unsafe {
        NSPropertyListSerialization::propertyListWithData_options_format_error(
            &data,
            NSPropertyListReadOptions::Immutable,
            std::ptr::null_mut(),
        )
    }
    .ok()?;
    let dictionary = plist.downcast_ref::<NSDictionary>()?;
    let value = dictionary.objectForKey(ns_string!("CFBundleIdentifier"))?;
    Some(value.downcast_ref::<NSString>()?.to_string())
}

const BROWSERS: &[Browser] = &[
    Browser {
        name: "Google Chrome",
        bundle_id: "com.google.Chrome",
        data: Some("Google/Chrome"),
    },
    Browser {
        name: "Safari",
        bundle_id: "com.apple.Safari",
        data: None,
    },
    Browser {
        name: "Microsoft Edge",
        bundle_id: "com.microsoft.edgemac",
        data: Some("Microsoft Edge"),
    },
    Browser {
        name: "Brave Browser",
        bundle_id: "com.brave.Browser",
        data: Some("BraveSoftware/Brave-Browser"),
    },
    Browser {
        name: "Vivaldi",
        bundle_id: "com.vivaldi.Vivaldi",
        data: Some("Vivaldi"),
    },
    Browser {
        name: "Chromium",
        bundle_id: "org.chromium.Chromium",
        data: Some("Chromium"),
    },
    Browser {
        name: "Phi",
        bundle_id: crate::phi::BUNDLE_ID,
        data: Some("com.phibrowser.Mac"),
    },
    Browser {
        name: "Firefox",
        bundle_id: "org.mozilla.firefox",
        data: None,
    },
    Browser {
        name: "Arc",
        bundle_id: "company.thebrowser.Browser",
        data: None,
    },
    Browser {
        name: "Dia",
        bundle_id: "company.thebrowser.dia",
        data: None,
    },
];

#[derive(Clone, Debug, Eq, PartialEq)]
struct Profile {
    dir: String,
    name: String,
}

fn profile_number(dir: &str) -> Option<u32> {
    let number = dir.strip_prefix("Profile ")?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    number.parse().ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileError {
    AccessDenied,
    Unreadable,
    Invalid,
    NoProfiles,
}

impl From<io::Error> for ProfileError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::PermissionDenied => Self::AccessDenied,
            _ => Self::Unreadable,
        }
    }
}

enum ProfileIndex {
    Missing,
    Available(Vec<Profile>),
}

fn profiles(root: &Path) -> Result<ProfileIndex, ProfileError> {
    let path = root.join("Local State");
    // Only an absent directory entry permits an unqualified launch. A dangling
    // symlink or a file disappearing between inspection and read is not enough.
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(ProfileIndex::Missing),
        Err(e) => return Err(e.into()),
        Ok(meta) if !meta.is_file() => return Err(ProfileError::Unreadable),
        Ok(_) => {}
    }
    let state: Value =
        serde_json::from_slice(&fs::read(path)?).map_err(|_| ProfileError::Invalid)?;
    let entries = state
        .pointer("/profile/info_cache")
        .and_then(Value::as_object)
        .ok_or(ProfileError::Invalid)?;
    let mut results = Vec::new();
    for (dir, entry) in entries {
        if dir != "Default" && profile_number(dir).is_none() {
            continue;
        }
        // A malformed flag must not turn a hidden or temporary profile into a choice.
        if !entry.is_object()
            || ["is_omitted", "is_ephemeral"]
                .iter()
                .any(|key| entry.get(key).is_some_and(|v| !v.is_boolean()))
        {
            return Err(ProfileError::Invalid);
        }
        if entry["is_omitted"] == true || entry["is_ephemeral"] == true {
            continue;
        }
        match root.join(dir).symlink_metadata() {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        }
        let name: String = entry["name"]
            .as_str()
            .unwrap_or("")
            .chars()
            .filter(|c| {
                !c.is_control() && !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
            .take(100)
            .collect();
        results.push(Profile {
            dir: dir.clone(),
            name: if name.trim().is_empty() {
                dir.clone()
            } else {
                name.trim().to_string()
            },
        });
    }
    if results.is_empty() {
        return Err(ProfileError::NoProfiles);
    }
    results.sort_by_key(|p| profile_number(&p.dir));
    Ok(ProfileIndex::Available(results))
}

#[derive(Clone, PartialEq, Eq)]
enum Target {
    Browser,
    MissingIndex(PathBuf),
    Profile(PathBuf, Profile),
}

enum Plan<'a> {
    Open(Command),
    // Phi ignores --profile-directory URLs; see phi.rs.
    Phi(&'a str),
}

#[derive(Clone, PartialEq, Eq)]
pub struct Destination {
    app: PathBuf,
    browser: &'static Browser,
    target: Target,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ProfileIssue {
    pub browser: &'static str,
    pub app: PathBuf,
    pub reason: ProfileError,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Discovery {
    pub choices: Vec<Destination>,
    pub issues: Vec<ProfileIssue>,
}

pub fn discover() -> Discovery {
    let Some(home) = env::home_dir() else {
        return Discovery::default();
    };
    discover_in(
        &[
            PathBuf::from("/Applications"),
            home.join("Applications"),
            PathBuf::from("/System/Applications"),
        ],
        &home.join("Library/Application Support"),
    )
}

fn discover_in(folders: &[PathBuf], support: &Path) -> Discovery {
    let mut result = Discovery::default();
    for browser in BROWSERS {
        let Some(app) = folders
            .iter()
            .map(|d| d.join(format!("{}.app", browser.name)))
            .find(|app| browser.matches_app(app))
        else {
            continue;
        };
        let target = if let Some(data) = browser.data {
            let root = support.join(data);
            match profiles(&root) {
                Ok(ProfileIndex::Available(found)) => {
                    result
                        .choices
                        .extend(found.into_iter().map(|p| Destination {
                            app: app.clone(),
                            browser,
                            target: Target::Profile(root.clone(), p),
                        }));
                    continue;
                }
                Ok(ProfileIndex::Missing) => Target::MissingIndex(root),
                Err(reason) => {
                    result.issues.push(ProfileIssue {
                        browser: browser.name,
                        app,
                        reason,
                    });
                    continue;
                }
            }
        } else {
            Target::Browser
        };
        result.choices.push(Destination {
            app,
            browser,
            target,
        });
    }
    result
}

impl Destination {
    pub fn app_path(&self) -> &Path {
        &self.app
    }

    pub fn browser_name(&self) -> &'static str {
        self.browser.name
    }

    pub fn profile_dir(&self) -> Option<&str> {
        match &self.target {
            Target::Profile(_, p) => Some(&p.dir),
            _ => None,
        }
    }

    // Browser names are fixed by BROWSERS. Profile display names can change or collide.
    pub fn key(&self) -> String {
        match self.profile_dir() {
            Some(dir) => format!("{}/{dir}", self.browser.name),
            None => self.browser.name.into(),
        }
    }

    pub fn labels(&self) -> (String, String) {
        match &self.target {
            Target::Profile(_, p) => (
                p.name.clone(),
                format!("{}  ·  {}", self.browser.name, p.dir),
            ),
            Target::MissingIndex(_) => (self.browser.name.into(), "プロファイル指定なし".into()),
            Target::Browser => (self.browser.name.into(), "ブラウザで開く".into()),
        }
    }

    // Recheck the app and the profile right before every launch.
    fn plan(&self, link: &Link) -> Option<Plan<'_>> {
        if !self.browser.matches_app(&self.app) {
            return None;
        }
        let mut cmd = Command::new("/usr/bin/open");
        if let Target::Profile(root, profile) = &self.target {
            if !matches!(profiles(root), Ok(ProfileIndex::Available(list)) if list.contains(profile))
            {
                return None;
            }
            if self.browser.bundle_id == crate::phi::BUNDLE_ID {
                return Some(Plan::Phi(&profile.dir));
            }
            cmd.arg("-n")
                .arg("-a")
                .arg(&self.app)
                .arg("--args")
                .arg(format!("--profile-directory={}", profile.dir))
                .arg("--ignore-profile-directory-if-not-exists");
        } else {
            if let Target::MissingIndex(root) = &self.target
                && !matches!(profiles(root), Ok(ProfileIndex::Missing))
            {
                return None;
            }
            cmd.arg("-a").arg(&self.app).arg("-u");
        }
        cmd.arg(&link.raw);
        Some(Plan::Open(cmd))
    }

    #[cfg(test)]
    fn command(&self, link: &Link) -> Option<Command> {
        match self.plan(link)? {
            Plan::Open(cmd) => Some(cmd),
            Plan::Phi(_) => None,
        }
    }

    pub fn open(&self, link: &Link) -> bool {
        match self.plan(link) {
            Some(Plan::Open(cmd)) => run(cmd),
            Some(Plan::Phi(profile)) => {
                crate::phi::open(&mut crate::phi::Osascript, profile, &link.raw)
            }
            None => false,
        }
    }
}

#[derive(Clone, Copy)]
pub enum SettingsPane {
    Desktop,
    FilesAndFolders,
}

fn settings_command(pane: SettingsPane) -> Command {
    let mut cmd = Command::new("/usr/bin/open");
    let url = match pane {
        SettingsPane::Desktop => "x-apple.systempreferences:com.apple.Desktop-Settings.extension",
        SettingsPane::FilesAndFolders => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders"
        }
    };
    cmd.args(["-b", "com.apple.systempreferences", url]);
    cmd
}

pub fn open_settings(pane: SettingsPane) -> bool {
    run(settings_command(pane))
}

fn run(mut cmd: Command) -> bool {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(test)]
#[path = "browser_tests.rs"]
pub(crate) mod tests;
