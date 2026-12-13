use super::*;
use crate::preferences::Preferences;
use std::sync::atomic::{AtomicUsize, Ordering};

pub(crate) struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = env::temp_dir().join(format!("manannan-{}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let f = Self(root);
        f.install("Google Chrome", "com.google.Chrome");
        f.install("Safari", "com.apple.Safari");
        fs::create_dir_all(f.chrome()).unwrap();
        f
    }

    fn install(&self, name: &str, identifier: &str) {
        let contents = self.0.join(format!("{name}.app/Contents"));
        fs::create_dir_all(&contents).unwrap();
        let plist = format!(
            r#"<plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{identifier}</string></dict></plist>"#
        );
        fs::write(contents.join("Info.plist"), plist).unwrap();
    }

    fn chrome(&self) -> PathBuf {
        self.0.join("Google/Chrome")
    }

    pub(crate) fn choices(&self) -> Vec<Destination> {
        discover_in(std::slice::from_ref(&self.0), &self.0)
    }

    pub(crate) fn with_profiles() -> Self {
        let f = Self::new();
        for dir in ["Default", "Profile 1"] {
            fs::create_dir(f.chrome().join(dir)).unwrap();
        }
        f.state(
            r#"{"profile":{"info_cache":{"Default":{"name":"同名"},"Profile 1":{"name":"同名"}}}}"#,
        );
        f
    }

    pub(crate) fn preferences(&self) -> Preferences {
        Preferences::read(Some(self.0.join("ce-manannan/disabled.json")))
    }

    pub(crate) fn state(&self, json: &str) {
        fs::write(self.chrome().join("Local State"), json).unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn reject_non_web_urls_or_misleading_authority() {
    for input in [
        "file:///etc/hosts",
        "javascript:alert(1)",
        "mailto:a@example.test",
        "https://",
        "http:example.test",
        "https:///example.test",
        "--profile-directory=Default",
        "https://example.test@elsewhere.test/",
        "http://example.test:99999",
        "http://a.test\\@b.test",
        "https://a.test/\nx",
        "https://a.test/x y",
    ] {
        assert!(Link::parse(input.to_owned()).is_none(), "{input:?}");
    }
}

#[test]
fn display_origin_only() {
    let link =
        Link::parse("HTTPS://Example.test:8443/private?q=sensitive#fragment".into()).unwrap();
    assert_eq!(link.origin, "https://example.test:8443");
    assert_eq!(
        Link::parse("http://[::1]/".into()).unwrap().origin,
        "http://[::1]"
    );
}

#[test]
fn unusable_index_always_has_an_explicit_browser_only_choice() {
    let f = Fixture::new();
    for state in ["{", "{}", r#"{"profile":{"info_cache":[]}}"#] {
        f.state(state);
        let choices = f.choices();
        assert_eq!(choices.len(), 2);
        assert_eq!(choices[0].labels().1, "プロファイル指定なし");
        assert_eq!(choices[1].labels().0, "Safari");
    }
}

#[test]
fn profile_order_and_disambiguation() {
    let f = Fixture::new();
    for dir in [
        "Default",
        "Profile 10",
        "Profile 2",
        "Guest Profile",
        "Profile 3",
        "Profile 4",
    ] {
        fs::create_dir(f.chrome().join(dir)).unwrap();
    }
    f.state(
        r#"{"profile":{"info_cache":{
        "Profile 10":{"name":"同名"}, "Profile 2":{"name":"同名"}, "Default":{"name":"個人"},
        "Profile 3":{"is_omitted":true}, "Profile 4":{"is_ephemeral":true},
        "Profile 5":{}, "Guest Profile":{}, "../Chrome":{}, "Profile ../":{}
    }}}"#,
    );
    let choices = f.choices();
    assert_eq!(choices.len(), 4);
    assert_eq!(choices[0].labels().0, "個人");
    assert!(choices[1].labels().1.ends_with("Profile 2"));
    assert!(choices[2].labels().1.ends_with("Profile 10"));
}

#[test]
fn command_preserves_one_url_argument_and_never_uses_the_default_handler() {
    let f = Fixture::new();
    let raw = "https://example.test/a%2Fb?q=a&v=$(echo)+%2B#section";
    let link = Link::parse(raw.into()).unwrap();
    fs::create_dir(f.chrome().join("Profile 2")).unwrap();
    f.state(r#"{"profile":{"info_cache":{"Profile 2":{"name":"仕事"}}}}"#);
    let choices = f.choices();
    let cmd = choices[0].command(&link).unwrap();
    assert_eq!(cmd.get_program(), "/usr/bin/open");
    let args: Vec<_> = cmd.get_args().map(|arg| arg.to_str().unwrap()).collect();
    assert_eq!(&args[..2], &["-n", "-a"]);
    assert!(args[2].ends_with("Google Chrome.app"));
    assert_eq!(
        &args[3..],
        &[
            "--args",
            "--profile-directory=Profile 2",
            "--ignore-profile-directory-if-not-exists",
            raw
        ]
    );
    let cmd = choices[1].command(&link).unwrap();
    let args: Vec<_> = cmd.get_args().map(|arg| arg.to_str().unwrap()).collect();
    assert_eq!(args[0], "-a");
    assert!(args[1].ends_with("Safari.app"));
    assert_eq!(&args[2..], &["-u", raw]);
    f.state("{}");
    assert!(choices[0].command(&link).is_none());
}

#[test]
fn stale_choice_cannot_launch_a_different_profile_or_app() {
    let f = Fixture::new();
    let link = Link::parse("https://example.test/".into()).unwrap();
    let directory = f.chrome().join("Default");
    fs::create_dir(&directory).unwrap();
    let original = r#"{"profile":{"info_cache":{"Default":{"name":"個人"}}}}"#;
    f.state(original);
    let choices = f.choices();
    let choice = &choices[0];
    assert!(choice.command(&link).is_some());

    f.state(r#"{"profile":{"info_cache":{"Default":{"name":"仕事"}}}}"#);
    assert!(choice.command(&link).is_none());
    f.state(original);
    fs::remove_dir(&directory).unwrap();
    assert!(choice.command(&link).is_none());
    fs::create_dir(&directory).unwrap();
    fs::remove_file(choice.app.join("Contents/Info.plist")).unwrap();
    assert!(choice.command(&link).is_none());
}

#[test]
fn symlinked_profiles_are_ignored_and_fallback_is_explicit() {
    let f = Fixture::new();
    std::os::unix::fs::symlink(&f.0, f.chrome().join("Profile 1")).unwrap();
    f.state(r#"{"profile":{"info_cache":{"Profile 1":{"name":"仕事"}}}}"#);
    let choices = f.choices();
    assert_eq!(choices.len(), 2);
    assert!(choices[0].profile.is_none());
    assert_eq!(choices[0].labels().1, "プロファイル指定なし");
}

#[test]
fn preferences_survive_reload_and_profile_renaming_without_saving_names() {
    let f = Fixture::with_profiles();
    let choices = f.choices();
    let defaults = f.preferences();
    assert!(defaults.readable());
    assert_eq!(defaults.filter(choices.clone()).len(), 3);
    let prefs = defaults.toggled(&choices[1].key()).unwrap();
    assert!(prefs.allows(&choices[0]));
    assert!(!prefs.allows(&choices[1]));
    let bytes = fs::read(f.0.join("ce-manannan/disabled.json")).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        serde_json::json!(["Google Chrome/Profile 1"])
    );
    f.state(
        r#"{"profile":{"info_cache":{"Default":{"name":"個人"},"Profile 1":{"name":"仕事"}}}}"#,
    );
    let visible = f.preferences().filter(f.choices());
    assert_eq!(visible.len(), 2);
    assert_eq!(visible[0].labels().0, "個人");
    assert_eq!(visible[1].browser_name(), "Safari");
}

#[test]
fn browser_switch_keeps_individual_profile_preferences_and_allows_all_off() {
    let f = Fixture::with_profiles();
    let choices = f.choices();
    let prefs = f
        .preferences()
        .toggled(&choices[0].key())
        .unwrap()
        .toggled("Google Chrome")
        .unwrap()
        .toggled("Safari")
        .unwrap();
    assert!(prefs.filter(f.choices()).is_empty());
    let visible = f
        .preferences()
        .toggled("Google Chrome")
        .unwrap()
        .filter(f.choices());
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].profile_dir(), Some("Profile 1"));
    let restored = f
        .preferences()
        .toggled(&choices[0].key())
        .unwrap()
        .toggled("Safari")
        .unwrap();
    assert_eq!(restored.filter(f.choices()).len(), 3);
}

#[test]
fn same_profile_directory_in_another_browser_is_independent() {
    let f = Fixture::with_profiles();
    let edge = f.0.join("Microsoft Edge");
    fs::create_dir_all(edge.join("Default")).unwrap();
    fs::copy(f.chrome().join("Local State"), edge.join("Local State")).unwrap();
    f.install("Microsoft Edge", "com.microsoft.edgemac");
    let prefs = f.preferences().toggled("Google Chrome/Default").unwrap();
    let keys: Vec<_> = prefs
        .filter(f.choices())
        .iter()
        .map(Destination::key)
        .collect();
    assert_eq!(
        keys,
        [
            "Google Chrome/Profile 1",
            "Safari",
            "Microsoft Edge/Default"
        ]
    );
}

#[test]
fn profile_exclusions_block_unqualified_launch_if_the_index_disappears() {
    let f = Fixture::with_profiles();
    let prefs = f.preferences().toggled("Google Chrome/Default").unwrap();
    f.state("{");
    let choices = f.choices();
    assert!(choices[0].profile_dir().is_none());
    assert!(!prefs.allows(&choices[0]));
    assert!(prefs.allows(&choices[1]));
}

#[test]
fn unreadable_settings_hide_everything_and_are_not_overwritten() {
    let f = Fixture::with_profiles();
    let path = f.0.join("ce-manannan/disabled.json");
    fs::create_dir(path.parent().unwrap()).unwrap();
    fs::write(&path, b"{broken").unwrap();
    let prefs = f.preferences();
    assert!(!prefs.readable());
    assert!(prefs.filter(f.choices()).is_empty());
    assert!(prefs.toggled("Safari").is_err());
    assert_eq!(fs::read(path).unwrap(), b"{broken");
}

#[test]
fn failed_save_does_not_change_the_active_settings() {
    let f = Fixture::with_profiles();
    let prefs = f.preferences().toggled("Safari").unwrap();
    let path = f.0.join("ce-manannan/disabled.json");
    let saved = fs::read(&path).unwrap();
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temp, b"reserved").unwrap();
    assert!(prefs.toggled("Safari").is_err());
    assert!(!prefs.enabled("Safari"));
    assert_eq!(fs::read(path).unwrap(), saved);
    assert_eq!(fs::read(temp).unwrap(), b"reserved");
}

#[test]
fn app_identity_is_checked_on_discovery_and_again_before_launch() {
    let f = Fixture::with_profiles();
    let original = f.choices();
    assert_eq!(original.len(), 3);
    let link = Link::parse("https://example.test/".into()).unwrap();
    for name in ["Google Chrome", "Safari"] {
        f.install(name, "org.example.Synthetic");
    }
    assert!(f.choices().is_empty());
    assert!(
        original
            .iter()
            .all(|choice| choice.command(&link).is_none())
    );
    f.install("Safari", "COM.APPLE.SAFARI");
    assert_eq!(f.choices().len(), 1);
    assert!(original[2].command(&link).is_some());
}

#[test]
fn malformed_missing_and_non_string_bundle_ids_are_rejected() {
    for xml in [
        "not a plist",
        "<array/>",
        "<dict/>",
        "<dict><key>CFBundleIdentifier</key><integer>123</integer></dict>",
    ] {
        assert!(bundle_identifier(xml.as_bytes()).is_none());
    }
}

#[test]
fn binary_info_plist_is_supported() {
    let f = Fixture::new();
    let path = f.0.join("Safari.app/Contents/Info.plist");
    let result = Command::new("/usr/bin/plutil")
        .args(["-convert", "binary1"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(result.success());
    assert!(fs::read(&path).unwrap().starts_with(b"bplist00"));
    assert!(
        f.choices()
            .iter()
            .any(|choice| choice.browser_name() == "Safari")
    );
}

#[test]
fn damage_after_startup_blocks_launch_and_does_not_get_overwritten() {
    let f = Fixture::with_profiles();
    let prefs = f.preferences().toggled("Safari").unwrap();
    let path = f.0.join("ce-manannan/disabled.json");
    assert!(prefs.changed_on_disk().is_none());
    assert_eq!(prefs.filter(f.choices()).len(), 2);
    fs::write(&path, b"{broken").unwrap();
    let damaged = prefs.changed_on_disk().unwrap();
    assert!(!damaged.readable());
    assert!(damaged.filter(f.choices()).is_empty());
    assert!(prefs.toggled("Google Chrome").is_err());
    assert_eq!(fs::read(&path).unwrap(), b"{broken");
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    fs::write(&path, br#"["Google Chrome"]"#).unwrap();
    let restored = damaged.changed_on_disk().unwrap();
    let visible = restored.filter(f.choices());
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].browser_name(), "Safari");
}

#[test]
fn stale_window_cannot_overwrite_an_external_change() {
    let f = Fixture::with_profiles();
    let older = f.preferences();
    let newer = f.preferences().toggled("Google Chrome/Default").unwrap();
    assert!(older.toggled("Safari").is_err());
    let reloaded = older.changed_on_disk().unwrap();
    assert!(reloaded.enabled("Safari"));
    assert!(!reloaded.enabled("Google Chrome/Default"));
    assert!(newer.changed_on_disk().is_none());
}

#[test]
fn desktop_button_targets_the_dock_pane_in_system_settings() {
    let cmd = desktop_settings_command();
    assert_eq!(cmd.get_program(), "/usr/bin/open");
    assert_eq!(
        cmd.get_args().collect::<Vec<_>>(),
        [
            "-b",
            "com.apple.systempreferences",
            "x-apple.systempreferences:com.apple.Desktop-Settings.extension"
        ]
    );
}
