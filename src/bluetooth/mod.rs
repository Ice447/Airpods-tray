// SPDX-License-Identifier: GPL-3.0-or-later
//! BlueZ D-Bus discovery and asynchronous Linux L2CAP (`PSM 0x1001`) transport
//! for Apple AirPods Pro 2.

use crate::protocol::aacp::{
    self, AACP_PSM, AacpEvent, FEATURE_FLAGS_PACKET, HANDSHAKE_PACKET, NoiseControlMode,
    REQUEST_NOTIFICATIONS_PACKET,
};
use futures_util::StreamExt;
use std::collections::HashMap;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::Duration;
use tokio::io::unix::AsyncFd;
use tokio::sync::mpsc;
use tokio::time::{sleep, timeout};
use tracing::{debug, info, warn};
use zbus::zvariant::{OwnedObjectPath, OwnedValue};
use zbus::{Connection, MatchRule, MessageStream};

/// Apple proprietary AirPods AACP service UUID advertised via BlueZ.
const AIRPODS_UUID: &str = "74ec2172-0bad-4d01-8f77-997b2be0722a";
/// Apple Bluetooth SIG company ID used in BlueZ `Modalias`.
const APPLE_MODALIAS_PREFIX: &str = "bluetooth:v004Cp";

const AF_BLUETOOTH: libc::c_int = 31;
const BTPROTO_L2CAP: libc::c_int = 0;
const BDADDR_BREDR: u8 = 0;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const INIT_STEP_DELAY: Duration = Duration::from_millis(250);
const MAX_BACKOFF: Duration = Duration::from_secs(30);

/// Matches the Linux kernel `struct sockaddr_l2` ABI (`<bluetooth/l2cap.h>`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct SockAddrL2 {
    l2_family: libc::sa_family_t,
    l2_psm: u16,
    l2_bdaddr: [u8; 6],
    l2_cid: u16,
    l2_bdaddr_type: u8,
}

/// Discovered AirPods Bluetooth device metadata from BlueZ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AirPodsDeviceInfo {
    pub address: String,
    pub name: String,
}

/// Outbound commands sent from the UI to the active Bluetooth worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BluetoothCommand {
    SetNoiseControl(NoiseControlMode),
}

/// High-level events pushed from the Bluetooth worker to the COSMIC applet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BluetoothEvent {
    Connected(AirPodsDeviceInfo),
    Disconnected,
    Aacp(AacpEvent),
    Error(String),
}

/// Spawns the long-lived Bluetooth discovery + L2CAP AACP loop.
pub async fn run_worker(
    event_tx: mpsc::Sender<BluetoothEvent>,
    mut cmd_rx: mpsc::Receiver<BluetoothCommand>,
) {
    let mut backoff = Duration::from_secs(2);

    loop {
        let connection = match Connection::system().await {
            Ok(conn) => conn,
            Err(err) => {
                warn!(%err, "failed to connect to system D-Bus");
                let _ = event_tx
                    .send(BluetoothEvent::Error(format!("System D-Bus error: {err}")))
                    .await;
                sleep(backoff).await;
                backoff = (backoff * 2).min(MAX_BACKOFF);
                continue;
            }
        };

        let device = match find_connected_airpods(&connection).await {
            Ok(Some(dev)) => {
                backoff = Duration::from_secs(2);
                dev
            }
            Ok(None) => {
                debug!("no connected AirPods found; waiting for BlueZ changes");
                wait_for_bluez_change(&connection).await;
                continue;
            }
            Err(err) => {
                warn!(%err, "failed to query BlueZ devices");
                sleep(backoff).await;
                backoff = (backoff * 2).min(MAX_BACKOFF);
                continue;
            }
        };

        info!(
            address = %device.address,
            name = %device.name,
            "connected AirPods detected; opening AACP L2CAP channel"
        );

        match connect_l2cap(&device.address, AACP_PSM).await {
            Ok(socket) => {
                let _ = event_tx.send(BluetoothEvent::Connected(device)).await;
                if let Err(err) = run_session(socket, &event_tx, &mut cmd_rx).await {
                    warn!(%err, "AACP session ended with error");
                }
                let _ = event_tx.send(BluetoothEvent::Disconnected).await;
                // Brief pause before attempting rediscovery to avoid tight loops on flap.
                sleep(Duration::from_secs(2)).await;
            }
            Err(err) => {
                warn!(%err, address = %device.address, "failed to open L2CAP channel");
                let _ = event_tx
                    .send(BluetoothEvent::Error(format!(
                        "L2CAP connect failed: {err}"
                    )))
                    .await;
                sleep(backoff).await;
                backoff = (backoff * 2).min(MAX_BACKOFF);
            }
        }
    }
}

async fn run_session(
    socket: L2capSeqPacket,
    event_tx: &mpsc::Sender<BluetoothEvent>,
    cmd_rx: &mut mpsc::Receiver<BluetoothCommand>,
) -> io::Result<()> {
    socket.send(&HANDSHAKE_PACKET).await?;
    sleep(INIT_STEP_DELAY).await;
    socket.send(&FEATURE_FLAGS_PACKET).await?;
    sleep(INIT_STEP_DELAY).await;
    socket.send(&REQUEST_NOTIFICATIONS_PACKET).await?;
    info!("AACP handshake and notification subscription sent");

    let mut buf = vec![0u8; 1024];

    loop {
        tokio::select! {
            recv = socket.recv(&mut buf) => {
                let n = recv?;
                if n == 0 {
                    info!("AirPods closed AACP L2CAP channel");
                    return Ok(());
                }
                let data = &buf[..n];
                if let Some(event) = aacp::parse_packet(data) {
                    debug!(?event, "received AACP event");
                    if event_tx.send(BluetoothEvent::Aacp(event)).await.is_err() {
                        return Ok(());
                    }
                } else {
                    debug!(len = n, "ignoring unhandled AACP frame");
                }
            }
            maybe_cmd = cmd_rx.recv() => {
                match maybe_cmd {
                    Some(BluetoothCommand::SetNoiseControl(mode)) => {
                        info!(?mode, "sending noise control command");
                        if mode == NoiseControlMode::Off {
                            // AirPods Pro 2 ignore ListeningMode::Off unless AllowOffOption (0x34) is enabled.
                            let allow_off = aacp::build_allow_off_command(true);
                            socket.send(&allow_off).await?;
                            sleep(Duration::from_millis(100)).await;
                        }
                        let packet = aacp::build_noise_control_command(mode);
                        socket.send(&packet).await?;
                    }
                    None => {
                        return Ok(());
                    }
                }
            }
        }
    }
}

async fn find_connected_airpods(
    connection: &Connection,
) -> zbus::Result<Option<AirPodsDeviceInfo>> {
    let proxy = zbus::Proxy::new(
        connection,
        "org.bluez",
        "/",
        "org.freedesktop.DBus.ObjectManager",
    )
    .await?;

    type InterfacesMap = HashMap<String, HashMap<String, OwnedValue>>;
    let objects: HashMap<OwnedObjectPath, InterfacesMap> =
        proxy.call("GetManagedObjects", &()).await?;

    for interfaces in objects.values() {
        let Some(props) = interfaces.get("org.bluez.Device1") else {
            continue;
        };

        let connected = props
            .get("Connected")
            .and_then(|v| bool::try_from(v).ok())
            .unwrap_or(false);
        if !connected {
            continue;
        }

        let Some(address) = props
            .get("Address")
            .and_then(|v| <&str>::try_from(v).ok())
            .map(str::to_owned)
        else {
            continue;
        };

        let name = props
            .get("Alias")
            .or_else(|| props.get("Name"))
            .and_then(|v| <&str>::try_from(v).ok())
            .unwrap_or("AirPods")
            .to_owned();

        let uuids: Vec<String> = props
            .get("UUIDs")
            .and_then(|v| Vec::<String>::try_from(v.clone()).ok())
            .unwrap_or_default();

        let modalias = props
            .get("Modalias")
            .and_then(|v| <&str>::try_from(v).ok())
            .unwrap_or_default();

        if is_airpods_device(&name, &uuids, modalias) {
            return Ok(Some(AirPodsDeviceInfo { address, name }));
        }
    }

    Ok(None)
}

fn is_airpods_device(name: &str, uuids: &[String], modalias: &str) -> bool {
    let has_aacp_uuid = uuids.iter().any(|u| u.eq_ignore_ascii_case(AIRPODS_UUID));
    if has_aacp_uuid {
        return true;
    }
    let is_apple = modalias.starts_with(APPLE_MODALIAS_PREFIX);
    is_apple && name.to_ascii_lowercase().contains("airpods")
}

async fn wait_for_bluez_change(connection: &Connection) {
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.bluez")
        .ok()
        .map(zbus::match_rule::Builder::build);

    let Some(rule) = rule else {
        sleep(Duration::from_secs(5)).await;
        return;
    };

    let Ok(mut stream) = MessageStream::for_match_rule(rule, connection, Some(8)).await else {
        sleep(Duration::from_secs(5)).await;
        return;
    };

    // Wait for any BlueZ signal (or periodically recheck as a safety net).
    let _ = timeout(Duration::from_secs(30), stream.next()).await;
}

/// Parses a colon-separated MAC address (`AA:BB:CC:DD:EE:FF`) into Linux
/// Bluetooth little-endian byte order.
fn parse_bdaddr(addr: &str) -> io::Result<[u8; 6]> {
    let mut parts = addr.split(':');
    let mut bytes = [0u8; 6];
    for slot in bytes.iter_mut().rev() {
        let part = parts.next().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("invalid Bluetooth address: {addr}"),
            )
        })?;
        *slot = u8::from_str_radix(part, 16).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("invalid Bluetooth address byte: {part}"),
            )
        })?;
    }
    if parts.next().is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid Bluetooth address: {addr}"),
        ));
    }
    Ok(bytes)
}

/// Async wrapper around a non-blocking Linux `BTPROTO_L2CAP` `SOCK_SEQPACKET` fd.
struct L2capSeqPacket {
    inner: AsyncFd<OwnedFd>,
}

impl L2capSeqPacket {
    async fn send(&self, data: &[u8]) -> io::Result<usize> {
        loop {
            let mut guard = self.inner.writable().await?;
            match guard.try_io(|inner| {
                let fd = inner.get_ref().as_raw_fd();
                // SAFETY: `fd` is a valid open socket owned by `OwnedFd`, and `data`
                // points to a live initialized slice of length `data.len()`.
                let ret = unsafe {
                    libc::send(
                        fd,
                        data.as_ptr().cast::<libc::c_void>(),
                        data.len(),
                        libc::MSG_NOSIGNAL,
                    )
                };
                if ret < 0 {
                    Err(io::Error::last_os_error())
                } else {
                    #[allow(clippy::cast_sign_loss)]
                    Ok(ret as usize)
                }
            }) {
                Ok(res) => return res,
                Err(_would_block) => continue,
            }
        }
    }

    async fn recv(&self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            let mut guard = self.inner.readable().await?;
            match guard.try_io(|inner| {
                let fd = inner.get_ref().as_raw_fd();
                // SAFETY: `fd` is a valid open socket owned by `OwnedFd`, and `buf`
                // points to writable memory of length `buf.len()`.
                let ret = unsafe {
                    libc::recv(fd, buf.as_mut_ptr().cast::<libc::c_void>(), buf.len(), 0)
                };
                if ret < 0 {
                    Err(io::Error::last_os_error())
                } else {
                    #[allow(clippy::cast_sign_loss)]
                    Ok(ret as usize)
                }
            }) {
                Ok(res) => return res,
                Err(_would_block) => continue,
            }
        }
    }
}

async fn connect_l2cap(addr: &str, psm: u16) -> io::Result<L2capSeqPacket> {
    let bdaddr = parse_bdaddr(addr)?;

    // SAFETY: Creating a Bluetooth L2CAP seqpacket socket with no pointer arguments.
    let raw_fd = unsafe {
        libc::socket(
            AF_BLUETOOTH,
            libc::SOCK_SEQPACKET | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
            BTPROTO_L2CAP,
        )
    };
    if raw_fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `raw_fd` was just returned by `socket()` and is exclusively owned here.
    let owned = unsafe { OwnedFd::from_raw_fd(raw_fd) };

    let sockaddr = SockAddrL2 {
        l2_family: AF_BLUETOOTH as libc::sa_family_t,
        l2_psm: psm.to_le(),
        l2_bdaddr: bdaddr,
        l2_cid: 0,
        l2_bdaddr_type: BDADDR_BREDR,
    };

    // SAFETY: `owned` is a valid L2CAP socket and `sockaddr` matches `sockaddr_l2`.
    let ret = unsafe {
        libc::connect(
            owned.as_raw_fd(),
            std::ptr::addr_of!(sockaddr).cast::<libc::sockaddr>(),
            std::mem::size_of::<SockAddrL2>() as libc::socklen_t,
        )
    };

    // SAFETY: `owned` is an exclusively owned `OwnedFd` whose file descriptor
    // remains valid and open for the entire lifetime of the returned `AsyncFd`.
    let async_fd = unsafe { AsyncFd::register(owned) }.map_err(|err| err.into_parts().1)?;

    if ret < 0 {
        let err = io::Error::last_os_error();
        if err.raw_os_error() != Some(libc::EINPROGRESS) {
            return Err(err);
        }

        // Wait for non-blocking connect completion and inspect SO_ERROR.
        let _ready = timeout(CONNECT_TIMEOUT, async_fd.writable())
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "L2CAP connect timed out"))??;

        let mut so_error: libc::c_int = 0;
        let mut optlen = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
        // SAFETY: `async_fd` owns a valid socket fd; `so_error` and `optlen` are valid stack pointers.
        let gs_ret = unsafe {
            libc::getsockopt(
                async_fd.get_ref().as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_ERROR,
                std::ptr::addr_of_mut!(so_error).cast::<libc::c_void>(),
                std::ptr::addr_of_mut!(optlen),
            )
        };
        if gs_ret < 0 {
            return Err(io::Error::last_os_error());
        }
        if so_error != 0 {
            return Err(io::Error::from_raw_os_error(so_error));
        }
    }

    Ok(L2capSeqPacket { inner: async_fd })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bdaddr_in_little_endian_order() {
        let parsed = parse_bdaddr("AA:BB:CC:DD:EE:FF").expect("valid mac");
        assert_eq!(parsed, [0xFF, 0xEE, 0xDD, 0xCC, 0xBB, 0xAA]);
    }

    #[test]
    fn rejects_invalid_bdaddr() {
        assert!(parse_bdaddr("AA:BB:CC:DD:EE").is_err());
        assert!(parse_bdaddr("AA:BB:CC:DD:EE:FF:00").is_err());
        assert!(parse_bdaddr("ZZ:BB:CC:DD:EE:FF").is_err());
    }

    #[test]
    fn detects_airpods_by_uuid_or_modalias() {
        assert!(is_airpods_device(
            "My Headphones",
            &[AIRPODS_UUID.to_uppercase()],
            ""
        ));
        assert!(is_airpods_device(
            "AirPods Pro - Find My",
            &[],
            "bluetooth:v004Cp2027d215C"
        ));
        assert!(!is_airpods_device(
            "Generic Mouse",
            &[],
            "bluetooth:v0000p0000d0000"
        ));
    }
}
