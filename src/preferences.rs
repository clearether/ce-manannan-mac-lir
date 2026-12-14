use crate::browser::{self, Destination};
use std::{
    collections::BTreeSet,
    env, fs,
    io::{self, Write},
    path::PathBuf,
};

pub struct Preferences {
    path: Option<PathBuf>,
    disabled: io::Result<BTreeSet<String>>,
}

// Both windows see one snapshot, including when only the profile names changed.
pub struct Catalog {
    pub discovery: browser::Discovery,
    pub preferences: Preferences,
}

impl gpui::Global for Catalog {}

impl Catalog {
    pub fn load() -> Self {
        Self {
            discovery: browser::discover(),
            preferences: Preferences::load(),
        }
    }
}

impl Preferences {
    pub fn load() -> Self {
        Self::read(
            env::home_dir()
                .map(|home| home.join("Library/Application Support/ce-manannan/disabled.json")),
        )
    }

    pub fn read(path: Option<PathBuf>) -> Self {
        let disabled = match path.as_ref().map(fs::read) {
            Some(Ok(bytes)) => serde_json::from_slice(&bytes).map_err(io::Error::from),
            Some(Err(e)) if e.kind() == io::ErrorKind::NotFound => Ok(BTreeSet::new()),
            Some(Err(e)) => Err(e),
            None => Err(io::Error::other("Home directory unavailable")),
        };
        Self { path, disabled }
    }

    pub fn readable(&self) -> bool {
        self.disabled.is_ok()
    }

    pub fn changed_on_disk(&self) -> Option<Self> {
        let fresh = Self::read(self.path.clone());
        match (&self.disabled, &fresh.disabled) {
            (Ok(current), Ok(new)) if current == new => None,
            _ => Some(fresh),
        }
    }

    pub fn enabled(&self, key: &str) -> bool {
        self.disabled.as_ref().is_ok_and(|set| !set.contains(key))
    }

    pub fn allows(&self, choice: &Destination) -> bool {
        let browser = choice.browser_name();
        if !self.enabled(browser) {
            return false;
        }
        if choice.profile_dir().is_some() {
            return self.enabled(&choice.key());
        }
        // A missing profile index must not make a hidden profile reachable
        // via an unqualified launch into the last-used profile.
        !self.has_hidden_profiles(browser)
    }

    pub fn has_hidden_profiles(&self, browser: &str) -> bool {
        let prefix = format!("{browser}/");
        self.disabled
            .as_ref()
            .is_ok_and(|set| set.iter().any(|key| key.starts_with(&prefix)))
    }

    pub fn filter(&self, choices: Vec<Destination>) -> Vec<Destination> {
        choices.into_iter().filter(|d| self.allows(d)).collect()
    }

    // Publish the new state to GPUI only after the entire file has been replaced.
    pub fn toggled(&self, key: &str) -> io::Result<Self> {
        let path = self
            .path
            .as_ref()
            .ok_or_else(|| io::Error::other("Missing path"))?;
        let mut disabled = self
            .disabled
            .as_ref()
            .map_err(|_| io::Error::other("Unreadable preferences"))?
            .clone();
        if !disabled.remove(key) {
            disabled.insert(key.to_owned());
        }
        let data = serde_json::to_vec_pretty(&disabled)?;
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Invalid path"))?;
        fs::create_dir_all(parent)?;
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&tmp)?;
        let result = file.write_all(&data).and_then(|_| {
            // Never overwrite a damaged or externally updated file from a stale window.
            if self.changed_on_disk().is_some() {
                return Err(io::Error::other("Preferences changed on disk"));
            }
            fs::rename(&tmp, path)
        });
        if let Err(err) = result {
            let _ = fs::remove_file(&tmp);
            return Err(err);
        }
        Ok(Self {
            path: self.path.clone(),
            disabled: Ok(disabled),
        })
    }
}
