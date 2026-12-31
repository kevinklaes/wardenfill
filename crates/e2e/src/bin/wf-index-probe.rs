//! Builds the metadata index through the vault adapter, the same way the
//! app does, then writes this process's memory to a file for a test to search
//! (VAULT-010). Configuration comes from the environment the test passes.
//!
//! The probe reads its own memory because a hardened kernel (Yama's
//! ptrace_scope) lets no other process read it, not even the parent.
//!
//! Usage: wf-index-probe <bwx|rbw> <client-path> <dump-file>
//! Prints "ready <count of logins>" once the index is built and the dump is written.
//! Linux only: elsewhere there is no dump.

use std::io::Write;

use wardenfill_core::vault::Vault;
use wardenfill_vault::{CliVault, ClientKind};

/// Buffers for the dump. They are allocated before the vault is read: taken
/// later, they could reuse freed memory and overwrite a secret left in it,
/// which is what the test looks for.
#[cfg(target_os = "linux")]
struct Dump {
    out: std::fs::File,
    maps: String,
    chunk: Vec<u8>,
}

#[cfg(target_os = "linux")]
impl Dump {
    fn new(path: &str) -> std::io::Result<Self> {
        Ok(Dump {
            out: std::fs::File::create(path)?,
            maps: String::with_capacity(256 * 1024),
            chunk: vec![0; 1024 * 1024],
        })
    }

    /// Writes every readable region of this process to the file.
    fn write(&mut self) -> std::io::Result<()> {
        use std::io::{Read, Seek, SeekFrom};
        std::fs::File::open("/proc/self/maps")?.read_to_string(&mut self.maps)?;
        let mut mem = std::fs::File::open("/proc/self/mem")?;
        for line in self.maps.lines() {
            let mut parts = line.split_whitespace();
            let (Some(range), Some(perms)) = (parts.next(), parts.next()) else {
                continue;
            };
            let Some((start, end)) = range.split_once('-') else {
                continue;
            };
            let (Ok(start), Ok(end)) =
                (u64::from_str_radix(start, 16), u64::from_str_radix(end, 16))
            else {
                continue;
            };
            if !perms.starts_with('r') || end - start > 512 * 1024 * 1024 {
                continue;
            }
            // Special regions such as [vvar] can't be read; skip them.
            if mem.seek(SeekFrom::Start(start)).is_err() {
                continue;
            }
            let mut left = (end - start) as usize;
            while left > 0 {
                let want = left.min(self.chunk.len());
                let Ok(got @ 1..) = mem.read(&mut self.chunk[..want]) else {
                    break;
                };
                self.out.write_all(&self.chunk[..got])?;
                left -= got;
            }
        }
        self.out.flush()
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let kind = ClientKind::parse(args.get(1).map(String::as_str).unwrap_or("bwx"));
    let program = args.get(2).cloned().unwrap_or_else(|| "bwx".into());
    #[cfg(target_os = "linux")]
    let mut dump = Dump::new(args.get(3).expect("dump file")).expect("create the dump file");
    let vault = CliVault::new(kind, program);
    let index = match vault.list_all() {
        Ok(i) => i,
        Err(e) => {
            eprintln!("list failed: {e}");
            std::process::exit(1);
        }
    };
    #[cfg(target_os = "linux")]
    dump.write().expect("dump this process's memory");
    // The index has to be alive while the memory is read.
    std::hint::black_box(&index);
    println!("ready {}", index.logins.len());
    std::io::stdout().flush().ok();
}
