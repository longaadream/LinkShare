//! Desktop adapters for macOS and Linux. Nothing here installs a packet driver or asks for elevation.
use crate::config::{Plan, Profile, bad, system_endpoint};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    env,
    fs::{self, File},
    io::{self, BufRead, BufReader, Write},
    net::Ipv4Addr,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

#[derive(Clone, Serialize)]
pub struct Adapter {
    pub name: String,
    pub id: String,
    pub ip: Ipv4Addr,
    pub prefix: u32,
    pub router: Option<Ipv4Addr>,
    pub wifi: bool,
    pub virtual_card: bool,
}
pub fn data_dir() -> PathBuf {
    let home = PathBuf::from(env::var_os("HOME").expect("HOME is required"));
    #[cfg(target_os = "macos")]
    let dir = home.join("Library/Application Support");
    #[cfg(not(target_os = "macos"))]
    let dir = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".config"));
    dir.join("LinkShare")
}
pub fn adapters() -> Vec<Adapter> {
    let mut list = vec![];
    for nic in if_addrs::get_if_addrs().unwrap_or_default() {
        let name = nic.name;
        if matches!(nic.oper_status, if_addrs::IfOperStatus::Down) {
            continue;
        }
        let if_addrs::IfAddr::V4(a) = nic.addr else {
            continue;
        };
        if !a.ip.is_private() || !(8..=30).contains(&a.prefixlen) {
            continue;
        }
        let virtual_card = [
            "lo",
            "tun",
            "tap",
            "docker",
            "veth",
            "bridge",
            "br-",
            "vmnet",
            "utun",
            "wg",
            "tailscale",
            "virbr",
            "zt",
        ]
        .iter()
        .any(|p| name.starts_with(p));
        let wifi = name.starts_with("wl")
            || Path::new("/sys/class/net")
                .join(&name)
                .join("wireless")
                .exists();
        list.push(Adapter {
            id: name.clone(),
            name,
            ip: a.ip,
            prefix: a.prefixlen as u32,
            router: None,
            wifi,
            virtual_card,
        });
    }
    list.sort_by_key(|n| (n.virtual_card, !n.wifi, n.name.clone()));
    list
}
pub fn auto() -> Profile {
    for var in [
        "ALL_PROXY",
        "all_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "http_proxy",
        "HTTP_PROXY",
    ] {
        if let Ok(value) = env::var(var)
            && !value.contains('@')
            && let Some(p) = system_endpoint(&value)
        {
            return p;
        }
    }
    let mut p = Profile::local();
    p.name = "默认本机端口".into();
    p
}

/// Unix persists preferences and unauthenticated profiles only. Never accept
/// saved credentials from a manually modified file.
fn safe_preferences(plain: &[u8]) -> io::Result<()> {
    if plain.len() > 524288 {
        return Err(bad("配置文件过大"));
    }
    let value: serde_json::Value = serde_json::from_slice(plain)?;
    for profile in value["profiles"]
        .as_array()
        .ok_or_else(|| bad("无效的配置"))?
    {
        if ["user", "password"]
            .iter()
            .any(|key| !profile[*key].as_str().unwrap_or_default().is_empty())
        {
            return Err(bad("含密码的出口只在当前会话使用"));
        }
    }
    Ok(())
}
pub fn read_config(bytes: &[u8]) -> io::Result<Vec<u8>> {
    safe_preferences(bytes)?;
    Ok(bytes.to_owned())
}
pub fn store(path: &Path, plain: &[u8]) -> io::Result<()> {
    safe_preferences(plain)?;
    let parent = path.parent().ok_or_else(|| bad("缺少配置目录"))?;
    fs::create_dir_all(parent)?;
    let mut f = tempfile::NamedTempFile::new_in(parent)?;
    f.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))?;
    f.write_all(plain)?;
    f.as_file().sync_all()?;
    f.persist(path).map_err(|e| e.error)?;
    Ok(())
}

fn helper() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    if let Ok(exe) = env::current_exe()
        && let Some(contents) = exe.parent().and_then(Path::parent)
        && contents.ends_with("Contents")
        && exe.parent().is_some_and(|p| p.ends_with("MacOS"))
    {
        let bundled = contents.join("Helpers/pcap2socks");
        if bundled
            .metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        {
            return Some(bundled);
        }
    }
    [
        "/usr/local/bin/pcap2socks",
        "/opt/homebrew/bin/pcap2socks",
        "/usr/bin/pcap2socks",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| {
        p.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}
pub fn has_driver() -> bool {
    helper().is_some()
}
fn acquire() -> io::Result<File> {
    fs::create_dir_all(data_dir())?;
    let f = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(data_dir().join("gateway.lock"))?;
    f.try_lock().map_err(|_| bad("已有网关在运行"))?;
    Ok(f)
}
pub fn other_gateway() -> bool {
    if !has_driver() {
        return false;
    }
    acquire().is_err()
}

pub struct Gateway {
    proc: Child,
    _lock: File,
    pub clients: Arc<Mutex<BTreeSet<Ipv4Addr>>>,
}
impl Gateway {
    pub fn open(lan: &Adapter, plan: &Plan, port: u16) -> io::Result<Self> {
        let path = helper().ok_or_else(|| bad("未找到 pcap2socks，可先使用混合代理"))?;
        let lock = acquire()?;
        let dest = format!("127.0.0.1:{port}");
        let mut cmd = Command::new(path);
        cmd.args([
            "-i",
            &lan.id,
            "-s",
            &plan.source(),
            "-p",
            &plan.router.to_string(),
            "-d",
            &dest,
            "--mtu",
            "1400",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::process::CommandExt;
            // The child must not keep receiving packets if the parent crashes.
            unsafe {
                cmd.pre_exec(|| {
                    if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0) == -1 {
                        return Err(io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
        }
        let mut child = cmd
            .spawn()
            .map_err(|_| bad("无法启动网关组件，请检查 libpcap 和可执行文件权限"))?;
        let out = child.stdout.take().expect("piped stdout");
        let clients = Arc::new(Mutex::new(BTreeSet::new()));
        let peers = clients.clone();
        let allowed = plan.devices.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if line.contains("Proxy ") && line.contains(&dest) {
                    let _ = tx.send(());
                }
                if line.contains("joined the network")
                    && let Some((_, fields)) = line.split_once("Device ")
                    && let Some(ip) = fields
                        .split_whitespace()
                        .next()
                        .and_then(|a| a.parse::<Ipv4Addr>().ok())
                    && allowed.contains(&ip)
                {
                    peers.lock().unwrap().insert(ip);
                }
            }
        });
        let mut gw = Self {
            proc: child,
            _lock: lock,
            clients,
        };
        if rx.recv_timeout(Duration::from_secs(6)).is_err() || !gw.alive() {
            return Err(bad("网关未就绪，请检查组件的网卡访问权限，或使用混合代理"));
        }
        Ok(gw)
    }
    pub fn alive(&mut self) -> bool {
        matches!(self.proc.try_wait(), Ok(None))
    }
}
impl Drop for Gateway {
    fn drop(&mut self) {
        let _ = self.proc.kill();
        let _ = self.proc.wait();
    }
}
