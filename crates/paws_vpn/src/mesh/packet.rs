//! Translate the system VPN address to each EasyTier lease and back.
//! Incremental pseudo-header updates also work on the first UDP fragment.
//! Noninitial fragments carry no transport header.
use super::*;

#[derive(Clone, Copy, Debug)]
pub(super) struct Packet {
    pub src: IpAddr,
    pub dst: IpAddr,
    pub protocol: u8,
    pub transport: usize,
    pub fragment: u32,
    pub offset: usize,
    pub more: bool,
}
fn word(ip: &[u8], i: usize) -> usize {
    u16::from_be_bytes([ip[i], ip[i + 1]]) as usize
}

fn parse_packet(data: &[u8], require_full_length: bool) -> Option<Packet> {
    match data.first()? >> 4 {
        4 if data.len() >= 20 && (!require_full_length || word(data, 2) == data.len()) => {
            let h = (data[0] as usize & 15) * 4;
            if h < 20 || h > data.len() {
                return None;
            }
            let flags = word(data, 6);
            Some(Packet {
                src: IpAddr::V4(Ipv4Addr::from(<[u8; 4]>::try_from(&data[12..16]).ok()?)),
                dst: IpAddr::V4(Ipv4Addr::from(<[u8; 4]>::try_from(&data[16..20]).ok()?)),
                protocol: data[9],
                transport: h,
                fragment: word(data, 4) as u32,
                offset: (flags & 8191) * 8,
                more: flags & 8192 != 0,
            })
        }
        6 if data.len() >= 40 && (!require_full_length || word(data, 4) + 40 == data.len()) => {
            let mut p = Packet {
                src: IpAddr::V6(std::net::Ipv6Addr::from(
                    <[u8; 16]>::try_from(&data[8..24]).ok()?,
                )),
                dst: IpAddr::V6(std::net::Ipv6Addr::from(
                    <[u8; 16]>::try_from(&data[24..40]).ok()?,
                )),
                protocol: data[6],
                transport: 40,
                fragment: 0,
                offset: 0,
                more: false,
            };
            for _ in 0..8 {
                let i = p.transport;
                match p.protocol {
                    0 | 60 => p.transport += 8 * (*data.get(i + 1)? as usize + 1),
                    44 if i + 8 <= data.len() => {
                        let f = word(data, i + 2);
                        p.more = f & 1 != 0;
                        p.offset = f & 0xfff8;
                        p.fragment = u32::from_be_bytes(data[i + 4..i + 8].try_into().ok()?);
                        p.transport += 8;
                    }
                    _ => return Some(p),
                }
                if p.transport > data.len() {
                    return None;
                }
                p.protocol = data[i];
            }
            None
        }
        _ => None,
    }
}

pub(super) fn parse(data: &[u8]) -> Option<Packet> {
    parse_packet(data, true)
}

fn parse_embedded(data: &[u8]) -> Option<Packet> {
    parse_packet(data, false)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Flow(pub IpAddr, pub u8, pub u16, pub u16);
impl Packet {
    pub fn flow(self, data: &[u8], back: bool) -> Option<Flow> {
        if self.offset != 0 || self.transport + 8 > data.len() {
            return None;
        }
        let t = self.transport;
        let (a, b) = match self.protocol {
            6 | 17 => (word(data, t) as u16, word(data, t + 2) as u16),
            1 | 58
                if matches!(
                    (self.protocol, back, data[t]),
                    (1, false, 8) | (1, true, 0) | (58, false, 128) | (58, true, 129)
                ) =>
            {
                (word(data, t + 4) as u16, word(data, t + 4) as u16)
            }
            _ => return None,
        };
        Some(if back {
            Flow(self.src, self.protocol, b, a)
        } else {
            Flow(self.dst, self.protocol, a, b)
        })
    }
    pub fn translate(self, data: &mut [u8], ip: IpAddr, back: bool) -> Option<()> {
        let (start, bytes, len) = match ip {
            IpAddr::V4(addr) if self.src.is_ipv4() => {
                let mut bytes = [0; 16];
                bytes[..4].copy_from_slice(&addr.octets());
                (if back { 16 } else { 12 }, bytes, 4)
            }
            IpAddr::V6(addr) if self.src.is_ipv6() => {
                (if back { 24 } else { 8 }, addr.octets(), 16)
            }
            _ => return None,
        };
        let field = match self.protocol {
            6 => Some(16),
            17 => Some(6),
            58 if len == 16 => Some(2),
            1 if len == 4 => None,
            _ => return None,
        };
        if let Some(delta) = field.filter(|delta| {
            self.offset <= *delta && *delta < self.offset + data.len() - self.transport
        }) {
            let pos = self.transport + delta - self.offset;
            if pos + 2 > data.len() {
                return None;
            }
            let old = word(data, pos) as u16;
            if self.protocol != 17 || old != 0 || len != 4 {
                let mut sum = (!old) as u32;
                for i in (0..len).step_by(2) {
                    sum += (!word(data, start + i) as u16) as u32 + word(&bytes, i) as u32;
                }
                while sum > 65535 {
                    sum = (sum & 65535) + (sum >> 16);
                }
                let mut check = !(sum as u16);
                if self.protocol == 17 && check == 0 {
                    check = 65535
                }
                data[pos..pos + 2].copy_from_slice(&check.to_be_bytes());
            }
        }
        data[start..start + len].copy_from_slice(&bytes[..len]);
        if len == 4 {
            data[10..12].fill(0);
            let check = ip_checksum(&data[..self.transport]);
            data[10..12].copy_from_slice(&check.to_be_bytes());
        }
        Some(())
    }
    pub fn is_icmp_error(self, data: &[u8]) -> bool {
        self.offset == 0
            && !self.more
            && self.transport + 8 <= data.len()
            && ((self.protocol == 1 && matches!(data[self.transport], 3 | 11 | 12))
                || (self.protocol == 58 && matches!(data[self.transport], 1..=4)))
    }
    pub fn embedded_flow(self, data: &[u8], lease: IpAddr) -> Option<Flow> {
        if !self.is_icmp_error(data) {
            return None;
        }
        let embedded = &data[self.transport + 8..];
        let inner = parse_embedded(embedded)?;
        if inner.src != lease {
            return None;
        }
        inner.flow(embedded, false)
    }
    pub fn translate_icmp_error(self, data: &mut [u8], lease: IpAddr, local: IpAddr) -> Option<()> {
        if !self.is_icmp_error(data) {
            return None;
        }
        let t = self.transport;
        let inner_start = t + 8;
        let inner = parse_embedded(&data[inner_start..])?;
        if inner.src != lease {
            return None;
        }
        match (self.src, lease, local) {
            (IpAddr::V4(_), IpAddr::V4(_), IpAddr::V4(local_v4))
                if self.protocol == 1 && inner.src.is_ipv4() =>
            {
                let local_bytes = local_v4.octets();
                data[inner_start + 12..inner_start + 16].copy_from_slice(&local_bytes);
                data[inner_start + 10..inner_start + 12].fill(0);
                let inner_check = ip_checksum(&data[inner_start..inner_start + inner.transport]);
                data[inner_start + 10..inner_start + 12]
                    .copy_from_slice(&inner_check.to_be_bytes());
                data[t + 2..t + 4].fill(0);
                let icmp_check = ip_checksum(&data[t..]);
                data[t + 2..t + 4].copy_from_slice(&icmp_check.to_be_bytes());
                data[16..20].copy_from_slice(&local_bytes);
                data[10..12].fill(0);
                let outer_check = ip_checksum(&data[..t]);
                data[10..12].copy_from_slice(&outer_check.to_be_bytes());
                Some(())
            }
            (IpAddr::V6(_), IpAddr::V6(_), IpAddr::V6(local_v6))
                if self.protocol == 58 && inner.src.is_ipv6() =>
            {
                let local_bytes = local_v6.octets();
                data[inner_start + 8..inner_start + 24].copy_from_slice(&local_bytes);
                data[24..40].copy_from_slice(&local_bytes);
                data[t + 2..t + 4].fill(0);
                let mut pseudo = Vec::with_capacity(40 + data.len() - t);
                pseudo.extend_from_slice(&data[8..40]);
                pseudo.extend_from_slice(&((data.len() - t) as u32).to_be_bytes());
                pseudo.extend_from_slice(&58u32.to_be_bytes());
                pseudo.extend_from_slice(&data[t..]);
                let icmp_check = ip_checksum(&pseudo);
                data[t + 2..t + 4].copy_from_slice(&icmp_check.to_be_bytes());
                Some(())
            }
            _ => None,
        }
    }
}

pub(super) fn udp_answer(p: Packet, request: &[u8], body: &[u8]) -> Option<Vec<u8>> {
    let src = word(request, p.transport) as u16;
    let dst = word(request, p.transport + 2) as u16;
    match (p.src, p.dst) {
        (IpAddr::V4(a), IpAddr::V4(b)) => Some(build_udp_packet(
            u32::from_ne_bytes(b.octets()),
            dst,
            u32::from_ne_bytes(a.octets()),
            src,
            body,
        )),
        (IpAddr::V6(a), IpAddr::V6(b)) => {
            let len = (8 + body.len()) as u16;
            let mut out = vec![0; 48];
            out[0] = 0x60;
            out[4..6].copy_from_slice(&len.to_be_bytes());
            out[6] = 17;
            out[7] = 64;
            out[8..24].copy_from_slice(&b.octets());
            out[24..40].copy_from_slice(&a.octets());
            out[40..42].copy_from_slice(&dst.to_be_bytes());
            out[42..44].copy_from_slice(&src.to_be_bytes());
            out[44..46].copy_from_slice(&len.to_be_bytes());
            out.extend_from_slice(body);
            let mut pseudo = out[8..40].to_vec();
            pseudo.extend_from_slice(&(len as u32).to_be_bytes());
            pseudo.extend_from_slice(&17u32.to_be_bytes());
            pseudo.extend_from_slice(&out[40..]);
            let sum = ip_checksum(&pseudo);
            out[46..48].copy_from_slice(&if sum == 0 { 65535 } else { sum }.to_be_bytes());
            Some(out)
        }
        _ => None,
    }
}
