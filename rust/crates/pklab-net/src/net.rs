use std::io;
use std::net::IpAddr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use pklab_wire::text::b64encode;
use rustls::client::WantsClientCert;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ConfigBuilder, RootCertStore, WantsVerifier};

#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    pub netloc: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Proxy {
    pub host: String,
    pub port: u16,
    pub auth: Option<String>,
}

const GUARDED: bool = cfg!(feature = "horloge-essai");

fn own(address: IpAddr) -> bool {
    !address.is_unspecified()
        && !address.is_multicast()
        && std::net::UdpSocket::bind((address, 0)).is_ok()
}

pub(crate) fn guard_ip(address: IpAddr) -> bool {
    !GUARDED || address.is_loopback() || own(address)
}

pub(crate) fn guard(host: &str) -> io::Result<()> {
    let local = host == "localhost" || host.parse().is_ok_and(|ip: IpAddr| ip.is_loopback());
    if !GUARDED || local {
        Ok(())
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

fn split_scheme(value: &str) -> Option<(String, &str)> {
    let (scheme, rest) = value.split_once("://")?;
    let known = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    known.then(|| (scheme.to_ascii_lowercase(), rest))
}

fn host_port(netloc: &str) -> Option<(String, Option<&str>)> {
    let (host, port) = match netloc.strip_prefix('[') {
        Some(rest) => {
            let (host, rest) = rest.split_once(']')?;
            host.parse::<IpAddr>().ok()?;
            match rest.strip_prefix(':') {
                Some(port) => (host, Some(port)),
                None if rest.is_empty() => (host, None),
                None => return None,
            }
        }
        None => match netloc.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (netloc, None),
        },
    };
    let clean = !host.is_empty()
        && host
            .chars()
            .all(|c| !c.is_control() && !c.is_whitespace() && !"[]@\\/?#".contains(c));
    clean.then(|| (host.to_lowercase(), port.filter(|port| !port.is_empty())))
}

impl Target {
    pub fn parse(value: &str) -> Option<Self> {
        let (scheme, netloc) = split_scheme(value)?;
        let secure = match scheme.as_str() {
            "https" | "wss" => true,
            "http" | "ws" => false,
            _ => return None,
        };
        if netloc.contains(['/', '?', '#', '@']) {
            return None;
        }
        let (host, port) = host_port(netloc)?;
        let port = match port {
            Some(port) if port.bytes().all(|b| b.is_ascii_digit()) => port.parse().ok()?,
            Some(_) => return None,
            None if secure => 443,
            None => 80,
        };
        Some(Self {
            secure,
            host,
            port,
            netloc: netloc.to_string(),
        })
    }

    pub fn loopback(&self) -> bool {
        matches!(self.host.as_str(), "localhost" | "127.0.0.1" | "::1")
    }

    pub fn server_name(&self) -> io::Result<ServerName<'static>> {
        ServerName::try_from(self.host.clone())
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))
    }

    pub fn bracketed(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        }
    }
}

fn unquote(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let digit = |index: usize| {
            bytes
                .get(index)
                .and_then(|&byte| (byte as char).to_digit(16))
        };
        match (byte, digit(at + 1), digit(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high << 4 | low) as u8);
                at += 3;
            }
            _ => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl Proxy {
    pub fn parse(value: &str) -> io::Result<Self> {
        let broken = || io::Error::new(io::ErrorKind::InvalidInput, "proxy");
        let (scheme, rest) = split_scheme(value).unwrap_or(("http".into(), value));
        let netloc = rest.split('/').next().unwrap_or("");
        let (user, hostport) = match netloc.rsplit_once('@') {
            Some((user, hostport)) => (Some(user), hostport),
            None => (None, netloc),
        };
        let (host, port) = host_port(hostport).ok_or_else(broken)?;
        let port = match port {
            Some(port) => port.parse().map_err(|_| broken())?,
            None if scheme == "https" => 443,
            None => 80,
        };
        let auth = user
            .and_then(|user| user.split_once(':'))
            .filter(|(user, password)| !user.is_empty() && !password.is_empty())
            .map(|(user, password)| format!("{}:{}", unquote(user), unquote(password)))
            .map(|pair| format!("Basic {}", b64encode(pair.as_bytes())));
        Ok(Self { host, port, auth })
    }
}

type Pairs = Vec<(String, String)>;

fn environment(variables: impl Iterator<Item = (String, String)> + Clone) -> Pairs {
    let mut found = Pairs::new();
    let mut put = |name: &str, value: String| {
        found.retain(|(known, _)| known != name);
        if !value.is_empty() {
            found.push((name.to_string(), value));
        }
    };
    for (name, value) in variables.clone() {
        let name = name.to_lowercase();
        if let Some(scheme) = name.strip_suffix("_proxy").filter(|_| !value.is_empty()) {
            put(scheme, value);
        }
    }
    for (name, value) in variables {
        if let Some(scheme) = name.strip_suffix("_proxy") {
            put(&scheme.to_lowercase(), value);
        }
    }
    found
}

fn process_environment() -> Pairs {
    let variables: Pairs = std::env::vars_os()
        .filter_map(|(name, value)| {
            let name = name.into_string().ok()?;
            let name = if cfg!(windows) {
                name.to_uppercase()
            } else {
                name
            };
            Some((name, value.into_string().ok()?))
        })
        .collect();
    environment(variables.iter().cloned())
}

fn lookup<'a>(pairs: &'a Pairs, name: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(known, _)| known == name)
        .map(|(_, value)| value.as_str())
}

fn environment_bypass(host: &str, pairs: &Pairs) -> bool {
    let Some(list) = lookup(pairs, "no") else {
        return false;
    };
    if list == "*" {
        return true;
    }
    let host = host.to_lowercase();
    let only = host
        .rsplit_once(':')
        .filter(|(_, port)| port.bytes().all(|b| b.is_ascii_digit()))
        .map_or(host.as_str(), |(only, _)| only);
    list.split(',')
        .map(|name| name.trim().trim_start_matches('.').to_lowercase())
        .filter(|name| !name.is_empty())
        .any(|name| {
            let suffix = format!(".{name}");
            only == name || host == name || only.ends_with(&suffix) || host.ends_with(&suffix)
        })
}

#[cfg_attr(not(windows), allow(dead_code))]
fn system_pairs(server: &str) -> Pairs {
    let spread = if server.contains(['=', ';']) {
        server.to_string()
    } else {
        format!("http={server};https={server};ftp={server}")
    };
    let mut found = Pairs::new();
    for part in spread.split(';') {
        let Some((protocol, address)) = part.split_once('=') else {
            break;
        };
        let typed = address
            .split_once("://")
            .is_some_and(|(kind, _)| !kind.is_empty() && !kind.contains(['/', ':']));
        let address = match protocol {
            "http" | "https" | "ftp" if !typed => format!("http://{address}"),
            "socks" if !typed => format!("socks://{address}"),
            _ => address.to_string(),
        };
        found.retain(|(known, _)| known != protocol);
        found.push((protocol.to_string(), address));
    }
    if let Some(socks) = lookup(&found, "socks").filter(|value| !value.is_empty()) {
        let address = match socks.strip_prefix("socks://") {
            Some(rest) => format!("socks4://{rest}"),
            None => socks.to_string(),
        };
        for protocol in ["http", "https"] {
            if lookup(&found, protocol).is_none_or(str::is_empty) {
                found.retain(|(known, _)| known != protocol);
                found.push((protocol.to_string(), address.clone()));
            }
        }
    }
    found
}

fn wildcard(pattern: &[char], text: &[char]) -> bool {
    match (pattern.first(), text.first()) {
        (None, None) => true,
        (Some('*'), _) => {
            wildcard(&pattern[1..], text) || (!text.is_empty() && wildcard(pattern, &text[1..]))
        }
        (Some('?'), Some(_)) => wildcard(&pattern[1..], &text[1..]),
        (Some(wanted), Some(found)) if wanted == found => wildcard(&pattern[1..], &text[1..]),
        _ => false,
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn system_bypass(host: &str, list: &str) -> bool {
    let chars = |value: &str| value.to_lowercase().chars().collect::<Vec<_>>();
    list.split(';').map(str::trim).any(|test| match test {
        "<local>" => !host.contains('.'),
        _ if test.len() > 256 => false,
        _ if cidr_matches(host, test) => true,
        _ => wildcard(&chars(&test.replace("**", "*")), &chars(host)),
    })
}

fn cidr_matches(host: &str, pattern: &str) -> bool {
    let Some((network, prefix)) = pattern.split_once('/') else {
        return false;
    };
    let Ok(prefix) = prefix.parse::<u32>() else {
        return false;
    };
    match (host.parse::<IpAddr>(), network.parse::<IpAddr>()) {
        (Ok(IpAddr::V4(host)), Ok(IpAddr::V4(network))) if prefix <= 32 => {
            let shift = 32 - prefix;
            prefix == 0 || u32::from(host) >> shift == u32::from(network) >> shift
        }
        (Ok(IpAddr::V6(host)), Ok(IpAddr::V6(network))) if prefix <= 128 => {
            let shift = 128 - prefix;
            prefix == 0 || u128::from(host) >> shift == u128::from(network) >> shift
        }
        _ => false,
    }
}

#[cfg(windows)]
fn system_setting(name: &str) -> Option<winsafe::RegistryValue> {
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
    winsafe::HKEY::CURRENT_USER
        .RegGetValue(Some(KEY), Some(name), winsafe::co::RRF::RT_ANY)
        .ok()
}

#[cfg(windows)]
fn system_proxy(host: &str) -> Option<Pairs> {
    use winsafe::RegistryValue::{Dword, Sz};
    if !matches!(system_setting("ProxyEnable"), Some(Dword(enabled)) if enabled != 0) {
        return None;
    }
    let Some(Sz(server)) = system_setting("ProxyServer") else {
        return None;
    };
    match system_setting("ProxyOverride") {
        Some(Sz(list)) if system_bypass(host, &list) => None,
        _ => Some(system_pairs(&server)),
    }
}

#[cfg(not(windows))]
fn take_gvariant_string(value: &str) -> Option<(String, &str)> {
    let value = value.trim_start().strip_prefix('\'')?;
    let mut out = String::new();
    let mut escaped = false;
    for (at, ch) in value.char_indices() {
        if escaped {
            match ch {
                '\\' | '\'' => out.push(ch),
                _ => return None,
            }
            escaped = false;
        } else {
            match ch {
                '\\' => escaped = true,
                '\'' => return Some((out, &value[at + 1..])),
                _ => out.push(ch),
            }
        }
    }
    None
}

#[cfg(not(windows))]
fn gvariant_string(value: &str) -> Option<String> {
    let (value, rest) = take_gvariant_string(value)?;
    rest.trim().is_empty().then_some(value)
}

#[cfg(not(windows))]
fn gvariant_strings(value: &str) -> Option<Vec<String>> {
    let mut rest = value.trim().strip_prefix('[')?.strip_suffix(']')?.trim();
    let mut values = Vec::new();
    while !rest.is_empty() {
        let (value, tail) = take_gvariant_string(rest)?;
        values.push(value);
        rest = tail.trim_start();
        if rest.is_empty() {
            break;
        }
        rest = rest.strip_prefix(',')?.trim_start();
    }
    Some(values)
}

#[cfg(not(windows))]
fn gnome_value<'a>(settings: &'a str, schema: &str, key: &str) -> Option<&'a str> {
    settings.lines().find_map(|line| {
        let (found_schema, rest) = line.split_once(' ')?;
        let (found_key, value) = rest.split_once(' ')?;
        (found_schema == schema && found_key == key).then_some(value)
    })
}

#[cfg(not(windows))]
fn gnome_proxy_pairs(settings: &str, host: &str) -> Option<Pairs> {
    if gnome_value(settings, "org.gnome.system.proxy", "mode")
        .and_then(gvariant_string)
        .as_deref()
        != Some("manual")
    {
        return None;
    }
    let ignored = gnome_value(settings, "org.gnome.system.proxy", "ignore-hosts")
        .and_then(gvariant_strings)?;
    if ignored.iter().any(|pattern| system_bypass(host, pattern)) {
        return None;
    }
    let mut entries = Vec::new();
    for (protocol, schema) in [
        ("http", "org.gnome.system.proxy.http"),
        ("https", "org.gnome.system.proxy.https"),
        ("socks", "org.gnome.system.proxy.socks"),
    ] {
        let address = gnome_value(settings, schema, "host").and_then(gvariant_string)?;
        let port = gnome_value(settings, schema, "port")?
            .trim()
            .parse::<u16>()
            .ok()?;
        if address.is_empty() || port == 0 {
            continue;
        }
        let address = if address.contains(':') {
            format!("[{address}]")
        } else {
            address
        };
        let scheme = if protocol == "socks" { "socks" } else { "http" };
        entries.push(format!("{protocol}={scheme}://{address}:{port}"));
    }
    if !entries.iter().any(|entry| entry.starts_with("https=")) {
        if let Some(http) = entries.iter().find(|entry| entry.starts_with("http=")) {
            entries.push(http.replacen("http=", "https=", 1));
        }
    }
    (!entries.is_empty()).then(|| system_pairs(&entries.join(";")))
}

#[cfg(test)]
#[test]
fn mac_proxy_requires_an_enabled_endpoint_and_respects_exceptions() {
    let settings = "<dictionary> {\n HTTPEnable : 1\n HTTPProxy : box\n HTTPPort : 8080\n HTTPSEnable : 0\n ExceptionsList : <array> {\n  0 : *.local\n }\n}";
    assert!(mac_proxy_pairs(settings, "mac.local").is_none());
    let pairs = mac_proxy_pairs(settings, "example.org").unwrap();
    assert_eq!(lookup(&pairs, "http"), Some("http://box:8080"));
    assert!(mac_proxy_pairs("", "example.org").is_none());
}

#[cfg(any(test, target_os = "macos"))]
fn mac_proxy_pairs(settings: &str, host: &str) -> Option<Pairs> {
    let fields = settings
        .lines()
        .filter_map(|line| line.trim().split_once(" : "));
    let value = |name: &str| {
        fields
            .clone()
            .find_map(|(key, value)| (key == name).then_some(value))
    };
    if value("ExcludeSimpleHostnames") == Some("1") && !host.contains('.')
        || fields
            .clone()
            .any(|(key, pattern)| key.parse::<usize>().is_ok() && system_bypass(host, pattern))
    {
        return None;
    }
    let mut entries = Vec::new();
    for kind in ["HTTP", "HTTPS", "SOCKS"] {
        if value(&format!("{kind}Enable")) != Some("1") {
            continue;
        }
        let address = value(&format!("{kind}Proxy"))?;
        let port = value(&format!("{kind}Port"))?.parse::<u16>().ok()?;
        if address.is_empty() || address.contains([';', '=']) || port == 0 {
            return None;
        }
        let address = if address.contains(':') && !address.starts_with('[') {
            format!("[{address}]")
        } else {
            address.to_owned()
        };
        entries.push(format!("{}={address}:{port}", kind.to_ascii_lowercase()));
    }
    (!entries.is_empty()).then(|| system_pairs(&entries.join(";")))
}

#[cfg(target_os = "macos")]
fn system_proxy(host: &str) -> Option<Pairs> {
    let output = std::process::Command::new("/usr/sbin/scutil")
        .arg("--proxy")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    mac_proxy_pairs(&String::from_utf8_lossy(&output.stdout), host)
}

#[cfg(target_os = "linux")]
fn system_proxy(host: &str) -> Option<Pairs> {
    let mut settings = String::new();
    for (schema, key) in [
        ("org.gnome.system.proxy", "mode"),
        ("org.gnome.system.proxy", "ignore-hosts"),
        ("org.gnome.system.proxy.http", "host"),
        ("org.gnome.system.proxy.http", "port"),
        ("org.gnome.system.proxy.https", "host"),
        ("org.gnome.system.proxy.https", "port"),
        ("org.gnome.system.proxy.socks", "host"),
        ("org.gnome.system.proxy.socks", "port"),
    ] {
        let output = std::process::Command::new("gsettings")
            .args(["get", schema, key])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        settings.push_str(schema);
        settings.push(' ');
        settings.push_str(key);
        settings.push(' ');
        settings.push_str(std::str::from_utf8(&output.stdout).ok()?.trim());
        settings.push('\n');
    }
    gnome_proxy_pairs(&settings, host)
}

fn choose(pairs: &Pairs, schemes: &[&str]) -> io::Result<Option<Proxy>> {
    schemes
        .iter()
        .find_map(|scheme| lookup(pairs, scheme))
        .map(Proxy::parse)
        .transpose()
}

pub fn proxy_for(target: &Target, schemes: &[&str]) -> io::Result<Option<Proxy>> {
    if !target.host.ends_with(".invalid") {
        guard(&target.host)?;
    }
    let pairs = process_environment();
    if pairs.iter().all(|(name, _)| name == "no") {
        if environment_bypass(&target.netloc, &pairs) {
            return Ok(None);
        }
        return match system_proxy(&target.host) {
            Some(pairs) => choose(&pairs, schemes),
            None => Ok(None),
        };
    }
    if environment_bypass(&target.netloc, &pairs) {
        return Ok(None);
    }
    choose(&pairs, schemes)
}

pub fn connect_request(target: &Target, proxy: &Proxy) -> String {
    let authority = format!("{}:{}", target.bracketed(), target.port);
    let auth = proxy.auth.as_ref().map_or(String::new(), |auth| {
        format!("Proxy-Authorization: {auth}\r\n")
    });
    format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n{auth}\r\n")
}

pub fn tunnel_open(head: &[u8]) -> io::Result<()> {
    let line = head.split(|&byte| byte == b'\n').next().unwrap_or(&[]);
    let status = line.split(|&byte| byte == b' ').nth(1);
    if head.starts_with(b"HTTP/1.") && status.is_some_and(|status| status.starts_with(b"2")) {
        Ok(())
    } else {
        Err(io::Error::other("proxy refused the tunnel"))
    }
}

pub fn head_end(buffer: &[u8]) -> Option<usize> {
    let mut line = 0;
    for (at, _) in buffer.iter().enumerate().filter(|(_, &byte)| byte == b'\n') {
        if matches!(&buffer[line..at], b"" | b"\r") && line > 0 {
            return Some(at + 1);
        }
        line = at + 1;
    }
    None
}

fn builder() -> io::Result<ConfigBuilder<ClientConfig, WantsVerifier>> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(io::Error::other)
}

fn finish(config: ConfigBuilder<ClientConfig, WantsClientCert>) -> Arc<ClientConfig> {
    let mut config = config.with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Arc::new(config)
}

pub fn tls_with(roots: RootCertStore) -> io::Result<Arc<ClientConfig>> {
    Ok(finish(builder()?.with_root_certificates(roots)))
}

#[cfg(windows)]
fn system_tls() -> io::Result<Arc<ClientConfig>> {
    use rustls_platform_verifier::BuilderVerifierExt;
    let config = builder()?.with_platform_verifier();
    Ok(finish(config.map_err(io::Error::other)?))
}

#[cfg(not(windows))]
fn system_tls() -> io::Result<Arc<ClientConfig>> {
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
    if roots.is_empty() {
        return Err(io::Error::other("no trusted certificate"));
    }
    tls_with(roots)
}

pub fn tls() -> io::Result<Arc<ClientConfig>> {
    static SHARED: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    if let Some(config) = SHARED.get() {
        return Ok(config.clone());
    }
    let config = system_tls()?;
    Ok(SHARED.get_or_init(|| config).clone())
}

pub const STEP: Duration = Duration::from_secs(4);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_never_leave_the_machine() {
        for host in ["localhost", "127.0.0.1", "::1"] {
            assert!(guard(host).is_ok(), "{host}");
        }
        for host in [
            "",
            "192.0.2.1",
            "192.168.1.2",
            "relais.invalid",
            "exemple.org",
        ] {
            assert!(guard(host).is_err(), "{host}");
        }
        let step = Duration::from_secs(4);
        let refused = crate::http::dial("192.0.2.1", 443, step).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
        let target = Target::parse("https://192.0.2.1").unwrap();
        assert!(proxy_for(&target, &["https"]).is_err());
        assert!(!guard_ip([192, 0, 2, 1].into()) && guard_ip([127, 0, 0, 1].into()));
    }

    fn pairs(values: &[(&str, &str)]) -> Pairs {
        values
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn targets_are_strict() {
        let target = Target::parse("HTTPS://Example.org:8443").unwrap();
        assert_eq!(
            (target.host.as_str(), target.port, target.secure),
            ("example.org", 8443, true)
        );
        assert_eq!(Target::parse("http://[::1]:80").unwrap().host, "::1");
        for bad in [
            "",
            "example.org",
            "ftp://a",
            "https://",
            "https://a/b",
            "https://a?b",
            "https://u@a",
            "https://a#b",
            "https://[::1",
            "https://[::1]x",
            "https://:443",
            "https://a:99999",
            "https://a b",
        ] {
            assert_eq!(Target::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn proxies_follow_the_python_rules() {
        let found = environment(
            pairs(&[
                ("HTTPS_PROXY", "http://upper:1"),
                ("https_proxy", "http://u:p%40@lower:2"),
                ("NO_PROXY", ".local, 127.0.0.1"),
            ])
            .iter()
            .cloned(),
        );
        assert_eq!(lookup(&found, "https"), Some("http://u:p%40@lower:2"));
        let proxy = choose(&found, &["https"]).unwrap().unwrap();
        assert_eq!((proxy.host.as_str(), proxy.port), ("lower", 2));
        assert_eq!(proxy.auth.as_deref(), Some("Basic dTpwQA=="));
        assert!(environment_bypass("127.0.0.1:8000", &found));
        assert!(environment_bypass("a.LOCAL", &found));
        assert!(!environment_bypass("notlocal", &found));
        let system = system_pairs("proxy:3128");
        assert_eq!(lookup(&system, "https"), Some("http://proxy:3128"));
        let system = system_pairs("socks=box:1080;http=web:80");
        assert_eq!(lookup(&system, "https"), Some("socks4://box:1080"));
        assert_eq!(lookup(&system, "http"), Some("http://web:80"));
        assert!(system_bypass("pc", "*.lan;<local>"));
        assert!(system_bypass("a.LAN", "*.lan;<local>"));
        assert!(!system_bypass("social.pklab.fr", "*.lan;<local>;10.*"));
        assert!(cidr_matches("2001:db8::5", "2001:db8::/32"));
        assert!(!cidr_matches("2001:db9::5", "2001:db8::/32"));
    }

    #[cfg(not(windows))]
    #[test]
    fn manual_gnome_proxy_uses_protocol_fallbacks_and_ignored_hosts() {
        let settings = concat!(
            "org.gnome.system.proxy mode 'manual'\n",
            "org.gnome.system.proxy ignore-hosts ['localhost', '127.0.0.0/8']\n",
            "org.gnome.system.proxy.http host 'proxy.local'\n",
            "org.gnome.system.proxy.http port 8080\n",
            "org.gnome.system.proxy.https host ''\n",
            "org.gnome.system.proxy.https port 0\n",
            "org.gnome.system.proxy.socks host ''\n",
            "org.gnome.system.proxy.socks port 0\n",
        );
        let pairs = gnome_proxy_pairs(settings, "api.example").unwrap();
        let proxy = choose(&pairs, &["https"]).unwrap().unwrap();
        assert_eq!((proxy.host.as_str(), proxy.port), ("proxy.local", 8080));
        assert!(gnome_proxy_pairs(settings, "localhost").is_none());
        assert!(gnome_proxy_pairs(settings, "127.10.2.3").is_none());
        assert!(
            gnome_proxy_pairs(&settings.replace("'manual'", "'auto'"), "api.example").is_none()
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn gnome_socks_proxy_is_used_when_no_protocol_proxy_is_set() {
        let settings = concat!(
            "org.gnome.system.proxy mode 'manual'\n",
            "org.gnome.system.proxy ignore-hosts []\n",
            "org.gnome.system.proxy.http host ''\n",
            "org.gnome.system.proxy.http port 0\n",
            "org.gnome.system.proxy.https host ''\n",
            "org.gnome.system.proxy.https port 0\n",
            "org.gnome.system.proxy.socks host 'socks.local'\n",
            "org.gnome.system.proxy.socks port 1080\n",
        );
        let pairs = gnome_proxy_pairs(settings, "api.example").unwrap();
        let proxy = choose(&pairs, &["https"]).unwrap().unwrap();
        assert_eq!((proxy.host.as_str(), proxy.port), ("socks.local", 1080));
    }

    #[test]
    fn a_head_ends_at_its_empty_line() {
        assert_eq!(head_end(b"HTTP/1.1 200 OK\r\nA: b\r\n\r\nrest"), Some(25));
        assert_eq!(head_end(b"HTTP/1.1 200 OK\n\nrest"), Some(17));
        assert_eq!(head_end(b"HTTP/1.1 200 OK\r\nA: b\r\n"), None);
    }
}
