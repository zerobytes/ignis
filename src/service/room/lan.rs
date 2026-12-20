//! Optional LAN visibility. Passive discovery never dials a peer.
use super::Invite;
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    net::{Ipv4Addr, UdpSocket},
    time::{Duration, Instant},
};

const PORT: u16 = 48591;
const LIMIT: usize = 1400;
pub(super) struct Beacon {
    socket: UdpSocket,
    next: Instant,
}
impl Beacon {
    pub fn new(ip: Ipv4Addr) -> Result<Self> {
        ensure!(
            ip.is_private() || ip.is_link_local(),
            "Visibilidade LAN requer um IPv4 local"
        );
        let socket = UdpSocket::bind((ip, 0))?;
        socket.set_nonblocking(true)?;
        socket.set_broadcast(true)?;
        Ok(Self {
            socket,
            next: Instant::now(),
        })
    }
    pub fn publish(&mut self, code: &str) -> Result<()> {
        let now = Instant::now();
        if now >= self.next {
            self.next = now + Duration::from_secs(2);
            ensure!(
                code.len() <= LIMIT,
                "Convite grande demais para a rede local"
            );
            self.socket
                .send_to(code.as_bytes(), (Ipv4Addr::BROADCAST, PORT))?;
        }
        Ok(())
    }
}
#[derive(Default)]
pub(super) struct Browser {
    scan: Option<(UdpSocket, Instant)>,
    pub rooms: Vec<Value>,
}
impl Browser {
    pub fn start(&mut self) -> Result<()> {
        if self.scan.is_some() {
            return Ok(());
        }
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT))?;
        socket.set_nonblocking(true)?;
        self.rooms.clear();
        self.scan = Some((socket, Instant::now() + Duration::from_secs(5)));
        Ok(())
    }
    pub fn busy(&self) -> bool {
        self.scan.is_some()
    }
    pub fn poll(&mut self) {
        let Some((socket, end)) = &self.scan else {
            return;
        };
        if Instant::now() >= *end {
            self.scan = None;
            return;
        }
        let mut buf = [0; LIMIT + 1];
        for _ in 0..8 {
            let Ok((len, source)) = socket.recv_from(&mut buf) else {
                break;
            };
            if len > LIMIT || self.rooms.len() >= 32 {
                continue;
            }
            let Ok(code) = std::str::from_utf8(&buf[..len]) else {
                continue;
            };
            let Ok(i) = Invite::parse(code) else { continue };
            if source.ip() != i.address.ip() || self.rooms.iter().any(|r| r["invite"] == code) {
                continue;
            }
            let std::net::IpAddr::V4(ip) = source.ip() else {
                continue;
            };
            if ip.is_private() || ip.is_link_local() {
                self.rooms
                    .push(json!({"name":i.name,"address":i.address,"invite":code}));
            }
        }
    }
}
