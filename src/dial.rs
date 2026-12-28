use crate::config::{Profile, Target, bad, public_ip};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    io::{self, Error},
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::{TcpStream, lookup_host},
    time::timeout,
};

pub trait Duplex: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Duplex for T {}
pub type Pipe = Box<dyn Duplex>;
pub async fn timed<T>(
    n: u64,
    f: impl std::future::Future<Output = io::Result<T>>,
) -> io::Result<T> {
    timeout(Duration::from_secs(n), f)
        .await
        .map_err(|_| Error::new(io::ErrorKind::TimedOut, "连接超时"))?
}
pub async fn resolve(host: &str, port: u16, check: bool) -> io::Result<SocketAddrV4> {
    let mut addrs = lookup_host((host, port)).await?;
    addrs
        .find_map(|a| match a {
            SocketAddr::V4(v) if !check || public_ip(*v.ip()) => Some(v),
            _ => None,
        })
        .ok_or_else(|| bad("未解析到有效的 IPv4 地址"))
}
pub async fn tls(host: &str, stream: Pipe) -> io::Result<Pipe> {
    let cx = tokio_native_tls::TlsConnector::from(
        native_tls::TlsConnector::new().map_err(|_| bad("系统 TLS 初始化失败"))?,
    );
    Ok(Box::new(cx.connect(host, stream).await.map_err(|_| {
        bad("无法验证 TLS 连接，请检查证书、时间和代理协议")
    })?))
}
pub async fn endpoint(p: &Profile) -> io::Result<(Pipe, Ipv4Addr)> {
    let addr = resolve(&p.host, p.port, false).await?;
    let socket = TcpStream::connect(addr)
        .await
        .map_err(|_| bad("连不上代理，请检查运行状态、地址和端口"))?;
    socket.set_nodelay(true)?;
    let mut s: Pipe = Box::new(socket);
    if p.kind == "https" {
        s = tls(&p.host, s).await?;
    }
    Ok((s, *addr.ip()))
}
async fn handshake(p: &Profile, s: &mut Pipe) -> io::Result<()> {
    let method = if p.user.is_empty() { 0 } else { 2 };
    s.write_all(&[5, 1, method]).await?;
    let mut ans = [0; 2];
    s.read_exact(&mut ans).await?;
    if ans != [5, method] {
        return Err(bad("SOCKS5 协议或认证方式不匹配"));
    }
    if method == 2 {
        let mut req = vec![1, p.user.len() as u8];
        req.extend(p.user.as_bytes());
        req.push(p.password.len() as u8);
        req.extend(p.password.as_bytes());
        s.write_all(&req).await?;
        s.read_exact(&mut ans).await?;
        if ans != [1, 0] {
            return Err(bad("SOCKS5 用户名或密码有误"));
        }
    }
    Ok(())
}
pub async fn prepare(mut p: Profile) -> io::Result<Profile> {
    p.validate()?;
    if p.kind == "direct" {
        return Ok(p);
    }
    let (mut s, _) = timed(6, endpoint(&p)).await?;
    if p.kind == "auto" {
        let helo = timed(2, handshake(&p, &mut s)).await;
        if helo.is_ok() {
            p.kind = "socks5".into();
        } else {
            p.kind = "http".into();
            let (mut h, _) = timed(4, endpoint(&p)).await?;
            timed(5, async {
                h.write_all(b"OPTIONS * HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                    .await?;
                let mut version = [0; 5];
                h.read_exact(&mut version).await?;
                if &version != b"HTTP/" {
                    return Err(bad("无法识别代理，请手动指定协议"));
                }
                Ok(())
            })
            .await
            .map_err(|_| bad("无法识别端口，请添加指定协议的出口"))?;
        }
    } else if p.kind == "socks5" {
        timed(6, handshake(&p, &mut s)).await?;
    }
    Ok(p)
}
pub async fn read_addr<R: AsyncRead + Unpin>(s: &mut R) -> io::Result<(String, u16)> {
    let h = match s.read_u8().await? {
        1 => {
            let mut b = [0; 4];
            s.read_exact(&mut b).await?;
            Ipv4Addr::from(b).to_string()
        }
        3 => {
            let mut b = vec![0; s.read_u8().await? as usize];
            s.read_exact(&mut b).await?;
            String::from_utf8(b).map_err(|_| bad("地址编码无效"))?
        }
        4 => {
            let mut b = [0; 16];
            s.read_exact(&mut b).await?;
            std::net::Ipv6Addr::from(b).to_string()
        }
        _ => return Err(bad("地址类型无效")),
    };
    Ok((h, s.read_u16().await?))
}
pub fn encode(h: &str, port: u16, buf: &mut Vec<u8>) {
    if let Ok(a) = h.parse::<Ipv4Addr>() {
        buf.push(1);
        buf.extend(a.octets());
    } else {
        buf.push(3);
        buf.push(h.len() as u8);
        buf.extend(h.as_bytes());
    }
    buf.extend(port.to_be_bytes());
}
async fn request_socks(s: &mut Pipe, cmd: u8, h: &str, port: u16) -> io::Result<(String, u16)> {
    let mut req = vec![5, cmd, 0];
    encode(h, port, &mut req);
    s.write_all(&req).await?;
    let mut b = [0; 3];
    s.read_exact(&mut b).await?;
    if b != [5, 0, 0] {
        return Err(bad(if cmd == 3 {
            "上游拒绝 UDP，请检查节点或改用 DNS 兼容模式"
        } else {
            "SOCKS5 未能连接目标"
        }));
    }
    read_addr(s).await
}
pub async fn associate(p: &Profile) -> io::Result<(Pipe, SocketAddrV4)> {
    let (mut s, server) = endpoint(p).await?;
    handshake(p, &mut s).await?;
    let (h, port) = request_socks(&mut s, 3, "0.0.0.0", 0).await?;
    if port == 0 {
        return Err(bad("代理的 UDP 端口无效"));
    }
    let result = if h == "0.0.0.0" || h == "::" {
        SocketAddrV4::new(server, port)
    } else {
        let addr = resolve(&h, port, false).await?;
        if *addr.ip() != server && !public_ip(*addr.ip()) {
            SocketAddrV4::new(server, port)
        } else {
            addr
        }
    };
    Ok((s, result))
}
pub async fn header<R: AsyncRead + Unpin>(s: &mut R, mut data: Vec<u8>) -> io::Result<Vec<u8>> {
    while data.len() < 32768 {
        data.push(s.read_u8().await?);
        if data.ends_with(b"\r\n\r\n") {
            return Ok(data);
        }
    }
    Err(bad("请求头过长"))
}
pub fn status(h: &[u8]) -> io::Result<u16> {
    let mut fields = [httparse::EMPTY_HEADER; 100];
    let mut res = httparse::Response::new(&mut fields);
    if !res.parse(h).map_err(|_| bad("响应格式错误"))?.is_complete() {
        return Err(bad("响应不完整"));
    }
    res.code.ok_or_else(|| bad("缺少状态码"))
}
pub async fn dial(p: &Profile, t: &Target) -> io::Result<Pipe> {
    if p.kind == "direct" {
        let socket = TcpStream::connect(resolve(&t.host, t.port, true).await?).await?;
        socket.set_nodelay(true)?;
        return Ok(Box::new(socket));
    }
    let (mut s, _) = endpoint(p).await?;
    if p.kind == "socks5" {
        handshake(p, &mut s).await?;
        request_socks(&mut s, 1, &t.host, t.port).await?;
        return Ok(s);
    }
    if !matches!(p.kind.as_str(), "http" | "https") {
        return Err(bad("未知的上游协议"));
    }
    let auth = if p.user.is_empty() {
        String::new()
    } else {
        format!(
            "Proxy-Authorization: Basic {}\r\n",
            STANDARD.encode(format!("{}:{}", p.user, p.password))
        )
    };
    let name = t.authority();
    s.write_all(format!("CONNECT {name} HTTP/1.1\r\nHost: {name}\r\n{auth}\r\n").as_bytes())
        .await?;
    let mut buf = BufReader::new(s);
    let code = status(&header(&mut buf, vec![]).await?)?;
    match code {
        200..=299 => Ok(Box::new(buf)),
        407 => Err(bad("HTTP 代理认证失败，请检查用户名和密码")),
        _ => Err(bad(&format!(
            "HTTP 代理拒绝 CONNECT（{code}），请检查允许的端口"
        ))),
    }
}
pub async fn doh(p: &Profile, server: &str, q: &[u8]) -> io::Result<Vec<u8>> {
    if !(12..=4096).contains(&q.len()) || q[2] & 0x80 != 0 || q[4..6] != [0, 1] {
        return Err(bad("DNS 请求不完整"));
    }
    let host = if server == "8.8.8.8" {
        "dns.google"
    } else {
        "cloudflare-dns.com"
    };
    let conn = dial(p, &Target::new(host, 443)?).await?;
    let mut s = BufReader::new(tls(host, conn).await?);
    let mut payload = q.to_vec();
    payload[0] = 0;
    payload[1] = 0;
    s.write_all(format!("POST /dns-query HTTP/1.1\r\nHost: {host}\r\nAccept: application/dns-message\r\nContent-Type: application/dns-message\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",q.len()).as_bytes()).await?;
    s.write_all(&payload).await?;
    s.flush().await?;
    let h = header(&mut s, vec![]).await?;
    let text = String::from_utf8_lossy(&h).to_lowercase();
    if status(&h)? != 200 || !text.contains("application/dns-message") {
        return Err(bad("DNS 服务返回错误"));
    }
    let mut body = vec![];
    if text.contains("transfer-encoding: chunked") {
        loop {
            let mut line = Vec::new();
            while !line.ends_with(b"\r\n") && line.len() < 60 {
                line.push(s.read_u8().await?);
            }
            let n = usize::from_str_radix(
                String::from_utf8_lossy(&line)
                    .trim()
                    .split(';')
                    .next()
                    .unwrap_or(""),
                16,
            )
            .map_err(|_| bad("DNS 响应无效"))?;
            if n == 0 {
                break;
            }
            let start = body.len();
            if n > 65507 - start {
                return Err(bad("DNS 响应过长"));
            }
            body.resize(start + n, 0);
            s.read_exact(&mut body[start..]).await?;
            if s.read_u16().await? != 0xd0a {
                return Err(bad("DNS 响应无效"));
            }
        }
    } else if let Some(n) = text.lines().find_map(|line| {
        line.strip_prefix("content-length:")?
            .trim()
            .parse::<usize>()
            .ok()
    }) {
        if n > 65507 {
            return Err(bad("DNS 响应过长"));
        }
        body.resize(n, 0);
        s.read_exact(&mut body).await?;
    } else {
        s.take(65507).read_to_end(&mut body).await?;
    }
    if body.len() < 12 || body[2] & 128 == 0 {
        return Err(bad("DNS 响应无效"));
    }
    body[..2].copy_from_slice(&q[..2]);
    Ok(body)
}
