use crate::config::{Plan, Profile, bad, system_endpoint};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    env, fs,
    io::{self, BufRead, BufReader},
    net::{IpAddr, Ipv4Addr},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, INVALID_HANDLE_VALUE, LocalFree},
    Security::Cryptography::*,
    System::{Diagnostics::ToolHelp::*, JobObjects::*},
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};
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
pub fn adapters() -> Vec<Adapter> {
    let mut all = vec![];
    for n in ipconfig::get_adapters().unwrap_or_default() {
        if n.oper_status() != ipconfig::OperStatus::IfOperStatusUp {
            continue;
        }
        let wifi = n.if_type() == ipconfig::IfType::Ieee80211;
        let info = format!("{} {}", n.friendly_name(), n.description()).to_lowercase();
        let virtual_card = (!wifi && n.if_type() != ipconfig::IfType::EthernetCsmacd)
            || [
                "virtual",
                "vmware",
                "vpn",
                "wintun",
                "tun ",
                "tap-",
                "radmin",
                "tailscale",
                "twingate",
                "zerotier",
                "hyper-v",
                "wireguard",
                "mihomo",
                "clash",
            ]
            .iter()
            .any(|s| info.contains(s));
        let id = n.adapter_name().to_ascii_uppercase();
        if !id.starts_with('{')
            || !id.ends_with('}')
            || id.len() != 38
            || !id[1..37]
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b == b'-')
        {
            continue;
        }
        let router = n.gateways().iter().find_map(|a| match *a {
            IpAddr::V4(x) if !x.is_unspecified() => Some(x),
            _ => None,
        });
        for ip in n.ip_addresses() {
            let IpAddr::V4(ip) = *ip else { continue };
            if !ip.is_private() {
                continue;
            }
            let Some(prefix) = n
                .prefixes()
                .iter()
                .filter_map(|(a, p)| match *a {
                    IpAddr::V4(base)
                        if (8..=30).contains(p)
                            && (u32::from(ip) ^ u32::from(base)) >> (32 - p) == 0 =>
                    {
                        Some(*p)
                    }
                    _ => None,
                })
                .max()
            else {
                continue;
            };
            all.push(Adapter {
                name: n.friendly_name().into(),
                id: id.clone(),
                ip,
                prefix,
                router,
                wifi,
                virtual_card,
            });
        }
    }
    all.sort_by_key(|x| (x.virtual_card, x.router.is_none(), !x.wifi));
    all
}
pub fn auto() -> Profile {
    if let Ok(reg) = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        && reg.get_value::<u32, _>("ProxyEnable").ok() == Some(1)
        && let Ok(value) = reg.get_value::<String, _>("ProxyServer")
        && let Some(p) = system_endpoint(&value)
    {
        return p;
    }
    let mut p = Profile::local();
    p.name = "默认本机端口".into();
    p
}
pub fn data_dir() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_else(|| env::temp_dir().into_os_string()))
        .join("LinkShare")
}
pub fn seal(bytes: &[u8], protect: bool) -> io::Result<Vec<u8>> {
    if bytes.len() > 524288 {
        return Err(bad("保存的配置过大"));
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        use std::ptr::{null, null_mut};
        let ok = if protect {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return Err(bad("无法读写当前 Windows 用户的加密配置"));
        }
        let data = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(data)
    }
}
pub fn other_gateway() -> bool {
    unsafe {
        let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if h == INVALID_HANDLE_VALUE {
            return true;
        }
        let mut x = PROCESSENTRY32W::default();
        x.dwSize = std::mem::size_of_val(&x) as u32;
        let mut yes = Process32FirstW(h, &mut x);
        let mut live = false;
        while yes != 0 {
            let end = x
                .szExeFile
                .iter()
                .position(|&x| x == 0)
                .unwrap_or(x.szExeFile.len());
            if String::from_utf16_lossy(&x.szExeFile[..end]).eq_ignore_ascii_case("pcap2socks.exe")
            {
                live = true;
                break;
            }
            yes = Process32NextW(h, &mut x);
        }
        CloseHandle(h);
        live
    }
}
fn system() -> PathBuf {
    PathBuf::from(env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
        .join("System32")
}
fn packet_lib() -> Option<PathBuf> {
    let sys = system();
    for folder in [sys.join("Npcap"), sys] {
        if folder.join("Packet.dll").is_file() {
            return Some(folder);
        }
    }
    let root = PathBuf::from(env::var_os("ProgramFiles")?).join(r"Tencent\Androws\Application");
    for dir in fs::read_dir(root).ok()?.flatten() {
        let path = dir.path().join(r"leigod\winpacp\64");
        if let Ok(b) = fs::read(path.join("Packet.dll"))
            && format!("{:X}", Sha256::digest(&b))
                == "3DEC61995D23D603224C67C41A1F49FE39D9C7C174A92A387BC5507A3CEBA863"
        {
            return Some(path);
        }
    }
    None
}
pub fn has_driver() -> bool {
    packet_lib().is_some()
}
fn monitor_job(process: &Child) -> io::Result<OwnedHandle> {
    unsafe {
        let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        let handle = OwnedHandle::from_raw_handle(h);
        let mut opt = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        opt.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            h,
            JobObjectExtendedLimitInformation,
            (&opt as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&opt) as u32,
        ) == 0
            || AssignProcessToJobObject(h, process.as_raw_handle()) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(handle)
    }
}
pub struct Gateway {
    proc: Child,
    _job: OwnedHandle,
    _dir: tempfile::TempDir,
    pub clients: Arc<Mutex<BTreeSet<Ipv4Addr>>>,
}
impl Gateway {
    pub fn open(lan: &Adapter, plan: &Plan, port: u16) -> io::Result<Self> {
        let dir = tempfile::Builder::new().prefix("LinkShare-gw-").tempdir()?;
        let path = dir.path().join("pcap2socks.exe");
        let image = include_bytes!("../vendor/pcap2socks.exe");
        fs::write(&path, image)?;
        if fs::read(&path)?.as_slice() != image {
            return Err(bad("网关组件校验失败"));
        }
        let dll = packet_lib().ok_or_else(|| bad("缺少 Npcap，可先使用混合代理"))?;
        let paths = env::join_paths([system(), dll]).map_err(|_| bad("无法载入 Npcap"))?;
        let src = plan.source();
        let dest = format!("127.0.0.1:{port}");
        let mut cmd = Command::new(path);
        cmd.args([
            "-i",
            &format!(r"\Device\NPF_{}", lan.id),
            "-s",
            &src,
            "-p",
            &plan.router.to_string(),
            "-d",
            &dest,
            "--mtu",
            "1400",
        ])
        .env("PATH", paths)
        .current_dir(dir.path())
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
        let mut child = cmd
            .spawn()
            .map_err(|_| bad("无法启动网关组件，请检查 Npcap 和权限"))?;
        let job = match monitor_job(&child) {
            Ok(h) => h,
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(bad("无法托管网关进程，已取消启动"));
            }
        };
        let stdout = child.stdout.take().unwrap();
        let clients = Arc::new(Mutex::new(BTreeSet::new()));
        let peers = clients.clone();
        let allowed = plan.devices.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if line.contains("Proxy ") && line.contains(&dest) {
                    let _ = tx.send(());
                }
                if line.contains("joined the network")
                    && let Some((_, fields)) = line.split_once("Device ")
                    && let Some(ip) = fields
                        .split_whitespace()
                        .next()
                        .and_then(|h| h.parse::<Ipv4Addr>().ok())
                    && allowed.contains(&ip)
                {
                    peers.lock().unwrap().insert(ip);
                }
            }
        });
        let mut gw = Self {
            proc: child,
            _job: job,
            _dir: dir,
            clients,
        };
        if rx.recv_timeout(Duration::from_secs(6)).is_err() || !gw.alive() {
            return Err(bad("网关启动失败，请检查 Npcap 和网卡，或改用混合代理"));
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
pub fn store(path: &Path, plain: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let parent = path.parent().ok_or_else(|| bad("缺少配置文件夹"))?;
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(&seal(plain, true)?)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

pub fn read_config(input: &[u8]) -> io::Result<Vec<u8>> {
    seal(input, false)
}
