use std::ffi::OsStr;
use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6};
use std::ptr;
use std::time::Duration;

use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
use windows_sys::Win32::Networking::WinSock::{
    ADDRINFOW, AF_INET, AF_INET6, FD_SET, FIONBIO, FreeAddrInfoW, GetAddrInfoW, IN_ADDR, IN_ADDR_0, IN6_ADDR,
    IN6_ADDR_0, INVALID_SOCKET, SIO_TCP_INITIAL_RTO, SO_ERROR, SO_RCVTIMEO, SO_SNDTIMEO, SOCK_DGRAM, SOCK_STREAM,
    SOCKADDR, SOCKADDR_IN, SOCKADDR_IN6, SOCKADDR_IN6_0, SOCKADDR_INET, SOCKET, SOL_SOCKET,
    TCP_INITIAL_RTO_NO_SYN_RETRANSMISSIONS, TCP_INITIAL_RTO_PARAMETERS, TIMEVAL, WSA_FLAG_NO_HANDLE_INHERIT,
    WSA_FLAG_OVERLAPPED, WSADATA, WSAEMSGSIZE, WSAESHUTDOWN, WSAEWOULDBLOCK, WSAGetLastError, WSAIoctl, WSANO_DATA,
    WSASocketW, WSAStartup, accept, bind, closesocket, connect, getpeername, getsockname, getsockopt, ioctlsocket,
    listen, recv, recvfrom, select, send, sendto, setsockopt,
};
use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;

use super::{milliseconds, wide};
use crate::calls::Once;

const WAITING: i32 = 128;
const ADDRESS: i32 = size_of::<SOCKADDR_INET>() as i32;

#[repr(transparent)]
pub(crate) struct Socket(SOCKET);

impl Drop for Socket {
    fn drop(&mut self) {
        unsafe { closesocket(self.0) };
    }
}

fn last_error() -> io::Error {
    io::Error::from_raw_os_error(unsafe { WSAGetLastError() })
}

fn counted(status: i32) -> io::Result<usize> {
    usize::try_from(status).map_err(|_| last_error())
}

fn received(status: i32) -> io::Result<usize> {
    match counted(status) {
        Err(error) if error.raw_os_error() == Some(WSAESHUTDOWN) => Ok(0),
        counted => counted,
    }
}

fn written(address: &SocketAddr) -> SOCKADDR_INET {
    match address {
        SocketAddr::V4(address) => {
            let numbers = IN_ADDR { S_un: IN_ADDR_0 { S_addr: u32::from_ne_bytes(address.ip().octets()) } };
            let port = address.port().to_be();
            SOCKADDR_INET {
                Ipv4: SOCKADDR_IN { sin_family: AF_INET, sin_port: port, sin_addr: numbers, sin_zero: [0; 8] },
            }
        }
        SocketAddr::V6(address) => SOCKADDR_INET {
            Ipv6: SOCKADDR_IN6 {
                sin6_family: AF_INET6,
                sin6_port: address.port().to_be(),
                sin6_flowinfo: address.flowinfo(),
                sin6_addr: IN6_ADDR { u: IN6_ADDR_0 { Byte: address.ip().octets() } },
                Anonymous: SOCKADDR_IN6_0 { sin6_scope_id: address.scope_id() },
            },
        },
    }
}

fn read(address: &SOCKADDR_INET) -> Option<SocketAddr> {
    match unsafe { address.si_family } {
        AF_INET => {
            let held = unsafe { address.Ipv4 };
            let numbers = Ipv4Addr::from(unsafe { held.sin_addr.S_un.S_addr }.to_ne_bytes());
            Some(SocketAddrV4::new(numbers, u16::from_be(held.sin_port)).into())
        }
        AF_INET6 => {
            let held = unsafe { address.Ipv6 };
            let numbers = Ipv6Addr::from(unsafe { held.sin6_addr.u.Byte });
            let scope = unsafe { held.Anonymous.sin6_scope_id };
            Some(SocketAddrV6::new(numbers, u16::from_be(held.sin6_port), held.sin6_flowinfo, scope).into())
        }
        _ => None,
    }
}

fn length(bytes: &[u8]) -> i32 {
    i32::try_from(bytes.len()).unwrap_or(i32::MAX)
}

fn started() {
    static READY: Once<()> = Once::new();
    READY.get(|| {
        let mut data = WSADATA::default();
        let status = unsafe { WSAStartup(0x202, &raw mut data) };
        assert!(status == 0, "the system starts its sockets");
    });
}

pub(crate) fn resolve(host: &str) -> io::Result<Vec<SocketAddr>> {
    if host.is_empty() {
        return Err(io::Error::from_raw_os_error(WSANO_DATA));
    }
    started();
    let host = wide(OsStr::new(host))?;
    let hints = ADDRINFOW { ai_socktype: SOCK_STREAM, ..ADDRINFOW::default() };
    let mut found = ptr::null_mut();
    match unsafe { GetAddrInfoW(host.as_ptr(), ptr::null(), &raw const hints, &raw mut found) } {
        0 => {}
        refused => return Err(io::Error::from_raw_os_error(refused)),
    }
    let (mut addresses, mut entry) = (Vec::new(), found);
    while let Some(each) = unsafe { entry.as_ref() } {
        let mut address = SOCKADDR_INET::default();
        let size = each.ai_addrlen.min(size_of::<SOCKADDR_INET>());
        unsafe { ptr::copy_nonoverlapping(each.ai_addr.cast::<u8>(), (&raw mut address).cast::<u8>(), size) };
        addresses.extend(read(&address));
        entry = each.ai_next;
    }
    unsafe { FreeAddrInfoW(found) };
    Ok(addresses)
}

impl Socket {
    fn made(address: &SocketAddr, kind: i32) -> io::Result<Self> {
        started();
        let family = if address.is_ipv4() { AF_INET } else { AF_INET6 };
        let flags = WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT;
        let socket = unsafe { WSASocketW(family.into(), kind, 0, ptr::null(), 0, flags) };
        if socket == INVALID_SOCKET { Err(last_error()) } else { Ok(Self(socket)) }
    }

    fn wait_for_calls(&self, waits: bool) -> io::Result<()> {
        let mut returns = u32::from(!waits);
        counted(unsafe { ioctlsocket(self.0, FIONBIO, &raw mut returns) }).map(drop)
    }

    fn bind(&self, address: &SocketAddr) -> io::Result<()> {
        let address = written(address);
        counted(unsafe { bind(self.0, (&raw const address).cast(), ADDRESS) }).map(drop)
    }

    fn unretried(&self) {
        static HONORED: Once<bool> = Once::new();
        let honored = HONORED.get(|| {
            let mut version =
                OSVERSIONINFOW { dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32, ..OSVERSIONINFOW::default() };
            let known = unsafe { RtlGetVersion(&raw mut version) } == 0;
            known && (version.dwMajorVersion, version.dwMinorVersion, version.dwBuildNumber) >= (10, 0, 16_299)
        });
        if *honored {
            let retries = TCP_INITIAL_RTO_PARAMETERS {
                MaxSynRetransmissions: TCP_INITIAL_RTO_NO_SYN_RETRANSMISSIONS as u8,
                ..TCP_INITIAL_RTO_PARAMETERS::default()
            };
            let (given, size, mut returned) = ((&raw const retries).cast(), size_of_val(&retries) as u32, 0);
            unsafe {
                WSAIoctl(
                    self.0,
                    SIO_TCP_INITIAL_RTO,
                    given,
                    size,
                    ptr::null_mut(),
                    0,
                    &raw mut returned,
                    ptr::null_mut(),
                    None,
                )
            };
        }
    }

    pub(crate) fn connect(address: &SocketAddr, within: Duration) -> io::Result<Self> {
        let socket = Self::made(address, SOCK_STREAM)?;
        if address.ip().is_loopback() {
            socket.unretried();
        }
        let address = written(address);
        socket.wait_for_calls(false)?;
        let connected = counted(unsafe { connect(socket.0, (&raw const address).cast(), ADDRESS) });
        socket.wait_for_calls(true)?;
        match connected {
            Err(error) if error.raw_os_error() == Some(WSAEWOULDBLOCK) => {
                if !socket.ready(false, within)? {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "connection timed out"));
                }
            }
            connected => drop(connected?),
        }
        let (mut failure, mut size) = (0_i32, size_of::<i32>() as i32);
        let into = (&raw mut failure).cast();
        counted(unsafe { getsockopt(socket.0, SOL_SOCKET, SO_ERROR, into, &raw mut size) })?;
        if failure != 0 {
            return Err(io::Error::from_raw_os_error(failure));
        }
        socket.named(getpeername)?;
        Ok(socket)
    }

    pub(crate) fn listen(address: &SocketAddr) -> io::Result<Self> {
        let socket = Self::made(address, SOCK_STREAM)?;
        socket.bind(address)?;
        counted(unsafe { listen(socket.0, WAITING) })?;
        socket.wait_for_calls(false)?;
        Ok(socket)
    }

    pub(crate) fn udp(address: &SocketAddr) -> io::Result<Self> {
        let socket = Self::made(address, SOCK_DGRAM)?;
        socket.bind(address)?;
        Ok(socket)
    }

    pub(crate) fn asked(&self, within: Duration) -> io::Result<()> {
        self.ready(true, within).map(drop)
    }

    fn ready(&self, reads: bool, within: Duration) -> io::Result<bool> {
        let mut set = FD_SET { fd_count: 1, fd_array: [0; 64] };
        set.fd_array[0] = self.0;
        let mut failing = set;
        let (readable, writable) =
            if reads { (&raw mut set, ptr::null_mut()) } else { (ptr::null_mut(), &raw mut set) };
        let seconds = i32::try_from(within.as_secs()).unwrap_or(i32::MAX);
        let within = TIMEVAL { tv_sec: seconds, tv_usec: within.subsec_micros().cast_signed() };
        counted(unsafe { select(1, readable, writable, &raw mut failing, &raw const within) }).map(|count| count > 0)
    }

    pub(crate) fn accept(&self) -> io::Result<Self> {
        let socket = unsafe { accept(self.0, ptr::null_mut(), ptr::null_mut()) };
        if socket == INVALID_SOCKET {
            return Err(last_error());
        }
        let socket = Self(socket);
        socket.wait_for_calls(true)?;
        Ok(socket)
    }

    fn limit(&self, what: i32, within: Duration) -> io::Result<()> {
        let within = milliseconds(within);
        let (within, size) = ((&raw const within).cast(), size_of::<u32>() as i32);
        counted(unsafe { setsockopt(self.0, SOL_SOCKET, what, within, size) }).map(drop)
    }

    pub(crate) fn limit_reads(&self, within: Duration) -> io::Result<()> {
        self.limit(SO_RCVTIMEO, within)
    }

    pub(crate) fn limit_writes(&self, within: Duration) -> io::Result<()> {
        self.limit(SO_SNDTIMEO, within)
    }

    fn named(
        &self,
        ask: unsafe extern "system" fn(SOCKET, *mut SOCKADDR, *mut i32) -> i32,
    ) -> io::Result<SOCKADDR_INET> {
        let (mut address, mut size) = (SOCKADDR_INET::default(), ADDRESS);
        counted(unsafe { ask(self.0, (&raw mut address).cast(), &raw mut size) })?;
        Ok(address)
    }

    pub(crate) fn local(&self) -> Option<SocketAddr> {
        self.named(getsockname).ok().as_ref().and_then(read)
    }

    pub(crate) fn peer(&self) -> Option<SocketAddr> {
        self.named(getpeername).ok().as_ref().and_then(read)
    }

    pub(crate) fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        let length = length(into);
        received(unsafe { recv(self.0, into.as_mut_ptr(), length, 0) })
    }

    pub(crate) fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        counted(unsafe { send(self.0, bytes.as_ptr(), length(bytes), 0) })
    }

    pub(crate) fn send_to(&self, bytes: &[u8], address: &SocketAddr) -> io::Result<()> {
        let length = i32::try_from(bytes.len()).map_err(|_| io::Error::from_raw_os_error(WSAEMSGSIZE))?;
        let address = written(address);
        let address = (&raw const address).cast();
        counted(unsafe { sendto(self.0, bytes.as_ptr(), length, 0, address, ADDRESS) }).map(drop)
    }

    pub(crate) fn receive_from(&self, into: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        let (mut address, mut size, length) = (SOCKADDR_INET::default(), ADDRESS, length(into));
        let from = (&raw mut address).cast();
        let count = received(unsafe { recvfrom(self.0, into.as_mut_ptr(), length, 0, from, &raw mut size) })?;
        let unnamed = || io::Error::new(io::ErrorKind::InvalidInput, "invalid argument");
        Ok((count, read(&address).ok_or_else(unnamed)?))
    }
}
