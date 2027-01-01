use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs, UdpSocket};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aws_lc_rs::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use aws_lc_rs::hkdf::{Salt, HKDF_SHA256};
use pklab_wire::clock::monotonic;
use pklab_wire::error::{Error, Result};
use pklab_wire::text::{hex, is_lower_hex, random, strip, unhex};
use pklab_wire::value::{Dict, Value};

use crate::net::{guard, guard_ip};
use crate::pose::Pose;
use crate::stream::{CoopStream, Packet, Status, PACKET_BYTES};

pub const STUN_SERVER: &str = "stun.cloudflare.com:3478";
const GAIT_FLAG: u64 = 1 << 63;
const CAP_FLAG: u64 = 1 << 62;
const WATCH_FLAG: u64 = 1 << 61;
const WATCH_HOLD: f64 = 3.0;
const BATTLE_CAP: u8 = 6;
const POSITION_LIMIT: i32 = 0x2000 << 16;
const STUN_COOKIE: u32 = 0x2112_A442;

pub type Relay = Arc<dyn Fn(Dict) -> Result<Dict> + Send + Sync>;

pub fn address(value: &str) -> Option<Ipv4Addr> {
    let address: Ipv4Addr = strip(value).parse().ok()?;
    let [first, ..] = address.octets();
    let usable = !address.is_unspecified()
        && !address.is_multicast()
        && !address.is_link_local()
        && first < 240;
    usable.then_some(address)
}

fn is_private(address: Ipv4Addr) -> bool {
    match address.octets() {
        [192, 0, 0, 9 | 10] => false,
        [0 | 10 | 127 | 240..=255, ..]
        | [169, 254, ..]
        | [172, 16..=31, ..]
        | [192, 0, 0 | 2, _]
        | [192, 168, ..]
        | [198, 18 | 19, ..]
        | [198, 51, 100, _]
        | [203, 0, 113, _] => true,
        _ => false,
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn mac_hostname_has_no_line_breaks() {
    let name = host_name();
    assert!(!name.is_empty());
    assert_eq!(name.trim(), name);
}

fn host_name() -> String {
    if cfg!(target_os = "macos") {
        return std::process::Command::new("/bin/hostname")
            .output()
            .ok()
            .filter(|result| result.status.success())
            .map(|result| String::from_utf8_lossy(&result.stdout).trim().to_owned())
            .unwrap_or_default();
    }
    if cfg!(windows) {
        return String::new();
    }
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|name| name.trim().to_string())
        .unwrap_or_default()
}

fn local(address: SocketAddr) -> Option<Ipv4Addr> {
    match address.ip() {
        IpAddr::V4(address)
            if is_private(address)
                && !address.is_loopback()
                && !address.is_link_local()
                && !address.is_unspecified() =>
        {
            Some(address)
        }
        _ => None,
    }
}

fn routed() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    local(socket.local_addr().ok()?)
}

fn address_of(name: &str) -> Ipv4Addr {
    let named = (name, 0u16).to_socket_addrs().into_iter().flatten();
    let found = { named }.find_map(local).or_else(routed);
    found.unwrap_or(Ipv4Addr::LOCALHOST)
}

pub fn direct_address() -> Ipv4Addr {
    address_of(&host_name())
}

fn values_of(pose: Option<&Pose>) -> ([i32; 4], u8) {
    pose.map_or(([0; 4], 0), |pose| {
        ([pose.zone, pose.x, pose.height, pose.z], pose.facing)
    })
}

fn pose_of(values: ([i32; 4], u8)) -> std::result::Result<Option<Pose>, ()> {
    if values == ([0; 4], 0) {
        return Ok(None);
    }
    let ([zone, x, height, z], facing) = values;
    let sound = (2..=614).contains(&zone)
        && (0..POSITION_LIMIT).contains(&x)
        && (0..POSITION_LIMIT).contains(&z)
        && (-POSITION_LIMIT..POSITION_LIMIT).contains(&height)
        && facing <= 3;
    if !sound {
        return Err(());
    }
    Ok(Some(Pose {
        zone,
        x,
        height,
        z,
        facing,
        ..Pose::default()
    }))
}

fn packet_number(sequence: u64, pose: Option<&Pose>, battle: bool, watching: bool) -> u64 {
    let gait = pose.and_then(|pose| pose.gait).unwrap_or(3);
    let cap = if battle || pose.is_some_and(|pose| pose.battle) {
        BATTLE_CAP
    } else {
        pose.and_then(|pose| pose.cap).unwrap_or(7)
    };
    let watch = if watching { WATCH_FLAG } else { 0 };
    let sequence = (sequence << 5) & (WATCH_FLAG - 1);
    GAIT_FLAG | CAP_FLAG | watch | sequence | u64::from(cap & 7) << 2 | u64::from(gait & 3)
}

struct Heard {
    number: u64,
    pose: Option<Pose>,
    battle: bool,
    watching: bool,
}

fn heard(number: u64, values: ([i32; 4], u8)) -> std::result::Result<Heard, ()> {
    let watching = number & WATCH_FLAG != 0;
    let mut number = number & !WATCH_FLAG;
    let cap = (number >> 2 & 7) as u8;
    let flags = GAIT_FLAG | CAP_FLAG;
    let battle = number & flags == flags && cap == BATTLE_CAP;
    let mut pose = pose_of(values)?;
    if number & GAIT_FLAG != 0 {
        let gait = (number & 3) as u8;
        number ^= GAIT_FLAG;
        let capped = number & CAP_FLAG != 0;
        number = if capped {
            (number ^ CAP_FLAG) >> 5
        } else {
            number >> 2
        };
        if let Some(pose) = &mut pose {
            pose.battle = battle;
            pose.cap = (capped && cap < BATTLE_CAP).then_some(cap);
            pose.gait = (gait != 3).then_some(gait);
        }
    }
    Ok(Heard {
        number,
        pose,
        battle,
        watching,
    })
}

fn mapped_address(packet: &[u8], transaction: &[u8; 12]) -> Option<SocketAddrV4> {
    let (head, mut rest) = packet.split_at_checked(20)?;
    let pair = |bytes: &[u8], at: usize| {
        let [high, low] = bytes.get(at..at + 2)? else {
            return None;
        };
        Some(u16::from_be_bytes([*high, *low]))
    };
    if pair(head, 0)? != 0x0101
        || usize::from(pair(head, 2)?) != rest.len()
        || head[4..8] != STUN_COOKIE.to_be_bytes()
        || head[8..] != *transaction
    {
        return None;
    }
    while rest.len() >= 4 {
        let (kind, size) = (pair(rest, 0)?, usize::from(pair(rest, 2)?));
        let value = rest.get(4..4 + size)?;
        if kind == 0x0020 {
            if let [_, 1, p0, p1, a, b, c, d] = *value {
                let port = u16::from_be_bytes([p0, p1]) ^ (STUN_COOKIE >> 16) as u16;
                let address = u32::from_be_bytes([a, b, c, d]) ^ STUN_COOKIE;
                return Some(SocketAddrV4::new(address.into(), port));
            }
        }
        rest = rest.get(4 + size.next_multiple_of(4)..).unwrap_or(&[]);
    }
    None
}

fn candidate(address_text: &str, port: i64) -> Option<SocketAddrV4> {
    let port = u16::try_from(port).ok().filter(|port| *port >= 1024)?;
    Some(SocketAddrV4::new(address(address_text)?, port))
}

fn candidate_value(value: &Value) -> Option<SocketAddrV4> {
    match value.as_list()? {
        [address, port] => candidate(address.as_str()?, port.as_int()?),
        _ => None,
    }
}

struct Crypt {
    key: LessSafeKey,
    outgoing: Vec<u8>,
    incoming: Vec<u8>,
}

impl Crypt {
    fn new(session: &str, host: bool) -> Result<Self> {
        if !is_lower_hex(session, 32) {
            return Err(Error::Crash("Invalid co-op session"));
        }
        let broken = |_| Error::Crash("cipher");
        let session = unhex(session);
        let secret = Salt::new(HKDF_SHA256, &[]).extract(&session);
        let info: [&[u8]; 1] = [b"PKLab BW2 direct short invitation v2"];
        let key = secret.expand(&info, &AES_256_GCM).map_err(broken)?;
        let scope = |side: &[u8]| [b"PKLab BW2 automatic v1", session.as_slice(), side].concat();
        let (outgoing, incoming) = if host { (b"H", b"G") } else { (b"G", b"H") };
        Ok(Self {
            key: LessSafeKey::new(UnboundKey::from(key)),
            outgoing: scope(outgoing),
            incoming: scope(incoming),
        })
    }

    fn seal(&self, number: u64, values: ([i32; 4], u8)) -> Result<Packet> {
        let mark = random::<12>()?;
        let mut plain = number.to_be_bytes().to_vec();
        plain.extend(values.0.iter().flat_map(|value| value.to_be_bytes()));
        plain.push(values.1);
        self.key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(mark),
                Aad::from(&self.outgoing),
                &mut plain,
            )
            .map_err(|_| Error::Crash("cipher"))?;
        let packet = [mark.as_slice(), &plain].concat();
        Packet::try_from(packet).map_err(|_| Error::Crash("packet"))
    }

    fn open(&self, packet: &[u8]) -> Option<(u64, ([i32; 4], u8))> {
        let packet: &Packet = packet.try_into().ok()?;
        let (mark, sealed) = packet.split_first_chunk::<12>()?;
        let mut sealed = sealed.to_vec();
        let plain = self
            .key
            .open_in_place(
                Nonce::assume_unique_for_key(*mark),
                Aad::from(&self.incoming),
                &mut sealed,
            )
            .ok()?;
        let (number, rest) = plain.split_first_chunk::<8>()?;
        let (words, facing) = rest.as_chunks::<4>();
        let [zone, x, height, z] = *words else {
            return None;
        };
        let values = [zone, x, height, z].map(i32::from_be_bytes);
        Some((u64::from_be_bytes(*number), (values, *facing.first()?)))
    }
}

fn unique(values: impl IntoIterator<Item = SocketAddrV4>) -> Vec<SocketAddrV4> {
    let mut found = Vec::new();
    for value in values {
        if !found.contains(&value) {
            found.push(value);
        }
    }
    found
}

type Found = (Option<SocketAddrV4>, Vec<Ipv4Addr>);

fn send(socket: &UdpSocket, bytes: &[u8], address: SocketAddrV4) {
    if guard_ip((*address.ip()).into()) {
        let _ = socket.send_to(bytes, address);
    }
}

fn discover(server: &str) -> Found {
    let host = server.rsplit_once(':').map_or(server, |(host, _)| host);
    let stun = guard(host)
        .and_then(|()| server.to_socket_addrs())
        .into_iter()
        .flatten()
        .find_map(|address| match address {
            SocketAddr::V4(address) => Some(address),
            SocketAddr::V6(_) => None,
        });
    let mut addresses = vec![direct_address()];
    if let Some(stun) = stun {
        let route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).and_then(|route| {
            route.connect(stun)?;
            route.local_addr()
        });
        if let Ok(SocketAddr::V4(route)) = route {
            if *route.ip() != addresses[0] {
                addresses.insert(0, *route.ip());
            }
        }
    }
    (stun, addresses)
}

fn background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (sender, receiver) = channel();
    let _ = std::thread::Builder::new()
        .name("pklab-coop-link".into())
        .spawn(move || sender.send(work()));
    receiver
}

pub struct AutomaticMovement {
    relay: Relay,
    stream: Option<CoopStream>,
    used_stream: bool,
    stream_wait_until: f64,
    crypt: Crypt,
    socket: Option<UdpSocket>,
    pending: Option<Receiver<Result<Dict>>>,
    lookup: Option<Receiver<Found>>,
    stun: Option<SocketAddrV4>,
    transaction: [u8; 12],
    candidates: Vec<SocketAddrV4>,
    local_candidates: Vec<SocketAddrV4>,
    endpoints: Vec<SocketAddrV4>,
    endpoint: Option<SocketAddrV4>,
    next_relay: f64,
    next_stun: f64,
    received: f64,
    received_udp: f64,
    last_sequence: u64,
    peer: Option<Pose>,
    peer_battle: bool,
    peer_watch_seen: f64,
    peer_direct: bool,
}

pub struct Options<'a> {
    pub udp: bool,
    pub stream: Option<CoopStream>,
    pub stun: &'a str,
}

impl Default for Options<'_> {
    fn default() -> Self {
        Self {
            udp: true,
            stream: None,
            stun: STUN_SERVER,
        }
    }
}

impl AutomaticMovement {
    pub fn new(session: &str, host: bool, relay: Relay, options: Options) -> Result<Self> {
        let crypt = Crypt::new(session, host)?;
        let socket = options.udp.then(|| {
            let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
            socket.set_nonblocking(true).ok()?;
            Some(socket)
        });
        let socket = socket.flatten();
        let server = options.stun.to_string();
        let lookup = socket
            .is_some()
            .then(|| background(move || discover(&server)));
        if let Some(stream) = &options.stream {
            stream.start()?;
        }
        Ok(Self {
            relay,
            used_stream: false,
            stream_wait_until: monotonic() + if options.stream.is_some() { 0.45 } else { 0.0 },
            stream: options.stream,
            crypt,
            socket,
            pending: None,
            lookup,
            stun: None,
            transaction: random()?,
            candidates: Vec::new(),
            local_candidates: Vec::new(),
            endpoints: Vec::new(),
            endpoint: None,
            next_relay: 0.0,
            next_stun: 0.0,
            received: 0.0,
            received_udp: 0.0,
            last_sequence: 0,
            peer: None,
            peer_battle: false,
            peer_watch_seen: 0.0,
            peer_direct: false,
        })
    }

    pub fn close(&mut self) {
        self.socket = None;
        self.lookup = None;
        self.pending = None;
        if let Some(stream) = &self.stream {
            stream.close();
        }
    }

    fn receive(&mut self, packet: &[u8], now: f64, endpoint: Option<SocketAddrV4>) {
        let Some((number, values)) = self.crypt.open(packet) else {
            return;
        };
        let Ok(heard) = heard(number, values) else {
            return;
        };
        if heard.number > self.last_sequence {
            if endpoint.is_some() {
                self.endpoint = endpoint;
                self.received_udp = now;
            }
            self.last_sequence = heard.number;
            self.peer = heard.pose;
            self.peer_battle = heard.battle;
            if heard.watching {
                self.peer_watch_seen = now;
            }
            self.received = now;
        }
    }

    fn found(&mut self) {
        let Some(lookup) = &self.lookup else {
            return;
        };
        let (stun, addresses) = match lookup.try_recv() {
            Ok(found) => found,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => (None, Vec::new()),
        };
        self.lookup = None;
        self.stun = stun;
        let port = self.socket.as_ref().and_then(|s| s.local_addr().ok());
        let port = port.map_or(0, |address| address.port());
        self.local_candidates = addresses
            .into_iter()
            .map(|address| SocketAddrV4::new(address, port))
            .collect();
        self.candidates.clone_from(&self.local_candidates);
    }

    fn udp(&mut self, packet: &Packet, now: f64) {
        self.found();
        let Some(socket) = &self.socket else {
            return;
        };
        if let Some(stun) = self.stun.filter(|_| now >= self.next_stun) {
            self.next_stun = now + 1.0;
            let mut request = vec![0, 1, 0, 0];
            request.extend(STUN_COOKIE.to_be_bytes());
            request.extend(self.transaction);
            send(socket, &request, stun);
        }
        let targets = match self.endpoint {
            Some(endpoint) if self.direct(now) => vec![endpoint],
            _ => unique(self.endpoints.iter().copied()),
        };
        for endpoint in targets {
            send(socket, packet, endpoint);
        }
        for _ in 0..24 {
            let mut buffer = [0; 1024];
            let received = self.socket.as_ref().map(|s| s.recv_from(&mut buffer));
            let Some(Ok((size, SocketAddr::V4(from)))) = received else {
                break;
            };
            let received = &buffer[..size];
            if Some(from) != self.stun {
                self.receive(received, now, Some(from));
                continue;
            }
            let mapped = mapped_address(received, &self.transaction)
                .and_then(|mapped| candidate(&mapped.ip().to_string(), i64::from(mapped.port())));
            if let Some(mapped) = mapped {
                let known = self.local_candidates.iter().copied();
                self.candidates = unique(known.chain([mapped]));
                self.next_stun = now + 20.0;
            }
        }
    }

    fn peer_status(&mut self, response: &Dict) {
        if let (Some(candidates), Value::Bool(direct)) =
            (response.get("candidates").as_list(), response.get("direct"))
        {
            self.endpoints = candidates.iter().filter_map(candidate_value).collect();
            self.peer_direct = *direct;
        }
    }

    fn status(&self, direct: bool) -> Status {
        let candidates = self.candidates.iter();
        Status {
            candidates: candidates
                .map(|found| (found.ip().to_string(), found.port()))
                .collect(),
            direct,
        }
    }

    fn stream_exchange(&mut self, packet: &Packet, now: f64) -> bool {
        let udp = self.direct(now);
        let status = self.status(udp);
        let Some(stream) = &self.stream else {
            return false;
        };
        let sent = (!(udp && self.peer_direct)).then_some(*packet);
        let found = stream.exchange(sent, status);
        if let Some(status) = &found.status {
            self.peer_status(status);
        }
        if let Some(incoming) = &found.packet {
            self.receive(incoming, now, None);
        }
        self.used_stream = found.ready;
        found.ready
    }

    fn https(&mut self, packet: &Packet, now: f64) {
        let answer = match self.pending.as_ref().map(Receiver::try_recv) {
            None | Some(Err(TryRecvError::Empty)) => None,
            Some(Ok(answer)) => Some(answer),
            Some(Err(TryRecvError::Disconnected)) => Some(Err(Error::Crash("worker"))),
        };
        if let Some(answer) = answer {
            self.pending = None;
            match answer {
                Ok(response) => {
                    self.peer_status(&response);
                    let packet = response.get("packet").as_str().unwrap_or("");
                    if is_lower_hex(&packet.to_ascii_lowercase(), 2 * PACKET_BYTES) {
                        self.receive(&unhex(packet), now, None);
                    }
                }
                Err(_) => self.next_relay = now + 0.4,
            }
        }
        if self.pending.is_none() && now >= self.next_relay {
            let udp = self.direct(now);
            let direct = udp && self.peer_direct;
            let status = self.status(udp);
            let request = Dict::new()
                .with("candidates", status.values())
                .with("direct", udp)
                .with("packet", (!direct).then(|| hex(packet)));
            let relay = self.relay.clone();
            self.pending = Some(background(move || relay(request)));
            self.next_relay = now + if direct { 0.25 } else { 0.06 };
        }
    }

    pub fn exchange(
        &mut self,
        sequence: u64,
        pose: Option<&Pose>,
        battle: bool,
        watching: bool,
    ) -> Result<Option<Pose>> {
        let now = monotonic();
        let number = packet_number(sequence, pose, battle, watching);
        let packet = self.crypt.seal(number, values_of(pose))?;
        if self.socket.is_some() {
            self.udp(&packet, now);
        }
        if self.stream_exchange(&packet, now) {
            self.pending = None;
        } else if now >= self.stream_wait_until {
            self.https(&packet, now);
        }
        Ok(self.last_pose(pose))
    }

    pub fn last_pose(&self, local: Option<&Pose>) -> Option<Pose> {
        let peer = self.peer.as_ref()?;
        (local?.zone == peer.zone && self.connected()).then(|| peer.clone())
    }

    pub fn peer_pose(&self) -> Option<&Pose> {
        self.peer.as_ref().filter(|_| self.connected())
    }

    pub fn is_battling(&self) -> bool {
        self.peer_battle && self.connected()
    }

    pub fn is_watched(&self) -> bool {
        self.connected() && monotonic() - self.peer_watch_seen <= WATCH_HOLD
    }

    fn direct(&self, now: f64) -> bool {
        self.received_udp > 0.0 && now - self.received_udp <= 0.6
    }

    pub fn route(&self) -> Option<&'static str> {
        self.connected().then(|| {
            if self.direct(monotonic()) {
                "UDP"
            } else if self.used_stream {
                "WSS"
            } else {
                "HTTPS"
            }
        })
    }

    pub fn connected(&self) -> bool {
        self.received > 0.0 && monotonic() - self.received <= 1.5
    }

    pub fn wait_for_host(&mut self, limit: Duration) -> Result<bool> {
        let deadline = monotonic() + limit.as_secs_f64();
        while monotonic() < deadline {
            self.exchange(sequence_now(), None, false, false)?;
            if self.connected() {
                return Ok(true);
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        Ok(false)
    }
}

impl Drop for AutomaticMovement {
    fn drop(&mut self) {
        self.close();
    }
}

pub fn sequence_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_micros() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pklab_relay::store::SocialStore;
    use proptest::prelude::*;

    const SESSION: &str = "00112233445566778899aabbccddeeff";

    #[test]
    fn a_name_on_the_loopback_still_gives_the_network_address() {
        assert_eq!(
            address_of("localhost"),
            routed().unwrap_or(Ipv4Addr::LOCALHOST)
        );
    }

    #[test]
    fn a_sequence_never_goes_back() {
        let relay: Relay = Arc::new(|_| Err(Error::Invalid));
        let options = || Options {
            udp: false,
            ..Options::default()
        };
        let mut guest = AutomaticMovement::new(SESSION, false, relay, options()).unwrap();
        let host = Crypt::new(SESSION, true).unwrap();
        let pose = Pose {
            zone: 5,
            x: 7,
            ..Pose::default()
        };
        let send = |sequence, x| {
            let pose = Pose { x, ..pose.clone() };
            let number = packet_number(sequence, Some(&pose), false, true);
            host.seal(number, values_of(Some(&pose))).unwrap()
        };
        guest.receive(&send(5, 7), 2000.0, None);
        guest.receive(&send(5, 9), 2000.0, None);
        guest.receive(&send(4, 9), 2000.0, None);
        assert_eq!(guest.peer.as_ref().unwrap().x, 7);
        guest.receive(&send(6, 9), 2000.0, None);
        assert_eq!(guest.peer.as_ref().unwrap().x, 9);
        let echo = guest.crypt.seal(1 << 40, values_of(Some(&pose))).unwrap();
        guest.receive(&echo, 2000.0, None);
        assert_eq!(guest.last_sequence, 6);
    }

    #[test]
    fn candidates_stay_public_and_unprivileged() {
        for (text, port, good) in [
            ("1.2.3.4", 1024, true),
            (" 10.0.0.1 ", 65535, true),
            ("1.2.3.4", 1023, false),
            ("1.2.3.4", 65536, false),
            ("0.0.0.0", 5000, false),
            ("224.0.0.1", 5000, false),
            ("169.254.0.1", 5000, false),
            ("240.0.0.1", 5000, false),
            ("01.2.3.4", 5000, false),
            ("::1", 5000, false),
        ] {
            assert_eq!(candidate(text, port).is_some(), good, "{text}:{port}");
        }
    }

    struct Room {
        _folder: tempfile::TempDir,
        store: SocialStore,
        tokens: Vec<String>,
        ids: Vec<String>,
        session: String,
    }

    impl Room {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("relay.db");
            let store = SocialStore::open(&path.to_string_lossy()).unwrap();
            let tokens: Vec<String> = ["a", "b", "c", "d"].map(|mark| mark.repeat(43)).into();
            let ask = |seat: usize, action: &str, data: Dict| {
                let result = store.request(&tokens[seat], &action.into(), &data, None);
                let result = result.unwrap();
                let session = result.get("session").as_dict();
                session.map_or(String::new(), |session| session.str("id").unwrap().into())
            };
            for seat in 0..4 {
                let nickname = format!("user{seat}");
                ask(seat, "register", Dict::new().with("nickname", nickname));
            }
            let db = store.connect().unwrap();
            let sql = "SELECT id FROM profiles ORDER BY rowid LIMIT 1 OFFSET ?";
            let find = |rank: usize| db.query_row(sql, [rank as i64], |row| row.get(0));
            let ids: Vec<String> = (0..4).map(|rank| find(rank).unwrap()).collect();
            for guest in &ids[1..] {
                let sql = "INSERT INTO friends VALUES (?, ?, 1)";
                db.execute(sql, [&ids[0], guest]).unwrap();
            }
            let game = Dict::new()
                .with("game", "POKEMON B2")
                .with("rom", "c".repeat(64));
            let peer = |seat: usize| Dict::new().with("peer", ids[seat].as_str());
            let nonce = peer(1).with("nonce", "4".repeat(32));
            let session = ask(0, "coop_create", game.clone().merge(nonce));
            for seat in 1..4 {
                if seat > 1 {
                    ask(
                        0,
                        "coop_invite",
                        peer(seat).with("session", session.as_str()),
                    );
                }
                ask(
                    seat,
                    "coop_join",
                    game.clone().with("session", session.as_str()),
                );
            }
            Self {
                _folder: folder,
                store,
                tokens,
                ids,
                session,
            }
        }

        fn view(&self, seat: usize) -> Dict {
            let data = Dict::new().with("session", self.session.as_str());
            let result = self
                .store
                .request(&self.tokens[seat], &"coop_state".into(), &data, None);
            let result = result.unwrap();
            result.get("session").as_dict().unwrap().clone()
        }

        fn link(&self, seat: usize, other: usize) -> (String, bool) {
            let view = self.view(seat);
            let mut links = view.get("links").as_list().unwrap().iter();
            let link = links
                .find_map(|link| {
                    let link = link.as_dict()?;
                    let same = link.get("peer").equals_str(&self.ids[other]);
                    same.then_some(link)
                })
                .unwrap();
            (link.str("id").unwrap().into(), link.get("offer").is_true())
        }
    }

    fn channel((link, host): (String, bool)) -> AutomaticMovement {
        let relay: Relay = Arc::new(|_| Err(Error::Invalid));
        let options = Options {
            udp: false,
            ..Options::default()
        };
        AutomaticMovement::new(&link, host, relay, options).unwrap()
    }

    fn battle(sender: &AutomaticMovement) -> Packet {
        let number = packet_number(7, None, true, false);
        sender.crypt.seal(number, values_of(None)).unwrap()
    }

    #[test]
    fn only_intended_pair_can_receive() {
        let room = Room::new();
        let packet = battle(&channel(room.link(0, 1)));
        let mut guest = channel(room.link(1, 0));
        guest.receive(&packet, 10.0, None);
        assert!(guest.peer_battle);
        for seat in 2..4 {
            let view = room.view(seat);
            let links = view.get("links").as_list().unwrap().iter();
            let links = links.map(|link| link.as_dict().unwrap().str("id").unwrap());
            let mut tried = 0;
            for link in links.chain([view.str("id").unwrap()]) {
                let mut other = channel((link.into(), false));
                other.receive(&packet, 10.0, None);
                assert!(!other.peer_battle);
                assert_eq!(other.last_sequence, 0);
                tried += 1;
            }
            assert_eq!(tried, 4);
        }
    }

    #[test]
    fn v104_wire_compatibility_in_both_roles() {
        let room = Room::new();
        for (old, new) in [(0, 1), (1, 0)] {
            let (link, _) = room.link(old, new);
            let raw = unhex(&link);
            let secret = Salt::new(HKDF_SHA256, &[]).extract(&raw);
            let info: [&[u8]; 1] = [b"PKLab BW2 direct short invitation v2"];
            let key = secret.expand(&info, &AES_256_GCM).unwrap();
            let cipher = LessSafeKey::new(UnboundKey::from(key));
            let scope = |side: &[u8]| [b"PKLab BW2 automatic v1", raw.as_slice(), side].concat();
            let (theirs, ours): (&[u8], &[u8]) = if old == 0 { (b"G", b"H") } else { (b"H", b"G") };
            let mut current = channel(room.link(new, old));
            let packet = battle(&current);
            let mark: [u8; 12] = packet[..12].try_into().unwrap();
            let mut plain = packet[12..].to_vec();
            let nonce = Nonce::assume_unique_for_key(mark);
            let plain = cipher
                .open_in_place(nonce, Aad::from(scope(theirs)), &mut plain)
                .unwrap();
            let number = u64::from_be_bytes(plain[..8].try_into().unwrap());
            assert_eq!(number & (WATCH_FLAG - 1), 7 << 5 | 6 << 2 | 3);
            let mut answer = plain.to_vec();
            let mark = random::<12>().unwrap();
            let nonce = Nonce::assume_unique_for_key(mark);
            cipher
                .seal_in_place_append_tag(nonce, Aad::from(scope(ours)), &mut answer)
                .unwrap();
            current.receive(&[&mark, answer.as_slice()].concat(), 10.0, None);
            assert_eq!(current.last_sequence, 7);
            assert!(current.peer_battle);
        }
    }

    #[test]
    fn tampering_reflection_and_cross_transport_replay() {
        let room = Room::new();
        let mut guest = channel(room.link(1, 0));
        let packet = battle(&channel(room.link(0, 1)));
        let mut forged = packet.to_vec();
        *forged.last_mut().unwrap() ^= 1;
        let bad = [
            Vec::new(),
            vec![b'a'; 53],
            packet[..packet.len() - 1].to_vec(),
            [&packet[..], b"x"].concat(),
            forged,
            battle(&guest).to_vec(),
            battle(&channel(room.link(0, 2))).to_vec(),
        ];
        for bad in bad {
            guest.receive(&bad, 9.0, None);
            assert_eq!(guest.last_sequence, 0);
        }
        guest.receive(&packet, 10.0, None);
        let endpoint = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 9999);
        guest.receive(&packet, 11.0, Some(endpoint));
        assert_eq!(guest.received, 10.0);
        assert!(guest.endpoint.is_none());
    }

    proptest! {
        #[test]
        fn hostile_packets_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..90), number: u64, a: i32, b: i32, facing: u8) {
            let _ = mapped_address(&bytes, &[0; 12]);
            let mut stun = vec![1, 1, 0, bytes.len() as u8, 0x21, 0x12, 0xa4, 0x42];
            stun.extend([0; 12]);
            stun.extend(&bytes);
            let _ = mapped_address(&stun, &[0; 12]);
            let _ = Crypt::new(SESSION, true).unwrap().open(&bytes);
            let _ = heard(number, ([a, b, a, b], facing));
        }
    }
}
