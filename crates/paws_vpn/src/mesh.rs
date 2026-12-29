//! Intercept mesh datagrams before the selected engine. The OS owns the
//! original TUN, engines borrow a datagram pair and duplicate it as usual.
//! Only profiles opting into the HarmonyOS companion pay for this path.
use super::*;
use hickory_proto::{
    op::{Message, MessageType, OpCode, ResponseCode},
    rr::{rdata::A, RData, Record, RecordType},
};
use ipnet::Ipv4Net;
use tokio::{
    io::unix::AsyncFd,
    net::{UdpSocket, UnixDatagram},
    task::JoinSet,
};

pub struct MeshRoute {
    pub port: u16,
    pub networks: Vec<Ipv4Net>,
}

pub struct MeshBridge {
    engine: UnixDatagram,
    task: JoinHandle<()>,
}

type Tun = Arc<AsyncFd<OwnedFd>>;
type Header = [u8; 18];
type Endpoint = (u32, u16);
const MAX_FLOWS: usize = 256;

impl Drop for MeshBridge {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl MeshBridge {
    pub fn start(fd: RawFd, routes: Vec<MeshRoute>) -> Result<Self, PawsError> {
        let io_error = |e: io::Error| PawsError::Io(e.to_string());
        // SAFETY: duplicate_fd returns a fresh descriptor owned by this session.
        let owned = unsafe { OwnedFd::from_raw_fd(duplicate_fd(fd)?) };
        set_nonblocking(owned.as_raw_fd())?;
        let tun = Arc::new(AsyncFd::new(owned).map_err(io_error)?);
        let (engine, relay) = UnixDatagram::pair().map_err(io_error)?;
        let task = tokio::spawn(async move {
            if let Err(error) = pump(tun, relay, routes.into()).await {
                tracing::warn!(%error,"mesh VPN relay stopped");
            }
        });
        Ok(Self { engine, task })
    }
    pub fn engine_fd(&self) -> RawFd {
        self.engine.as_raw_fd()
    }
}

impl MeshRoute {
    fn contains(&self, ip: Ipv4Addr) -> bool {
        self.networks.iter().any(|n| n.contains(&ip))
    }
}

// PM1 + command + opaque 64-bit flow ID + remote IPv4 + remote port.
// Each flow has its own connected socket. Replies never specify the local
// destination or the IP header to write back into the VPN.
fn header(op: u8, dst: Endpoint) -> io::Result<Header> {
    let mut h = [0; 18];
    h[..3].copy_from_slice(b"PM1");
    h[3] = op;
    getrandom::getrandom(&mut h[4..12]).map_err(|_| io::Error::other("flow ID unavailable"))?;
    h[12..16].copy_from_slice(&dst.0.to_ne_bytes());
    h[16..18].copy_from_slice(&dst.1.to_be_bytes());
    Ok(h)
}

async fn connect(port: u16) -> io::Result<UdpSocket> {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    socket.connect((Ipv4Addr::LOCALHOST, port)).await?;
    Ok(socket)
}

async fn exchange(port: u16, h: Header, body: &[u8]) -> Option<Vec<u8>> {
    let socket = connect(port).await.ok()?;
    socket.send(&[&h[..], body].concat()).await.ok()?;
    let mut buf = vec![0; 18 + body.len().max(64) + 1];
    let len = tokio::time::timeout(Duration::from_millis(1500), socket.recv(&mut buf))
        .await
        .ok()?
        .ok()?;
    (buf.get(..18)? == h && len >= 18).then(|| buf[18..len].to_vec())
}

pub async fn probe_mesh(port: u16) -> bool {
    let Ok(h) = header(b'?', (0, 0)) else {
        return false;
    };
    exchange(port, h, &[]).await.as_deref() == Some(b"OK")
}

async fn read_tun(tun: &AsyncFd<OwnedFd>, buf: &mut [u8]) -> io::Result<usize> {
    loop {
        let mut ready = tun.readable().await?;
        if let Ok(result) = ready.try_io(|fd| {
            // SAFETY: buf is exclusively borrowed and valid for the supplied length.
            let n = unsafe { libc::read(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if n < 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(n as usize)
            }
        }) {
            return result;
        }
    }
}

async fn pump(tun: Tun, relay: UnixDatagram, routes: Arc<[MeshRoute]>) -> io::Result<()> {
    // Independent directions allow backpressure without dropping the
    // engine's first datagram or blocking its return path.
    let returning = async {
        let mut output = vec![0u8; 65535];
        loop {
            let n = relay.recv(&mut output).await?;
            if n == 0 {
                return Ok(());
            }
            write_tun_packet(tun.as_raw_fd(), &output[..n]).await;
        }
    };
    tokio::select! {
        result = returning => result,
        result = dispatch(&tun, &relay, routes) => result,
    }
}

async fn dispatch(tun: &Tun, relay: &UnixDatagram, routes: Arc<[MeshRoute]>) -> io::Result<()> {
    let mut input = vec![0; 65535];
    let mut work = JoinSet::new();
    let mut flows = HashMap::<(Endpoint, Endpoint), mpsc::Sender<Vec<u8>>>::new();
    loop {
        let n = tokio::select! {
            _ = work.join_next(), if !work.is_empty() => {
                flows.retain(|_, tx| !tx.is_closed());
                continue;
            }
            result = read_tun(tun, &mut input) => result?,
        };
        if n == 0 {
            return Ok(());
        }
        let ip = &input[..n];
        if ip.len() >= 20 && ip[0] >> 4 == 4 && matches!(ip[9], 1 | 17) {
            let dst = Ipv4Addr::new(ip[16], ip[17], ip[18], ip[19]);
            let route = routes.iter().find(|r| r.contains(dst));
            if let Some((src_ip, src_port, dst_ip, dst_port, payload)) = parse_udp_packet(ip) {
                if dst_port == 53 {
                    if let Some((query, host)) = magic_query(payload) {
                        if work.len() < MAX_FLOWS {
                            work.spawn(resolve(
                                tun.clone(),
                                routes.clone(),
                                (src_ip, src_port),
                                (dst_ip, dst_port),
                                query,
                                host,
                            ));
                        }
                        continue;
                    }
                }
                if let Some(route) = route {
                    let key = ((src_ip, src_port), (dst_ip, dst_port));
                    if flows.get(&key).is_none_or(|tx| tx.is_closed())
                        && work.len() < MAX_FLOWS - 32
                    {
                        let (tx, rx) = mpsc::channel(16);
                        flows.insert(key, tx);
                        work.spawn(udp_flow(tun.clone(), route.port, key.0, key.1, rx));
                    }
                    if let Some(tx) = flows.get(&key) {
                        let _ = tx.try_send(payload.to_vec());
                    }
                    continue;
                }
            }
            if let Some(route) = route {
                // Drop fragments and unsupported ICMP types for mesh
                // destinations. Never let a local stack fake a reply.
                if work.len() < MAX_FLOWS && valid_echo(ip) {
                    work.spawn(ping(tun.clone(), route.port, ip.to_vec()));
                }
                continue;
            }
        }

        relay.send(ip).await?;
    }
}

async fn udp_flow(
    tun: Tun,
    port: u16,
    src: Endpoint,
    dst: Endpoint,
    mut requests: mpsc::Receiver<Vec<u8>>,
) {
    let (Ok(socket), Ok(h)) = (connect(port).await, header(b'U', dst)) else {
        return;
    };
    let mut buf = vec![0; 65535];
    let mut frame = h.to_vec();
    loop {
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(85)) => return,
            item = requests.recv() => {
                let Some(data) = item else { return };
                frame.truncate(h.len());
                frame.extend_from_slice(&data);
                if socket.send(&frame).await.is_err() { return }
            }
            reply = socket.recv(&mut buf) => {
                let Ok(n) = reply else { return };
                if n >= h.len() && buf[..h.len()] == h && n - h.len() <= 65507 {
                    let ip = build_udp_packet(dst.0, dst.1, src.0, src.1, &buf[h.len()..n]);
                    write_tun_packet(tun.as_raw_fd(), &ip).await;
                }
            }
        }
    }
}

fn valid_echo(ip: &[u8]) -> bool {
    (28..=8212).contains(&ip.len())
        && ip[0] == 0x45
        && ip[9] == 1
        && ip[6] & 0x3f == 0
        && ip[7] == 0
        && ip[20..22] == [8, 0]
        && u16::from_be_bytes([ip[2], ip[3]]) as usize == ip.len()
        && ip_checksum(&ip[20..]) == 0
}

async fn ping(tun: Tun, port: u16, mut ip: Vec<u8>) {
    let dst = u32::from_ne_bytes(ip[16..20].try_into().unwrap());
    let Ok(h) = header(b'I', (dst, 0)) else {
        return;
    };
    let Some(reply) = exchange(port, h, &ip[20..]).await else {
        return;
    };
    if reply.len() != ip.len() - 20
        || reply[..2] != [0, 0]
        || reply[4..] != ip[24..]
        || ip_checksum(&reply) != 0
    {
        return;
    }
    ip[12..20].rotate_left(4);
    ip[20..].copy_from_slice(&reply);
    ip[10..12].fill(0);
    let sum = ip_checksum(&ip[..20]);
    ip[10..12].copy_from_slice(&sum.to_be_bytes());
    write_tun_packet(tun.as_raw_fd(), &ip).await;
}

fn magic_query(body: &[u8]) -> Option<(Message, String)> {
    let msg = Message::from_vec(body).ok()?;
    if msg.metadata.message_type != MessageType::Query
        || msg.metadata.op_code != OpCode::Query
        || msg.queries.len() != 1
    {
        return None;
    }
    let name = msg.queries[0].name.to_ascii().to_ascii_lowercase();
    let host = name.trim_end_matches('.').strip_suffix(".et.net")?;
    Some((msg, host.to_owned()))
}

async fn resolve(
    tun: Tun,
    routes: Arc<[MeshRoute]>,
    src: Endpoint,
    dst: Endpoint,
    query: Message,
    host: String,
) {
    let Ok(h) = header(b'D', (0, 0)) else { return };
    let q = &query.queries[0];
    let mut msg = Message::response(query.metadata.id, OpCode::Query);
    msg.metadata.recursion_desired = query.metadata.recursion_desired;
    msg.metadata.recursion_available = true;
    msg.add_query(q.clone());
    let mut found = false;
    let mut answered = false;
    let answers =
        futures::future::join_all(routes.iter().map(|r| exchange(r.port, h, host.as_bytes())))
            .await;
    for (route, reply) in routes.iter().zip(answers) {
        let Some(bytes) = reply else { continue };
        if bytes.len() % 4 != 0 || bytes.len() > 64 {
            continue;
        }
        answered = true;
        for addr in bytes.chunks_exact(4) {
            let ip = Ipv4Addr::new(addr[0], addr[1], addr[2], addr[3]);
            if !route.contains(ip) {
                continue;
            }
            found = true;
            if matches!(q.query_type, RecordType::A | RecordType::ANY) && msg.answers.len() < 12 {
                msg.add_answer(Record::from_rdata(q.name.clone(), 5, RData::A(A(ip))));
            }
        }
    }
    if !found {
        msg.metadata.response_code = if answered {
            ResponseCode::NXDomain
        } else {
            ResponseCode::ServFail
        };
    }
    if let Ok(payload) = msg.to_vec() {
        let ip = build_udp_packet(dst.0, dst.1, src.0, src.1, &payload);
        write_tun_packet(tun.as_raw_fd(), &ip).await;
    }
}

#[cfg(test)]
mod tests;
