use local_ip_address::{list_afinet_netifas, local_ip};
use serde::Serialize;

#[derive(Serialize, Clone, Debug)]
pub struct NetworkInterface {
    pub name: String,
    pub ip: String,
}

#[derive(Serialize)]
pub struct SystemInfo {
    pub local_ip: String,
    pub port: u16,
    pub lan_url: String,
    pub hostname: String,
    pub available_shells: Vec<ShellOption>,
    pub interfaces: Vec<NetworkInterface>,
    pub active_workspace_id: Option<String>,
    pub active_session_id: Option<String>,
    pub version: String,
    pub data_dir: String,
    pub install_mode: crate::session::paths::InstallMode,
    pub daemon_mode: bool,
}

#[derive(Serialize)]
pub struct ShellOption {
    pub name: String,
    pub cmd: String,
    pub icon: String,
}

pub fn score_ip(name: &str, ip: &std::net::Ipv4Addr) -> i32 {
    if ip.is_loopback() || ip.is_unspecified() {
        return -1000;
    }
    if ip.is_link_local() {
        return -500;
    }

    let octets = ip.octets();
    let name_lower = name.to_lowercase();

    let is_virtual = name_lower.contains("vethernet")
        || name_lower.contains("wsl")
        || name_lower.contains("docker")
        || name_lower.contains("xray")
        || name_lower.contains("happ-")
        || name_lower.contains("tun")
        || name_lower.contains("tap")
        || name_lower.contains("vpn")
        || name_lower.contains("wireguard")
        || name_lower.contains("tailscale")
        || name_lower.contains("zerotier")
        || name_lower.contains("hyper-v")
        || name_lower.contains("vmware")
        || name_lower.contains("virtualbox")
        || name_lower.contains("pseudo");

    let is_likely_wifi_or_ethernet = name_lower.contains("wi-fi")
        || name_lower.contains("wifi")
        || name_lower.contains("wlan")
        || name_lower.contains("беспроводн")
        || name_lower.contains("ethernet")
        || name_lower.contains("сеть");

    let is_192_168 = octets[0] == 192 && octets[1] == 168;
    let is_10 = octets[0] == 10;
    let is_172 = octets[0] == 172 && (16..=31).contains(&octets[1]);

    let mut score = 100;

    if is_likely_wifi_or_ethernet {
        score += 500;
    }
    if is_virtual {
        score -= 600;
    }

    if is_192_168 {
        score += 400;
    } else if is_10 {
        score += 300;
    } else if is_172 {
        score += 100;
    }

    score
}

pub fn get_network_interfaces() -> (String, Vec<NetworkInterface>) {
    let mut candidates: Vec<(String, std::net::Ipv4Addr, i32)> = Vec::new();

    if let Ok(ifaces) = list_afinet_netifas() {
        for (name, ip) in ifaces {
            if let std::net::IpAddr::V4(ipv4) = ip {
                let score = score_ip(&name, &ipv4);
                candidates.push((name, ipv4, score));
            }
        }
    }

    // Sort by score descending (highest priority first)
    candidates.sort_by_key(|b| std::cmp::Reverse(b.2));

    let best_ip = candidates
        .first()
        .map(|(_, ip, _)| ip.to_string())
        .unwrap_or_else(|| {
            local_ip()
                .map(|ip| ip.to_string())
                .unwrap_or_else(|_| "127.0.0.1".to_string())
        });

    // Exclude loopback and unspecified addresses from interfaces list for the UI
    let interfaces = candidates
        .into_iter()
        .filter(|(_, ip, _)| !ip.is_loopback() && !ip.is_unspecified())
        .map(|(name, ip, _)| NetworkInterface {
            name,
            ip: ip.to_string(),
        })
        .collect();

    (best_ip, interfaces)
}
