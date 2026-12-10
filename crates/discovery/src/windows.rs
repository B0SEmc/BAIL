//! The Windows side: TCP and UDP tables per process, and executable names.
//! None of these calls needs admin rights.

use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP_STATE_ESTAB, MIB_TCP6ROW_OWNER_PID,
    MIB_TCPROW_OWNER_PID, MIB_UDP6ROW_OWNER_PID, MIB_UDPROW_OWNER_PID,
    TCP_TABLE_OWNER_PID_CONNECTIONS, UDP_TABLE_OWNER_PID,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};

use crate::RawProcess;

pub(crate) fn processes() -> Vec<RawProcess> {
    let mut by_pid: HashMap<u32, RawProcess> = HashMap::new();
    for (pid, remote) in tcp_connections() {
        by_pid.entry(pid).or_default().tcp_remotes.push(remote);
    }
    for pid in udp_owners() {
        by_pid.entry(pid).or_default().udp_sockets += 1;
    }
    by_pid
        .into_iter()
        .filter(|(pid, _)| *pid > 4) // System Idle and System
        .filter_map(|(pid, mut p)| {
            let path = image_path(pid)?;
            p.pid = pid;
            p.exe = Path::new(&path).file_name()?.to_string_lossy().into_owned();
            p.description = file_description(&path);
            Some(p)
        })
        .collect()
}

/// Calls a Get*Table function twice: once for the size, once for the data.
fn table(fetch: impl Fn(*mut c_void, &mut u32) -> u32) -> Option<Vec<u8>> {
    let mut size = 0u32;
    let mut buf: Vec<u8> = Vec::new();
    for _ in 0..4 {
        let ptr = if buf.is_empty() {
            null_mut()
        } else {
            buf.as_mut_ptr() as *mut c_void
        };
        match fetch(ptr, &mut size) {
            NO_ERROR if !buf.is_empty() => return Some(buf),
            NO_ERROR | ERROR_INSUFFICIENT_BUFFER => buf = vec![0u8; size as usize + 1024],
            _ => return None,
        }
        // Tables can grow between the two calls; the loop retries with the new size.
    }
    None
}

/// Reads `dwNumEntries` then the rows that follow it.
///
/// SAFETY: `buf` must hold a table whose rows are of type `T`, as returned by
/// the matching Get*Table call. Rows start after the 4-byte count, aligned to `T`.
unsafe fn rows<T: Copy>(buf: &[u8]) -> Vec<T> {
    let count = u32::from_ne_bytes(buf[..4].try_into().unwrap()) as usize;
    let offset = 4usize.next_multiple_of(std::mem::align_of::<T>());
    let max = (buf.len() - offset) / size_of::<T>();
    let base = unsafe { buf.as_ptr().add(offset) } as *const T;
    (0..count.min(max))
        .map(|i| unsafe { base.add(i).read_unaligned() })
        .collect()
}

fn port(dw: u32) -> u16 {
    u16::from_be(dw as u16)
}

fn tcp_connections() -> Vec<(u32, SocketAddr)> {
    let mut out = Vec::new();
    let v4 = table(|p, s| unsafe {
        GetExtendedTcpTable(p, s, 0, AF_INET as u32, TCP_TABLE_OWNER_PID_CONNECTIONS, 0)
    });
    if let Some(buf) = v4 {
        // SAFETY: an AF_INET TCP_TABLE_OWNER_PID_* table holds MIB_TCPROW_OWNER_PID rows.
        for r in unsafe { rows::<MIB_TCPROW_OWNER_PID>(&buf) } {
            if r.dwState == MIB_TCP_STATE_ESTAB as u32 {
                let ip = Ipv4Addr::from(r.dwRemoteAddr.to_ne_bytes());
                out.push((
                    r.dwOwningPid,
                    SocketAddr::new(IpAddr::V4(ip), port(r.dwRemotePort)),
                ));
            }
        }
    }
    let v6 = table(|p, s| unsafe {
        GetExtendedTcpTable(p, s, 0, AF_INET6 as u32, TCP_TABLE_OWNER_PID_CONNECTIONS, 0)
    });
    if let Some(buf) = v6 {
        // SAFETY: an AF_INET6 table holds MIB_TCP6ROW_OWNER_PID rows.
        for r in unsafe { rows::<MIB_TCP6ROW_OWNER_PID>(&buf) } {
            if r.dwState == MIB_TCP_STATE_ESTAB as u32 {
                let ip = Ipv6Addr::from(r.ucRemoteAddr);
                out.push((
                    r.dwOwningPid,
                    SocketAddr::new(IpAddr::V6(ip), port(r.dwRemotePort)),
                ));
            }
        }
    }
    out
}

fn udp_owners() -> Vec<u32> {
    let mut out = Vec::new();
    let v4 = table(|p, s| unsafe {
        GetExtendedUdpTable(p, s, 0, AF_INET as u32, UDP_TABLE_OWNER_PID, 0)
    });
    if let Some(buf) = v4 {
        // SAFETY: an AF_INET UDP_TABLE_OWNER_PID table holds MIB_UDPROW_OWNER_PID rows.
        out.extend(
            unsafe { rows::<MIB_UDPROW_OWNER_PID>(&buf) }
                .iter()
                .map(|r| r.dwOwningPid),
        );
    }
    let v6 = table(|p, s| unsafe {
        GetExtendedUdpTable(p, s, 0, AF_INET6 as u32, UDP_TABLE_OWNER_PID, 0)
    });
    if let Some(buf) = v6 {
        // SAFETY: an AF_INET6 table holds MIB_UDP6ROW_OWNER_PID rows.
        out.extend(
            unsafe { rows::<MIB_UDP6ROW_OWNER_PID>(&buf) }
                .iter()
                .map(|r| r.dwOwningPid),
        );
    }
    out
}

fn image_path(pid: u32) -> Option<String> {
    // SAFETY: plain call; the handle is checked and closed below.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` and `len` describe a valid buffer.
    let ok = unsafe {
        QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len)
    };
    // SAFETY: the handle came from OpenProcess.
    unsafe { CloseHandle(handle) };
    (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
}

fn wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(Some(0))
        .collect()
}

/// The "File description" from the executable's version resource, such as
/// "Discord" for Discord.exe.
fn file_description(path: &str) -> Option<String> {
    let wpath = wide(path);
    // SAFETY: `wpath` is NUL-terminated.
    let size = unsafe { GetFileVersionInfoSizeW(wpath.as_ptr(), null_mut()) };
    if size == 0 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    // SAFETY: `data` has the size Windows asked for.
    if unsafe { GetFileVersionInfoW(wpath.as_ptr(), 0, size, data.as_mut_ptr() as *mut c_void) }
        == 0
    {
        return None;
    }
    let query = |sub: &str| -> Option<(*const u8, u32)> {
        let wsub = wide(sub);
        let mut ptr: *mut c_void = null_mut();
        let mut len = 0u32;
        // SAFETY: `data` holds the version block; the result points inside it.
        let ok = unsafe {
            VerQueryValueW(
                data.as_ptr() as *const c_void,
                wsub.as_ptr(),
                &mut ptr,
                &mut len,
            )
        };
        (ok != 0 && !ptr.is_null() && len > 0).then_some((ptr as *const u8, len))
    };
    // The first language and code page the file declares.
    let (tr, tr_len) = query("\\VarFileInfo\\Translation")?;
    if tr_len < 4 {
        return None;
    }
    // SAFETY: the translation entry is two u16 values inside `data`.
    let (lang, cp) = unsafe {
        let t = tr as *const u16;
        (t.read_unaligned(), t.add(1).read_unaligned())
    };
    let (text, chars) = query(&format!(
        "\\StringFileInfo\\{lang:04x}{cp:04x}\\FileDescription"
    ))?;
    // SAFETY: the value is `chars` UTF-16 units inside `data`.
    let units = unsafe { std::slice::from_raw_parts(text as *const u16, chars as usize) };
    let s = String::from_utf16_lossy(units)
        .trim_end_matches('\0')
        .trim()
        .to_string();
    (!s.is_empty()).then_some(s)
}
