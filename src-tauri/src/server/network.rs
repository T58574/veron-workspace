use local_ip_address::{list_afinet_netifas, local_ip};
use serde::Serialize;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};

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

/// Queries the OS routing table for the active outbound LAN IPv4 without sending packets.
pub fn probe_default_route_ipv4() -> Option<Ipv4Addr> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("1.1.1.1:80").ok()?;
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if !v4.is_loopback() && !v4.is_unspecified() && !v4.is_link_local() => {
            Some(v4)
        }
        _ => None,
    }
}

pub fn score_ip(name: &str, ip: &Ipv4Addr) -> i32 {
    if ip.is_loopback() || ip.is_unspecified() {
        return -1000;
    }
    if ip.is_link_local() {
        return -800;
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
        || name_lower.contains("bluetooth")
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
        score -= 700;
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
    let default_route_ip = probe_default_route_ipv4();
    let mut candidates: Vec<(String, Ipv4Addr, i32)> = Vec::new();

    if let Ok(ifaces) = list_afinet_netifas() {
        for (name, ip) in ifaces {
            if let IpAddr::V4(ipv4) = ip {
                if ipv4.is_loopback() || ipv4.is_unspecified() || ipv4.is_link_local() {
                    continue;
                }
                let mut score = score_ip(&name, &ipv4);
                if default_route_ip == Some(ipv4) {
                    score += 1000;
                }
                candidates.push((name, ipv4, score));
            }
        }
    }

    // Ensure the OS default-route IP is always present even if netifas missed it.
    if let Some(def_ip) = default_route_ip {
        if !candidates.iter().any(|(_, ip, _)| *ip == def_ip) {
            candidates.push(("LAN".to_string(), def_ip, 1500));
        }
    }

    // Sort by score descending (highest priority first)
    candidates.sort_by_key(|b| std::cmp::Reverse(b.2));

    let best_ip = candidates
        .first()
        .map(|(_, ip, _)| ip.to_string())
        .or_else(|| default_route_ip.map(|ip| ip.to_string()))
        .unwrap_or_else(|| {
            local_ip()
                .map(|ip| ip.to_string())
                .unwrap_or_else(|_| "127.0.0.1".to_string())
        });

    let interfaces = candidates
        .into_iter()
        .map(|(name, ip, _)| NetworkInterface {
            name,
            ip: ip.to_string(),
        })
        .collect();

    (best_ip, interfaces)
}
