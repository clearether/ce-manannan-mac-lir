use objc2_foundation::{
    NSData, NSDictionary, NSPropertyListReadOptions, NSPropertyListSerialization, NSString,
    ns_string,
};
use serde_json::Value;
use std::{
    env, fs,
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

fn profiles(root: &Path) -> Vec<Profile> {
    let Some(state) = fs::read(root.join("Local State"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
    else {
        return vec![];
    };
    let Some(entries) = state
        .pointer("/profile/info_cache")
        .and_then(Value::as_object)
    else {
        return vec![];
    };
    let mut results = Vec::new();
    for (dir, entry) in entries {
        if (dir != "Default" && profile_number(dir).is_none())
            || !entry.is_object()
            || entry["is_omitted"] == true
            || entry["is_ephemeral"] == true
            || !root.join(dir).symlink_metadata().is_ok_and(|m| m.is_dir())
        {
            continue;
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
    results.sort_by_key(|p| profile_number(&p.dir));
    results
}

#[derive(Clone, PartialEq, Eq)]
pub struct Destination {
    app: PathBuf,
    browser: &'static Browser,
    profile: Option<(PathBuf, Profile)>,
}

pub fn discover() -> Vec<Destination> {
    let Some(home) = env::home_dir() else {
        return vec![];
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

fn discover_in(folders: &[PathBuf], support: &Path) -> Vec<Destination> {
    let mut choices = Vec::new();
    for browser in BROWSERS {
        let Some(app) = folders
            .iter()
            .map(|d| d.join(format!("{}.app", browser.name)))
            .find(|app| browser.matches_app(app))
        else {
            continue;
        };
        if let Some(data) = browser.data {
            let root = support.join(data);
            let found = profiles(&root);
            if !found.is_empty() {
                choices.extend(found.into_iter().map(|p| Destination {
                    app: app.clone(),
                    browser,
                    profile: Some((root.clone(), p)),
                }));
                continue;
            }
        }
        choices.push(Destination {
            app,
            browser,
            profile: None,
        });
    }
    choices
}

impl Destination {
    pub fn app_path(&self) -> &Path {
        &self.app
    }

    pub fn browser_name(&self) -> &'static str {
        self.browser.name
    }

    pub fn profile_dir(&self) -> Option<&str> {
        self.profile.as_ref().map(|(_, p)| p.dir.as_str())
    }

    // Browser names are fixed by BROWSERS. Profile display names can change or collide.
    pub fn key(&self) -> String {
        match self.profile_dir() {
            Some(dir) => format!("{}/{dir}", self.browser.name),
            None => self.browser.name.into(),
        }
    }

    pub fn labels(&self) -> (String, String) {
        match &self.profile {
            Some((_, p)) => (
                p.name.clone(),
                format!("{}  ·  {}", self.browser.name, p.dir),
            ),
            None if self.browser.data.is_some() => {
                (self.browser.name.into(), "プロファイル指定なし".into())
            }
            None => (self.browser.name.into(), "ブラウザで開く".into()),
        }
    }

    fn command(&self, link: &Link) -> Option<Command> {
        if !self.browser.matches_app(&self.app) {
            return None;
        }
        let mut cmd = Command::new("/usr/bin/open");
        if let Some((root, profile)) = &self.profile {
            // The profile may have been deleted or renamed while the picker was open.
            if !profiles(root).contains(profile) {
                return None;
            }
            cmd.arg("-n")
                .arg("-a")
                .arg(&self.app)
                .arg("--args")
                .arg(format!("--profile-directory={}", profile.dir))
                .arg("--ignore-profile-directory-if-not-exists");
        } else {
            cmd.arg("-a").arg(&self.app).arg("-u");
        }
        cmd.arg(&link.raw);
        Some(cmd)
    }

    pub fn open(&self, link: &Link) -> bool {
        self.command(link).is_some_and(run)
    }
}

fn desktop_settings_command() -> Command {
    let mut cmd = Command::new("/usr/bin/open");
    cmd.args([
        "-b",
        "com.apple.systempreferences",
        "x-apple.systempreferences:com.apple.Desktop-Settings.extension",
    ]);
    cmd
}

pub fn open_desktop_settings() -> bool {
    run(desktop_settings_command())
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
