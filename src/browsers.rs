//! The browsers offered, all from Flathub.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Browser {
    /// Flatpak app ID, also the name of its .desktop file.
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
}

pub const BROWSERS: &[Browser] = &[
    Browser {
        id: "org.mozilla.firefox",
        name: "Firefox",
        description: "Mozilla's open-source browser",
    },
    Browser {
        id: "io.gitlab.librewolf-community",
        name: "LibreWolf",
        description: "Firefox with a focus on privacy, no telemetry",
    },
    Browser {
        id: "app.zen_browser.zen",
        name: "Zen Browser",
        description: "Firefox-based, with vertical tabs and workspaces",
    },
    Browser {
        id: "org.chromium.Chromium",
        name: "Chromium",
        description: "The open-source base of Google Chrome",
    },
    Browser {
        id: "com.brave.Browser",
        name: "Brave",
        description: "Chromium-based, blocks ads and trackers",
    },
    Browser {
        id: "com.vivaldi.Vivaldi",
        name: "Vivaldi",
        description: "Chromium-based, highly customizable",
    },
    Browser {
        id: "com.google.Chrome",
        name: "Google Chrome",
        description: "Google's browser (proprietary)",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_look_like_app_ids() {
        let mut ids: Vec<_> = BROWSERS.iter().map(|b| b.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), BROWSERS.len());
        for b in BROWSERS {
            assert!(b.id.split('.').count() >= 3, "{}", b.id);
            assert!(!b.id.contains(' '), "{}", b.id);
        }
    }
}
