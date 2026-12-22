//! Dynamic OpenSSL (`libssl.so.1.1` / `libssl.so.3`) TLS TCP stream wrapper.
//!
//! Zero external crates, zero `ring` — reuses the exact `libssl.so.1.1` and
//! `libcrypto.so.1.1` bundled in `lib/` for LG webOS 3.5 (with `libssl.so.3`
//! fallback on modern desktop Linux) so Twitch IRCv3 (`irc.chat.twitch.tv:6697`)
//! runs crash-free on ARMv7 Linux 3.10.

use std::ffi::{c_void, CString};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::os::raw::{c_char, c_int, c_long};
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::ptr;
use std::sync::Mutex;
use std::time::Duration;

const RTLD_LAZY: c_int = 1;
const RTLD_GLOBAL: c_int = 0x100;

const SSL_CTRL_SET_TLSEXT_HOSTNAME: c_int = 55;
const TLSEXT_NAMETYPE_HOST_NAME: c_long = 0;
const SSL_VERIFY_PEER: c_int = 0x01;
const SSL_ERROR_WANT_READ: c_int = 2;
const SSL_ERROR_WANT_WRITE: c_int = 3;

extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn poll(fds: *mut PollFd, nfds: usize, timeout: c_int) -> c_int;
}

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}
const POLLIN: i16 = 0x0001;

type TlsClientMethodFn = unsafe extern "C" fn() -> *const c_void;
type SslCtxNewFn = unsafe extern "C" fn(*const c_void) -> *mut c_void;
type SslCtxFreeFn = unsafe extern "C" fn(*mut c_void);
type SslCtxLoadVerifyLocationsFn =
    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int;
type SslCtxSetDefaultVerifyPathsFn = unsafe extern "C" fn(*mut c_void) -> c_int;
type SslCtxSetVerifyFn = unsafe extern "C" fn(*mut c_void, c_int, *const c_void);

type SslNewFn = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type SslFreeFn = unsafe extern "C" fn(*mut c_void);
type SslSetFdFn = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type SslCtrlFn = unsafe extern "C" fn(*mut c_void, c_int, c_long, *mut c_void) -> c_long;
type SslSet1HostFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int;
type SslConnectFn = unsafe extern "C" fn(*mut c_void) -> c_int;
type SslReadFn = unsafe extern "C" fn(*mut c_void, *mut c_void, c_int) -> c_int;
type SslWriteFn = unsafe extern "C" fn(*mut c_void, *const c_void, c_int) -> c_int;
type SslShutdownFn = unsafe extern "C" fn(*mut c_void) -> c_int;
type SslGetErrorFn = unsafe extern "C" fn(*const c_void, c_int) -> c_int;

#[derive(Clone, Copy)]
struct OpenSslFfi {
    tls_client_method: TlsClientMethodFn,
    ctx_new: SslCtxNewFn,
    ctx_free: SslCtxFreeFn,
    ctx_load_verify_locations: SslCtxLoadVerifyLocationsFn,
    ctx_set_default_verify_paths: SslCtxSetDefaultVerifyPathsFn,
    ctx_set_verify: SslCtxSetVerifyFn,
    ssl_new: SslNewFn,
    ssl_free: SslFreeFn,
    ssl_set_fd: SslSetFdFn,
    ssl_ctrl: SslCtrlFn,
    ssl_set1_host: Option<SslSet1HostFn>,
    ssl_connect: SslConnectFn,
    ssl_read: SslReadFn,
    ssl_write: SslWriteFn,
    ssl_shutdown: SslShutdownFn,
    ssl_get_error: SslGetErrorFn,
    ssl_pending: Option<unsafe extern "C" fn(*const c_void) -> c_int>,
}

static OPENSSL_FFI: Mutex<Option<OpenSslFfi>> = Mutex::new(None);

unsafe fn sym<T>(handle: *mut c_void, name: &str) -> Option<T> {
    let cname = CString::new(name).ok()?;
    let ptr = dlsym(handle, cname.as_ptr());
    if ptr.is_null() {
        None
    } else {
        Some(std::mem::transmute_copy(&ptr))
    }
}

fn load_openssl_ffi() -> io::Result<OpenSslFfi> {
    if let Ok(guard) = OPENSSL_FFI.lock() {
        if let Some(ffi) = *guard {
            return Ok(ffi);
        }
    }

    // Load libcrypto first (RTLD_LAZY | RTLD_GLOBAL) so libssl resolves symbols cleanly
    // when loaded from $ORIGIN/lib on LG webOS 3.5.
    let crypto_candidates = [
        "libcrypto.so.1.1",
        "libcrypto.so.3",
        "libcrypto.so.1.0.2",
        "libcrypto.so",
    ];
    for name in &crypto_candidates {
        if let Ok(c) = CString::new(*name) {
            let h = unsafe { dlopen(c.as_ptr(), RTLD_LAZY | RTLD_GLOBAL) };
            if !h.is_null() {
                break;
            }
        }
    }

    let ssl_candidates = [
        "libssl.so.1.1",
        "libssl.so.3",
        "libssl.so.1.0.2",
        "libssl.so",
    ];
    let mut handle = ptr::null_mut();
    for name in &ssl_candidates {
        if let Ok(c) = CString::new(*name) {
            let h = unsafe { dlopen(c.as_ptr(), RTLD_LAZY) };
            if !h.is_null() {
                handle = h;
                break;
            }
        }
    }
    if handle.is_null() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "failed to dlopen libssl.so.1.1 / libssl.so.3",
        ));
    }

    let ffi = unsafe {
        OpenSslFfi {
            tls_client_method: sym(handle, "TLS_client_method")
                .or_else(|| sym(handle, "SSLv23_client_method"))
                .ok_or_else(|| io::Error::other("missing TLS_client_method"))?,
            ctx_new: sym(handle, "SSL_CTX_new")
                .ok_or_else(|| io::Error::other("missing SSL_CTX_new"))?,
            ctx_free: sym(handle, "SSL_CTX_free")
                .ok_or_else(|| io::Error::other("missing SSL_CTX_free"))?,
            ctx_load_verify_locations: sym(handle, "SSL_CTX_load_verify_locations").ok_or_else(
                || {
                    io::Error::other(
                        "missing SSL_CTX_load_verify_locations",
                    )
                },
            )?,
            ctx_set_default_verify_paths: sym(handle, "SSL_CTX_set_default_verify_paths")
                .ok_or_else(|| {
                    io::Error::other(
                        "missing SSL_CTX_set_default_verify_paths",
                    )
                })?,
            ctx_set_verify: sym(handle, "SSL_CTX_set_verify").ok_or_else(|| {
                io::Error::other("missing SSL_CTX_set_verify")
            })?,
            ssl_new: sym(handle, "SSL_new")
                .ok_or_else(|| io::Error::other("missing SSL_new"))?,
            ssl_free: sym(handle, "SSL_free")
                .ok_or_else(|| io::Error::other("missing SSL_free"))?,
            ssl_set_fd: sym(handle, "SSL_set_fd")
                .ok_or_else(|| io::Error::other("missing SSL_set_fd"))?,
            ssl_ctrl: sym(handle, "SSL_ctrl")
                .ok_or_else(|| io::Error::other("missing SSL_ctrl"))?,
            ssl_set1_host: sym(handle, "SSL_set1_host"),
            ssl_connect: sym(handle, "SSL_connect")
                .ok_or_else(|| io::Error::other("missing SSL_connect"))?,
            ssl_read: sym(handle, "SSL_read")
                .ok_or_else(|| io::Error::other("missing SSL_read"))?,
            ssl_write: sym(handle, "SSL_write")
                .ok_or_else(|| io::Error::other("missing SSL_write"))?,
            ssl_shutdown: sym(handle, "SSL_shutdown")
                .ok_or_else(|| io::Error::other("missing SSL_shutdown"))?,
            ssl_get_error: sym(handle, "SSL_get_error")
                .ok_or_else(|| io::Error::other("missing SSL_get_error"))?,
            ssl_pending: sym(handle, "SSL_pending"),
        }
    };

    if let Ok(mut guard) = OPENSSL_FFI.lock() {
        *guard = Some(ffi);
    }
    Ok(ffi)
}

fn find_ca_bundle() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let bundled = dir.join("cacert.pem");
            if bundled.is_file() {
                return Some(bundled);
            }
        }
    }
    for path in &[
        "cacert.pem",
        "/etc/ssl/certs/ca-certificates.crt",
        "/etc/ssl/cert.pem",
        "/usr/share/ca-certificates/cacert.pem",
    ] {
        let p = PathBuf::from(path);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// TLS-wrapped TCP stream backed by dynamically loaded OpenSSL (`libssl.so.1.1`/`libssl.so.3`).
pub struct TlsTcpStream {
    ffi: OpenSslFfi,
    ssl: *mut c_void,
    ctx: *mut c_void,
    read_timeout_ms: c_int,
    // Declared last so `TcpStream` is dropped AFTER `SSL_shutdown` / `SSL_free`.
    tcp: TcpStream,
}

unsafe impl Send for TlsTcpStream {}

impl TlsTcpStream {
    /// Connects to `host:port` over TCP and completes a verified TLS handshake (SNI + hostname).
    pub fn connect(
        host: &str,
        port: u16,
        connect_timeout: Duration,
        read_timeout: Option<Duration>,
    ) -> io::Result<Self> {
        let ffi = load_openssl_ffi()?;
        let addrs: Vec<SocketAddr> = (host, port).to_socket_addrs()?.collect();
        if addrs.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::AddrNotAvailable,
                format!("DNS resolution returned no addresses for {host}:{port}"),
            ));
        }

        let mut last_err = None;
        let mut connected = None;
        for addr in addrs {
            match TcpStream::connect_timeout(&addr, connect_timeout) {
                Ok(s) => {
                    connected = Some(s);
                    break;
                }
                Err(e) => last_err = Some(e),
            }
        }
        let tcp = match connected {
            Some(s) => s,
            None => {
                return Err(last_err.unwrap_or_else(|| {
                    io::Error::new(io::ErrorKind::NotConnected, "TCP connect failed")
                }))
            }
        };
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(8)));

        let host_c = CString::new(host)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid TLS hostname"))?;

        unsafe {
            let method = (ffi.tls_client_method)();
            if method.is_null() {
                return Err(io::Error::other(
                    "TLS_client_method returned null",
                ));
            }
            let ctx = (ffi.ctx_new)(method);
            if ctx.is_null() {
                return Err(io::Error::other(
                    "SSL_CTX_new returned null",
                ));
            }

            let mut loaded_ca = false;
            if let Some(ca) = find_ca_bundle() {
                if let Some(s) = ca.to_str() {
                    if let Ok(ca_c) = CString::new(s) {
                        if (ffi.ctx_load_verify_locations)(ctx, ca_c.as_ptr(), ptr::null()) == 1 {
                            loaded_ca = true;
                        }
                    }
                }
            }
            if !loaded_ca {
                let _ = (ffi.ctx_set_default_verify_paths)(ctx);
            }
            (ffi.ctx_set_verify)(ctx, SSL_VERIFY_PEER, ptr::null());

            let ssl = (ffi.ssl_new)(ctx);
            if ssl.is_null() {
                (ffi.ctx_free)(ctx);
                return Err(io::Error::other(
                    "SSL_new returned null",
                ));
            }

            // Set SNI extension.
            let _ = (ffi.ssl_ctrl)(
                ssl,
                SSL_CTRL_SET_TLSEXT_HOSTNAME,
                TLSEXT_NAMETYPE_HOST_NAME,
                host_c.as_ptr() as *mut c_void,
            );
            // Enforce certificate hostname check (OpenSSL 1.1.0+).
            if let Some(set1_host) = ffi.ssl_set1_host {
                let _ = set1_host(ssl, host_c.as_ptr());
            }

            if (ffi.ssl_set_fd)(ssl, tcp.as_raw_fd()) != 1 {
                (ffi.ssl_free)(ssl);
                (ffi.ctx_free)(ctx);
                return Err(io::Error::other("SSL_set_fd failed"));
            }

            let rc = (ffi.ssl_connect)(ssl);
            if rc != 1 {
                let err_code = (ffi.ssl_get_error)(ssl, rc);
                (ffi.ssl_free)(ssl);
                (ffi.ctx_free)(ctx);
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    format!("SSL_connect failed (rc={rc}, ssl_err={err_code})"),
                ));
            }

            let _ = tcp.set_read_timeout(Some(Duration::from_secs(15)));
            let read_timeout_ms = read_timeout
                .map(|d| d.as_millis().clamp(10, 60_000) as c_int)
                .unwrap_or(-1);
            Ok(Self { ffi, ssl, ctx, read_timeout_ms, tcp })
        }
    }

    pub fn set_poll_timeout(&mut self, dur: Option<Duration>) {
        self.read_timeout_ms = dur
            .map(|d| d.as_millis().clamp(10, 60_000) as c_int)
            .unwrap_or(-1);
    }

    pub fn set_read_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        self.tcp.set_read_timeout(dur)
    }
}

impl Read for TlsTcpStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let pending = self
            .ffi
            .ssl_pending
            .map(|f| unsafe { f(self.ssl) })
            .unwrap_or(0);
        if pending <= 0 && self.read_timeout_ms >= 0 {
            let mut pfd = PollFd {
                fd: self.tcp.as_raw_fd(),
                events: POLLIN,
                revents: 0,
            };
            let prc = unsafe { poll(&mut pfd, 1, self.read_timeout_ms) };
            if prc == 0 {
                return Err(io::Error::new(io::ErrorKind::WouldBlock, "TLS poll timeout"));
            } else if prc < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    return Err(io::Error::new(io::ErrorKind::WouldBlock, "TLS poll EINTR"));
                }
                return Err(err);
            }
        }
        let len = buf.len().min(c_int::MAX as usize) as c_int;
        let rc = unsafe { (self.ffi.ssl_read)(self.ssl, buf.as_mut_ptr() as *mut c_void, len) };
        if rc > 0 {
            return Ok(rc as usize);
        }
        let err_code = unsafe { (self.ffi.ssl_get_error)(self.ssl, rc) };
        match err_code {
            SSL_ERROR_WANT_READ | SSL_ERROR_WANT_WRITE => {
                Err(io::Error::new(io::ErrorKind::WouldBlock, "TLS would block"))
            }
            0 => Ok(0),
            _ => {
                // On socket timeout (SO_RCVTIMEO), OpenSSL returns SSL_ERROR_SYSCALL (5)
                // with errno == EAGAIN/EWOULDBLOCK.
                let os_err = io::Error::last_os_error();
                if os_err.kind() == io::ErrorKind::WouldBlock
                    || os_err.kind() == io::ErrorKind::TimedOut
                {
                    Err(io::Error::new(io::ErrorKind::WouldBlock, "TLS read timeout"))
                } else if rc == 0 {
                    Ok(0)
                } else {
                    Err(io::Error::other(
                        format!("SSL_read error (rc={rc}, ssl_err={err_code})"),
                    ))
                }
            }
        }
    }
}

impl Write for TlsTcpStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let len = buf.len().min(c_int::MAX as usize) as c_int;
        let rc = unsafe { (self.ffi.ssl_write)(self.ssl, buf.as_ptr() as *const c_void, len) };
        if rc > 0 {
            return Ok(rc as usize);
        }
        let err_code = unsafe { (self.ffi.ssl_get_error)(self.ssl, rc) };
        match err_code {
            SSL_ERROR_WANT_READ | SSL_ERROR_WANT_WRITE => {
                Err(io::Error::new(io::ErrorKind::WouldBlock, "TLS write would block"))
            }
            _ => Err(io::Error::other(
                format!("SSL_write error (rc={rc}, ssl_err={err_code})"),
            )),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for TlsTcpStream {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.ffi.ssl_shutdown)(self.ssl);
            (self.ffi.ssl_free)(self.ssl);
            (self.ffi.ctx_free)(self.ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openssl_ffi_loads_on_host() {
        assert!(load_openssl_ffi().is_ok());
    }
}
