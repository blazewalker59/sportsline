//! Which addresses this device has, and which one it would leave by: how `/live` tells that the
//! network its socket was on has gone, and that there's one to try again on. Only that: a phone's
//! other interfaces (tunnels, AirDrop, cellular beside Wi-Fi) come and go by themselves.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, UdpSocket};

/// The address this device would send from, if there's any way out. Nothing is sent: connecting
/// a UDP socket only picks its route (192.0.2.1 and 2001:db8::1 are set aside for documentation).
pub fn way_out() -> Option<IpAddr> {
    let by = |from: IpAddr, to: IpAddr| {
        let s = UdpSocket::bind((from, 0)).ok()?;
        s.connect((to, 443)).ok()?;
        s.local_addr().ok().map(|a| a.ip()).filter(|ip| !ip.is_unspecified())
    };
    by(Ipv4Addr::UNSPECIFIED.into(), Ipv4Addr::new(192, 0, 2, 1).into())
        .or_else(|| by(Ipv6Addr::UNSPECIFIED.into(), Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1).into()))
}

/// Whether this device still has an address: only its own can be bound.
pub fn has(ip: IpAddr) -> bool {
    match UdpSocket::bind((ip, 0)) {
        Ok(_) => true,
        // Anything but "not ours" says nothing about the address.
        Err(e) => e.kind() != std::io::ErrorKind::AddrNotAvailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_addresses_are_ours() {
        assert!(has(Ipv4Addr::LOCALHOST.into()));
        assert!(!has(Ipv4Addr::new(192, 0, 2, 7).into()));
        assert!(way_out().is_none_or(has), "the way out is an address of ours");
    }
}
