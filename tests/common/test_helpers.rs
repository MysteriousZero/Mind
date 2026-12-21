#![allow(dead_code)]

use mind::db::backend::ConnectionConfig;
use mind::db::registry::DriverRegistry;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static UNIQUE_SEQ: AtomicU64 = AtomicU64::new(1);

pub fn unique_test_suffix() -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let seq = UNIQUE_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{:x}_{:x}_{:x}", std::process::id(), ts & 0xffff_ffff, seq)
}

pub struct SqlCleanupGuard {
    pub config: ConnectionConfig,
    pub stmts: Vec<String>,
}

impl Drop for SqlCleanupGuard {
    fn drop(&mut self) {
        if let Ok(backend) = DriverRegistry::with_builtin_drivers().connect(&self.config) {
            for stmt in &self.stmts {
                let _ = backend.execute_with_params(stmt, &[]);
            }
        }
    }
}

pub struct TempArtifactGuard(pub PathBuf);

impl Drop for TempArtifactGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub fn parse_bool_flag(val: Option<&str>) -> bool {
    val.map(str::trim)
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

pub fn env_flag_enabled(name: &str) -> bool {
    parse_bool_flag(std::env::var(name).ok().as_deref())
}

pub fn pct_decode(input: &str) -> Result<String, String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err("incomplete percent-encoding in URL".into());
            }
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3])
                .map_err(|_| "invalid percent-encoding in URL".to_string())?;
            let val = u8::from_str_radix(hex, 16)
                .map_err(|_| format!("invalid percent-encoding '%{hex}' in URL"))?;
            out.push(val);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| "URL component is not valid UTF-8".into())
}

pub fn has_tool(tool: &str) -> bool {
    Command::new(tool)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}
