//! Route system VPN packets to authenticated EasyTier virtual interfaces.
//! The selected proxy engine sees only traffic outside the mesh policy.
use super::*;
use ipnet::IpNet;
use paws_model::MeshService;
use serde_json::Value;
use std::path::{Path, PathBuf};
use tokio::{io::unix::AsyncFd, net::UnixDatagram, task::JoinSet, time::timeout};

mod directory;
mod dns;
mod link;
mod packet;

use directory::{bad, connect, ip, networks};
pub use directory::{forget_mesh_network, mesh_networks};
use link::Link;
use packet::{Flow, Packet};

pub struct MeshBridge {
    engine: UnixDatagram,
    task: JoinHandle<()>,
}

type Tun = Arc<AsyncFd<OwnedFd>>;
impl Drop for MeshBridge {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl MeshBridge {
    pub fn start(
        fd: RawFd,
        root: PathBuf,
        services: Vec<MeshService>,
        options: VpnOptions,
    ) -> Result<Self, PawsError> {
        let io_error = |e: io::Error| PawsError::Io(e.to_string());
        // SAFETY: duplicate_fd returns a fresh descriptor owned by this session.
        let owned = unsafe { OwnedFd::from_raw_fd(duplicate_fd(fd)?) };
        set_nonblocking(owned.as_raw_fd())?;
        let tun = Arc::new(AsyncFd::new(owned).map_err(io_error)?);
        let (engine, relay) = UnixDatagram::pair().map_err(io_error)?;
        let task = tokio::spawn(async move {
            if let Err(e) = pump(tun, relay, root, services, options).await {
                tracing::warn!(%e,"mesh VPN relay stopped");
            }
        });
        Ok(Self { engine, task })
    }
    pub fn engine_fd(&self) -> RawFd {
        self.engine.as_raw_fd()
    }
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

enum Event {
    State(Value, mpsc::Sender<Vec<u8>>),
    Packet(Vec<u8>),
    Offline,
}

async fn run_session(
    root: &Path,
    id: &str,
    index: usize,
    events: &mpsc::Sender<(usize, Event)>,
) -> io::Result<()> {
    let mut channel = timeout(Duration::from_secs(3), connect(root, id, true)).await??;
    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(128);
    let mut buf = vec![0; 65535];
    let mut deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        tokio::select! {
            _=tokio::time::sleep_until(deadline)=>return Err(io::ErrorKind::TimedOut.into()),
            packet=rx.recv()=>{
                let Some(data)=packet else{return Ok(())};
                timeout(Duration::from_secs(4),channel.send(&data)).await??;
            }
            n=channel.recv(&mut buf)=>{
                let n=n?;
                let event=if buf[0]==b'{' {
                    let state:Value=serde_json::from_slice(&buf[..n])?;
                    if state["id"]!=id{return Err(bad())}
                    deadline=tokio::time::Instant::now()+Duration::from_secs(8);
                    Event::State(state,tx.clone())
                }else{Event::Packet(buf[..n].to_vec())};
                if events.send((index,event)).await.is_err(){return Ok(())}
            }
        }
    }
}

struct Route {
    policy: MeshService,
    routes: Vec<IpNet>,
    last: Vec<IpNet>,
    exits: Vec<IpNet>,
    info: Value,
    tx: Option<mpsc::Sender<Vec<u8>>>,
    replies: HashMap<Flow, Instant>,
    fragments: HashMap<(IpAddr, u8, u32), Instant>,
}
const MAX_FLOWS: usize = 4096;
impl Route {
    fn new(policy: MeshService) -> Self {
        let routes = policy.cidrs.iter().filter_map(|s| s.parse().ok()).collect();
        let exits = policy
            .exit_routes
            .lines()
            .filter_map(|s| s.trim().parse().ok())
            .collect();
        Self {
            routes,
            exits,
            last: vec![],
            policy,
            info: Value::Null,
            tx: None,
            replies: HashMap::new(),
            fragments: HashMap::new(),
        }
    }
    fn update(&mut self, state: Value, tx: mpsc::Sender<Vec<u8>>, locals: &[IpNet]) {
        let mut routes = networks(&state);
        routes.retain(|net| {
            !locals
                .iter()
                .any(|local| net.contains(local) || local.contains(net))
        });
        if routes != self.routes {
            for n in self.routes.drain(..) {
                if !self.last.contains(&n) {
                    self.last.push(n)
                }
            }
            if self.last.len() > 256 {
                self.last.drain(..self.last.len() - 256);
            }
            self.routes = routes;
        }
        self.replies
            .retain(|_, t| t.elapsed() < Duration::from_secs(180));
        self.fragments
            .retain(|_, t| t.elapsed() < Duration::from_secs(30));
        self.info = state;
        self.tx = Some(tx);
    }
    fn lease(&self, v4: bool) -> Option<IpAddr> {
        ip(&self.info[if v4 { "v4" } else { "v6" }])
    }
    fn discovery(&self, p: Packet) -> bool {
        self.policy.broadcast
            && self.info["broadcast"] == true
            && p.protocol == 17
            && matches!(p.dst,IpAddr::V4(v) if v.is_multicast()||v.is_broadcast()||self.routes.iter().any(|net|matches!(net,IpNet::V4(n) if n.prefix_len()<31&&n.broadcast()==v)))
    }
    fn rank(&self, p: Packet) -> Option<(u8, u8)> {
        if p.dst.is_multicast() || p.dst == Ipv4Addr::BROADCAST {
            return self.discovery(p).then_some((3, 32));
        }
        if let Some(n) = self
            .routes
            .iter()
            .filter(|n| n.contains(&p.dst))
            .map(IpNet::prefix_len)
            .max()
        {
            return Some((2, n));
        }
        if self.last.iter().any(|n| n.contains(&p.dst)) {
            return Some((1, 0));
        }
        if p.dst.is_loopback() || p.dst.is_unspecified() {
            return None;
        }
        self.exits
            .iter()
            .filter(|n| n.contains(&p.dst))
            .map(|n| (0, n.prefix_len()))
            .max()
    }
    fn outgoing(&mut self, p: Packet, packet: &mut [u8], rank: u8) -> Option<()> {
        if rank == 1 || rank == 0 && self.info["exit"] != true {
            return None;
        }
        if self
            .routes
            .iter()
            .any(|net| matches!(net,IpNet::V4(n) if n.prefix_len()<31 && p.dst==n.broadcast()))
            && !self.discovery(p)
        {
            return None;
        }
        let tx = self.tx.as_ref()?;
        let lease = self.lease(p.src.is_ipv4())?;
        let flow = p.flow(packet, false);
        p.translate(packet, lease, false)?;
        tx.try_send(packet.to_vec()).ok()?;
        if let Some(mut f) = flow {
            if self.discovery(p) {
                f.0 = IpAddr::V4(Ipv4Addr::BROADCAST);
            }
            if self.replies.len() < MAX_FLOWS || self.replies.contains_key(&f) {
                self.replies.insert(f, Instant::now());
            }
        }
        Some(())
    }
    fn incoming(&mut self, data: &mut [u8], locals: &[IpNet]) -> Option<()> {
        let p = packet::parse(data)?;
        let local = locals
            .iter()
            .find(|n| n.addr().is_ipv4() == p.dst.is_ipv4())?
            .addr();
        if self.tx.is_none()
            || !self
                .routes
                .iter()
                .chain(&self.exits)
                .any(|n| n.contains(&p.src))
        {
            return None;
        }
        let relay = self.discovery(p);
        let lease = self.lease(local.is_ipv4())?;
        if !relay && p.dst != lease {
            return None;
        }
        if !relay && p.is_icmp_error(data) {
            if !self.policy.inbound || !self.routes.iter().any(|n| n.contains(&p.src)) {
                let flow = p.embedded_flow(data, lease)?;
                *self.replies.get_mut(&flow)? = Instant::now();
            }
            p.translate_icmp_error(data, lease, local)?;
            return Some(());
        }
        let frag_key = (p.src, p.protocol, p.fragment);
        if !self.policy.inbound || !self.routes.iter().any(|n| n.contains(&p.src)) {
            if p.offset != 0 {
                self.fragments.get(&frag_key)?;
            } else {
                let mut flow = p.flow(data, true)?;
                if !self.replies.contains_key(&flow) && self.policy.broadcast && flow.1 == 17 {
                    flow.0 = IpAddr::V4(Ipv4Addr::BROADCAST);
                }
                *self.replies.get_mut(&flow)? = Instant::now();
            }
        }
        if p.more && self.fragments.len() < 256 {
            self.fragments.insert(frag_key, Instant::now());
        }
        if !relay {
            p.translate(data, local, true)?;
        }
        Some(())
    }
}

fn select(routes: &[Route], p: Packet) -> Result<Option<(usize, u8)>, ()> {
    let mut selected = None;
    let mut conflict = false;
    for (index, r) in routes.iter().enumerate() {
        let Some(rank) = r.rank(p) else { continue };
        match selected {
            Some((_, prev)) if prev == rank => conflict = true,
            Some((_, prev)) if prev > rank => {}
            _ => {
                selected = Some((index, rank));
                conflict = false
            }
        }
    }
    if conflict {
        Err(())
    } else {
        Ok(selected.map(|(i, (k, _))| (i, k)))
    }
}

async fn pump(
    tun: Tun,
    relay: UnixDatagram,
    root: PathBuf,
    services: Vec<MeshService>,
    options: VpnOptions,
) -> io::Result<()> {
    let mut routes: Vec<_> = services
        .into_iter()
        .filter(|s| s.enabled)
        .map(Route::new)
        .collect();
    let locals: Vec<IpNet> = options
        .addresses
        .iter()
        .filter_map(|s| s.parse().ok())
        .collect();
    let dns_addrs: Vec<IpAddr> = options
        .dns_addresses
        .iter()
        .filter_map(|s| s.parse().ok())
        .collect();
    let mut work = JoinSet::new();
    let (events, mut rx) = mpsc::channel(256);
    for (index, route) in routes.iter().enumerate() {
        let root = root.clone();
        let id = route.policy.network_id.clone();
        let events = events.clone();
        work.spawn(async move {
            loop {
                let _ = run_session(&root, &id, index, &events).await;
                if events.send((index, Event::Offline)).await.is_err() {
                    return;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
    }
    let mut input = vec![0; 65535];
    let mut output = vec![0; 65535];
    let returning = async {
        loop {
            let n = relay.recv(&mut output).await?;
            if n == 0 {
                return Ok(());
            }
            write_tun_packet(tun.as_raw_fd(), &output[..n]).await;
        }
    };
    let dispatch = async {
        loop {
            let n = tokio::select! {
                Some((idx,event))=rx.recv()=>{
                    let r=&mut routes[idx];
                    match event{
                        Event::Offline=>{r.tx=None;r.replies.clear();r.fragments.clear();}
                        Event::State(state,tx)=>r.update(state,tx,&locals),
                        Event::Packet(mut data)=>if r.incoming(&mut data,&locals).is_some(){
                            write_tun_packet(tun.as_raw_fd(),&data).await;
                        }
                    }
                    continue
                }
                result=read_tun(&tun,&mut input)=>result?,
            };
            if n == 0 {
                return Ok(());
            }
            let data = &mut input[..n];
            if let Some(p) = packet::parse(data) {
                if let Some(reply) = dns::answer(p, data, &routes) {
                    write_tun_packet(tun.as_raw_fd(), &reply).await;
                    continue;
                }
                if !dns_addrs.contains(&p.dst) && !locals.iter().any(|l| l.contains(&p.dst)) {
                    match select(&routes, p) {
                        Ok(Some((i, rank))) => {
                            routes[i].outgoing(p, data, rank);
                            continue;
                        }
                        Err(()) => continue,
                        _ => {}
                    }
                }
            }
            if let Err(err) = relay.send(data).await {
                match err.kind() {
                    io::ErrorKind::BrokenPipe
                    | io::ErrorKind::ConnectionReset
                    | io::ErrorKind::ConnectionRefused
                    | io::ErrorKind::NotConnected => return Err(err),
                    _ => {
                        tracing::debug!(
                            %err,
                            len = data.len(),
                            "dropped non-mesh packet forwarding to engine"
                        );
                    }
                }
            }
        }
    };
    tokio::select! {r=returning=>r,r=dispatch=>r}
}

#[cfg(test)]
mod tests;
