//! Which process holds a loopback listening port, read from Linux /proc.
//!
//! A port taken from `free_port` is released before the server binds it, so
//! another test's server can take it in between. A ready answer on that port
//! then comes from the wrong server; this check tells the two apart.

use std::fs::{self, File};
use std::io::{BufRead, BufReader};

/// The code a server prints when it cannot bind its port.
pub const BIND_FAILED: &str = "STARTUP_BIND_FAILED";

/// True when process `pid` holds the socket listening on 127.0.0.1:`port`.
pub fn listens_on(pid: u32, port: u16) -> bool {
    let Some(inode) = listening_inode(port) else {
        return false;
    };
    let target = format!("socket:[{inode}]");
    let Ok(entries) = fs::read_dir(format!("/proc/{pid}/fd")) else {
        return false;
    };
    entries.flatten().any(|entry| {
        fs::read_link(entry.path()).is_ok_and(|link| link.as_os_str() == target.as_str())
    })
}

fn listening_inode(port: u16) -> Option<String> {
    const LISTEN: &str = "0A";
    let local = format!("0100007F:{port:04X}");
    // Streamed line by line: the table grows with every open socket.
    let table = BufReader::new(File::open("/proc/net/tcp").ok()?);
    table
        .lines()
        .skip(1)
        .map_while(Result::ok)
        .find_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            (fields.get(1) == Some(&local.as_str()) && fields.get(3) == Some(&LISTEN))
                .then(|| fields.get(9).map(|inode| (*inode).to_owned()))
                .flatten()
        })
}
