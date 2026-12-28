use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::{self, Error, ErrorKind},
    net::{IpAddr, Ipv4Addr},
};

pub fn bad(s: &str) -> Error {
    Error::new(ErrorKind::InvalidInput, s.to_owned())
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    pub udp: String,
}
impl Profile {
    pub fn local() -> Self {
        Self {
            id: "auto".into(),
            name: "自动识别".into(),
            kind: "auto".into(),
            host: "127.0.0.1".into(),
            port: 7890,
            udp: "follow".into(),
            ..Self::default()
        }
    }
    pub fn direct() -> Self {
        Self {
            id: "direct".into(),
            name: "电脑网络".into(),
            kind: "direct".into(),
            host: String::new(),
            port: 0,
            udp: "follow".into(),
            ..Self::default()
        }
    }
    pub fn summary(&self) -> Value {
        json!({"id":self.id,"name":self.name,"kind":self.kind,"host":self.host,"port":self.port,"user":self.user,"hasPassword":!self.password.is_empty(),"udp":self.udp})
    }
    pub fn validate(&self) -> io::Result<()> {
        if self.name.trim().is_empty()
            || self.name.chars().count() > 36
            || self.name.chars().any(char::is_control)
        {
            return Err(bad("请填写 1 到 36 个字的出口名称"));
        }
        if !matches!(self.udp.as_str(), "follow" | "dns" | "local") {
            return Err(bad("请选择 UDP 处理方式"));
        }
        if self.kind == "direct" && self.id == "direct" {
            return Ok(());
        }
        if !matches!(self.kind.as_str(), "auto" | "http" | "socks5" | "https") || self.port == 0 {
            return Err(bad("请检查代理类型和端口"));
        }
        let h = &self.host;
        if h.is_empty()
            || h.len() > 253
            || !h.is_ascii()
            || h.split('.').any(|p| {
                p.is_empty()
                    || p.len() > 63
                    || p.starts_with('-')
                    || p.ends_with('-')
                    || p.bytes().any(|b| !(b.is_ascii_alphanumeric() || b == b'-'))
            })
            || h == "0.0.0.0"
        {
            return Err(bad("地址栏只填 IPv4 或主机名，端口单独填写"));
        }
        if self.user.is_empty() != self.password.is_empty()
            || self.user.len() > 255
            || self.password.len() > 255
            || self.user.contains(':')
            || self
                .user
                .chars()
                .chain(self.password.chars())
                .any(char::is_control)
        {
            return Err(bad("请同时填写代理用户名和密码，或全部留空"));
        }
        if self.kind == "auto" && !self.user.is_empty() {
            return Err(bad("带认证的代理请明确选择协议"));
        }
        Ok(())
    }
    pub fn udp_mode(&self) -> &'static str {
        if self.udp == "local" || self.kind == "direct" {
            "local"
        } else if self.udp == "dns" || matches!(self.kind.as_str(), "http" | "https") {
            "dns"
        } else {
            "socks5"
        }
    }
}
pub fn system_endpoint(raw: &str) -> Option<Profile> {
    let mut choices = Vec::new();
    for x in raw.split(';') {
        let (tag, part) = x.trim().split_once('=').unwrap_or(("", x.trim()));
        let (scheme, hostport) = part.trim().split_once("://").unwrap_or(("", part.trim()));
        let Some((host, port)) = hostport.trim_end_matches('/').rsplit_once(':') else {
            continue;
        };
        let Ok(port) = port.parse::<u16>() else {
            continue;
        };
        let (prio, kind) = match (scheme, tag) {
            ("socks5" | "socks5h" | "socks", _) | ("", "socks" | "socks5") => (3, "socks5"),
            ("https", _) => (2, "https"),
            ("" | "http", "" | "http" | "https") => (
                1,
                if host == "127.0.0.1" || host == "localhost" {
                    "auto"
                } else {
                    "http"
                },
            ),
            _ => continue,
        };
        let p = Profile {
            kind: kind.into(),
            host: host.into(),
            port,
            ..Profile::local()
        };
        if p.validate().is_ok() {
            choices.push((prio, p));
        }
    }
    choices.into_iter().max_by_key(|(p, _)| *p).map(|(_, v)| v)
}

pub fn public_ip(a: Ipv4Addr) -> bool {
    let [x, y, z, _] = a.octets();
    !a.is_private()
        && !a.is_loopback()
        && !a.is_link_local()
        && x > 0
        && x < 224
        && !(x == 100 && (64..=127).contains(&y))
        && !(x == 192 && y == 0 && z == 0)
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    pub host: String,
    pub port: u16,
}
impl Target {
    pub fn parse(input: &str, default: Option<u16>) -> io::Result<Self> {
        let (h, p) = if let Some((h, port)) = input.rsplit_once(':') {
            if !port.bytes().all(|c| c.is_ascii_digit()) {
                return Err(bad("端口格式不正确"));
            }
            (h, port.parse::<u16>().ok())
        } else {
            (input, default)
        };
        Self::new(h, p.ok_or_else(|| bad("需要端口"))?)
    }
    pub fn new(h: &str, p: u16) -> io::Result<Self> {
        let host = h.strip_suffix('.').unwrap_or(h).to_ascii_lowercase();
        let ok = match host.parse::<IpAddr>() {
            Ok(IpAddr::V4(a)) => public_ip(a),
            Ok(_) => false,
            _ => {
                host.len() <= 253
                    && host.contains('.')
                    && host.split('.').all(|q| {
                        !q.is_empty()
                            && q.len() <= 63
                            && !q.starts_with('-')
                            && !q.ends_with('-')
                            && q.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                    })
                    && host
                        .rsplit('.')
                        .next()
                        .unwrap_or("")
                        .bytes()
                        .any(|b| b.is_ascii_alphabetic())
                    && ![
                        ".local",
                        ".lan",
                        ".localhost",
                        ".internal",
                        ".home.arpa",
                        ".localdomain",
                        ".home",
                        ".corp",
                    ]
                    .iter()
                    .any(|s| host.ends_with(s))
                    && matches!(url::Host::parse(&host), Ok(url::Host::Domain(_)))
            }
        };
        if !ok || p == 0 {
            return Err(bad("仅接受有效的公网目标和端口"));
        }
        Ok(Self { host, port: p })
    }
    pub fn authority(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}
fn mask(p: u32) -> u32 {
    u32::MAX.checked_shl(32 - p.min(32)).unwrap_or(0)
}
#[derive(Clone, Serialize)]
pub struct Plan {
    pub devices: Vec<Ipv4Addr>,
    pub router: Ipv4Addr,
}
impl Plan {
    pub fn choose(nets: &[(Ipv4Addr, u32)], n: u8) -> Option<Self> {
        if ![1, 2, 4, 8].contains(&n) {
            return None;
        }
        for b in [29, 27, 21, 30, 19, 26, 17] {
            let router = Ipv4Addr::new(172, b, 84, 1);
            if nets
                .iter()
                .any(|(a, p)| (u32::from(*a) ^ u32::from(router)) & mask(24.min(*p)) == 0)
            {
                continue;
            }
            let devices = (0..n)
                .map(|i| Ipv4Addr::new(172, b, 84, n.max(2) + i))
                .collect();
            return Some(Self { devices, router });
        }
        None
    }
    pub fn source(&self) -> String {
        if self.devices.len() == 1 {
            self.devices[0].to_string()
        } else {
            format!("{}/{}", self.devices[0], 32 - self.devices.len().ilog2())
        }
    }
}
pub struct Access {
    bind: Ipv4Addr,
    mask: u32,
    router: Option<Ipv4Addr>,
    max: usize,
    list: BTreeSet<Ipv4Addr>,
    internal: bool,
    pub paired: BTreeSet<Ipv4Addr>,
}
impl Access {
    pub fn internal() -> Self {
        Self {
            bind: Ipv4Addr::LOCALHOST,
            mask: u32::MAX,
            router: None,
            max: 1,
            list: BTreeSet::new(),
            internal: true,
            paired: BTreeSet::new(),
        }
    }
    pub fn lan(
        bind: Ipv4Addr,
        prefix: u32,
        router: Option<Ipv4Addr>,
        max: u8,
        s: &str,
    ) -> io::Result<Self> {
        if !bind.is_private() || !(8..=30).contains(&prefix) || ![1, 2, 4, 8].contains(&max) {
            return Err(bad("请检查网卡或设备数量"));
        }
        let mut a = Self {
            bind,
            mask: mask(prefix),
            router,
            max: max as usize,
            list: BTreeSet::new(),
            internal: false,
            paired: BTreeSet::new(),
        };
        for item in s.split([',', '，', ' ', ';']).filter(|i| !i.is_empty()) {
            let ip = item
                .parse()
                .map_err(|_| bad("请填写有效的设备 IPv4，多个地址用逗号隔开"))?;
            if !a.same_net(ip) {
                return Err(bad("设备 IP 必须在所选网卡的局域网内"));
            }
            a.list.insert(ip);
        }
        if a.list.len() > a.max {
            return Err(bad("指定的地址数超过设备上限"));
        }
        Ok(a)
    }
    fn same_net(&self, ip: Ipv4Addr) -> bool {
        if self.internal {
            return ip == self.bind;
        }
        let subnet = u32::from(ip) & self.mask;
        ip.is_private()
            && ip != self.bind
            && Some(ip) != self.router
            && subnet == u32::from(self.bind) & self.mask
            && u32::from(ip) != subnet
            && u32::from(ip) != subnet | !self.mask
    }
    pub fn allow(&mut self, ip: Ipv4Addr, take: bool) -> bool {
        if !self.same_net(ip) || !self.list.is_empty() && !self.list.contains(&ip) {
            return false;
        }
        if self.paired.contains(&ip) {
            return true;
        }
        if self.paired.len() >= self.max {
            return false;
        }
        if take {
            self.paired.insert(ip);
        }
        true
    }
}
