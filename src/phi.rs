//! Phi drops URLs given on its command line and routes Apple Event opens by its
//! own rules, so a profile is reached through one of its Spaces instead.
//! Every step is checked; any doubt is a failed launch, never another target.

use serde_json::Value;
use std::{
    process::{Command, Stdio},
    thread,
    time::Duration,
};

pub(crate) const BUNDLE_ID: &str = "com.phibrowser.Mac";

// Values travel as argv only. Nothing from the link or from Phi is spliced into
// script source.
const LIST_WINDOWS: &str = r#"tell application id "com.phibrowser.Mac" to list windows"#;
const LIST_SPACES: &str = r#"tell application id "com.phibrowser.Mac" to list spaces"#;
const LIST_TABS: &str = r#"tell application id "com.phibrowser.Mac" to list tabs scope "all""#;
const ACTIVATE_APP: &str = r#"tell application id "com.phibrowser.Mac" to activate"#;
const ACTIVATE_SPACE: &str = r#"on run argv
tell application id "com.phibrowser.Mac" to activate space space id (item 1 of argv)
end run"#;
const ACTIVATE_WINDOW: &str = r#"on run argv
tell application id "com.phibrowser.Mac" to activate phi window system window id ((item 1 of argv) as integer)
end run"#;
const NEW_TAB: &str = r#"on run argv
tell application id "com.phibrowser.Mac"
set newTab to make new tab at window id ((item 1 of argv) as integer) with properties {URL:(item 2 of argv)}
return id of newTab
end tell
end run"#;

const POLL: Duration = Duration::from_millis(250);
// Phi restores its windows a few seconds after a cold launch.
const LAUNCH_POLLS: usize = 40;
const SPACE_POLLS: usize = 12;

pub(crate) trait Script {
    fn run(&mut self, script: &str, args: &[&str]) -> Option<String>;
    fn wait(&mut self) {
        thread::sleep(POLL);
    }
}

pub(crate) struct Osascript;

impl Script for Osascript {
    fn run(&mut self, script: &str, args: &[&str]) -> Option<String> {
        let out = Command::new("/usr/bin/osascript")
            .arg("-e")
            .arg(script)
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8(out.stdout).ok())
            .flatten()
    }
}

fn listing(s: &mut impl Script, script: &str, key: &str) -> Option<Vec<Value>> {
    let value: Value = serde_json::from_str(&s.run(script, &[])?).ok()?;
    if value["ok"] != true {
        return None;
    }
    value[key].as_array().cloned()
}

fn spaces_of(spaces: &[Value], profile: &str) -> Vec<String> {
    spaces
        .iter()
        .filter(|space| space["profileId"].as_str() == Some(profile))
        .filter_map(|space| space["id"].as_str())
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A window already showing one of `spaces`, preferring the active one.
fn window_showing(windows: &[Value], spaces: &[String]) -> Option<i64> {
    windows
        .iter()
        .filter(|w| {
            w["activeSpaceId"]
                .as_str()
                .is_some_and(|id| spaces.iter().any(|s| s == id))
        })
        .filter_map(|w| Some((w, w["systemWindowId"].as_i64().filter(|id| *id > 0)?)))
        .min_by_key(|(w, _)| (w["isActive"] != true, w["isMiniaturized"] == true))
        .map(|(_, id)| id)
}

pub(crate) fn open(s: &mut impl Script, profile: &str, url: &str) -> bool {
    let mut windows = Vec::new();
    for attempt in 0..LAUNCH_POLLS {
        if let Some(found) = listing(s, LIST_WINDOWS, "windows")
            && !found.is_empty()
        {
            windows = found;
            break;
        }
        if attempt + 1 < LAUNCH_POLLS {
            s.wait();
        }
    }
    if windows.is_empty() {
        return false;
    }
    let Some(spaces) = listing(s, LIST_SPACES, "spaces") else {
        return false;
    };
    let spaces = spaces_of(&spaces, profile);
    let Some(first) = spaces.first() else {
        return false;
    };
    let window = match window_showing(&windows, &spaces) {
        Some(window) => window,
        None => {
            // Phi switches the focused window, so bring Phi forward first.
            s.run(ACTIVATE_APP, &[]);
            let accepted = s
                .run(ACTIVATE_SPACE, &[first])
                .and_then(|out| serde_json::from_str::<Value>(&out).ok())
                .is_some_and(|v| v["ok"] == true);
            if !accepted {
                return false;
            }
            let target = std::slice::from_ref(first);
            let mut shown = None;
            for _ in 0..SPACE_POLLS {
                s.wait();
                shown = listing(s, LIST_WINDOWS, "windows")
                    .and_then(|found| window_showing(&found, target));
                if shown.is_some() {
                    break;
                }
            }
            let Some(window) = shown else {
                return false;
            };
            window
        }
    };
    let window = window.to_string();
    let Some(tab) = s.run(NEW_TAB, &[&window, url]) else {
        return false;
    };
    let tab = tab.trim();
    // Confirm the Space the tab joined before reporting success.
    let landed = !tab.is_empty()
        && listing(s, LIST_TABS, "tabs").is_some_and(|tabs| {
            tabs.iter().any(|t| {
                t["id"].as_str() == Some(tab)
                    && t["spaceId"]
                        .as_str()
                        .is_some_and(|id| spaces.iter().any(|s| s == id))
            })
        });
    if landed {
        s.run(ACTIVATE_WINDOW, &[&window]);
        s.run(ACTIVATE_APP, &[]);
    }
    landed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    #[derive(Default)]
    struct Fake {
        replies: Vec<(&'static str, VecDeque<Option<String>>)>,
        calls: Vec<(String, Vec<String>)>,
        waits: usize,
    }

    impl Fake {
        fn reply(mut self, script: &'static str, out: &str) -> Self {
            let out = Some(out.to_owned());
            match self.replies.iter_mut().find(|(s, _)| *s == script) {
                Some((_, queue)) => queue.push_back(out),
                None => self.replies.push((script, VecDeque::from([out]))),
            }
            self
        }

        fn called(&self, script: &str) -> Vec<&Vec<String>> {
            self.calls
                .iter()
                .filter(|(s, _)| s == script)
                .map(|(_, args)| args)
                .collect()
        }
    }

    impl Script for Fake {
        fn run(&mut self, script: &str, args: &[&str]) -> Option<String> {
            self.calls
                .push((script.into(), args.iter().map(|a| (*a).into()).collect()));
            let (_, queue) = self.replies.iter_mut().find(|(s, _)| *s == script)?;
            // The last reply repeats, like a state that stays put.
            if queue.len() > 1 {
                queue.pop_front()?
            } else {
                queue.front().cloned()?
            }
        }

        fn wait(&mut self) {
            self.waits += 1;
        }
    }

    const SPACES: &str = r#"{"ok":true,"schemaVersion":1,"spaces":[
        {"id":"default-space","profileId":"Default"},
        {"id":"work-a","profileId":"Profile 1"},
        {"id":"work-b","profileId":"Profile 1"}]}"#;

    fn windows(entries: &[(i64, &str, bool)]) -> String {
        let list: Vec<_> = entries
            .iter()
            .map(|(id, space, active)| {
                serde_json::json!({"systemWindowId": id, "activeSpaceId": space, "isActive": active})
            })
            .collect();
        serde_json::json!({"ok": true, "windows": list}).to_string()
    }

    fn tabs(id: &str, space: &str) -> String {
        serde_json::json!({"ok": true, "tabs": [{"id": "other", "spaceId": "default-space"}, {"id": id, "spaceId": space}]})
            .to_string()
    }

    const URL: &str = r#"https://example.test/a"b'c?q=$(x)&r=\"#;

    #[test]
    fn reuses_a_window_already_showing_the_profile() {
        let mut s = Fake::default()
            .reply(
                LIST_WINDOWS,
                &windows(&[(7, "default-space", true), (9, "work-b", false)]),
            )
            .reply(LIST_SPACES, SPACES)
            .reply(NEW_TAB, "42\n")
            .reply(LIST_TABS, &tabs("42", "work-b"));
        assert!(open(&mut s, "Profile 1", URL));
        assert!(s.called(ACTIVATE_SPACE).is_empty());
        assert_eq!(s.called(NEW_TAB), [&vec!["9".to_string(), URL.to_string()]]);
        assert_eq!(s.called(ACTIVATE_WINDOW), [&vec!["9".to_string()]]);
        // The link reaches Phi only as an argument, never as script source.
        assert!(
            s.calls
                .iter()
                .all(|(script, _)| !script.contains("example.test"))
        );
    }

    #[test]
    fn switches_a_space_and_waits_until_the_window_shows_it() {
        let mut s = Fake::default()
            .reply(LIST_WINDOWS, &windows(&[(7, "default-space", true)]))
            .reply(LIST_WINDOWS, &windows(&[(7, "default-space", true)]))
            .reply(LIST_WINDOWS, &windows(&[(7, "work-a", true)]))
            .reply(LIST_SPACES, SPACES)
            .reply(ACTIVATE_SPACE, r#"{"ok":true,"outcome":"accepted"}"#)
            .reply(NEW_TAB, "42")
            .reply(LIST_TABS, &tabs("42", "work-a"));
        assert!(open(&mut s, "Profile 1", URL));
        assert_eq!(s.called(ACTIVATE_SPACE), [&vec!["work-a".to_string()]]);
        assert_eq!(s.waits, 2);
        assert_eq!(s.called(NEW_TAB)[0][0], "7");
    }

    #[test]
    fn a_tab_in_another_profile_is_a_failure() {
        let mut s = Fake::default()
            .reply(LIST_WINDOWS, &windows(&[(9, "work-a", true)]))
            .reply(LIST_SPACES, SPACES)
            .reply(NEW_TAB, "42")
            .reply(LIST_TABS, &tabs("42", "default-space"));
        assert!(!open(&mut s, "Profile 1", URL));
        assert!(s.called(ACTIVATE_WINDOW).is_empty());
        let mut s = Fake::default()
            .reply(LIST_WINDOWS, &windows(&[(9, "work-a", true)]))
            .reply(LIST_SPACES, SPACES)
            .reply(NEW_TAB, "42")
            .reply(LIST_TABS, &tabs("43", "work-a"));
        assert!(!open(&mut s, "Profile 1", URL));
    }

    #[test]
    fn never_creates_a_tab_without_a_confirmed_window() {
        let space_never_shows = Fake::default()
            .reply(LIST_WINDOWS, &windows(&[(7, "default-space", true)]))
            .reply(LIST_SPACES, SPACES)
            .reply(ACTIVATE_SPACE, r#"{"ok":true,"outcome":"accepted"}"#);
        let refused = Fake::default()
            .reply(LIST_WINDOWS, &windows(&[(7, "default-space", true)]))
            .reply(LIST_SPACES, SPACES)
            .reply(ACTIVATE_SPACE, r#"{"ok":false,"error":"no_windows"}"#);
        let no_space = Fake::default()
            .reply(LIST_WINDOWS, &windows(&[(7, "default-space", true)]))
            .reply(LIST_SPACES, SPACES);
        let no_windows = Fake::default().reply(LIST_WINDOWS, &windows(&[]));
        let denied = Fake::default();
        let malformed = Fake::default()
            .reply(LIST_WINDOWS, &windows(&[(7, "work-a", true)]))
            .reply(LIST_SPACES, r#"{"ok":false,"spaces":[]}"#);
        for (mut s, profile, waits) in [
            (space_never_shows, "Profile 1", SPACE_POLLS),
            (refused, "Profile 1", 0),
            (no_space, "Profile 2", 0),
            (no_windows, "Default", LAUNCH_POLLS - 1),
            (denied, "Default", LAUNCH_POLLS - 1),
            (malformed, "Profile 1", 0),
        ] {
            assert!(!open(&mut s, profile, URL));
            assert!(s.called(NEW_TAB).is_empty());
            assert_eq!(s.waits, waits);
        }
    }

    #[test]
    fn waits_for_windows_after_a_cold_launch() {
        let mut s = Fake::default()
            .reply(LIST_WINDOWS, r#"{"ok":true,"windows":[]}"#)
            .reply(LIST_WINDOWS, &windows(&[(3, "default-space", true)]))
            .reply(LIST_SPACES, SPACES)
            .reply(NEW_TAB, "1")
            .reply(LIST_TABS, &tabs("1", "default-space"));
        assert!(open(&mut s, "Default", URL));
        assert_eq!(s.waits, 1);
    }

    #[test]
    fn scripts_take_values_only_from_argv() {
        for script in [ACTIVATE_SPACE, ACTIVATE_WINDOW, NEW_TAB] {
            assert!(script.starts_with("on run argv\n"));
        }
        for script in [
            LIST_WINDOWS,
            LIST_SPACES,
            LIST_TABS,
            ACTIVATE_APP,
            ACTIVATE_SPACE,
            ACTIVATE_WINDOW,
            NEW_TAB,
        ] {
            assert!(script.contains(&format!(r#"application id "{BUNDLE_ID}""#)));
        }
    }
}
