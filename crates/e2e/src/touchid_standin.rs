//! A stand-in for bwx's macOS-only `touchid` commands, so the Touch ID
//! setup runs end to end on Linux against a real server and the real bwx.
//!
//! It is a small shell script in front of the real client: `touchid status`,
//! `touchid enroll` and `config set touchid_gate` are answered from a state
//! file, the way bwx 2.3 answers them (status fails when the real agent
//! isn't running, enroll fails while the real vault is locked); every other
//! command, unlock included, goes to the real bwx.
//! What it can't show is the Touch ID dialog itself; that is checked by hand
//! on a Mac (docs/mac-testing.md).

use std::path::PathBuf;

use wardenfill_vault::{CliVault, ClientKind};

use crate::profile::ClientProfile;

pub struct TouchIdStandIn {
    dir: PathBuf,
    pub vault: CliVault,
}

impl TouchIdStandIn {
    pub fn new(profile: &ClientProfile, enrolled: bool, gate: &str) -> Self {
        assert_eq!(profile.kind, ClientKind::Bwx, "the stand-in mimics bwx");
        let real = profile.vault().resolved_program();
        let dir = profile.dir().join("touchid-standin");
        std::fs::create_dir_all(&dir).unwrap();
        let state = dir.join("state");
        let calls = dir.join("calls");
        std::fs::write(
            &state,
            format!(
                "ENROLLED={}\nGATE={gate}\n",
                if enrolled { "yes" } else { "no" }
            ),
        )
        .unwrap();
        std::fs::write(&calls, "").unwrap();
        let script = format!(
            r#"#!/bin/sh
REAL='{real}'
STATE='{state}'
CALLS='{calls}'
PATH="$(dirname "$REAL"):$PATH"
export PATH
. "$STATE"
case "$1 $2" in
  "touchid status")
    echo "touchid status" >>"$CALLS"
    # Like bwx 2.3: this needs a running agent and doesn't start one.
    if "$REAL" unlocked 2>&1 | grep -q "agent not running"; then
      echo "bwx touchid status: failed to connect to bwx-agent (this often means that the agent failed to start; check agent.err for agent logs): Connection refused (os error 61)" >&2
      exit 1
    fi
    echo "enrolled: $ENROLLED"
    echo "gate: $GATE"
    exit 0 ;;
  "touchid enroll")
    echo "touchid enroll" >>"$CALLS"
    if "$REAL" unlocked; then
      printf 'ENROLLED=yes\nGATE=%s\n' "$GATE" >"$STATE"
      exit 0
    fi
    echo 'bwx touchid enroll: cannot enroll Touch ID while vault is locked; run `bwx unlock` first' >&2
    exit 1 ;;
  "config set")
    if [ "$3" = touchid_gate ]; then
      echo "config set touchid_gate $4" >>"$CALLS"
      printf 'ENROLLED=%s\nGATE=%s\n' "$ENROLLED" "$4" >"$STATE"
      exit 0
    fi ;;
esac
case "$1" in
  unlock|lock) echo "$1" >>"$CALLS" ;;
esac
exec "$REAL" "$@"
"#,
            real = real.display(),
            state = state.display(),
            calls = calls.display(),
        );
        let path = dir.join("bwx");
        std::fs::write(&path, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let mut vault = CliVault::new(ClientKind::Bwx, &path);
        for (k, v) in profile.vault().envs() {
            vault = vault.with_env(k.clone(), v.clone());
        }
        Self { dir, vault }
    }

    /// Commands the stand-in saw, in order (Touch ID ones, unlock, lock).
    pub fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("calls"))
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect()
    }

    /// `(enrolled, gate)` as bwx would now report them.
    pub fn state(&self) -> (bool, String) {
        let s = std::fs::read_to_string(self.dir.join("state")).unwrap();
        let get = |k: &str| {
            s.lines()
                .find_map(|l| l.strip_prefix(k))
                .unwrap_or("")
                .to_string()
        };
        (get("ENROLLED=") == "yes", get("GATE="))
    }
}
