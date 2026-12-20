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

    pub(crate) fn discover(&self) -> Discovery {
        discover_in(std::slice::from_ref(&self.0), &self.0)
    }

    pub(crate) fn choices(&self) -> Vec<Destination> {
        self.discover().choices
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
fn invalid_or_empty_index_never_offers_unqualified_launch() {
    let f = Fixture::new();
    fs::create_dir(f.chrome().join("Default")).unwrap();
    use ProfileError::{Invalid, NoProfiles};
    for (state, reason) in [
        ("{", Invalid),
        ("{}", Invalid),
        (r#"{"profile":{"info_cache":[]}}"#, Invalid),
        (r#"{"profile":{"info_cache":{"Default":null}}}"#, Invalid),
        (
            r#"{"profile":{"info_cache":{"Default":{"is_omitted":"true"}}}}"#,
            Invalid,
        ),
        (r#"{"profile":{"info_cache":{}}}"#, NoProfiles),
        (r#"{"profile":{"info_cache":{"Profile 2":{}}}}"#, NoProfiles),
        (
            r#"{"profile":{"info_cache":{"Default":{"is_ephemeral":true}}}}"#,
            NoProfiles,
        ),
    ] {
        f.state(state);
        let result = f.discover();
        assert_eq!(result.choices.len(), 1);
        assert_eq!(result.choices[0].browser_name(), "Safari");
        assert_eq!(result.issues.len(), 1);
        assert_eq!(result.issues[0].browser, "Google Chrome");
        assert_eq!(result.issues[0].reason, reason);
    }
}

#[test]
fn missing_index_allows_unqualified_launch_only_while_still_missing() {
    let f = Fixture::new();
    let choices = f.choices();
    assert_eq!(choices[0].labels().1, "プロファイル指定なし");
    let link = Link::parse("https://example.test/".into()).unwrap();
    assert!(choices[0].command(&link).is_some());
    f.state("{");
    assert!(choices[0].command(&link).is_none());
    fs::create_dir(f.chrome().join("Default")).unwrap();
    f.state(r#"{"profile":{"info_cache":{"Default":{}}}}"#);
    assert!(choices[0].command(&link).is_none());
    assert!(f.choices()[0].command(&link).is_some());
}

#[test]
fn denied_index_blocks_stale_and_new_choices_until_access_returns() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::with_profiles();
    let old = f.choices();
    let prefs = f.preferences().toggled("Google Chrome/Profile 1").unwrap();
    let path = f.chrome().join("Local State");
    let saved = fs::metadata(&path).unwrap().permissions();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    let link = Link::parse("https://example.test/".into()).unwrap();
    assert!(old[0].command(&link).is_none());
    let denied = f.discover();
    assert_eq!(denied.issues.len(), 1);
    assert_eq!(denied.issues[0].reason, ProfileError::AccessDenied);
    let visible = f.preferences().filter(denied.choices);
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].browser_name(), "Safari");
    fs::set_permissions(path, saved).unwrap();
    let recovered = f.discover();
    assert!(recovered.issues.is_empty());
    assert!(old == recovered.choices);
    assert!(prefs.changed_on_disk().is_none());
    let visible = f.preferences().filter(recovered.choices);
    assert_eq!(
        visible.iter().map(Destination::key).collect::<Vec<_>>(),
        ["Google Chrome/Default", "Safari"]
    );
}

#[test]
fn both_macos_permission_errors_are_distinct_from_other_io_failures() {
    for errno in [1, 13] {
        // Darwin EPERM and EACCES
        assert_eq!(
            ProfileError::from(io::Error::from_raw_os_error(errno)),
            ProfileError::AccessDenied
        );
    }
    assert_eq!(
        ProfileError::from(io::Error::other("fixture")),
        ProfileError::Unreadable
    );
}

#[test]
fn non_file_and_broken_symlink_are_not_missing_indexes() {
    let f = Fixture::new();
    let stale = f.choices();
    let link = Link::parse("https://example.test/".into()).unwrap();
    let path = f.chrome().join("Local State");
    fs::create_dir(&path).unwrap();
    assert_eq!(f.discover().issues[0].reason, ProfileError::Unreadable);
    assert!(stale[0].command(&link).is_none());
    fs::remove_dir(&path).unwrap();
    std::os::unix::fs::symlink(f.chrome().join("absent"), path).unwrap();
    assert_eq!(f.discover().issues[0].reason, ProfileError::Unreadable);
    assert!(stale[0].command(&link).is_none());
}

#[test]
fn chromium_browsers_recover_independently_without_changing_other_browsers() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let browsers = [
        ("Google Chrome", "com.google.Chrome", "Google/Chrome"),
        ("Microsoft Edge", "com.microsoft.edgemac", "Microsoft Edge"),
        (
            "Brave Browser",
            "com.brave.Browser",
            "BraveSoftware/Brave-Browser",
        ),
        ("Vivaldi", "com.vivaldi.Vivaldi", "Vivaldi"),
        ("Chromium", "org.chromium.Chromium", "Chromium"),
        ("Phi", "com.phibrowser.Mac", "com.phibrowser.Mac"),
    ];
    f.install("Firefox", "org.mozilla.firefox");
    for (browser, id, dir) in browsers {
        f.install(browser, id);
        let root = f.0.join(dir);
        fs::create_dir_all(root.join("Default")).unwrap();
        let path = root.join("Local State");
        fs::write(&path, br#"{"profile":{"info_cache":{"Default":{}}}}"#).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
    }
    let denied = f.discover();
    assert_eq!(
        denied
            .choices
            .iter()
            .map(Destination::key)
            .collect::<Vec<_>>(),
        ["Safari", "Firefox"]
    );
    assert_eq!(denied.issues.len(), 6);
    for (i, (browser, _, dir)) in browsers.into_iter().enumerate() {
        assert_eq!(denied.issues[i].browser, browser);
        assert_eq!(denied.issues[i].reason, ProfileError::AccessDenied);
        fs::set_permissions(
            f.0.join(dir).join("Local State"),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        let result = f.discover();
        assert_eq!(result.issues.len(), 5 - i);
        assert_eq!(result.choices.len(), 3 + i);
        assert!(
            result
                .choices
                .iter()
                .any(|choice| choice.key() == format!("{browser}/Default"))
        );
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
fn phi_profiles_open_through_spaces_and_are_rechecked_before_launch() {
    let f = Fixture::new();
    f.install("Phi", "com.phibrowser.Mac");
    let root = f.0.join("com.phibrowser.Mac");
    fs::create_dir_all(root.join("Profile 1")).unwrap();
    let path = root.join("Local State");
    fs::write(
        &path,
        r#"{"profile":{"info_cache":{"Profile 1":{"name":"仕事"}}}}"#,
    )
    .unwrap();
    let choices = f.choices();
    let phi = choices.iter().find(|c| c.browser_name() == "Phi").unwrap();
    assert_eq!(phi.key(), "Phi/Profile 1");
    let link = Link::parse("https://example.test/".into()).unwrap();
    // Phi drops URLs on its command line, so no `open` command is ever built.
    assert!(matches!(phi.plan(&link), Some(Plan::Phi("Profile 1"))));
    assert!(phi.command(&link).is_none());
    fs::write(
        &path,
        r#"{"profile":{"info_cache":{"Profile 1":{"name":"個人"}}}}"#,
    )
    .unwrap();
    assert!(phi.plan(&link).is_none());
    fs::write(
        &path,
        r#"{"profile":{"info_cache":{"Profile 1":{"name":"仕事"}}}}"#,
    )
    .unwrap();
    assert!(phi.plan(&link).is_some());
    f.install("Phi", "org.example.Synthetic");
    assert!(phi.plan(&link).is_none());
    assert!(!phi.open(&link));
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
fn symlinked_profiles_do_not_enable_unqualified_launch() {
    let f = Fixture::new();
    std::os::unix::fs::symlink(&f.0, f.chrome().join("Profile 1")).unwrap();
    f.state(r#"{"profile":{"info_cache":{"Profile 1":{"name":"仕事"}}}}"#);
    let choices = f.choices();
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].browser_name(), "Safari");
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
    fs::remove_file(f.chrome().join("Local State")).unwrap();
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
    let cmd = settings_command(SettingsPane::Desktop);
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

#[test]
fn permission_button_opens_only_files_and_folders() {
    let cmd = settings_command(SettingsPane::FilesAndFolders);
    assert_eq!(cmd.get_program(), "/usr/bin/open");
    assert_eq!(
        cmd.get_args().collect::<Vec<_>>(),
        [
            "-b",
            "com.apple.systempreferences",
            "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders"
        ]
    );
}
