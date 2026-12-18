use std::ffi::CStr;
use std::io;
use std::net::SocketAddr;
use std::ptr;
use std::time::Duration;

use rustix::event::PollFlags;
use rustix::fd::OwnedFd;
use rustix::io::{Errno, ioctl_fionbio, retry_on_intr};
use rustix::net::addr::SocketAddrStorage;
use rustix::net::sockopt::{Timeout, set_socket_reuseaddr, set_socket_timeout, socket_error};
use rustix::net::{AddressFamily, RecvFlags, SendFlags, SocketAddrAny, SocketType, bind, recv, recvfrom, send, sendto};

use super::{NUL, ready, terminated};
use crate::calls::{elapsed, uptime};

const WAITING: i32 = 128;
const MOST: usize = i32::MAX as usize;
#[cfg(not(target_os = "macos"))]
const QUIETLY: SendFlags = SendFlags::NOSIGNAL;
#[cfg(target_os = "macos")]
const QUIETLY: SendFlags = SendFlags::empty();

#[repr(transparent)]
pub(crate) struct Socket(OwnedFd);

fn addressed(address: SocketAddrAny) -> Option<SocketAddr> {
    SocketAddr::try_from(address).ok()
}

impl Socket {
    fn made(address: &SocketAddr, kind: SocketType) -> io::Result<Self> {
        let family = if address.is_ipv4() { AddressFamily::INET } else { AddressFamily::INET6 };
        #[cfg(not(target_os = "macos"))]
        let socket = rustix::net::socket_with(family, kind, rustix::net::SocketFlags::CLOEXEC, None)?;
        #[cfg(target_os = "macos")]
        let socket = closed_on_start(rustix::net::socket(family, kind, None)?)?;
        #[cfg(any(target_os = "macos", target_os = "freebsd", target_os = "netbsd"))]
        rustix::net::sockopt::set_socket_nosigpipe(&socket, true)?;
        Ok(Self(socket))
    }

    pub(crate) fn connect(address: &SocketAddr, within: Duration) -> io::Result<Self> {
        let Self(socket) = Self::made(address, SocketType::STREAM)?;
        ioctl_fionbio(&socket, true)?;
        let connected = rustix::net::connect(&socket, address);
        ioctl_fionbio(&socket, false)?;
        match connected {
            Err(Errno::INPROGRESS | Errno::INTR) => {
                let (started, mut happened) = (uptime(), PollFlags::empty());
                while happened.is_empty() {
                    let left = within.saturating_sub(elapsed(started));
                    if left.is_zero() {
                        return Err(io::Error::new(io::ErrorKind::TimedOut, "connection timed out"));
                    }
                    happened = ready(&socket, PollFlags::OUT, left)?;
                }
                if happened.intersects(PollFlags::HUP | PollFlags::ERR) {
                    socket_error(&socket)??;
                    return Err(io::Error::other("no error set after POLLHUP"));
                }
            }
            connected => connected?,
        }
        socket_error(&socket)??;
        rustix::net::getpeername(&socket)?;
        Ok(Self(socket))
    }

    pub(crate) fn listen(address: &SocketAddr) -> io::Result<Self> {
        let Self(socket) = Self::made(address, SocketType::STREAM)?;
        set_socket_reuseaddr(&socket, true)?;
        bind(&socket, address)?;
        rustix::net::listen(&socket, WAITING)?;
        ioctl_fionbio(&socket, true)?;
        Ok(Self(socket))
    }

    pub(crate) fn udp(address: &SocketAddr) -> io::Result<Self> {
        let Self(socket) = Self::made(address, SocketType::DGRAM)?;
        bind(&socket, address)?;
        Ok(Self(socket))
    }

    pub(crate) fn asked(&self, within: Duration) -> io::Result<()> {
        ready(&self.0, PollFlags::IN, within).map(drop)
    }

    pub(crate) fn accept(&self) -> io::Result<Self> {
        #[cfg(not(target_os = "macos"))]
        let socket = retry_on_intr(|| rustix::net::accept_with(&self.0, rustix::net::SocketFlags::CLOEXEC))?;
        #[cfg(target_os = "macos")]
        let socket = closed_on_start(retry_on_intr(|| rustix::net::accept(&self.0))?)?;
        ioctl_fionbio(&socket, false)?;
        Ok(Self(socket))
    }

    pub(crate) fn limit_reads(&self, within: Duration) -> io::Result<()> {
        Ok(set_socket_timeout(&self.0, Timeout::Recv, Some(within))?)
    }

    pub(crate) fn limit_writes(&self, within: Duration) -> io::Result<()> {
        Ok(set_socket_timeout(&self.0, Timeout::Send, Some(within))?)
    }

    pub(crate) fn local(&self) -> Option<SocketAddr> {
        rustix::net::getsockname(&self.0).ok().and_then(addressed)
    }

    pub(crate) fn peer(&self) -> Option<SocketAddr> {
        rustix::net::getpeername(&self.0).ok().flatten().and_then(addressed)
    }

    pub(crate) fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        Ok(recv(&self.0, into, RecvFlags::empty())?.0)
    }

    pub(crate) fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        Ok(send(&self.0, &bytes[..bytes.len().min(MOST)], QUIETLY)?)
    }

    pub(crate) fn send_to(&self, bytes: &[u8], address: &SocketAddr) -> io::Result<()> {
        if bytes.len() > MOST {
            return Err(Errno::MSGSIZE.into());
        }
        sendto(&self.0, bytes, QUIETLY, address)?;
        Ok(())
    }

    pub(crate) fn receive_from(&self, into: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        let (read, _, address) = recvfrom(&self.0, into, RecvFlags::empty())?;
        Ok((read, address.and_then(addressed).ok_or(Errno::AFNOSUPPORT)?))
    }
}

pub(crate) fn resolve(host: &str) -> io::Result<Vec<SocketAddr>> {
    let host = terminated(host.as_bytes(), NUL)?;
    let hints = libc::addrinfo {
        ai_flags: 0,
        ai_family: libc::AF_UNSPEC,
        ai_socktype: libc::SOCK_STREAM,
        ai_protocol: 0,
        ai_addrlen: 0,
        ai_addr: ptr::null_mut(),
        ai_canonname: ptr::null_mut(),
        ai_next: ptr::null_mut(),
    };
    let mut found = ptr::null_mut();
    let status = unsafe { libc::getaddrinfo(host.as_ptr(), ptr::null(), &raw const hints, &raw mut found) };
    if status != 0 {
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        if super::glibc_version().is_some_and(|version| version < (2, 26)) {
            unsafe { libc::res_init() };
        }
        if status == libc::EAI_SYSTEM {
            return Err(io::Error::last_os_error());
        }
        let reason = unsafe { CStr::from_ptr(libc::gai_strerror(status)) }.to_string_lossy();
        return Err(io::Error::other(format!("failed to lookup address information: {reason}")));
    }
    let (mut addresses, mut entry) = (Vec::new(), found);
    while let Some(each) = unsafe { entry.as_ref() } {
        let address = unsafe { SocketAddrAny::read(each.ai_addr.cast::<SocketAddrStorage>(), each.ai_addrlen) };
        addresses.extend(addressed(address));
        entry = each.ai_next;
    }
    unsafe { libc::freeaddrinfo(found) };
    Ok(addresses)
}

#[cfg(target_os = "macos")]
fn closed_on_start(socket: OwnedFd) -> rustix::io::Result<OwnedFd> {
    rustix::io::ioctl_fioclex(&socket)?;
    Ok(socket)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::net::{Ipv4Addr, SocketAddr};
    use std::thread;
    use std::time::Duration;

    use super::{MOST, Socket};
    use crate::calls::refuse;

    const NOWHERE: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 0);

    #[test]
    fn a_connection_hung_up_with_no_error_says_so() {
        let refused = thread::spawn(|| {
            refuse(libc::SYS_connect, libc::EINPROGRESS);
            Socket::connect(&NOWHERE, Duration::from_secs(10)).err().unwrap().to_string()
        });
        assert_eq!(refused.join().unwrap(), "no error set after POLLHUP");
    }

    #[test]
    fn a_packet_past_any_the_system_takes_is_never_handed_to_it() {
        let refused = thread::spawn(|| {
            let socket = Socket::udp(&NOWHERE).unwrap();
            refuse(libc::SYS_sendto, libc::EIO);
            let sent = |size| socket.send_to(&vec![0; size], &NOWHERE).unwrap_err().raw_os_error();
            (sent(1), sent(MOST + 1))
        });
        assert_eq!(refused.join().unwrap(), (Some(libc::EIO), Some(libc::EMSGSIZE)));
    }
}
