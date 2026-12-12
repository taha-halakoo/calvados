//! Winsock for an offline console, as MiniXS runs titles: the stack starts,
//! names do not resolve and sockets cannot be made, so nothing reaches the
//! network. Byte-order and address helpers work.
#![allow(non_snake_case)]

use libc::c_int;

use crate::exports;
use crate::thread::{last_error, set_last_error};

pub fn exports() -> Vec<super::Export> {
    exports![
        WSAStartup, WSACleanup, WSAGetLastError, WSASetLastError, __WSAFDIsSet, socket, accept, bind, closesocket,
        connect, getsockname, getsockopt, ioctlsocket, listen, recv, recvfrom, select, send, sendto, setsockopt,
        shutdown, htons, htonl, ntohs, ntohl, inet_addr, gethostbyname, gethostname, getaddrinfo, freeaddrinfo,
    ]
}

/// Winsock's exports by ordinal (titles import most of them that way).
pub fn ordinal_name(o: u16) -> Option<&'static str> {
    Some(match o {
        1 => "accept",
        2 => "bind",
        3 => "closesocket",
        4 => "connect",
        5 => "getpeername",
        6 => "getsockname",
        7 => "getsockopt",
        8 => "htonl",
        9 => "htons",
        10 => "ioctlsocket",
        11 => "inet_addr",
        12 => "inet_ntoa",
        13 => "listen",
        14 => "ntohl",
        15 => "ntohs",
        16 => "recv",
        17 => "recvfrom",
        18 => "select",
        19 => "send",
        20 => "sendto",
        21 => "setsockopt",
        22 => "shutdown",
        23 => "socket",
        51 => "gethostbyaddr",
        52 => "gethostbyname",
        57 => "gethostname",
        111 => "WSAGetLastError",
        112 => "WSASetLastError",
        115 => "WSAStartup",
        116 => "WSACleanup",
        151 => "__WSAFDIsSet",
        _ => return None,
    })
}

const SOCKET_ERROR: c_int = -1;
const INVALID_SOCKET: usize = usize::MAX;
const WSAENOTSOCK: u32 = 10038;
const WSAENETDOWN: u32 = 10050;
const WSAHOST_NOT_FOUND: u32 = 11001;

extern "win64" fn WSAStartup(version: u16, data: *mut u8) -> c_int {
    if !data.is_null() {
        let desc = b"vodka-mac Winsock (offline)\0";
        // WSADATA (x64): wVersion, wHighVersion, iMaxSockets, iMaxUdpDg, lpVendorInfo, szDescription[257], szSystemStatus[129].
        // SAFETY: the caller's WSADATA (408 bytes).
        unsafe {
            std::ptr::write_bytes(data, 0, 408);
            (data as *mut u16).write_unaligned(version.min(0x0202));
            (data.add(2) as *mut u16).write_unaligned(0x0202);
            std::ptr::copy_nonoverlapping(desc.as_ptr(), data.add(16), desc.len());
            std::ptr::copy_nonoverlapping(b"Running\0".as_ptr(), data.add(16 + 257), 8);
        }
    }
    0
}

extern "win64" fn WSACleanup() -> c_int {
    0
}

extern "win64" fn WSAGetLastError() -> u32 {
    last_error()
}

extern "win64" fn WSASetLastError(e: u32) {
    set_last_error(e)
}

extern "win64" fn __WSAFDIsSet(_s: usize, _set: usize) -> c_int {
    0
}

extern "win64" fn socket(_af: c_int, _kind: c_int, _proto: c_int) -> usize {
    set_last_error(WSAENETDOWN);
    INVALID_SOCKET
}

fn not_socket() -> c_int {
    set_last_error(WSAENOTSOCK);
    SOCKET_ERROR
}

extern "win64" fn accept(_s: usize, _a: usize, _l: usize) -> usize {
    set_last_error(WSAENOTSOCK);
    INVALID_SOCKET
}

extern "win64" fn bind(_s: usize, _a: usize, _l: c_int) -> c_int {
    not_socket()
}

extern "win64" fn closesocket(_s: usize) -> c_int {
    0
}

extern "win64" fn connect(_s: usize, _a: usize, _l: c_int) -> c_int {
    not_socket()
}

extern "win64" fn getsockname(_s: usize, _a: usize, _l: usize) -> c_int {
    not_socket()
}

extern "win64" fn getsockopt(_s: usize, _lvl: c_int, _opt: c_int, _v: usize, _l: usize) -> c_int {
    not_socket()
}

extern "win64" fn ioctlsocket(_s: usize, _cmd: i32, _arg: usize) -> c_int {
    not_socket()
}

extern "win64" fn listen(_s: usize, _n: c_int) -> c_int {
    not_socket()
}

extern "win64" fn recv(_s: usize, _b: usize, _l: c_int, _f: c_int) -> c_int {
    not_socket()
}

extern "win64" fn recvfrom(_s: usize, _b: usize, _l: c_int, _f: c_int, _a: usize, _al: usize) -> c_int {
    not_socket()
}

extern "win64" fn select(_n: c_int, _r: usize, _w: usize, _e: usize, _t: usize) -> c_int {
    not_socket()
}

extern "win64" fn send(_s: usize, _b: usize, _l: c_int, _f: c_int) -> c_int {
    not_socket()
}

extern "win64" fn sendto(_s: usize, _b: usize, _l: c_int, _f: c_int, _a: usize, _al: c_int) -> c_int {
    not_socket()
}

extern "win64" fn setsockopt(_s: usize, _lvl: c_int, _opt: c_int, _v: usize, _l: c_int) -> c_int {
    not_socket()
}

extern "win64" fn shutdown(_s: usize, _how: c_int) -> c_int {
    not_socket()
}

extern "win64" fn htons(v: u16) -> u16 {
    v.to_be()
}

extern "win64" fn htonl(v: u32) -> u32 {
    v.to_be()
}

extern "win64" fn ntohs(v: u16) -> u16 {
    u16::from_be(v)
}

extern "win64" fn ntohl(v: u32) -> u32 {
    u32::from_be(v)
}

extern "win64" fn inet_addr(s: *const u8) -> u32 {
    // SAFETY: a NUL-terminated dotted address.
    let text = unsafe { super::cstr(s) };
    text.parse::<std::net::Ipv4Addr>().map_or(u32::MAX, |a| u32::from_ne_bytes(a.octets()))
}

extern "win64" fn gethostbyname(_name: *const u8) -> usize {
    set_last_error(WSAHOST_NOT_FOUND);
    0
}

extern "win64" fn gethostname(name: *mut u8, len: c_int) -> c_int {
    let n = b"xbox\0";
    if (len as usize) < n.len() {
        return SOCKET_ERROR;
    }
    // SAFETY: the caller's buffer of `len` bytes.
    unsafe { std::ptr::copy_nonoverlapping(n.as_ptr(), name, n.len()) };
    0
}

extern "win64" fn getaddrinfo(_node: *const u8, _service: *const u8, _hints: usize, out: *mut usize) -> c_int {
    if !out.is_null() {
        // SAFETY: the caller's result pointer.
        unsafe { out.write_unaligned(0) };
    }
    WSAHOST_NOT_FOUND as c_int
}

extern "win64" fn freeaddrinfo(_ai: usize) {}
