use super::VectorcraftApp;

impl VectorcraftApp {
    /// Was Preferences confirmed since the last call? The host then writes the preferences file,
    /// so what the user just set survives a session that doesn't end with a normal quit (#1747).
    pub fn take_prefs_changed(&mut self) -> bool {
        std::mem::take(&mut self.prefs_changed)
    }

    /// Did the panel, toolbar or drawer layout change since the last call? The host then writes
    /// the preferences file at once, so the layout survives the app being killed and reopened
    /// (Android) instead of waiting for a debounced or exit-time write.
    pub fn take_layout_changed(&mut self) -> bool {
        let fingerprint = self.ui.layout_fingerprint();
        let changed = self.ui.layout_saved.is_some_and(|saved| saved != fingerprint);
        self.ui.layout_saved = Some(fingerprint);
        changed
    }
}
