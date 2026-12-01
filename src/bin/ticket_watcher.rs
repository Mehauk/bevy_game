use std::collections::HashMap;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const POLL_SECONDS: u64 = 20;
const LOCK_PORT: u16 = 52737;

fn repo_root() -> PathBuf {
    if let Ok(exe) = env::current_exe() {
        if let Some(root) = exe.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) {
            if root.join("tickets").join("complete").is_dir() {
                return root.to_path_buf();
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn log_path() -> PathBuf {
    env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| env::temp_dir())
        .join("ticket_watcher.log")
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86400) as i64;
    let tod = secs % 86400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
        y,
        m,
        d,
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60
    )
}

fn log(message: &str) {
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = writeln!(f, "[{}] {}", stamp(), message);
    }
}

fn is_valid(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() >= 5 && b[..4].iter().all(|c| c.is_ascii_digit()) && b[4] == b'-'
}

fn next_number(dir: &Path) -> u32 {
    let mut highest = 0;
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if is_valid(&name) {
                if let Ok(n) = name[..4].parse::<u32>() {
                    highest = highest.max(n);
                }
            }
        }
    }
    highest + 1
}

fn base_name(stem: &str) -> String {
    let digits = stem.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return stem.to_string();
    }
    let rest = stem[digits..].trim_start_matches(['-', '_']);
    if rest.is_empty() {
        stem.to_string()
    } else {
        rest.to_string()
    }
}

fn rename_if_needed(dir: &Path, path: &Path) {
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    if is_valid(&name) {
        return;
    }
    let stem = path.file_stem().unwrap().to_string_lossy().to_string();
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let mut number = next_number(dir);
    let target = loop {
        let candidate = format!("{:04}-{}{}", number, base_name(&stem), ext);
        if !dir.join(&candidate).exists() {
            break candidate;
        }
        number += 1;
    };
    match fs::rename(path, dir.join(&target)) {
        Ok(()) => log(&format!("renamed {} -> {}", name, target)),
        Err(e) => log(&format!("error renaming {}: {}", name, e)),
    }
}

fn scan(dir: &Path, pending: &mut HashMap<String, u64>) -> std::io::Result<()> {
    let mut present: HashMap<String, u64> = HashMap::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if !path.is_file() {
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if name.starts_with('.') || name.starts_with('~') {
            continue;
        }
        let size = path.metadata()?.len();
        present.insert(name, size);
    }
    for (name, size) in present.iter() {
        if is_valid(name) {
            pending.remove(name);
        } else {
            match pending.get(name) {
                None => {
                    pending.insert(name.clone(), *size);
                }
                Some(prev) if prev == size => {
                    let path = dir.join(name);
                    if path.exists() {
                        rename_if_needed(dir, &path);
                    }
                    pending.remove(name);
                }
                Some(_) => {
                    pending.insert(name.clone(), *size);
                }
            }
        }
    }
    pending.retain(|name, _| present.contains_key(name));
    Ok(())
}

fn respawn_detached() {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        if let Ok(exe) = env::current_exe() {
            let _ = Command::new(exe)
                .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
                .spawn();
        }
    }
}

fn main() {
    if env::args().any(|a| a == "--daemon") {
        respawn_detached();
        return;
    }
    let _lock = match TcpListener::bind(("127.0.0.1", LOCK_PORT)) {
        Ok(listener) => listener,
        Err(_) => return,
    };
    let dir = repo_root().join("tickets").join("complete");
    let _ = fs::create_dir_all(&dir);
    log("watcher started");
    let mut pending = HashMap::new();
    loop {
        if let Err(e) = scan(&dir, &mut pending) {
            log(&format!("error: {e}"));
        }
        thread::sleep(Duration::from_secs(POLL_SECONDS));
    }
}
