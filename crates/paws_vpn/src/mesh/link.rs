//! The local channel carries authenticated snapshots and one IP datagram per
//! record. This file is shared by the Paws and EasyTier release trees.
use std::io;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

pub(super) const MAX: usize = 65535 - 16;
const PROTOCOL: &str = "Noise_NNpsk0_25519_ChaChaPoly_SHA256";

pub(super) struct Link {
    stream: TcpStream,
    transport: snow::TransportState,
    wire: Vec<u8>,
    received: usize,
    output: Vec<u8>,
}

fn invalid<T>(_: T) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "EasyTier link authentication failed",
    )
}

impl Link {
    // Client requests either a read-only snapshot or the VPN data plane.
    pub async fn open(
        mut stream: TcpStream,
        key: &[u8; 32],
        request: Option<bool>,
    ) -> io::Result<(Self, bool)> {
        stream.set_nodelay(true)?;
        let builder = snow::Builder::new(PROTOCOL.parse().map_err(invalid)?)
            .psk(0, key)
            .map_err(invalid)?
            .prologue(b"Paws/EasyTier/2")
            .map_err(invalid)?;
        let mut frame = [0; 128];
        let mut mode = [0; 1];
        let state = if let Some(data) = request {
            let mut s = builder.build_initiator().map_err(invalid)?;
            let len = s
                .write_message(&[u8::from(data)], &mut frame)
                .map_err(invalid)?;
            stream.write_all(&frame[..len]).await?;
            stream.read_exact(&mut frame[..49]).await?;
            if s.read_message(&frame[..49], &mut mode).map_err(invalid)? != 1
                || mode[0] != u8::from(data)
            {
                return Err(invalid(()));
            }
            s
        } else {
            let mut s = builder.build_responder().map_err(invalid)?;
            stream.read_exact(&mut frame[..49]).await?;
            if s.read_message(&frame[..49], &mut mode).map_err(invalid)? != 1 || mode[0] > 1 {
                return Err(invalid(()));
            }
            let len = s.write_message(&mode, &mut frame).map_err(invalid)?;
            stream.write_all(&frame[..len]).await?;
            s
        };
        Ok((
            Self {
                stream,
                transport: state.into_transport_mode().map_err(invalid)?,
                wire: vec![0; 65537],
                received: 0,
                output: vec![0; 65537],
            },
            mode[0] == 1,
        ))
    }

    pub async fn send(&mut self, data: &[u8]) -> io::Result<()> {
        if data.is_empty() || data.len() > MAX {
            return Err(invalid(()));
        }
        let n = self
            .transport
            .write_message(data, &mut self.output[2..])
            .map_err(invalid)?;
        self.output[..2].copy_from_slice(&(n as u16).to_be_bytes());
        self.stream.write_all(&self.output[..2 + n]).await
    }

    // Cancellation-safe under select! even when TCP splits the length field.
    pub async fn recv(&mut self, out: &mut [u8]) -> io::Result<usize> {
        loop {
            let end = if self.received < 2 {
                2
            } else {
                let n = u16::from_be_bytes([self.wire[0], self.wire[1]]) as usize;
                if n <= 16 {
                    return Err(invalid(()));
                }
                n + 2
            };
            if self.received == end {
                self.received = 0;
                return self
                    .transport
                    .read_message(&self.wire[2..end], out)
                    .map_err(invalid);
            }
            let n = self.stream.read(&mut self.wire[self.received..end]).await?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.received += n;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn authenticated_roundtrip_and_wrong_grant() {
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        for valid in [true, false] {
            let address = server.local_addr().unwrap();
            let (client, peer) = tokio::join!(
                async {
                    let s = TcpStream::connect(address).await.unwrap();
                    Link::open(s, &[if valid { 1 } else { 2 }; 32], Some(true)).await
                },
                async { Link::open(server.accept().await.unwrap().0, &[1; 32], None).await }
            );
            if !valid {
                assert!(client.is_err() && peer.is_err());
                continue;
            }
            let (mut a, _) = client.unwrap();
            let (mut b, mode) = peer.unwrap();
            assert!(mode);
            for payload in [b"snapshot".as_slice(), &[42; 1500]] {
                a.send(payload).await.unwrap();
                let mut buf = vec![0; 65536];
                let n = b.recv(&mut buf).await.unwrap();
                assert_eq!(&buf[..n], payload);
            }
        }
    }
}
