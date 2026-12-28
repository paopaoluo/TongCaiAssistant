//! Verify the exact server end of an established loopback connection before sending anything.
use crate::Result;
use std::{
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::Duration,
};

pub(crate) fn connect(port: u16, pid: u32) -> Result<TcpStream> {
    let remote = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let stream = TcpStream::connect_timeout(&remote, Duration::from_millis(700))
        .map_err(|_| "本机工作台未连接，请重新打开。")?;
    let err = "工作台端口不属于本次启动的服务，连接已停止。";
    let local = stream.local_addr().map_err(|_| err)?;
    if stream.peer_addr().ok() != Some(remote)
        || local.ip() != Ipv4Addr::LOCALHOST
        || !owns_connection(pid, port, local.port())
    {
        return Err(err.into());
    }
    let tick = Some(Duration::from_millis(100));
    stream
        .set_read_timeout(tick)
        .and_then(|_| stream.set_write_timeout(tick))
        .map_err(|_| "无法设置工作台通信超时。")?;
    Ok(stream)
}

#[cfg(windows)]
fn owns_connection(pid: u32, server: u16, client: u16) -> bool {
    #[link(name = "iphlpapi")]
    unsafe extern "system" {
        fn GetExtendedTcpTable(
            table: *mut std::ffi::c_void,
            bytes: *mut u32,
            sort: i32,
            family: u32,
            class: i32,
            reserved: u32,
        ) -> u32;
    }
    const AF_INET: u32 = 2;
    const TCP_TABLE_OWNER_PID_CONNECTIONS: i32 = 4;
    const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
    const ESTABLISHED: u32 = 5;
    let local = u32::from_ne_bytes(Ipv4Addr::LOCALHOST.octets());
    let mut table = vec![0u32; 1024];
    for _ in 0..4 {
        let mut bytes = size_of_val(&table[..]) as u32;
        // SAFETY: aligned DWORD buffer and byte capacity are supplied for this synchronous call.
        // MIB_TCPTABLE_OWNER_PID contains a DWORD count, then rows of six DWORD fields.
        let status = unsafe {
            GetExtendedTcpTable(
                table.as_mut_ptr().cast(),
                &mut bytes,
                0,
                AF_INET,
                TCP_TABLE_OWNER_PID_CONNECTIONS,
                0,
            )
        };
        match status {
            ERROR_INSUFFICIENT_BUFFER if bytes <= 16 * 1024 * 1024 => {
                table.resize((bytes as usize).div_ceil(4) + 64, 0);
            }
            0 => {
                let (rows, _) = table[1..].as_chunks::<6>();
                return rows.get(..table[0] as usize).is_some_and(|rows| {
                    rows.iter()
                        .any(|&[state, addr, port, peer_addr, peer_port, owner]| {
                            state == ESTABLISHED
                                && owner == pid
                                && addr == local
                                && peer_addr == local
                                && u16::from_be(port as u16) == server
                                && u16::from_be(peer_port as u16) == client
                        })
                });
            }
            _ => return false,
        }
    }
    false
}

#[cfg(not(windows))]
fn owns_connection(_: u32, _: u16, _: u16) -> bool {
    false
}

#[cfg(all(windows, test))]
mod tests {
    use super::*;
    #[test]
    fn the_connected_party_must_be_the_expected_process() {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(connect(port, std::process::id()).is_ok());
        assert!(connect(port, 0).is_err());
    }
}
