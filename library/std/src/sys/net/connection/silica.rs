use super::each_addr;
use crate::ffi::{c_char, c_void};
use crate::io::{self, BorrowedCursor, IoSlice, IoSliceMut};
use crate::net::{
    Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, SocketAddrV4, SocketAddrV6, ToSocketAddrs,
};
use crate::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, IntoRawFd, RawFd};
use crate::sys::fd::FileDesc;
use crate::sys::helpers::run_with_cstr;
use crate::sys::pal::{abi, cvt_errno, unsupported};
use crate::sys::{AsInner, FromInner, IntoInner};
use crate::time::Duration;
use crate::{ptr, vec};

fn addr_family(addr: &SocketAddr) -> i32 {
    match addr {
        SocketAddr::V4(_) => abi::AF_INET,
        SocketAddr::V6(_) => abi::AF_INET6,
    }
}

fn to_sockaddr(addr: &SocketAddr) -> (abi::SockaddrStorage, u32) {
    let mut storage = abi::SockaddrStorage::default();
    match addr {
        SocketAddr::V4(v4) => {
            let sa = abi::SockaddrIn {
                sin_family: abi::AF_INET as u16,
                sin_port: v4.port().to_be(),
                sin_addr: u32::from_ne_bytes(v4.ip().octets()),
            };
            unsafe {
                ptr::copy_nonoverlapping(
                    (&sa as *const abi::SockaddrIn).cast::<u8>(),
                    storage.raw.as_mut_ptr(),
                    size_of::<abi::SockaddrIn>(),
                );
            }
            (storage, size_of::<abi::SockaddrIn>() as u32)
        }
        SocketAddr::V6(v6) => {
            let sa = abi::SockaddrIn6 {
                sin6_family: abi::AF_INET6 as u16,
                sin6_port: v6.port().to_be(),
                sin6_flowinfo: v6.flowinfo().to_be(),
                sin6_addr: v6.ip().octets(),
                sin6_scope_id: v6.scope_id(),
            };
            unsafe {
                ptr::copy_nonoverlapping(
                    (&sa as *const abi::SockaddrIn6).cast::<u8>(),
                    storage.raw.as_mut_ptr(),
                    size_of::<abi::SockaddrIn6>(),
                );
            }
            (storage, size_of::<abi::SockaddrIn6>() as u32)
        }
    }
}

fn from_sockaddr(storage: &abi::SockaddrStorage) -> io::Result<SocketAddr> {
    let family = i32::from(u16::from_ne_bytes([storage.raw[0], storage.raw[1]]));
    if family == abi::AF_INET {
        let sa = unsafe { (storage.raw.as_ptr().cast::<abi::SockaddrIn>()).read_unaligned() };
        let ip = Ipv4Addr::from(sa.sin_addr.to_ne_bytes());
        let port = u16::from_be(sa.sin_port);
        Ok(SocketAddr::V4(SocketAddrV4::new(ip, port)))
    } else if family == abi::AF_INET6 {
        let sa = unsafe { (storage.raw.as_ptr().cast::<abi::SockaddrIn6>()).read_unaligned() };
        let ip = Ipv6Addr::from(sa.sin6_addr);
        let port = u16::from_be(sa.sin6_port);
        Ok(SocketAddr::V6(SocketAddrV6::new(
            ip,
            port,
            u32::from_be(sa.sin6_flowinfo),
            sa.sin6_scope_id,
        )))
    } else {
        Err(io::Error::from_raw_os_error(abi::EAFNOSUPPORT))
    }
}

fn duration_to_timeval(dur: Option<Duration>) -> io::Result<abi::Timeval> {
    match dur {
        None => Ok(abi::Timeval { tv_sec: 0, tv_usec: 0 }),
        Some(d) => {
            if d.as_secs() == 0 && d.subsec_nanos() == 0 {
                return Err(io::const_error!(
                    io::ErrorKind::InvalidInput,
                    "cannot set a 0 duration timeout",
                ));
            }
            let secs = i64::try_from(d.as_secs()).unwrap_or(i64::MAX);
            let mut usec = i64::from(d.subsec_micros());
            if secs == 0 && usec == 0 {
                usec = 1;
            }
            Ok(abi::Timeval { tv_sec: secs, tv_usec: usec })
        }
    }
}

fn timeval_to_duration(tv: abi::Timeval) -> Option<Duration> {
    if tv.tv_sec == 0 && tv.tv_usec == 0 {
        None
    } else if tv.tv_sec < 0 || tv.tv_usec < 0 {
        None
    } else {
        Some(Duration::new(tv.tv_sec as u64, (tv.tv_usec as u32) * 1000))
    }
}

#[derive(Debug)]
pub struct Socket(FileDesc);

impl AsInner<FileDesc> for Socket {
    #[inline]
    fn as_inner(&self) -> &FileDesc {
        &self.0
    }
}

impl IntoInner<FileDesc> for Socket {
    #[inline]
    fn into_inner(self) -> FileDesc {
        self.0
    }
}

impl FromInner<FileDesc> for Socket {
    #[inline]
    fn from_inner(file_desc: FileDesc) -> Self {
        Self(file_desc)
    }
}

impl AsFd for Socket {
    #[inline]
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl AsRawFd for Socket {
    #[inline]
    fn as_raw_fd(&self) -> RawFd {
        self.0.as_raw_fd()
    }
}

impl IntoRawFd for Socket {
    #[inline]
    fn into_raw_fd(self) -> RawFd {
        self.0.into_raw_fd()
    }
}

impl FromRawFd for Socket {
    #[inline]
    unsafe fn from_raw_fd(raw_fd: RawFd) -> Self {
        unsafe { Self(FileDesc::from_raw_fd(raw_fd)) }
    }
}

impl Socket {
    fn fd(&self) -> i32 {
        self.0.as_raw_fd()
    }

    fn new_socket(family: i32, ty: i32, proto: i32) -> io::Result<Socket> {
        let mut fd: i32 = -1;
        cvt_errno(unsafe {
            abi::__silica_sys_socket(family, ty | abi::SOCK_CLOEXEC, proto, &mut fd)
        })?;
        Ok(unsafe { Socket::from_raw_fd(fd) })
    }

    fn new_tcp(family: i32) -> io::Result<Socket> {
        Self::new_socket(family, abi::SOCK_STREAM, abi::IPPROTO_TCP)
    }

    fn new_udp(family: i32) -> io::Result<Socket> {
        Self::new_socket(family, abi::SOCK_DGRAM, abi::IPPROTO_UDP)
    }

    fn duplicate(&self) -> io::Result<Socket> {
        let mut newfd: i32 = -1;
        cvt_errno(unsafe { abi::__silica_sys_dup(self.fd(), abi::O_CLOEXEC, &mut newfd) })?;
        Ok(unsafe { Socket::from_raw_fd(newfd) })
    }

    fn sockname(&self, of_peer: i32) -> io::Result<SocketAddr> {
        let mut storage = abi::SockaddrStorage::default();
        let mut actual: u32 = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_sockname(
                self.fd(),
                storage.raw.as_mut_ptr().cast::<c_void>(),
                storage.raw.len() as u32,
                &mut actual,
                of_peer,
            )
        })?;
        from_sockaddr(&storage)
    }

    fn setsockopt<T>(&self, level: i32, optname: i32, val: T) -> io::Result<()> {
        cvt_errno(unsafe {
            abi::__silica_sys_setsockopt(
                self.fd(),
                level,
                optname,
                (&val as *const T).cast::<c_void>(),
                size_of::<T>() as u32,
            )
        })
    }

    fn getsockopt<T: Default>(&self, level: i32, optname: i32) -> io::Result<T> {
        let mut val = T::default();
        let mut len = size_of::<T>() as u32;
        cvt_errno(unsafe {
            abi::__silica_sys_getsockopt(
                self.fd(),
                level,
                optname,
                (&mut val as *mut T).cast::<c_void>(),
                &mut len,
            )
        })?;
        Ok(val)
    }

    fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        let mut val: i32 = if nonblocking { 1 } else { 0 };
        let mut result: i32 = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_ioctl(
                self.fd(),
                abi::FIONBIO,
                (&mut val as *mut i32).cast::<c_void>(),
                &mut result,
            )
        })
    }

    fn take_error(&self) -> io::Result<Option<io::Error>> {
        let err: i32 = self.getsockopt(abi::SOL_SOCKET, abi::SO_ERROR)?;
        if err == 0 { Ok(None) } else { Ok(Some(io::Error::from_raw_os_error(err))) }
    }

    fn set_ttl(&self, ttl: u32) -> io::Result<()> {
        self.setsockopt(abi::IPPROTO_IP, abi::IP_TTL, ttl as i32)
    }

    fn ttl(&self) -> io::Result<u32> {
        let ttl: i32 = self.getsockopt(abi::IPPROTO_IP, abi::IP_TTL)?;
        Ok(ttl as u32)
    }

    fn set_hop_limit_v6(&self, hop_limit: u8) -> io::Result<()> {
        self.setsockopt(abi::IPPROTO_IPV6, abi::IPV6_UNICAST_HOPS, i32::from(hop_limit))
    }

    fn hop_limit_v6(&self) -> io::Result<u8> {
        let v: i32 = self.getsockopt(abi::IPPROTO_IPV6, abi::IPV6_UNICAST_HOPS)?;
        Ok(v as u8)
    }

    fn set_read_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        let tv = duration_to_timeval(dur)?;
        self.setsockopt(abi::SOL_SOCKET, abi::SO_RCVTIMEO, tv)
    }

    fn set_write_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        let tv = duration_to_timeval(dur)?;
        self.setsockopt(abi::SOL_SOCKET, abi::SO_SNDTIMEO, tv)
    }

    fn read_timeout(&self) -> io::Result<Option<Duration>> {
        let tv: abi::Timeval = self.getsockopt(abi::SOL_SOCKET, abi::SO_RCVTIMEO)?;
        Ok(timeval_to_duration(tv))
    }

    fn write_timeout(&self) -> io::Result<Option<Duration>> {
        let tv: abi::Timeval = self.getsockopt(abi::SOL_SOCKET, abi::SO_SNDTIMEO)?;
        Ok(timeval_to_duration(tv))
    }
}

#[derive(Debug)]
pub struct TcpStream {
    inner: Socket,
}

impl FromInner<Socket> for TcpStream {
    #[inline]
    fn from_inner(socket: Socket) -> TcpStream {
        TcpStream { inner: socket }
    }
}

impl TcpStream {
    pub fn socket(&self) -> &Socket {
        &self.inner
    }

    pub fn into_socket(self) -> Socket {
        self.inner
    }

    pub fn connect<A: ToSocketAddrs>(addr: A) -> io::Result<TcpStream> {
        each_addr(addr, |addr| {
            let (sa, sa_len) = to_sockaddr(addr);
            let sock = Socket::new_tcp(addr_family(addr))?;
            cvt_errno(unsafe {
                abi::__silica_sys_connect(sock.fd(), sa.raw.as_ptr().cast::<c_void>(), sa_len)
            })?;
            Ok(TcpStream { inner: sock })
        })
    }

    pub fn connect_timeout(addr: &SocketAddr, timeout: Duration) -> io::Result<TcpStream> {
        if timeout.is_zero() {
            return Err(io::const_error!(
                io::ErrorKind::InvalidInput,
                "cannot set a 0 duration timeout"
            ));
        }
        let (sa, sa_len) = to_sockaddr(addr);
        let sock = Socket::new_tcp(addr_family(addr))?;
        sock.set_nonblocking(true)?;
        let rc = unsafe {
            abi::__silica_sys_connect(sock.fd(), sa.raw.as_ptr().cast::<c_void>(), sa_len)
        };
        if rc == 0 {
            sock.set_nonblocking(false)?;
            return Ok(TcpStream { inner: sock });
        }
        if rc != abi::EINPROGRESS {
            return Err(io::Error::from_raw_os_error(rc));
        }
        let timeout_ns = i64::try_from(timeout.as_nanos()).unwrap_or(i64::MAX);
        let mut pfd = abi::SilicaPollfdAbi { fd: sock.fd(), events: abi::POLLOUT, revents: 0 };
        let mut ready: i32 = 0;
        cvt_errno(unsafe { abi::__silica_sys_poll(&mut pfd, 1, timeout_ns, &mut ready) })?;
        if ready == 0 {
            return Err(io::Error::from_raw_os_error(abi::ETIMEDOUT));
        }
        if let Some(err) = sock.take_error()? {
            return Err(err);
        }
        sock.set_nonblocking(false)?;
        Ok(TcpStream { inner: sock })
    }

    pub fn set_read_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        self.inner.set_read_timeout(dur)
    }

    pub fn set_write_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        self.inner.set_write_timeout(dur)
    }

    pub fn read_timeout(&self) -> io::Result<Option<Duration>> {
        self.inner.read_timeout()
    }

    pub fn write_timeout(&self) -> io::Result<Option<Duration>> {
        self.inner.write_timeout()
    }

    pub fn peek(&self, buf: &mut [u8]) -> io::Result<usize> {
        let mut n: isize = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_recvfrom(
                self.inner.fd(),
                buf.as_mut_ptr().cast::<c_void>(),
                buf.len(),
                abi::MSG_PEEK,
                ptr::null_mut(),
                ptr::null_mut(),
                &mut n,
            )
        })?;
        Ok(n as usize)
    }

    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        let mut n: isize = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_recvfrom(
                self.inner.fd(),
                buf.as_mut_ptr().cast::<c_void>(),
                buf.len(),
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                &mut n,
            )
        })?;
        Ok(n as usize)
    }

    pub fn read_buf(&self, mut buf: BorrowedCursor<'_, u8>) -> io::Result<()> {
        let cap = buf.capacity();
        let mut n: isize = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_recvfrom(
                self.inner.fd(),
                buf.as_mut().as_mut_ptr().cast::<c_void>(),
                cap,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                &mut n,
            )
        })?;
        unsafe {
            buf.advance(n as usize);
        }
        Ok(())
    }

    pub fn read_vectored(&self, bufs: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        let buf = bufs.iter_mut().find(|b| !b.is_empty()).map_or(&mut [][..], |b| &mut **b);
        self.read(buf)
    }

    pub fn is_read_vectored(&self) -> bool {
        false
    }

    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        let mut n: isize = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_sendto(
                self.inner.fd(),
                buf.as_ptr().cast::<c_void>(),
                buf.len(),
                0,
                ptr::null(),
                0,
                &mut n,
            )
        })?;
        Ok(n as usize)
    }

    pub fn write_vectored(&self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        let buf = bufs.iter().find(|b| !b.is_empty()).map_or(&[][..], |b| &**b);
        self.write(buf)
    }

    pub fn is_write_vectored(&self) -> bool {
        false
    }

    pub fn peer_addr(&self) -> io::Result<SocketAddr> {
        self.inner.sockname(1)
    }

    pub fn socket_addr(&self) -> io::Result<SocketAddr> {
        self.inner.sockname(0)
    }

    pub fn shutdown(&self, how: Shutdown) -> io::Result<()> {
        let how = match how {
            Shutdown::Read => abi::SHUT_RD,
            Shutdown::Write => abi::SHUT_WR,
            Shutdown::Both => abi::SHUT_RDWR,
        };
        cvt_errno(unsafe { abi::__silica_sys_shutdown(self.inner.fd(), how) })
    }

    pub fn duplicate(&self) -> io::Result<TcpStream> {
        Ok(TcpStream { inner: self.inner.duplicate()? })
    }

    pub fn set_linger(&self, linger: Option<Duration>) -> io::Result<()> {
        let l = abi::Linger {
            l_onoff: i32::from(linger.is_some()),
            l_linger: linger.map_or(0, |d| i32::try_from(d.as_secs()).unwrap_or(i32::MAX)),
        };
        self.inner.setsockopt(abi::SOL_SOCKET, abi::SO_LINGER, l)
    }

    pub fn linger(&self) -> io::Result<Option<Duration>> {
        let l: abi::Linger = self.inner.getsockopt(abi::SOL_SOCKET, abi::SO_LINGER)?;
        if l.l_onoff == 0 { Ok(None) } else { Ok(Some(Duration::from_secs(l.l_linger as u64))) }
    }

    pub fn set_keepalive(&self, keepalive: bool) -> io::Result<()> {
        self.inner.setsockopt(abi::SOL_SOCKET, abi::SO_KEEPALIVE, i32::from(keepalive))
    }

    pub fn keepalive(&self) -> io::Result<bool> {
        let v: i32 = self.inner.getsockopt(abi::SOL_SOCKET, abi::SO_KEEPALIVE)?;
        Ok(v != 0)
    }

    pub fn set_nodelay(&self, nodelay: bool) -> io::Result<()> {
        self.inner.setsockopt(abi::IPPROTO_TCP, abi::TCP_NODELAY, i32::from(nodelay))
    }

    pub fn nodelay(&self) -> io::Result<bool> {
        let v: i32 = self.inner.getsockopt(abi::IPPROTO_TCP, abi::TCP_NODELAY)?;
        Ok(v != 0)
    }

    pub fn set_ttl(&self, ttl: u32) -> io::Result<()> {
        self.inner.set_ttl(ttl)
    }

    pub fn ttl(&self) -> io::Result<u32> {
        self.inner.ttl()
    }

    pub fn set_hop_limit_v6(&self, hop_limit: u8) -> io::Result<()> {
        self.inner.set_hop_limit_v6(hop_limit)
    }

    pub fn hop_limit_v6(&self) -> io::Result<u8> {
        self.inner.hop_limit_v6()
    }

    pub fn take_error(&self) -> io::Result<Option<io::Error>> {
        self.inner.take_error()
    }

    pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        self.inner.set_nonblocking(nonblocking)
    }
}

#[derive(Debug)]
pub struct TcpListener {
    inner: Socket,
}

impl FromInner<Socket> for TcpListener {
    #[inline]
    fn from_inner(socket: Socket) -> TcpListener {
        TcpListener { inner: socket }
    }
}

impl TcpListener {
    pub fn socket(&self) -> &Socket {
        &self.inner
    }

    pub fn into_socket(self) -> Socket {
        self.inner
    }

    pub fn bind<A: ToSocketAddrs>(addr: A) -> io::Result<TcpListener> {
        each_addr(addr, |addr| {
            let (sa, sa_len) = to_sockaddr(addr);
            let sock = Socket::new_tcp(addr_family(addr))?;
            let _ = sock.setsockopt(abi::SOL_SOCKET, abi::SO_REUSEADDR, 1i32);
            cvt_errno(unsafe {
                abi::__silica_sys_bind(sock.fd(), sa.raw.as_ptr().cast::<c_void>(), sa_len)
            })?;
            cvt_errno(unsafe { abi::__silica_sys_listen(sock.fd(), 128) })?;
            Ok(TcpListener { inner: sock })
        })
    }

    pub fn socket_addr(&self) -> io::Result<SocketAddr> {
        self.inner.sockname(0)
    }

    pub fn accept(&self) -> io::Result<(TcpStream, SocketAddr)> {
        let mut newfd: i32 = -1;
        let mut storage = abi::SockaddrStorage::default();
        let mut addrlen = storage.raw.len() as u32;
        cvt_errno(unsafe {
            abi::__silica_sys_accept(
                self.inner.fd(),
                &mut newfd,
                storage.raw.as_mut_ptr().cast::<c_void>(),
                &mut addrlen,
                abi::SOCK_CLOEXEC,
            )
        })?;
        let addr = from_sockaddr(&storage)?;
        Ok((TcpStream { inner: unsafe { Socket::from_raw_fd(newfd) } }, addr))
    }

    pub fn duplicate(&self) -> io::Result<TcpListener> {
        Ok(TcpListener { inner: self.inner.duplicate()? })
    }

    pub fn set_ttl(&self, ttl: u32) -> io::Result<()> {
        self.inner.set_ttl(ttl)
    }

    pub fn ttl(&self) -> io::Result<u32> {
        self.inner.ttl()
    }

    pub fn set_hop_limit_v6(&self, hop_limit: u8) -> io::Result<()> {
        self.inner.set_hop_limit_v6(hop_limit)
    }

    pub fn hop_limit_v6(&self) -> io::Result<u8> {
        self.inner.hop_limit_v6()
    }

    pub fn set_only_v6(&self, only_v6: bool) -> io::Result<()> {
        self.inner.setsockopt(abi::IPPROTO_IPV6, abi::IPV6_V6ONLY, i32::from(only_v6))
    }

    pub fn only_v6(&self) -> io::Result<bool> {
        let v: i32 = self.inner.getsockopt(abi::IPPROTO_IPV6, abi::IPV6_V6ONLY)?;
        Ok(v != 0)
    }

    pub fn take_error(&self) -> io::Result<Option<io::Error>> {
        self.inner.take_error()
    }

    pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        self.inner.set_nonblocking(nonblocking)
    }
}

#[derive(Debug)]
pub struct UdpSocket {
    inner: Socket,
}

impl FromInner<Socket> for UdpSocket {
    #[inline]
    fn from_inner(socket: Socket) -> UdpSocket {
        UdpSocket { inner: socket }
    }
}

impl UdpSocket {
    pub fn socket(&self) -> &Socket {
        &self.inner
    }

    pub fn into_socket(self) -> Socket {
        self.inner
    }

    pub fn bind<A: ToSocketAddrs>(addr: A) -> io::Result<UdpSocket> {
        each_addr(addr, |addr| {
            let (sa, sa_len) = to_sockaddr(addr);
            let sock = Socket::new_udp(addr_family(addr))?;
            cvt_errno(unsafe {
                abi::__silica_sys_bind(sock.fd(), sa.raw.as_ptr().cast::<c_void>(), sa_len)
            })?;
            Ok(UdpSocket { inner: sock })
        })
    }

    pub fn peer_addr(&self) -> io::Result<SocketAddr> {
        self.inner.sockname(1)
    }

    pub fn socket_addr(&self) -> io::Result<SocketAddr> {
        self.inner.sockname(0)
    }

    fn recv_from_with_flags(&self, buf: &mut [u8], flags: i32) -> io::Result<(usize, SocketAddr)> {
        let mut storage = abi::SockaddrStorage::default();
        let mut addrlen = storage.raw.len() as u32;
        let mut n: isize = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_recvfrom(
                self.inner.fd(),
                buf.as_mut_ptr().cast::<c_void>(),
                buf.len(),
                flags,
                storage.raw.as_mut_ptr().cast::<c_void>(),
                &mut addrlen,
                &mut n,
            )
        })?;
        let addr = from_sockaddr(&storage)?;
        Ok((n as usize, addr))
    }

    pub fn recv_from(&self, buf: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        self.recv_from_with_flags(buf, 0)
    }

    pub fn peek_from(&self, buf: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        self.recv_from_with_flags(buf, abi::MSG_PEEK)
    }

    pub fn send_to(&self, buf: &[u8], dst: &SocketAddr) -> io::Result<usize> {
        let (sa, sa_len) = to_sockaddr(dst);
        let mut n: isize = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_sendto(
                self.inner.fd(),
                buf.as_ptr().cast::<c_void>(),
                buf.len(),
                0,
                sa.raw.as_ptr().cast::<c_void>(),
                sa_len,
                &mut n,
            )
        })?;
        Ok(n as usize)
    }

    pub fn duplicate(&self) -> io::Result<UdpSocket> {
        Ok(UdpSocket { inner: self.inner.duplicate()? })
    }

    pub fn set_read_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        self.inner.set_read_timeout(dur)
    }

    pub fn set_write_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        self.inner.set_write_timeout(dur)
    }

    pub fn read_timeout(&self) -> io::Result<Option<Duration>> {
        self.inner.read_timeout()
    }

    pub fn write_timeout(&self) -> io::Result<Option<Duration>> {
        self.inner.write_timeout()
    }

    pub fn set_broadcast(&self, _: bool) -> io::Result<()> {
        unsupported()
    }
    pub fn broadcast(&self) -> io::Result<bool> {
        unsupported()
    }
    pub fn set_multicast_loop_v4(&self, _: bool) -> io::Result<()> {
        unsupported()
    }
    pub fn multicast_loop_v4(&self) -> io::Result<bool> {
        unsupported()
    }
    pub fn set_multicast_ttl_v4(&self, _: u32) -> io::Result<()> {
        unsupported()
    }
    pub fn multicast_ttl_v4(&self) -> io::Result<u32> {
        unsupported()
    }
    pub fn set_multicast_loop_v6(&self, _: bool) -> io::Result<()> {
        unsupported()
    }
    pub fn multicast_loop_v6(&self) -> io::Result<bool> {
        unsupported()
    }
    pub fn join_multicast_v4(&self, _: &Ipv4Addr, _: &Ipv4Addr) -> io::Result<()> {
        unsupported()
    }
    pub fn join_multicast_v6(&self, _: &Ipv6Addr, _: u32) -> io::Result<()> {
        unsupported()
    }
    pub fn leave_multicast_v4(&self, _: &Ipv4Addr, _: &Ipv4Addr) -> io::Result<()> {
        unsupported()
    }
    pub fn leave_multicast_v6(&self, _: &Ipv6Addr, _: u32) -> io::Result<()> {
        unsupported()
    }

    pub fn set_ttl(&self, ttl: u32) -> io::Result<()> {
        self.inner.set_ttl(ttl)
    }

    pub fn ttl(&self) -> io::Result<u32> {
        self.inner.ttl()
    }

    pub fn set_hop_limit_v6(&self, hop_limit: u8) -> io::Result<()> {
        self.inner.set_hop_limit_v6(hop_limit)
    }

    pub fn hop_limit_v6(&self) -> io::Result<u8> {
        self.inner.hop_limit_v6()
    }

    pub fn set_multicast_hop_limit_v6(&self, _: u8) -> io::Result<()> {
        unsupported()
    }
    pub fn multicast_hop_limit_v6(&self) -> io::Result<u8> {
        unsupported()
    }

    pub fn take_error(&self) -> io::Result<Option<io::Error>> {
        self.inner.take_error()
    }

    pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        self.inner.set_nonblocking(nonblocking)
    }

    pub fn recv(&self, buf: &mut [u8]) -> io::Result<usize> {
        let mut n: isize = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_recvfrom(
                self.inner.fd(),
                buf.as_mut_ptr().cast::<c_void>(),
                buf.len(),
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                &mut n,
            )
        })?;
        Ok(n as usize)
    }

    pub fn peek(&self, buf: &mut [u8]) -> io::Result<usize> {
        let mut n: isize = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_recvfrom(
                self.inner.fd(),
                buf.as_mut_ptr().cast::<c_void>(),
                buf.len(),
                abi::MSG_PEEK,
                ptr::null_mut(),
                ptr::null_mut(),
                &mut n,
            )
        })?;
        Ok(n as usize)
    }

    pub fn send(&self, buf: &[u8]) -> io::Result<usize> {
        let mut n: isize = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_sendto(
                self.inner.fd(),
                buf.as_ptr().cast::<c_void>(),
                buf.len(),
                0,
                ptr::null(),
                0,
                &mut n,
            )
        })?;
        Ok(n as usize)
    }

    pub fn connect<A: ToSocketAddrs>(&self, addr: A) -> io::Result<()> {
        each_addr(addr, |addr| {
            let (sa, sa_len) = to_sockaddr(addr);
            cvt_errno(unsafe {
                abi::__silica_sys_connect(self.inner.fd(), sa.raw.as_ptr().cast::<c_void>(), sa_len)
            })
        })
    }
}

pub struct LookupHost {
    iter: vec::IntoIter<SocketAddr>,
}

impl Iterator for LookupHost {
    type Item = SocketAddr;
    fn next(&mut self) -> Option<SocketAddr> {
        self.iter.next()
    }
}

pub fn lookup_host(host: &str, port: u16) -> io::Result<LookupHost> {
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        return Ok(LookupHost {
            iter: vec![SocketAddr::V4(SocketAddrV4::new(ip, port))].into_iter(),
        });
    }
    if let Ok(ip) = host.parse::<Ipv6Addr>() {
        return Ok(LookupHost {
            iter: vec![SocketAddr::V6(SocketAddrV6::new(ip, port, 0, 0))].into_iter(),
        });
    }
    run_with_cstr(host.as_bytes(), &|chost| {
        let mut addrs = [abi::SilicaDnsAddrAbi::default(); 16];
        let mut count: usize = 0;
        let rc = unsafe {
            abi::__silica_sys_dns_lookup_v2(
                chost.as_ptr() as *const c_char,
                abi::AF_UNSPEC,
                addrs.as_mut_ptr(),
                addrs.len(),
                &mut count,
            )
        };
        if rc == abi::EACCES && host.eq_ignore_ascii_case("localhost") {
            // Even without `net:dns`, `localhost` is an in-machine loopback name.
            return Ok(LookupHost {
                iter: vec![
                    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)),
                    SocketAddr::V6(SocketAddrV6::new(Ipv6Addr::LOCALHOST, port, 0, 0)),
                ]
                .into_iter(),
            });
        }
        cvt_errno(rc)?;
        let out: Vec<SocketAddr> = addrs[..count.min(addrs.len())]
            .iter()
            .map(|a| {
                if a.v6 != 0 {
                    SocketAddr::V6(SocketAddrV6::new(Ipv6Addr::from(a.addr), port, 0, 0))
                } else {
                    SocketAddr::V4(SocketAddrV4::new(
                        Ipv4Addr::new(a.addr[0], a.addr[1], a.addr[2], a.addr[3]),
                        port,
                    ))
                }
            })
            .collect();
        Ok(LookupHost { iter: out.into_iter() })
    })
}
