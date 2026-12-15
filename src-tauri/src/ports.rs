use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[cfg(not(target_os = "windows"))]
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedPort {
    pub port: u16,
    pub pid: u32,
    pub process_name: String,
}

#[cfg(target_os = "windows")]
#[repr(C)]
#[allow(non_snake_case)]
struct PROCESSENTRY32W {
    dwSize: u32,
    cntUsage: u32,
    th32ProcessID: u32,
    th32DefaultHeapID: usize,
    th32ModuleID: u32,
    cntThreads: u32,
    th32ParentProcessID: u32,
    pcPriClassBase: i32,
    dwFlags: u32,
    szExeFile: [u16; 260],
}

#[cfg(target_os = "windows")]
#[repr(C)]
#[derive(Copy, Clone)]
#[allow(non_snake_case)]
struct MIB_TCPROW_OWNER_PID {
    dwState: u32,
    dwLocalAddr: u32,
    dwLocalPort: u32,
    dwRemoteAddr: u32,
    dwRemotePort: u32,
    dwOwningPid: u32,
}

#[cfg(target_os = "windows")]
#[repr(C)]
#[allow(non_snake_case)]
struct MIB_TCPTABLE_OWNER_PID {
    dwNumEntries: u32,
    table: [MIB_TCPROW_OWNER_PID; 1],
}

#[cfg(target_os = "windows")]
#[repr(C)]
#[derive(Copy, Clone)]
#[allow(non_snake_case)]
struct MIB_TCP6ROW_OWNER_PID {
    ucLocalAddr: [u8; 16],
    dwLocalScopeId: u32,
    dwLocalPort: u32,
    ucRemoteAddr: [u8; 16],
    dwRemoteScopeId: u32,
    dwRemotePort: u32,
    dwState: u32,
    dwOwningPid: u32,
}

#[cfg(target_os = "windows")]
#[repr(C)]
#[allow(non_snake_case)]
struct MIB_TCP6TABLE_OWNER_PID {
    dwNumEntries: u32,
    table: [MIB_TCP6ROW_OWNER_PID; 1],
}

#[cfg(target_os = "windows")]
const AF_INET: u32 = 2;
#[cfg(target_os = "windows")]
const AF_INET6: u32 = 23;
#[cfg(target_os = "windows")]
const TCP_TABLE_OWNER_PID_LISTENER: i32 = 3;

#[cfg(target_os = "windows")]
#[link(name = "iphlpapi")]
extern "system" {
    fn CreateToolhelp32Snapshot(dwFlags: u32, th32ProcessID: u32) -> *mut std::ffi::c_void;
    fn Process32FirstW(hSnapshot: *mut std::ffi::c_void, lppe: *mut PROCESSENTRY32W) -> i32;
    fn Process32NextW(hSnapshot: *mut std::ffi::c_void, lppe: *mut PROCESSENTRY32W) -> i32;
    fn CloseHandle(hObject: *mut std::ffi::c_void) -> i32;
    fn GetExtendedTcpTable(
        pTcpTable: *mut std::ffi::c_void,
        pdwSize: *mut u32,
        bOrder: i32,
        ulAf: u32,
        TableClass: i32,
        Reserved: u32,
    ) -> u32;
}

#[cfg(target_os = "windows")]
const TH32CS_SNAPPROCESS: u32 = 0x00000002;
#[cfg(target_os = "windows")]
const INVALID_HANDLE_VALUE: *mut std::ffi::c_void = -1isize as *mut std::ffi::c_void;

/// Resolves all descendant PIDs starting from root PIDs on Windows
#[cfg(target_os = "windows")]
pub fn get_process_tree(root_pids: &[u32]) -> (HashSet<u32>, HashMap<u32, String>) {
    let mut children_map: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut names_map: HashMap<u32, String> = HashMap::new();

    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot != INVALID_HANDLE_VALUE {
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                cntUsage: 0,
                th32ProcessID: 0,
                th32DefaultHeapID: 0,
                th32ModuleID: 0,
                cntThreads: 0,
                th32ParentProcessID: 0,
                pcPriClassBase: 0,
                dwFlags: 0,
                szExeFile: [0; 260],
            };

            if Process32FirstW(snapshot, &mut entry) != 0 {
                loop {
                    let pid = entry.th32ProcessID;
                    let ppid = entry.th32ParentProcessID;

                    // Convert UTF-16 exe name to String
                    let end = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(260);
                    let name = String::from_utf16_lossy(&entry.szExeFile[..end]);

                    names_map.insert(pid, name);
                    children_map.entry(ppid).or_default().push(pid);

                    if Process32NextW(snapshot, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snapshot);
        }
    }

    // Collect all descendants recursively using BFS
    let mut descendants = HashSet::new();
    let mut queue = Vec::new();

    for &root in root_pids {
        descendants.insert(root);
        queue.push(root);
    }

    while let Some(current) = queue.pop() {
        if let Some(children) = children_map.get(&current) {
            for &child in children {
                if descendants.insert(child) {
                    queue.push(child);
                }
            }
        }
    }

    (descendants, names_map)
}

#[cfg(not(target_os = "windows"))]
pub fn get_process_tree(root_pids: &[u32]) -> (HashSet<u32>, HashMap<u32, String>) {
    let mut descendants = HashSet::new();
    let mut names = HashMap::new();
    let mut queue = Vec::new();

    for &pid in root_pids {
        descendants.insert(pid);
        queue.push(pid);
        if let Ok(name) = std::fs::read_to_string(format!("/proc/{}/comm", pid)) {
            names.insert(pid, name.trim().to_string());
        }
    }

    while let Some(current) = queue.pop() {
        if let Ok(children_str) =
            std::fs::read_to_string(format!("/proc/{}/task/{}/children", current, current))
        {
            for part in children_str.split_whitespace() {
                if let Ok(child_pid) = part.parse::<u32>() {
                    if descendants.insert(child_pid) {
                        queue.push(child_pid);
                        if let Ok(name) =
                            std::fs::read_to_string(format!("/proc/{}/comm", child_pid))
                        {
                            names.insert(child_pid, name.trim().to_string());
                        }
                    }
                }
            }
        }
    }

    (descendants, names)
}

pub fn clean_process_name(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    // Normalize path separators cross-platform
    let normalized = s.replace('\\', "/");
    let lower = normalized.to_lowercase();
    let file_name = lower.rsplit('/').next().unwrap_or(&lower);
    let base = file_name.strip_suffix(".exe").unwrap_or(file_name);

    if matches!(
        base,
        "powershell"
            | "powershell_ise"
            | "pwsh"
            | "cmd"
            | "bash"
            | "zsh"
            | "sh"
            | "fish"
            | "csh"
            | "tcsh"
            | "dash"
            | "ksh"
            | "conhost"
            | "openconsole"
            | "wsl"
            | "wslhost"
            | "terminal"
            | "windowsterminal"
            | "wt"
            | "veron"
            | "alacritty"
            | "kitty"
            | "wezterm"
            | "tmux"
            | "screen"
            | "login"
            | "init"
            | "systemd"
    ) {
        return None;
    }

    if base.contains('@')
        || base.contains(':')
        || base.contains('~')
        || base.contains('>')
        || base.contains('$')
    {
        return None;
    }

    if !base.chars().any(|c| c.is_alphabetic()) {
        return None;
    }

    Some(base.to_string())
}

/// A snapshot of the process tree, shared by every session.
///
/// Taking the snapshot is the expensive part — on Windows it enumerates
/// every process in the system — so it is taken once per request and reused
/// for all sessions.
pub type ProcessTree = (HashSet<u32>, HashMap<u32, String>);

/// Picks the most likely "active" child process of `root_pid` from an
/// already-taken process tree.
pub fn active_child_process_from_tree(root_pid: u32, tree: &ProcessTree) -> Option<String> {
    let (descendants, names_map) = tree;
    if descendants.len() <= 1 {
        return None;
    }

    let mut children: Vec<(u32, String)> = descendants
        .iter()
        .filter(|&pid| pid != &root_pid)
        .filter_map(|pid| {
            let name = names_map.get(pid)?;
            let clean = clean_process_name(name)?;
            Some((*pid, clean))
        })
        .collect();

    // Prefer the highest PID (youngest leaf process)
    children.sort_by_key(|&(pid, _)| pid);
    children.pop().map(|(_, name)| name)
}

#[cfg(target_os = "windows")]
fn get_listening_tcp_ports() -> Vec<(u16, u32)> {
    let mut ports = Vec::new();

    // 1. Query IPv4 listening sockets
    let mut size_v4: u32 = 0;
    unsafe {
        let _ = GetExtendedTcpTable(
            std::ptr::null_mut(),
            &mut size_v4,
            0,
            AF_INET,
            TCP_TABLE_OWNER_PID_LISTENER,
            0,
        );
        if size_v4 > 0 {
            // Allocate as Vec<u32> so the buffer satisfies 4-byte alignment
            // required by MIB_TCPTABLE_OWNER_PID (avoids UB on pointer cast).
            let words = (size_v4 as usize).div_ceil(std::mem::size_of::<u32>());
            let mut buffer_v4: Vec<u32> = vec![0u32; words];
            let byte_len = buffer_v4.len() * std::mem::size_of::<u32>();
            let ret = GetExtendedTcpTable(
                buffer_v4.as_mut_ptr() as *mut std::ffi::c_void,
                &mut size_v4,
                0,
                AF_INET,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            );
            if ret == 0 && byte_len >= std::mem::size_of::<u32>() {
                let table = buffer_v4.as_ptr() as *const MIB_TCPTABLE_OWNER_PID;
                let row_size = std::mem::size_of::<MIB_TCPROW_OWNER_PID>();
                let max_entries = (byte_len - std::mem::size_of::<u32>()) / row_size;
                let num_entries =
                    (std::ptr::read_unaligned(std::ptr::addr_of!((*table).dwNumEntries)) as usize)
                        .min(max_entries);
                let rows_ptr = std::ptr::addr_of!((*table).table) as *const MIB_TCPROW_OWNER_PID;
                for i in 0..num_entries {
                    let row = std::ptr::read_unaligned(rows_ptr.add(i));
                    let port = u16::from_be((row.dwLocalPort & 0xFFFF) as u16);
                    ports.push((port, row.dwOwningPid));
                }
            }
        }
    }

    // 2. Query IPv6 listening sockets
    let mut size_v6: u32 = 0;
    unsafe {
        let _ = GetExtendedTcpTable(
            std::ptr::null_mut(),
            &mut size_v6,
            0,
            AF_INET6,
            TCP_TABLE_OWNER_PID_LISTENER,
            0,
        );
        if size_v6 > 0 {
            let words = (size_v6 as usize).div_ceil(std::mem::size_of::<u32>());
            let mut buffer_v6: Vec<u32> = vec![0u32; words];
            let byte_len = buffer_v6.len() * std::mem::size_of::<u32>();
            let ret = GetExtendedTcpTable(
                buffer_v6.as_mut_ptr() as *mut std::ffi::c_void,
                &mut size_v6,
                0,
                AF_INET6,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            );
            if ret == 0 && byte_len >= std::mem::size_of::<u32>() {
                let table = buffer_v6.as_ptr() as *const MIB_TCP6TABLE_OWNER_PID;
                let row_size = std::mem::size_of::<MIB_TCP6ROW_OWNER_PID>();
                let max_entries = (byte_len - std::mem::size_of::<u32>()) / row_size;
                let num_entries =
                    (std::ptr::read_unaligned(std::ptr::addr_of!((*table).dwNumEntries)) as usize)
                        .min(max_entries);
                let rows_ptr = std::ptr::addr_of!((*table).table) as *const MIB_TCP6ROW_OWNER_PID;
                for i in 0..num_entries {
                    let row = std::ptr::read_unaligned(rows_ptr.add(i));
                    let port = u16::from_be((row.dwLocalPort & 0xFFFF) as u16);
                    ports.push((port, row.dwOwningPid));
                }
            }
        }
    }

    ports
}

/// Linux: reads the kernel's socket tables and maps the socket inodes back to
/// the owning process.
#[cfg(target_os = "linux")]
fn get_listening_tcp_ports() -> Vec<(u16, u32)> {
    let mut ports: Vec<(u16, u32)> = Vec::new();

    for table in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let Ok(content) = std::fs::read_to_string(table) else {
            continue;
        };

        // sl local_address rem_address st ... inode
        let mut inodes: Vec<(u16, u64)> = Vec::new();
        for line in content.lines().skip(1) {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.len() < 10 {
                continue;
            }
            // 0A = TCP_LISTEN
            if fields[3] != "0A" {
                continue;
            }
            let Some(port) = fields[1]
                .rsplit(':')
                .next()
                .and_then(|p| u16::from_str_radix(p, 16).ok())
            else {
                continue;
            };
            let Some(inode) = fields[9].parse::<u64>().ok() else {
                continue;
            };
            inodes.push((port, inode));
        }

        if inodes.is_empty() {
            continue;
        }

        let owners = socket_inode_owners(&inodes);
        for (port, inode) in inodes {
            if let Some(pid) = owners.get(&inode) {
                ports.push((port, *pid));
            }
        }
    }

    ports
}

/// Maps socket inodes to the PID that owns them by walking /proc/<pid>/fd.
#[cfg(target_os = "linux")]
fn socket_inode_owners(inodes: &[(u16, u64)]) -> HashMap<u64, u32> {
    let wanted: HashSet<u64> = inodes.iter().map(|(_, inode)| *inode).collect();
    let mut owners: HashMap<u64, u32> = HashMap::new();

    let Ok(entries) = std::fs::read_dir("/proc") else {
        return owners;
    };

    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(pid) = file_name.to_str().and_then(|n| n.parse::<u32>().ok()) else {
            continue;
        };
        let Ok(fds) = std::fs::read_dir(entry.path().join("fd")) else {
            continue;
        };
        for fd in fds.flatten() {
            let Ok(target) = std::fs::read_link(fd.path()) else {
                continue;
            };
            let Some(inode) = target
                .to_str()
                .and_then(|t| t.strip_prefix("socket:["))
                .and_then(|t| t.strip_suffix(']'))
                .and_then(|t| t.parse::<u64>().ok())
            else {
                continue;
            };
            if wanted.contains(&inode) {
                owners.entry(inode).or_insert(pid);
            }
        }
    }

    owners
}

/// macOS: `netstat -anv -p tcp` lists the listening sockets together with the
/// PID that owns them.
#[cfg(target_os = "macos")]
fn get_listening_tcp_ports() -> Vec<(u16, u32)> {
    let mut ports: Vec<(u16, u32)> = Vec::new();

    let Ok(output) = Command::new("netstat").args(["-anv", "-p", "tcp"]).output() else {
        return ports;
    };
    let stdout = String::from_utf8_lossy(&output.stdout);

    for line in stdout.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 9 {
            continue;
        }
        if !fields[0].starts_with("tcp") {
            continue;
        }
        // Header: Proto Recv-Q Send-Q Local Foreign (state) rhiwat shiwat pid ...
        // The state column position differs between macOS releases, so the
        // PID is located relative to it.
        let Some(listen_idx) = fields.iter().position(|f| *f == "LISTEN") else {
            continue;
        };
        let Some(pid) = fields
            .get(listen_idx + 3)
            .and_then(|p| p.parse::<u32>().ok())
        else {
            continue;
        };
        let Some(local) = fields.get(3).and_then(|l| l.rsplit('.').next()) else {
            continue;
        };
        let Some(port) = local.parse::<u16>().ok() else {
            continue;
        };
        ports.push((port, pid));
    }

    ports
}

/// Other Unix-like systems have no portable way to enumerate listening
/// sockets, so the caller is told the feature is unavailable instead of
/// silently receiving an empty list.
#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
fn get_listening_tcp_ports() -> Vec<(u16, u32)> {
    Vec::new()
}

/// Detects listening TCP ports for the given workspace session root PIDs
pub fn scan_listening_ports(session_root_pids: &[u32]) -> Vec<DetectedPort> {
    if session_root_pids.is_empty() {
        return Vec::new();
    }

    let (target_pids, names_map) = get_process_tree(session_root_pids);
    if target_pids.is_empty() {
        return Vec::new();
    }

    let raw_ports = get_listening_tcp_ports();

    let mut detected: Vec<DetectedPort> = Vec::new();
    let mut seen_ports: HashSet<u16> = HashSet::new();

    for (port, pid) in raw_ports {
        // Only match processes belonging to this session tree
        if !target_pids.contains(&pid) {
            continue;
        }

        // Skip internal/well-known windows service ports, Veron's own server port (4567), and AGY internal RPC/sidecars (3500-3510)
        if port == 135
            || port == 445
            || port == crate::server::DEFAULT_PORT
            || port == 5357
            || port == 7680
            || (3500..=3510).contains(&port)
        {
            continue;
        }

        let proc_name = names_map
            .get(&pid)
            .cloned()
            .unwrap_or_else(|| "process".to_string());

        let proc_lower = proc_name.to_lowercase();
        if proc_lower.contains("agy") || proc_lower.contains("antigravity") {
            continue;
        }

        if seen_ports.insert(port) {
            detected.push(DetectedPort {
                port,
                pid,
                process_name: proc_name,
            });
        }
    }

    detected.sort_by_key(|d| d.port);
    detected
}

/// Open URL in default browser safely
pub fn open_browser_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err("Only http and https URLs are allowed".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        extern "system" {
            fn ShellExecuteW(
                hwnd: *mut std::ffi::c_void,
                lpOperation: *const u16,
                lpFile: *const u16,
                lpParameters: *const u16,
                lpDirectory: *const u16,
                nShowCmd: i32,
            ) -> isize;
        }

        let op: Vec<u16> = "open\0".encode_utf16().collect();
        let target: Vec<u16> = format!("{}\0", trimmed).encode_utf16().collect();

        let res = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1, // SW_SHOWNORMAL
            )
        };

        if res > 32 {
            Ok(())
        } else {
            Err(format!("ShellExecuteW failed with error code: {}", res))
        }
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(trimmed)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(trimmed)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scan_listening_ports() {
        let empty_ports = scan_listening_ports(&[]);
        assert!(empty_ports.is_empty());
    }

    #[test]
    fn test_process_tree() {
        let (tree, names) = get_process_tree(&[std::process::id()]);
        assert!(tree.contains(&std::process::id()));
        assert!(names.contains_key(&std::process::id()));
    }

    #[test]
    fn test_open_browser_url_rejects_unsafe_schemes() {
        assert!(open_browser_url("file:///C:/Windows/win.ini").is_err());
        assert!(open_browser_url("javascript:alert(1)").is_err());
        assert!(open_browser_url("calc.exe").is_err());
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn test_get_listening_tcp_ports_win32() {
        let ports = get_listening_tcp_ports();
        assert!(
            !ports.is_empty(),
            "Should find listening ports via Win32 GetExtendedTcpTable"
        );
    }

    /// The port scanner has to find a socket that the test process itself
    /// owns. This exercises the whole path: kernel socket table, inode to
    /// PID mapping and the workspace filter.
    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn test_scan_listening_ports_finds_own_socket() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind failed");
        let port = listener.local_addr().expect("local_addr failed").port();

        let detected = scan_listening_ports(&[std::process::id()]);
        assert!(
            detected.iter().any(|d| d.port == port),
            "socket on port {} was not detected, got {:?}",
            port,
            detected
        );
    }
}
