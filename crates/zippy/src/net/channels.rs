use alloc::vec::Vec;

use embassy_net::{
    IpAddress, Stack,
    tcp::{TcpSocket, TcpWriter},
};
use esp_alloc::EspHeap;

use super::*;
use crate::PSRAM_HEAP;

const UDP_BYTES: usize = 100 * 1024;
const UDP_DATAGRAMS: usize = 100;

#[derive(bon::Builder)]
pub(super) struct Channels {
    pub(super) stack: Stack<'static>,
    pub(super) ip: IpAddress,
    pub(super) tcp_port: u16,
    #[builder(default = [0u8; 128])]
    pub(super) rx: [u8; 128],
    #[builder(default = [0u8; 128])]
    pub(super) tx: [u8; 128],
    pub(super) udp_port: u16,
    pub(super) udp_channels: UdpChannels,
    pub(super) udp_host: CString,
}

impl Channels {
    pub fn new_addr(
        &mut self,
        ip: IpAddress,
        tcp_port: Option<u16>,
        udp_port: Option<u16>,
        udp_host: CString,
    ) {
        self.ip = ip;
        self.tcp_port = tcp_port.unwrap_or(self.tcp_port);
        self.udp_port = udp_port.unwrap_or(self.udp_port);
        self.udp_host = udp_host;
    }
}

pub(super) struct TcpChannels<'a> {
    pub(super) actions: ActionStream<'a>,
    pub(super) write: TcpWriter<'a>,
}

impl<'a> TcpChannels<'a> {
    pub(super) fn new(socket: &'a mut TcpSocket) -> Self {
        let (read, write) = socket.split();
        Self { actions: ActionStream::new_embedded(read), write }
    }
}

pub(super) struct UdpChannels {
    pub(super) rx_meta: [PacketMetadata; UDP_DATAGRAMS],
    pub(super) tx_meta: [PacketMetadata; UDP_DATAGRAMS],
    pub(super) rx: Vec<u8, &'static EspHeap>,
    pub(super) tx: Vec<u8, &'static EspHeap>,
}

impl UdpChannels {
    pub(super) fn new() -> Self {
        let mut rx = Vec::with_capacity_in(UDP_BYTES, &PSRAM_HEAP);
        rx.resize(UDP_BYTES, 0);
        let mut tx = Vec::with_capacity_in(UDP_BYTES, &PSRAM_HEAP);
        tx.resize(UDP_BYTES, 0);
        Self {
            rx_meta: [PacketMetadata::EMPTY; UDP_DATAGRAMS],
            tx_meta: [PacketMetadata::EMPTY; UDP_DATAGRAMS],
            rx,
            tx,
        }
    }
}
