//! An isolated vault client profile (config, cache, agent socket) in a temp
//! directory, logged in to a test account.

use std::path::{Path, PathBuf};

use wardenfill_vault::{write_test_pinentry, CliVault, ClientKind};

pub struct ClientProfile {
    pub kind: ClientKind,
    dir: tempfile::TempDir,
    pinentry: PathBuf,
    vault: CliVault,
}

/// Path of the client binary for a kind: `WARDENFILL_BWX` / `WARDENFILL_RBW`,
/// or the bare name on PATH.
pub fn client_program(kind: ClientKind) -> String {
    let (var, default) = match kind {
        ClientKind::Bwx => ("WARDENFILL_BWX", "bwx"),
        ClientKind::Rbw => ("WARDENFILL_RBW", "rbw"),
    };
    std::env::var(var).unwrap_or_else(|_| default.to_string())
}

/// Client kinds available on this machine. `WARDENFILL_CLIENTS=bwx,rbw`
/// restricts or requires the list.
pub fn available_kinds() -> Vec<ClientKind> {
    let wanted: Vec<ClientKind> = match std::env::var("WARDENFILL_CLIENTS") {
        Ok(s) => s
            .split(',')
            .filter(|s| !s.trim().is_empty())
            .map(|s| ClientKind::parse(s.trim()))
            .collect(),
        Err(_) => vec![ClientKind::Bwx, ClientKind::Rbw],
    };
    let required = std::env::var("WARDENFILL_CLIENTS").is_ok();
    wanted
        .into_iter()
        .filter(|k| {
            let ok = std::process::Command::new(client_program(*k))
                .arg("--version")
                .output()
                .is_ok();
            if !ok && required {
                panic!("{k:?} client required by WARDENFILL_CLIENTS but not found");
            }
            ok
        })
        .collect()
}

impl ClientProfile {
    /// Creates a profile for `email` on `server`, logs in and syncs.
    pub fn login(
        kind: ClientKind,
        server: &str,
        email: &str,
        password: &str,
    ) -> Result<Self, String> {
        let p = Self::configured(kind, server, email, Some(password))?;
        p.vault.login().map_err(|e| format!("login: {e}"))?;
        use wardenfill_core::vault::Vault;
        p.vault.unlock().map_err(|e| format!("unlock: {e}"))?;
        p.vault.sync().map_err(|e| format!("sync: {e}"))?;
        Ok(p)
    }

    /// Creates and configures a profile without logging in.
    pub fn configured(
        kind: ClientKind,
        server: &str,
        email: &str,
        password: Option<&str>,
    ) -> Result<Self, String> {
        let dir = tempfile::Builder::new()
            .prefix("wf-profile-")
            .tempdir()
            .map_err(|e| e.to_string())?;
        let root = dir.path();
        for d in ["home", "config", "cache", "data", "run"] {
            std::fs::create_dir_all(root.join(d)).map_err(|e| e.to_string())?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ =
                std::fs::set_permissions(root.join("run"), std::fs::Permissions::from_mode(0o700));
        }
        let pinentry = root.join("pinentry-test");
        write_test_pinentry(&pinentry, password).map_err(|e| e.to_string())?;

        let vault = CliVault::new(kind, client_program(kind))
            .with_env("HOME", root.join("home"))
            .with_env("XDG_CONFIG_HOME", root.join("config"))
            .with_env("XDG_CACHE_HOME", root.join("cache"))
            .with_env("XDG_DATA_HOME", root.join("data"))
            .with_env("XDG_RUNTIME_DIR", root.join("run"))
            .with_env("BWX_PROFILE", "wardenfill-test")
            .with_env("RBW_PROFILE", "wardenfill-test");

        vault
            .config_set("email", email)
            .map_err(|e| e.to_string())?;
        vault
            .config_set("base_url", server)
            .map_err(|e| e.to_string())?;
        vault
            .config_set("pinentry", &pinentry.display().to_string())
            .map_err(|e| e.to_string())?;
        Ok(Self {
            kind,
            dir,
            pinentry,
            vault,
        })
    }

    pub fn vault(&self) -> CliVault {
        self.vault.clone()
    }

    pub fn dir(&self) -> &Path {
        self.dir.path()
    }

    /// Makes the next unlock prompt answer with `password`, or cancel.
    pub fn set_pinentry(&self, password: Option<&str>) {
        write_test_pinentry(&self.pinentry, password).expect("write pinentry");
    }

    pub fn config_set(&self, key: &str, value: &str) {
        self.vault.config_set(key, value).expect("config set");
    }
}

impl Drop for ClientProfile {
    fn drop(&mut self) {
        self.vault.stop_agent();
    }
}
