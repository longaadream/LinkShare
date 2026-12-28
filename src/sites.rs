//! A single site catalog for the picker, saved preferences and diagnostic requests.
use crate::config::{Target, bad};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io;
use url::Url;

const DEFAULT: &str = "https://www.apple.com/";
const LIMIT: usize = 32;
const PRESETS: &[(&str, &str, &str)] = &[
    (
        "Nintendo eShop · 港区",
        "https://ec.nintendo.com/HK/zh/titles/70010000009373",
        "game",
    ),
    (
        "Nintendo Store · 日本",
        "https://store-jp.nintendo.com/",
        "game",
    ),
    ("任天堂账号", "https://accounts.nintendo.com/", "game"),
    (
        "Steam 登录页",
        "https://steamcommunity.com/login/home/",
        "game",
    ),
    ("Steam 商店", "https://store.steampowered.com/", "game"),
    ("PlayStation", "https://www.playstation.com/", "game"),
    ("Xbox", "https://www.xbox.com/", "game"),
    ("Apple", DEFAULT, "general"),
    ("Microsoft", "https://www.microsoft.com/", "general"),
    ("Cloudflare", "https://www.cloudflare.com/", "general"),
    ("Example", "https://example.com/", "general"),
];

#[derive(Clone, Deserialize, Serialize)]
struct Entry {
    name: String,
    url: String,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Sites {
    active: String,
    custom: Vec<Entry>,
}

impl Default for Sites {
    fn default() -> Self {
        Self {
            active: DEFAULT.into(),
            custom: Vec::new(),
        }
    }
}

fn parse_https(input: &str) -> io::Result<Url> {
    let text = input.trim();
    if text.is_empty()
        || text.len() > 1024
        || text.contains('\\')
        || text.chars().any(char::is_control)
    {
        return Err(bad("请填写有效的网站域名或 HTTPS 网址，最长 1024 字节"));
    }
    let raw = match text.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => rest,
        Some(_) => return Err(bad("检测仅支持 HTTPS 网站")),
        None => text,
    };
    let authority = raw.split('/').next().unwrap_or("");
    if authority.is_empty()
        || authority.contains('@')
        || authority.ends_with(':')
        || raw.contains(['?', '#'])
    {
        return Err(bad("请仅填写域名和路径，去掉账号、密码、问号参数和 # 片段"));
    }
    let mut url =
        Url::parse(&format!("https://{raw}")).map_err(|_| bad("网址格式有误，请检查域名和路径"))?;
    if url.port().is_some() || !url.username().is_empty() || url.password().is_some() {
        return Err(bad("请使用 HTTPS 默认端口 443，移除账号和密码"));
    }
    let domain = url
        .domain()
        .ok_or_else(|| bad("请填写公网域名，不支持 IP 地址"))?;
    let target = Target::new(domain, 443)
        .map_err(|_| bad("请使用完整的公网域名，不能使用本机或局域网地址"))?;
    if target.host != domain {
        url.set_host(Some(&target.host))
            .map_err(|_| bad("域名格式有误"))?;
    }
    if url.as_str().len() > 1024 {
        return Err(bad("网址编码后过长，请缩短路径"));
    }
    Ok(url)
}

impl Entry {
    fn new(name: &str, input: &str) -> io::Result<Self> {
        let url = parse_https(input)?;
        let name = name.trim();
        if (name.chars().count() > 40 && Some(name) != url.domain())
            || name.chars().any(char::is_control)
        {
            return Err(bad("网站名称最多 40 个字"));
        }
        let display = if name.is_empty() {
            url.domain().unwrap()
        } else {
            name
        };
        Ok(Self {
            name: display.into(),
            url: url.into(),
        })
    }
}

impl Sites {
    fn contains(&self, url: &str) -> bool {
        PRESETS.iter().any(|(_, s, _)| *s == url) || self.custom.iter().any(|x| x.url == url)
    }
    pub fn repair(&mut self) {
        for item in std::mem::take(&mut self.custom).into_iter().take(LIMIT) {
            if let Ok(site) = Entry::new(&item.name, &item.url)
                && !self.contains(&site.url)
            {
                self.custom.push(site);
            }
        }
        if !self.contains(&self.active) {
            self.active = DEFAULT.into();
        }
    }
    pub fn view(&self) -> Value {
        let list = self
            .custom
            .iter()
            .map(|x| json!({"name":x.name,"url":x.url,"group":"custom"}))
            .chain(
                PRESETS
                    .iter()
                    .map(|(name, url, group)| json!({"name":name,"url":url,"group":group})),
            )
            .collect::<Vec<_>>();
        json!({"active":self.active,"list":list,"limit":LIMIT})
    }
    pub fn edit(&mut self, op: &str, data: &Value) -> io::Result<()> {
        match op {
            "siteSelect" => {
                let url = data.as_str().ok_or_else(|| bad("请先选择检测网站"))?;
                if !self.contains(url) {
                    return Err(bad("网站已移除，请重新选择"));
                }
                self.active = url.into();
            }
            "siteSave" => {
                let entry = Entry::new(
                    data["name"].as_str().unwrap_or(""),
                    data["url"].as_str().unwrap_or(""),
                )?;
                let prior = data["prior"].as_str().unwrap_or("");
                if entry.url != prior && self.contains(&entry.url) {
                    return Err(bad("该网址已在列表中，请直接选择"));
                }
                if prior.is_empty() {
                    if self.custom.len() >= LIMIT {
                        return Err(bad("最多保存 32 个自定义网站"));
                    }
                    self.active = entry.url.clone();
                    self.custom.push(entry);
                } else {
                    let existing = self
                        .custom
                        .iter_mut()
                        .find(|x| x.url == prior)
                        .ok_or_else(|| bad("只能编辑自己添加的网站"))?;
                    self.active = entry.url.clone();
                    *existing = entry;
                }
            }
            "siteRemove" => {
                let index = self
                    .custom
                    .iter()
                    .position(|x| data.as_str() == Some(x.url.as_str()))
                    .ok_or_else(|| bad("只能删除自己添加的网站"))?;
                if self.active == self.custom[index].url {
                    self.active = DEFAULT.into();
                }
                self.custom.remove(index);
            }
            _ => return Err(bad("网站操作无效")),
        }
        Ok(())
    }
    pub fn resolve(&self, body: &Value) -> io::Result<Url> {
        let requested = match body {
            Value::Null => self.active.as_str(),
            Value::String(s) => s,
            _ => return Err(bad("请从列表选择检测网站")),
        };
        if self.contains(requested) {
            return parse_https(requested);
        }
        // Older clients sent just the hostname of a preset.
        for &(_, url, _) in PRESETS {
            let preset = parse_https(url)?;
            if preset.domain() == Some(requested) {
                return Ok(preset);
            }
        }
        Err(bad("请从列表选择检测网站"))
    }
}
