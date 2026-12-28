use crate::{
    config::{Access, Profile, Target, bad},
    dial::{self, Pipe, timed},
};
use std::{
    collections::HashSet,
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed},
    },
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream, UdpSocket},
    task::{JoinHandle, JoinSet},
};
#[derive(Default)]
pub struct Stats {
    pub up: AtomicU64,
    pub down: AtomicU64,
    pub active: AtomicUsize,
    pub tcp: AtomicU64,
    pub udp: AtomicU64,
    pub blocked: AtomicU64,
    pub errors: AtomicU64,
    pub last: Mutex<String>,
}
impl Stats {
    fn error(&self, e: io::Error) {
        self.errors.fetch_add(1, Relaxed);
        *self.last.lock().unwrap() = if e.kind() == io::ErrorKind::InvalidInput {
            e.to_string()
        } else {
            "部分连接失败，请检测出口或核对目标端口".into()
        };
    }
}
pub struct Relay {
    pub port: u16,
    pub stats: Arc<Stats>,
    pub access: Arc<Mutex<Access>>,
    task: JoinHandle<()>,
}
impl Drop for Relay {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Relay {
    pub fn alive(&self) -> bool {
        !self.task.is_finished()
    }
    pub async fn open(
        bind: Ipv4Addr,
        port: u16,
        p: Profile,
        admit: Access,
        only_socks: bool,
    ) -> io::Result<Self> {
        let listen = TcpListener::bind((bind, port)).await?;
        let port = listen.local_addr()?.port();
        let access = Arc::new(Mutex::new(admit));
        let stats = Arc::new(Stats::default());
        let (meter, acl, exit) = (stats.clone(), access.clone(), Arc::new(p));
        let task = tokio::spawn(async move {
            let mut group = JoinSet::<()>::new();
            loop {
                tokio::select! {
                    Some(_)=group.join_next(),if !group.is_empty()=>{},
                    result=listen.accept()=>{
                        let Ok((stream,SocketAddr::V4(remote)))=result else{break};
                        let ip=*remote.ip();
                        if group.len()>=384|| !acl.lock().unwrap().allow(ip,false){continue;}
                        let (a,m,p)=(acl.clone(),meter.clone(),exit.clone());
                        group.spawn(async move{
                            let _=stream.set_nodelay(true);
                            let mut s=BufReader::new(stream);
                            let incoming=timed(12,incoming(&mut s,only_socks)).await;
                            let Ok(req)=incoming else{return};
                            if !a.lock().unwrap().allow(ip,true){return}
                            let _guard=Live::new(&m);
                            match req{
                                Request::Udp=>{if let Err(e)=udp(s,bind,ip,p,m.clone()).await{m.error(e);}},
                                Request::Tcp(t,origin,web)=>{
                                    let out=timed(18,dial::dial(&p,&t)).await;
                                    match out{
                                        Err(e)=>{
                                            m.error(e);
                                            let _=s.write_all(if web{b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\nContent-Length: 0\r\n\r\n" as &[u8]}else{&[5,5,0,1,0,0,0,0,0,0]}).await;
                                        }
                                        Ok(mut out)=>{
                                            if let Some(bytes)=origin{
                                                if out.write_all(&bytes).await.is_err(){return}
                                                m.up.fetch_add(bytes.len() as u64,Relaxed);
                                            }else if s.write_all(if web{b"HTTP/1.1 200 Connection Established\r\n\r\n" as &[u8]}else{&[5,0,0,1,0,0,0,0,0,0]}).await.is_err(){return}
                                            m.tcp.fetch_add(1,Relaxed);
                                            let (r,w)=tokio::io::split(s);
                                            let (u,v)=tokio::io::split(out);
                                            let _=tokio::try_join!(pump(r,v,&m.up),pump(u,w,&m.down));
                                        }
                                    }
                                }
                            }
                        });
                    }
                }
            }
        });
        Ok(Self {
            port,
            stats,
            access,
            task,
        })
    }
}
struct Live<'a>(&'a AtomicUsize);
impl<'a> Live<'a> {
    fn new(s: &'a Stats) -> Self {
        s.active.fetch_add(1, Relaxed);
        Self(&s.active)
    }
}
impl Drop for Live<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
    }
}
async fn pump(
    mut r: impl AsyncRead + Unpin,
    mut w: impl AsyncWrite + Unpin,
    n: &AtomicU64,
) -> io::Result<()> {
    let mut buf = vec![0; 32768];
    loop {
        let read = timed(600, r.read(&mut buf)).await?;
        if read == 0 {
            return w.shutdown().await;
        }
        timed(60, w.write_all(&buf[..read])).await?;
        n.fetch_add(read as u64, Relaxed);
    }
}
enum Request {
    Tcp(Target, Option<Vec<u8>>, bool),
    Udp,
}
fn parse_web(bytes: &[u8]) -> io::Result<Request> {
    let mut h = [httparse::EMPTY_HEADER; 128];
    let mut req = httparse::Request::new(&mut h);
    if !req.parse(bytes).map_err(|_| bad("请求无效"))?.is_complete() {
        return Err(bad("请求不完整"));
    }
    let method = req.method.unwrap_or("");
    let url = req.path.unwrap_or("");
    if method == "CONNECT" {
        return Ok(Request::Tcp(Target::parse(url, None)?, None, true));
    }
    if method.is_empty() || url.contains('\\') {
        return Err(bad("请求无效"));
    }
    let mut host = None;
    let mut extra = Vec::<u8>::new();
    for x in req.headers.iter() {
        match x.name.to_ascii_lowercase().as_str() {
            "host" => {
                if host.is_some() {
                    return Err(bad("多个 Host"));
                }
                host = Some(Target::parse(
                    std::str::from_utf8(x.value).map_err(|_| bad("地址无效"))?,
                    Some(80),
                )?);
            }
            "connection"
            | "keep-alive"
            | "proxy-connection"
            | "proxy-authorization"
            | "proxy-authenticate" => {}
            _ => {
                extra.extend(x.name.as_bytes());
                extra.extend(b": ");
                extra.extend(x.value);
                extra.extend(b"\r\n");
            }
        }
    }
    let host = host.ok_or_else(|| bad("缺少 Host"))?;
    let path = if let Some(rest) = url.strip_prefix("http://") {
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        if Target::parse(&rest[..end], Some(80))? != host {
            return Err(bad("目标和 Host 不一致"));
        }
        let part = &rest[end..];
        if part.starts_with('/') {
            part.to_owned()
        } else {
            format!("/{part}")
        }
    } else {
        url.into()
    };
    if !path.starts_with('/') || path.starts_with("//") {
        return Err(bad("无效路径"));
    }
    let name = if host.port == 80 {
        host.host.clone()
    } else {
        host.authority()
    };
    let mut headers = format!("{method} {path} HTTP/1.1\r\nHost: {name}\r\n").into_bytes();
    headers.extend(extra);
    headers.extend(b"Connection: close\r\n\r\n");
    Ok(Request::Tcp(host, Some(headers), true))
}
async fn incoming(s: &mut BufReader<TcpStream>, only_socks: bool) -> io::Result<Request> {
    let v = s.read_u8().await?;
    if v == 5 {
        let n = s.read_u8().await?;
        let mut methods = vec![0; n as usize];
        s.read_exact(&mut methods).await?;
        if !methods.contains(&0) {
            s.write_all(&[5, 255]).await?;
            return Err(bad("认证方式无效"));
        }
        s.write_all(&[5, 0]).await?;
        let mut h = [0; 3];
        s.read_exact(&mut h).await?;
        let (host, port) = dial::read_addr(s).await?;
        if h == [5, 3, 0] {
            return Ok(Request::Udp);
        }
        if h == [5, 1, 0]
            && let Ok(t) = Target::new(&host, port)
        {
            return Ok(Request::Tcp(t, None, false));
        }
        s.write_all(&[5, 2, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
        Err(bad("目标不允许"))
    } else if !only_socks && v.is_ascii_alphabetic() {
        let b = dial::header(s, vec![v]).await?;
        let r = parse_web(&b);
        if r.is_err() {
            s.write_all(
                b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
            )
            .await?;
        }
        r
    } else {
        Err(bad("不支持的协议"))
    }
}
fn packet(data: &[u8]) -> Option<(Target, usize)> {
    if data.len() < 7 || data[..3] != [0, 0, 0] {
        return None;
    }
    let (host, pos) = match data[3] {
        1 if data.len() >= 10 => (
            Ipv4Addr::new(data[4], data[5], data[6], data[7]).to_string(),
            8,
        ),
        3 if data.len() >= 7 + data[4] as usize => {
            let end = 5 + data[4] as usize;
            (std::str::from_utf8(&data[5..end]).ok()?.to_owned(), end)
        }
        _ => return None,
    };
    let t = Target::new(&host, u16::from_be_bytes([data[pos], data[pos + 1]])).ok()?;
    Some((t, pos + 2))
}
async fn monitor(s: &mut Option<Pipe>) {
    if let Some(control) = s {
        let _ = control.read_u8().await;
    } else {
        std::future::pending::<()>().await
    }
}
async fn udp(
    mut stream: BufReader<TcpStream>,
    bind: Ipv4Addr,
    client: Ipv4Addr,
    p: Arc<Profile>,
    m: Arc<Stats>,
) -> io::Result<()> {
    let local = UdpSocket::bind((bind, 0)).await?;
    let mode = p.udp_mode();
    let outbound = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    let mut control = None;
    if mode == "socks5" {
        let (s, relay) = match timed(9, dial::associate(&p)).await {
            Ok(x) => x,
            Err(e) => {
                stream.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
                return Err(e);
            }
        };
        outbound.connect(relay).await?;
        control = Some(s);
    }
    let mut reply = vec![5, 0, 0, 1];
    reply.extend(bind.octets());
    reply.extend(local.local_addr()?.port().to_be_bytes());
    stream.write_all(&reply).await?;
    let mut source: Option<SocketAddr> = None;
    let mut peers = HashSet::<SocketAddr>::new();
    let mut buf = vec![0; 65535];
    let mut back = vec![0; 65535];
    let mut dns = JoinSet::<io::Result<Vec<u8>>>::new();
    loop {
        tokio::select! {
            _=stream.read_u8()=>return Ok(()),
            _=monitor(&mut control)=>return Ok(()),
            incoming=local.recv_from(&mut buf)=>{
                let (n,peer)=incoming?;
                if peer.ip()!=IpAddr::V4(client)||source.is_some_and(|a|a!=peer){continue}
                let Some((target,k))=packet(&buf[..n]) else{m.blocked.fetch_add(1,Relaxed);continue};
                source=Some(peer);
                match mode{
                    "socks5"=>{outbound.send(&buf[..n]).await?;},
                    "dns"=>{
                        if target.port!=53 || !matches!(target.host.as_str(),"1.1.1.1"|"8.8.8.8") ||dns.len()>=24||n-k>4096{
                            m.blocked.fetch_add(1,Relaxed);continue
                        }
                        let bytes=buf[..n].to_vec();let up=p.clone();
                        dns.spawn(async move{
                            let mut ans=bytes[..k].to_vec();
                            let data=timed(11,dial::doh(&up,&target.host,&bytes[k..])).await?;
                            ans.extend(data);Ok(ans)
                        });
                    },
                    _=>{
                        let Ok(addr)=timed(4,dial::resolve(&target.host,target.port,true)).await else{continue};
                        if peers.len()>=1024{peers.clear();}
                        peers.insert(SocketAddr::V4(addr));
                        outbound.send_to(&buf[k..n],addr).await?;
                    }
                }
                m.udp.fetch_add(1,Relaxed);m.up.fetch_add((n-k) as u64,Relaxed);
            },
            response=outbound.recv_from(&mut back), if mode!="dns"=>{
                let (n,other)=match response{Ok(r)=>r,Err(e) if e.kind()==io::ErrorKind::ConnectionReset=>continue,Err(e)=>return Err(e)};
                let Some(peer)=source else{continue};
                if mode=="socks5"{
                    if let Some((_,k))=packet(&back[..n]){
                        if bind.is_loopback() && back[3]!=1{continue}
                        local.send_to(&back[..n],peer).await?;
                        m.down.fetch_add((n-k) as u64,Relaxed);
                    }
                }else if peers.contains(&other)&&n<=65497{
                    let mut data=vec![0,0,0];dial::encode(&other.ip().to_string(),other.port(),&mut data);
                    data.extend(&back[..n]);local.send_to(&data,peer).await?;m.down.fetch_add(n as u64,Relaxed);
                }
            },
            Some(result)=dns.join_next(),if !dns.is_empty()=>{
                match result{
                    Ok(Ok(data))=>{if let Some(peer)=source{local.send_to(&data,peer).await?;m.down.fetch_add((data.len()-10)as u64,Relaxed);}},
                    Ok(Err(e))=>m.error(e),Err(_)=>{}
                }
            }
        }
    }
}
