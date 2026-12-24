//! What noah knows about noah shield's tunnel, shared by the native messaging
//! host (which runs Tor for it and hears from the extension) and the device
//! room (which shows it beside the ad blocker).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::Duration;

pub const HOST_NAME: &str = "com.asherin.noah_shield";
/// Not Tor's usual 9050 or Tor Browser's 9150, so both can run alongside.
pub const SOCKS_PORT: u16 = 9350;
const MAX_FIELD_CHARS: usize = 200;

pub fn host_directory() -> PathBuf {
    paths::data_dir().join("shield-host")
}

pub fn tor_directory() -> PathBuf {
    paths::data_dir().join("tor")
}

pub fn pid_file() -> PathBuf {
    tor_directory().join("tor.pid")
}

pub fn country_file() -> PathBuf {
    tor_directory().join("tor.country")
}

pub fn log_file() -> PathBuf {
    tor_directory().join("tor.log")
}

fn report_file() -> PathBuf {
    host_directory().join("tunnel.json")
}

/// Whether something answers on the shield's Tor port.
pub fn tor_listening() -> bool {
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], SOCKS_PORT));
    std::net::TcpStream::connect_timeout(&address, Duration::from_millis(400)).is_ok()
}

pub fn tor_log_tail(lines: usize) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(log_file()) else {
        return Vec::new();
    };
    let all: Vec<&str> = text.lines().collect();
    let start = all.len().saturating_sub(lines);
    all[start..].iter().map(|line| line.to_string()).collect()
}

/// How far Tor has bootstrapped, from its log, and the last warning after
/// the latest progress line.
pub fn bootstrap_progress(lines: &[String]) -> (u8, Option<String>) {
    let mut percent = 0u8;
    let mut problem = None;
    for line in lines {
        if let Some(index) = line.find("Bootstrapped ") {
            let rest = &line[index + "Bootstrapped ".len()..];
            let digits: String = rest
                .chars()
                .take_while(|character| character.is_ascii_digit())
                .collect();
            if let Ok(value) = digits.parse::<u8>() {
                percent = value;
                problem = None;
            }
        } else if line.contains("[warn]") || line.contains("[err]") {
            let text = line.splitn(2, "] ").nth(1).unwrap_or(line).to_string();
            problem = Some(text);
        }
    }
    (percent, problem)
}

/// The shield's latest word on its tunnel, as it sent it to noah.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TunnelReport {
    /// "off", "checking", "up", "held" or "error", as the shield names them.
    pub state: String,
    #[serde(default)]
    pub server: String,
    /// Where the server is, as the shield's server list gives it.
    #[serde(default)]
    pub server_country: String,
    /// The country sites see the browser coming from, once the shield checked.
    #[serde(default)]
    pub exit_country: String,
    #[serde(default)]
    pub error: String,
    /// When noah heard it, RFC 3339.
    #[serde(default)]
    pub at: String,
}

impl TunnelReport {
    /// Reads a report from the extension, keeping only short text fields: it
    /// comes from a browser, so nothing in it is trusted beyond display.
    pub fn from_message(tunnel: &serde_json::Value, at: String) -> Option<Self> {
        let field = |name: &str| -> String {
            tunnel
                .get(name)
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .chars()
                .filter(|character| !character.is_control())
                .take(MAX_FIELD_CHARS)
                .collect()
        };
        let state = field("state");
        if !matches!(state.as_str(), "off" | "checking" | "up" | "held" | "error") {
            return None;
        }
        Some(Self {
            state,
            server: field("server"),
            server_country: field("serverCountry"),
            exit_country: field("exitCountry"),
            error: field("error"),
            at,
        })
    }
}

/// Saves what the shield sent, stamped with when noah heard it.
pub fn record_report(tunnel: &serde_json::Value) -> anyhow::Result<()> {
    let report = TunnelReport::from_message(tunnel, chrono::Local::now().to_rfc3339())
        .ok_or_else(|| anyhow::anyhow!("the tunnel report has no known state"))?;
    std::fs::create_dir_all(host_directory())?;
    std::fs::write(report_file(), serde_json::to_vec_pretty(&report)?)?;
    Ok(())
}

pub fn load_report() -> Option<TunnelReport> {
    let text = std::fs::read(report_file()).ok()?;
    serde_json::from_slice(&text).ok()
}

/// noah's Tor for the shield, as seen from outside the host.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TorState {
    pub listening: bool,
    pub bootstrapped: u8,
    pub problem: Option<String>,
    pub country: String,
}

pub fn tor_state() -> TorState {
    let listening = tor_listening();
    let (bootstrapped, problem) = if listening {
        bootstrap_progress(&tor_log_tail(400))
    } else {
        (0, None)
    };
    TorState {
        listening,
        bootstrapped,
        problem,
        country: std::fs::read_to_string(country_file())
            .unwrap_or_default()
            .trim()
            .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bootstrap_reads_the_latest_progress() {
        let lines = [
            "Dec 24 [notice] Bootstrapped 10% (conn_done): Connected to a relay",
            "Dec 24 [warn] Problem bootstrapping. Stuck at 10%",
            "Dec 24 [notice] Bootstrapped 45% (requesting_descriptors)",
        ]
        .map(String::from);
        assert_eq!(bootstrap_progress(&lines), (45, None));
        assert_eq!(
            bootstrap_progress(&lines[..2]),
            (10, Some("Problem bootstrapping. Stuck at 10%".to_string()))
        );
    }

    #[test]
    fn reports_from_the_browser_are_checked() {
        let at = "2026-12-24T10:00:00+00:00".to_string();
        let report = TunnelReport::from_message(
            &serde_json::json!({
                "state": "up",
                "server": "noah's Tor\n",
                "exitCountry": "DE",
                "extra": "ignored",
            }),
            at.clone(),
        )
        .expect("a valid report");
        assert_eq!(report.server, "noah's Tor");
        assert_eq!(report.exit_country, "DE");
        assert!(TunnelReport::from_message(&serde_json::json!({"state": "pwned"}), at).is_none());
    }
}
