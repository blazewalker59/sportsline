//! Which network this Mac is on, as a fingerprint of its interfaces: each IPv4 address of an
//! interface that's up, and the names of those up with IPv6 (whose temporary addresses rotate on
//! their own). When it changes (Wi-Fi to Ethernet, another network, a VPN), `/live` reconnects
//! at once rather than waiting out a dead socket or a backoff.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

/// The network's fingerprint; equal while nothing changed.
#[cfg(unix)]
pub fn fingerprint() -> u64 {
    let mut seen: Vec<(String, Option<[u8; 4]>)> = vec![];
    let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs fills `head` with a list we only read, then free with freeifaddrs.
    unsafe {
        if libc::getifaddrs(&mut head) != 0 {
            return 0;
        }
        let mut at = head;
        while !at.is_null() {
            let ifa = &*at;
            at = ifa.ifa_next;
            let flags = ifa.ifa_flags as libc::c_int;
            let up = flags & libc::IFF_UP != 0 && flags & libc::IFF_RUNNING != 0 && flags & libc::IFF_LOOPBACK == 0;
            if !up || ifa.ifa_addr.is_null() || ifa.ifa_name.is_null() {
                continue;
            }
            let name = std::ffi::CStr::from_ptr(ifa.ifa_name).to_string_lossy().into_owned();
            match (*ifa.ifa_addr).sa_family as libc::c_int {
                libc::AF_INET => {
                    let sin = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                    seen.push((name, Some(sin.sin_addr.s_addr.to_ne_bytes())));
                }
                libc::AF_INET6 => seen.push((name, None)),
                _ => {}
            }
        }
        libc::freeifaddrs(head);
    }
    seen.sort();
    seen.dedup();
    let mut h = DefaultHasher::new();
    seen.hash(&mut h);
    h.finish()
}

#[cfg(not(unix))]
pub fn fingerprint() -> u64 {
    0
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_fingerprint_is_stable_while_nothing_changes() {
        assert_eq!(super::fingerprint(), super::fingerprint());
    }
}
