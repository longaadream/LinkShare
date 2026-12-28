use crate::{
    config::{Access, Plan, Profile, Target, bad},
    dial,
    platform::{self, Adapter, Gateway},
    relay::Relay,
    sites::Sites,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io,
    net::Ipv4Addr,
    path::PathBuf,
    sync::atomic::Ordering::Relaxed,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncWriteExt, BufReader},
    net::UdpSocket,
};

#[derive(Clone, Serialize, Deserialize)]
struct Settings {
    active: String,
    ip: String,
    mode: String,
    count: u8,
    port: u16,
    pins: String,
    theme: String,
    pad: bool,
    #[serde(default)]
    pinned: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            active: "auto".into(),
            ip: String::new(),
            mode: if platform::has_driver() {
                "gateway"
            } else {
                "mixed"
            }
            .into(),
            count: 1,
            port: 17890,
            pins: String::new(),
            theme: "light".into(),
            pad: false,
            pinned: false,
        }
    }
}
#[derive(Clone, Serialize, Deserialize, Default)]
struct Saved {
    settings: Settings,
    profiles: Vec<Profile>,
    #[serde(default)]
    sites: Sites,
}
struct Running {
    gateway: Option<Gateway>,
    relay: Relay,
    started: Instant,
    actual: Profile,
}
pub struct App {
    db: Saved,
    path: PathBuf,
    nets: Vec<Adapter>,
    current: Option<Running>,
    notice: String,
    driver: bool,
    auto: Profile,
    busy_gateway: bool,
    last_poll: Instant,
}
impl App {
    pub fn load(path: PathBuf) -> Self {
        let mut notice = String::new();
        let mut db = if path.exists() {
            std::fs::read(&path)
                .ok()
                .and_then(|b| platform::read_config(&b).ok())
                .and_then(|plain| serde_json::from_slice(&plain).ok())
                .unwrap_or_else(|| {
                    notice = "已保存的配置无法读取，当前使用默认设置。".into();
                    Saved::default()
                })
        } else {
            Saved::default()
        };
        db.sites.repair();
        let mut app = Self {
            db,
            path,
            nets: vec![],
            current: None,
            notice,
            driver: platform::has_driver(),
            auto: platform::auto(),
            busy_gateway: false,
            last_poll: Instant::now(),
        };
        app.refresh();
        app
    }
    fn refresh(&mut self) {
        self.nets = platform::adapters();
        self.auto = platform::auto();
        self.driver = platform::has_driver();
        self.busy_gateway = platform::other_gateway();
        if self.net().is_none() {
            self.db.settings.ip = self
                .nets
                .iter()
                .find(|n| !n.virtual_card)
                .map(|n| n.ip.to_string())
                .unwrap_or_default();
        }
    }
    fn net(&self) -> Option<&Adapter> {
        self.nets
            .iter()
            .find(|a| a.ip.to_string() == self.db.settings.ip)
    }
    fn plan(&self) -> Option<Plan> {
        let ranges: Vec<_> = self.nets.iter().map(|x| (x.ip, x.prefix)).collect();
        Plan::choose(&ranges, self.db.settings.count)
    }
    fn lookup(&self, id: &str) -> io::Result<Profile> {
        match id {
            "auto" => Ok(self.auto.clone()),
            "direct" => Ok(Profile::direct()),
            _ => self
                .db
                .profiles
                .iter()
                .find(|p| p.id == id)
                .cloned()
                .ok_or_else(|| bad("未找到出口")),
        }
    }
    fn snapshot(&self) -> Value {
        let mut profiles = vec![self.auto.summary(), Profile::direct().summary()];
        profiles.extend(self.db.profiles.iter().map(|p| p.summary()));
        json!({"platform":std::env::consts::OS,"settings":self.db.settings,"profiles":profiles,"networks":self.nets,"plan":self.plan(),
            "sites":self.db.sites.view(),"runtime":self.stats(),"hasDriver":self.driver,"occupied":self.busy_gateway,"notice":self.notice})
    }
    fn stats(&self) -> Value {
        let Some(run) = &self.current else {
            return json!({"on":false,"notice":self.notice,"occupied":self.busy_gateway});
        };
        let s = &run.relay.stats;
        let peers = if let Some(g) = &run.gateway {
            g.clients.lock().unwrap().clone()
        } else {
            run.relay.access.lock().unwrap().paired.clone()
        };
        json!({"on":true,"kind":run.actual.kind,"udpMode":run.actual.udp_mode(),"seconds":run.started.elapsed().as_secs(),
            "up":s.up.load(Relaxed),"down":s.down.load(Relaxed),"tcp":s.tcp.load(Relaxed),"udp":s.udp.load(Relaxed),
            "blocked":s.blocked.load(Relaxed),"errors":s.errors.load(Relaxed),"active":s.active.load(Relaxed),
            "peers":peers,"last":s.last.lock().unwrap().clone()})
    }
    fn poll(&mut self) {
        let lost = self
            .current
            .as_mut()
            .is_some_and(|r| !r.relay.alive() || r.gateway.as_mut().is_some_and(|g| !g.alive()));
        if lost {
            self.current = None;
            self.notice = "转发进程已退出。请检查网卡后重新启动。".into();
            self.refresh();
            return;
        }
        if self.last_poll.elapsed().as_secs() >= 4 {
            self.last_poll = Instant::now();
            if self.current.is_some() {
                if !platform::adapters().iter().any(|x| {
                    self.net()
                        .is_some_and(|n| n.id == x.id && n.ip == x.ip && n.prefix == x.prefix)
                }) {
                    self.current = None;
                    self.notice = "网卡地址已改变，共享已停止。请重新核对网络。".into();
                    self.refresh();
                }
            } else {
                self.busy_gateway = platform::other_gateway();
            }
        }
    }
    fn edit(&mut self, op: &str, body: Value) -> io::Result<()> {
        let mut db = self.db.clone();
        match op {
            "siteSave" | "siteSelect" | "siteRemove" => db.sites.edit(op, &body)?,
            "select" => {
                let id = body.as_str().unwrap_or("");
                self.lookup(id)?;
                db.settings.active = id.into();
            }
            "delete" => {
                let index = db
                    .profiles
                    .iter()
                    .position(|p| body == p.id)
                    .ok_or_else(|| bad("只能删除手动添加的出口"))?;
                if db.settings.active == db.profiles[index].id {
                    db.settings.active = "auto".into();
                }
                db.profiles.remove(index);
            }
            "profile" => {
                let mut p: Profile =
                    serde_json::from_value(body).map_err(|_| bad("请核对代理地址与端口"))?;
                p.name = p.name.trim().into();
                p.host = p.host.trim().into();
                if !matches!(p.kind.as_str(), "http" | "https" | "socks5") {
                    return Err(bad("请选择支持的代理类型"));
                }
                if p.id.is_empty() {
                    if db.profiles.len() >= 32 {
                        return Err(bad("最多保存 32 个自定义出口"));
                    }
                    p.id = format!(
                        "p{}",
                        SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_micros()
                    );
                    p.validate()?;
                    db.settings.active = p.id.clone();
                    db.profiles.push(p);
                } else {
                    let old = db
                        .profiles
                        .iter_mut()
                        .find(|x| x.id == p.id)
                        .ok_or_else(|| bad("请选择自定义出口"))?;
                    if p.password.is_empty()
                        && !p.user.is_empty()
                        && old.host == p.host
                        && old.port == p.port
                        && old.kind == p.kind
                        && old.user == p.user
                    {
                        p.password = old.password.clone();
                    }
                    p.validate()?;
                    db.settings.active = p.id.clone();
                    *old = p;
                }
            }
            "set" => {
                let s: Settings =
                    serde_json::from_value(body).map_err(|_| bad("请填写正确的端口和设备上限"))?;
                if !matches!(s.mode.as_str(), "mixed" | "gateway")
                    || !matches!(s.theme.as_str(), "dark" | "light")
                    || s.port < 1024
                    || s.pins.len() > 256
                {
                    return Err(bad("请选择共享方式，并填写 1024 至 65535 的共享端口"));
                }
                self.lookup(&s.active)?;
                if let Some(net) = self.nets.iter().find(|x| x.ip.to_string() == s.ip) {
                    Access::lan(
                        net.ip,
                        net.prefix,
                        net.router,
                        s.count,
                        if s.mode == "gateway" { "" } else { &s.pins },
                    )?;
                } else if !self.nets.is_empty() {
                    return Err(bad("请重新选择局域网网卡"));
                }
                db.settings = s;
            }
            "pin" => {
                db.settings.pinned = body.as_bool().ok_or_else(|| bad("侧栏设置无效"))?;
            }
            "pad" => {
                db.settings.pad = body == true;
            }
            "theme" => {
                db.settings.theme = if body == "dark" { "dark" } else { "light" }.into();
            }
            _ => return Err(bad("无效操作")),
        }
        #[cfg(windows)]
        let bytes = serde_json::to_vec(&db)?;
        #[cfg(unix)]
        let bytes = {
            // Keep authenticated profiles out of files unless the OS implementation
            // has protected storage. A temporary selection never becomes a silent direct exit.
            let mut disk = db.clone();
            disk.profiles
                .retain(|p| p.user.is_empty() && p.password.is_empty());
            if !matches!(disk.settings.active.as_str(), "auto" | "direct")
                && !disk.profiles.iter().any(|p| p.id == disk.settings.active)
            {
                disk.settings.active = "auto".into();
            }
            serde_json::to_vec(&disk)?
        };
        platform::store(&self.path, &bytes)
            .map_err(|_| bad("无法保存配置，请检查用户配置目录权限"))?;
        self.db = db;
        self.notice.clear();
        Ok(())
    }
    async fn start(&mut self) -> io::Result<()> {
        let prev = self.db.settings.ip.clone();
        let prior = self.plan().map(|x| x.router);
        self.refresh();
        let s = &self.db.settings;
        let gateway = s.mode == "gateway";
        if gateway && self.busy_gateway {
            return Err(bad("已有网关在运行，请先停止旧版共享，或改用混合代理"));
        }
        if s.ip != prev || gateway && self.plan().map(|x| x.router) != prior {
            return Err(bad("网络环境已改变，请核对新参数后再启动"));
        }
        let n = self
            .net()
            .cloned()
            .ok_or_else(|| bad("请先连接家庭网络，并选择网络接口"))?;
        let profile = self.lookup(&s.active)?;
        if !gateway
            && profile.port == s.port
            && profile.kind != "direct"
            && dial::timed(4, dial::resolve(&profile.host, profile.port, false))
                .await?
                .ip()
                == &n.ip
        {
            return Err(bad("代理出口不能指回共享端口"));
        }
        let p = dial::prepare(profile).await?;
        let (gw, relay) = if gateway {
            let plan = self
                .plan()
                .ok_or_else(|| bad("找不到独立地址段，建议切换混合代理"))?;
            let relay =
                Relay::open(Ipv4Addr::LOCALHOST, 0, p.clone(), Access::internal(), true).await?;
            let port = relay.port;
            let gw = tokio::task::spawn_blocking(move || Gateway::open(&n, &plan, port))
                .await
                .map_err(|_| bad("网关启动异常"))??;
            (Some(gw), relay)
        } else {
            let access = Access::lan(n.ip, n.prefix, n.router, s.count, &s.pins)?;
            let relay = Relay::open(n.ip, s.port, p.clone(), access, false)
                .await
                .map_err(|_| bad("无法绑定共享端口，请更换端口或网卡"))?;
            (None, relay)
        };
        self.current = Some(Running {
            gateway: gw,
            relay,
            started: Instant::now(),
            actual: p,
        });
        self.notice.clear();
        Ok(())
    }
    pub fn diagnostic(&self, body: &Value) -> io::Result<(Profile, url::Url)> {
        let site = self.db.sites.resolve(body)?;
        Ok((
            if let Some(r) = &self.current {
                r.actual.clone()
            } else {
                self.lookup(&self.db.settings.active)?
            },
            site,
        ))
    }
    pub async fn handle(&mut self, op: &str, data: Value) -> io::Result<Value> {
        match op {
            "boot" => {}
            "tick" => {
                self.poll();
                return Ok(self.stats());
            }
            "check" => {
                let (p, h) = self.diagnostic(&data)?;
                return check(p, &h).await;
            }
            "stop" => {
                self.current = None;
                self.notice.clear();
                self.refresh();
            }
            "theme" | "pad" | "pin" | "siteSave" | "siteRemove" | "siteSelect" => {
                self.edit(op, data)?
            }
            _ if self.current.is_some() => return Err(bad("请先停止共享，再修改连接设置")),
            "refresh" => {
                self.refresh();
                self.notice.clear();
            }
            "start" => self.start().await?,
            _ => self.edit(op, data)?,
        }
        Ok(self.snapshot())
    }
}
async fn web_test(profile: &Profile, host: &str, path: &str) -> io::Result<(u64, u16)> {
    let now = Instant::now();
    let dest = Target::new(host, 443)?;
    let outgoing = dial::dial(profile, &dest).await?;
    let mut tls = BufReader::new(dial::tls(host, outgoing).await?);
    tls.write_all(format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: LinkShare/2.2\r\nConnection: close\r\n\r\n").as_bytes()).await?;
    tls.flush().await?;
    let code = dial::status(&dial::header(&mut tls, vec![]).await?)?;
    Ok((now.elapsed().as_millis() as u64, code))
}
fn dns_question(host: &str) -> Vec<u8> {
    let mut question = Vec::with_capacity(host.len() + 6);
    for label in host.split('.') {
        question.push(label.len() as u8);
        question.extend(label.as_bytes());
    }
    question.extend([0, 0, 1, 0, 1]); // A record, IN class
    question
}
async fn dns_test(p: &Profile, server: Ipv4Addr, host: &str) -> io::Result<u64> {
    let now = Instant::now();
    let (_ctrl, relay) = dial::associate(p).await?;
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    udp.connect(relay).await?;
    let mut query = vec![0, 0, 0, 1];
    query.extend(server.octets());
    query.extend([0, 53]);
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos() as u16;
    query.extend(id.to_be_bytes());
    query.extend(b"\x01\x00\x00\x01\x00\x00\x00\x00\x00\x00");
    query.extend(dns_question(host));
    udp.send(&query).await?;
    let mut result = [0; 4096];
    let n = udp.recv(&mut result).await?;
    if n < query.len()
        || result[10..12] != id.to_be_bytes()
        || result[12] & 128 == 0
        || result[13] & 15 != 0
        || result[14..16] != [0, 1]
        || !result[22..query.len()].eq_ignore_ascii_case(&query[22..])
        || result[16..18] == [0, 0]
    {
        return Err(bad("DNS 响应异常"));
    }
    Ok(now.elapsed().as_millis() as u64)
}
pub async fn check(p: Profile, site: &url::Url) -> io::Result<Value> {
    let host = site.domain().ok_or_else(|| bad("需要公网域名"))?;
    let p = dial::prepare(p).await?;
    let test = Relay::open(Ipv4Addr::LOCALHOST, 0, p.clone(), Access::internal(), true).await?;
    let local = Profile {
        kind: "socks5".into(),
        port: test.port,
        ..Profile::local()
    };
    let (response, dns) = tokio::join!(
        dial::timed(11, web_test(&local, host, site.path())),
        async {
            let first = dial::timed(5, dns_test(&local, Ipv4Addr::new(1, 1, 1, 1), host)).await;
            if first.is_ok() {
                first
            } else {
                dial::timed(6, dns_test(&local, Ipv4Addr::new(8, 8, 8, 8), host)).await
            }
        }
    );
    let reason = test.stats.last.lock().unwrap().clone();
    let code = response.as_ref().ok().map(|x| x.1);
    let web = response
        .as_ref()
        .ok()
        .filter(|(_, code)| (200..400).contains(code))
        .map(|x| x.0);
    let problem = match response {
        Ok((_, code)) if !(200..400).contains(&code) => {
            format!("已连接到网站，但该站点返回 HTTP {code}。可切换站点复测。")
        }
        Err(_) if !reason.is_empty() => reason,
        Err(e) => e.to_string(),
        _ if dns.is_err() => {
            "未收到该域名的有效 DNS 应答，请检查域名和 UDP，或改用仅 DNS 模式".to_owned()
        }
        _ => String::new(),
    };
    Ok(
        json!({"site":host,"path":site.path(),"kind":p.kind,"udpMode":p.udp_mode(),"web":web,"status":code,"dns":dns.ok(),"problem":problem}),
    )
}

#[cfg(test)]
#[test]
fn dns_query_uses_the_actual_site_domain() {
    assert_eq!(
        dns_question("ec.nintendo.com"),
        b"\x02ec\x08nintendo\x03com\0\0\x01\0\x01"
    );
}
