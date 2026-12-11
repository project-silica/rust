use super::each_addr;
use crate::ffi::{c_char, c_void};
use crate::io::{self, BorrowedCursor, IoSlice, IoSliceMut};
use crate::net::{Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, SocketAddrV4, ToSocketAddrs};
use crate::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, IntoRawFd, RawFd};
use crate::sys::fd::FileDesc;
use crate::sys::helpers::run_with_cstr;
use crate::sys::pal::{abi, cvt_errno, unsupported};
use crate::sys::{AsInner, FromInner, IntoInner};
use crate::time::Duration;
use crate::{ptr, vec};

fn to_sockaddr_in(addr: &SocketAddr) -> io::Result<abi::SockaddrIn> {
    match addr {
        SocketAddr::V4(v4) => Ok(abi::SockaddrIn {
            sin_family: abi::AF_INET as u16,
            sin_port: v4.port().to_be(),
            sin_addr: u32::from_ne_bytes(v4.ip().octets()),
            sin_zero: [0; 8],
        }),
        SocketAddr::V6(_) => Err(io::Error::from_raw_os_error(abi::EAFNOSUPPORT)),
    }
}

fn from_sockaddr_in(sa: &abi::SockaddrIn) -> io::Result<SocketAddr> {
    if i32::from(sa.sin_family) != abi::AF_INET {
        return Err(io::Error::from_raw_os_error(abi::EAFNOSUPPORT));
    }
    let ip = Ipv4Addr::from(sa.sin_addr.to_ne_bytes());
    let port = u16::from_be(sa.sin_port);
    Ok(SocketAddr::V4(SocketAddrV4::new(ip, port)))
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

    fn new_tcp() -> io::Result<Socket> {
        let mut fd: i32 = -1;
        cvt_errno(unsafe {
            abi::__silica_sys_socket(
                abi::AF_INET,
                abi::SOCK_STREAM | abi::SOCK_CLOEXEC,
                abi::IPPROTO_TCP,
                &mut fd,
            )
        })?;
        Ok(unsafe { Socket::from_raw_fd(fd) })
    }

    fn duplicate(&self) -> io::Result<Socket> {
        let mut newfd: i32 = -1;
        cvt_errno(unsafe { abi::__silica_sys_dup(self.fd(), abi::O_CLOEXEC, &mut newfd) })?;
        Ok(unsafe { Socket::from_raw_fd(newfd) })
    }

    fn sockname(&self, of_peer: i32) -> io::Result<SocketAddr> {
        let mut sa = abi::SockaddrIn::default();
        let mut actual: u32 = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_sockname(
                self.fd(),
                (&mut sa as *mut abi::SockaddrIn).cast::<c_void>(),
                size_of::<abi::SockaddrIn>() as u32,
                &mut actual,
                of_peer,
            )
        })?;
        from_sockaddr_in(&sa)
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
            let sa = to_sockaddr_in(addr)?;
            let sock = Socket::new_tcp()?;
            cvt_errno(unsafe {
                abi::__silica_sys_connect(
                    sock.fd(),
                    (&sa as *const abi::SockaddrIn).cast::<c_void>(),
                    size_of::<abi::SockaddrIn>() as u32,
                )
            })?;
            Ok(TcpStream { inner: sock })
        })
    }

    pub fn connect_timeout(addr: &SocketAddr, _timeout: Duration) -> io::Result<TcpStream> {
        let sa = to_sockaddr_in(addr)?;
        let sock = Socket::new_tcp()?;
        cvt_errno(unsafe {
            abi::__silica_sys_connect(
                sock.fd(),
                (&sa as *const abi::SockaddrIn).cast::<c_void>(),
                size_of::<abi::SockaddrIn>() as u32,
            )
        })?;
        Ok(TcpStream { inner: sock })
    }

    pub fn set_read_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        let tv = duration_to_timeval(dur)?;
        self.inner.setsockopt(abi::SOL_SOCKET, abi::SO_RCVTIMEO, tv)
    }

    pub fn set_write_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        let tv = duration_to_timeval(dur)?;
        self.inner.setsockopt(abi::SOL_SOCKET, abi::SO_SNDTIMEO, tv)
    }

    pub fn read_timeout(&self) -> io::Result<Option<Duration>> {
        let tv: abi::Timeval = self.inner.getsockopt(abi::SOL_SOCKET, abi::SO_RCVTIMEO)?;
        Ok(timeval_to_duration(tv))
    }

    pub fn write_timeout(&self) -> io::Result<Option<Duration>> {
        let tv: abi::Timeval = self.inner.getsockopt(abi::SOL_SOCKET, abi::SO_SNDTIMEO)?;
        Ok(timeval_to_duration(tv))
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

    pub fn set_hop_limit_v6(&self, _: u8) -> io::Result<()> {
        unsupported()
    }

    pub fn hop_limit_v6(&self) -> io::Result<u8> {
        unsupported()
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
            let sa = to_sockaddr_in(addr)?;
            let sock = Socket::new_tcp()?;
            let _ = sock.setsockopt(abi::SOL_SOCKET, abi::SO_REUSEADDR, 1i32);
            cvt_errno(unsafe {
                abi::__silica_sys_bind(
                    sock.fd(),
                    (&sa as *const abi::SockaddrIn).cast::<c_void>(),
                    size_of::<abi::SockaddrIn>() as u32,
                )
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
        let mut sa = abi::SockaddrIn::default();
        let mut addrlen = size_of::<abi::SockaddrIn>() as u32;
        cvt_errno(unsafe {
            abi::__silica_sys_accept(
                self.inner.fd(),
                &mut newfd,
                (&mut sa as *mut abi::SockaddrIn).cast::<c_void>(),
                &mut addrlen,
                abi::SOCK_CLOEXEC,
            )
        })?;
        let addr = from_sockaddr_in(&sa)?;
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

    pub fn set_hop_limit_v6(&self, _: u8) -> io::Result<()> {
        unsupported()
    }

    pub fn hop_limit_v6(&self) -> io::Result<u8> {
        unsupported()
    }

    pub fn set_only_v6(&self, _: bool) -> io::Result<()> {
        unsupported()
    }

    pub fn only_v6(&self) -> io::Result<bool> {
        unsupported()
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

    pub fn bind<A: ToSocketAddrs>(_: A) -> io::Result<UdpSocket> {
        unsupported()
    }
    pub fn peer_addr(&self) -> io::Result<SocketAddr> {
        unsupported()
    }
    pub fn socket_addr(&self) -> io::Result<SocketAddr> {
        unsupported()
    }
    pub fn recv_from(&self, _: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        unsupported()
    }
    pub fn peek_from(&self, _: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        unsupported()
    }
    pub fn send_to(&self, _: &[u8], _: &SocketAddr) -> io::Result<usize> {
        unsupported()
    }
    pub fn duplicate(&self) -> io::Result<UdpSocket> {
        Ok(UdpSocket { inner: self.inner.duplicate()? })
    }
    pub fn set_read_timeout(&self, _: Option<Duration>) -> io::Result<()> {
        unsupported()
    }
    pub fn set_write_timeout(&self, _: Option<Duration>) -> io::Result<()> {
        unsupported()
    }
    pub fn read_timeout(&self) -> io::Result<Option<Duration>> {
        unsupported()
    }
    pub fn write_timeout(&self) -> io::Result<Option<Duration>> {
        unsupported()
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
    pub fn set_ttl(&self, _: u32) -> io::Result<()> {
        unsupported()
    }
    pub fn ttl(&self) -> io::Result<u32> {
        unsupported()
    }
    pub fn set_hop_limit_v6(&self, _: u8) -> io::Result<()> {
        unsupported()
    }
    pub fn hop_limit_v6(&self) -> io::Result<u8> {
        unsupported()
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
    pub fn recv(&self, _: &mut [u8]) -> io::Result<usize> {
        unsupported()
    }
    pub fn peek(&self, _: &mut [u8]) -> io::Result<usize> {
        unsupported()
    }
    pub fn send(&self, _: &[u8]) -> io::Result<usize> {
        unsupported()
    }
    pub fn connect<A: ToSocketAddrs>(&self, _: A) -> io::Result<()> {
        unsupported()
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
        return Ok(LookupHost { iter: vec![SocketAddr::V4(SocketAddrV4::new(ip, port))].into_iter() });
    }
    if host.eq_ignore_ascii_case("localhost") {
        return Ok(LookupHost {
            iter: vec![SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))].into_iter(),
        });
    }
    run_with_cstr(host.as_bytes(), &|chost| {
        let mut addrs_be = [0u32; 16];
        let mut count: usize = 0;
        let rc = unsafe {
            abi::__silica_sys_dns_lookup(
                chost.as_ptr() as *const c_char,
                addrs_be.as_mut_ptr(),
                addrs_be.len(),
                &mut count,
            )
        };
        cvt_errno(rc)?;
        let out: Vec<SocketAddr> = addrs_be[..count.min(addrs_be.len())]
            .iter()
            .map(|&be| SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::from(be.to_ne_bytes()), port)))
            .collect();
        Ok(LookupHost { iter: out.into_iter() })
    })
}
