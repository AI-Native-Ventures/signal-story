/// Service name for the desktop OS keyring. Debug builds default to a distinct
/// service, while standalone worktree launches may request a scoped dev service.
fn dev_keyring_service(configured: Option<String>) -> String {
    configured
        .filter(|service| service.starts_with("signal-story-admin-dev."))
        .unwrap_or_else(|| "signal-story-admin-dev".to_string())
}

pub(crate) fn keyring_service() -> &'static str {
    if crate::build_identity::is_demo_build() {
        static DEMO_SERVICE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        DEMO_SERVICE
            .get_or_init(|| crate::build_identity::keyring_service().into_owned())
            .as_str()
    } else if cfg!(debug_assertions) {
        static DEV_SERVICE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        DEV_SERVICE
            .get_or_init(|| dev_keyring_service(std::env::var("BUZZ_DEV_KEYRING_SERVICE").ok()))
            .as_str()
    } else {
        "signal-story-admin"
    }
}

/// Fixed text that records, inside the compiled host, where this build keeps
/// its secrets: `keychain` (the `system-keyring` feature) or `file` (0600
/// files). The Electron package workflow greps the built host for it, so an
/// unsigned Mac build that still reads the Keychain (and logs the owner out on
/// every update) or a signed one that lost it fails before it can ship. Only
/// the selected literal reaches the binary.
static SECRET_STORAGE_MARKER: &str = if cfg!(feature = "system-keyring") {
    "colony-secret-storage=keychain"
} else {
    "colony-secret-storage=file"
};

/// The marker, kept alive in the binary by the boot log line.
pub(crate) fn secret_storage_marker() -> &'static str {
    std::hint::black_box(SECRET_STORAGE_MARKER)
}

pub(super) fn migration_marker_name(service: &str, default_name: &str) -> String {
    if service == "signal-story-admin" || service == "signal-story-admin-dev" {
        default_name.to_string()
    } else {
        format!("identity.{service}.migrated")
    }
}

#[cfg(test)]
mod tests {
    use super::{dev_keyring_service, migration_marker_name};

    #[test]
    fn standalone_scope_must_remain_under_dev_service() {
        assert_eq!(
            dev_keyring_service(Some("signal-story-admin-dev.example".to_string())),
            "signal-story-admin-dev.example"
        );
        assert_eq!(
            dev_keyring_service(Some("signal-story-admin".to_string())),
            "signal-story-admin-dev"
        );
    }

    #[test]
    fn standalone_scope_uses_its_own_migration_marker() {
        assert_eq!(
            migration_marker_name("signal-story-admin", "identity.migrated"),
            "identity.migrated"
        );
        assert_eq!(
            migration_marker_name("signal-story-admin-dev", "identity.migrated"),
            "identity.migrated"
        );
        assert_eq!(
            migration_marker_name("signal-story-admin-dev.example", "identity.migrated"),
            "identity.signal-story-admin-dev.example.migrated"
        );
    }
}
