//! Minimal rtnetlink client (RTM_GETLINK / RTM_NEWLINK) over a raw NETLINK_ROUTE socket.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

use crate::mac::MacAddr;

const NLMSG_HDRLEN: usize = 16;
const IFINFOMSG_LEN: usize = 16;
const NLMSG_ERROR: u16 = 2;
const RTM_NEWLINK: u16 = 16;
const RTM_GETLINK: u16 = 18;
const NLM_F_REQUEST: u16 = 0x1;
const NLM_F_ACK: u16 = 0x4;
const IFLA_ADDRESS: u16 = 1;
const IFLA_IFNAME: u16 = 3;
const IFLA_ALT_IFNAME: u16 = 53;
const IFLA_PERM_ADDRESS: u16 = 54;
/// Longest alternative name plus the NUL (ALTIFNAMSIZ).
const ALTIFNAMSIZ: usize = 128;
const IFF_UP: u32 = 0x1;

#[derive(Debug, Clone)]
pub struct Link {
    pub index: i32,
    pub name: String,
    pub link_type: u16,
    pub flags: u32,
    pub address: Option<MacAddr>,
    pub perm_address: Option<MacAddr>,
}

impl Link {
    pub fn is_up(&self) -> bool {
        self.flags & IFF_UP != 0
    }
}

pub struct Netlink {
    fd: OwnedFd,
    seq: u32,
}

impl Netlink {
    pub fn open() -> io::Result<Self> {
        let fd = unsafe {
            libc::socket(
                libc::AF_NETLINK,
                libc::SOCK_RAW | libc::SOCK_CLOEXEC,
                libc::NETLINK_ROUTE,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Netlink {
            fd: unsafe { OwnedFd::from_raw_fd(fd) },
            seq: 0,
        })
    }

    /// Looks a link up by name or alternative name.
    pub fn get_link(&mut self, name: &str) -> io::Result<Link> {
        if name.is_empty() || name.len() >= ALTIFNAMSIZ || name.contains(['/', '\0']) {
            return Err(io::Error::from_raw_os_error(libc::ENODEV));
        }
        let mut name_attr = name.as_bytes().to_vec();
        name_attr.push(0);
        // IFLA_IFNAME also finds altnames, but only short ones fit in it.
        let attr = if name.len() < libc::IFNAMSIZ {
            IFLA_IFNAME
        } else {
            IFLA_ALT_IFNAME
        };
        let msg = self.request(RTM_GETLINK, 0, ifinfomsg(0, 0, 0), &[(attr, &name_attr)]);
        let reply = self.transact(&msg)?;
        parse_link(&reply)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "bad RTM_NEWLINK reply"))
    }

    pub fn set_address(&mut self, index: i32, mac: MacAddr) -> io::Result<()> {
        let msg = self.request(
            RTM_NEWLINK,
            NLM_F_ACK,
            ifinfomsg(index, 0, 0),
            &[(IFLA_ADDRESS, &mac.0)],
        );
        self.transact(&msg).map(|_| ())
    }

    pub fn set_up(&mut self, index: i32, up: bool) -> io::Result<()> {
        let flags = if up { IFF_UP } else { 0 };
        let msg = self.request(RTM_NEWLINK, NLM_F_ACK, ifinfomsg(index, flags, IFF_UP), &[]);
        self.transact(&msg).map(|_| ())
    }

    fn request(
        &mut self,
        kind: u16,
        flags: u16,
        body: [u8; IFINFOMSG_LEN],
        attrs: &[(u16, &[u8])],
    ) -> Vec<u8> {
        self.seq = self.seq.wrapping_add(1);
        build_message(kind, NLM_F_REQUEST | flags, self.seq, &body, attrs)
    }

    /// Sends one request and returns the payload of the matching reply.
    /// Error replies become io errors, a plain ACK returns an empty payload.
    fn transact(&mut self, msg: &[u8]) -> io::Result<Vec<u8>> {
        let fd = self.fd.as_raw_fd();
        let n = unsafe { libc::send(fd, msg.as_ptr().cast(), msg.len(), 0) };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut buf = vec![0u8; 32 * 1024];
        loop {
            // Peek with MSG_TRUNC for the full datagram size, so a reply bigger than
            // the buffer (many altnames, VFs) isn't cut off and waited for forever.
            let size = recv_retry(fd, &mut buf, libc::MSG_PEEK | libc::MSG_TRUNC)?;
            if size > buf.len() {
                buf.resize(size, 0);
            }
            let n = recv_retry(fd, &mut buf, 0)?;
            for (kind, seq, payload) in split_messages(&buf[..n]) {
                if seq != self.seq {
                    continue;
                }
                if kind == NLMSG_ERROR {
                    let code = payload
                        .get(..4)
                        .map(|b| i32::from_ne_bytes(b.try_into().unwrap()))
                        .unwrap_or(-libc::EIO);
                    if code == 0 {
                        return Ok(Vec::new());
                    }
                    // A negative errno. Anything else (or i32::MIN, which can't be
                    // negated) is a malformed reply.
                    let errno = code.checked_neg().filter(|&e| e > 0).unwrap_or(libc::EIO);
                    return Err(io::Error::from_raw_os_error(errno));
                }
                return Ok(payload.to_vec());
            }
        }
    }
}

/// recv() that retries on EINTR and returns the byte count.
fn recv_retry(fd: libc::c_int, buf: &mut [u8], flags: libc::c_int) -> io::Result<usize> {
    loop {
        let n = unsafe { libc::recv(fd, buf.as_mut_ptr().cast(), buf.len(), flags) };
        if n >= 0 {
            return Ok(n as usize);
        }
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
}

fn align4(n: usize) -> usize {
    (n + 3) & !3
}

fn ifinfomsg(index: i32, flags: u32, change: u32) -> [u8; IFINFOMSG_LEN] {
    // family, pad, type, index, flags, change
    let mut b = [0u8; IFINFOMSG_LEN];
    b[0] = libc::AF_UNSPEC as u8;
    b[4..8].copy_from_slice(&index.to_ne_bytes());
    b[8..12].copy_from_slice(&flags.to_ne_bytes());
    b[12..16].copy_from_slice(&change.to_ne_bytes());
    b
}

fn build_message(kind: u16, flags: u16, seq: u32, body: &[u8], attrs: &[(u16, &[u8])]) -> Vec<u8> {
    let mut msg = vec![0u8; NLMSG_HDRLEN];
    msg.extend_from_slice(body);
    msg.resize(align4(msg.len()), 0);
    for (ty, data) in attrs {
        let len = 4 + data.len();
        msg.extend_from_slice(&(len as u16).to_ne_bytes());
        msg.extend_from_slice(&ty.to_ne_bytes());
        msg.extend_from_slice(data);
        msg.resize(align4(msg.len()), 0);
    }
    let total = msg.len() as u32;
    msg[0..4].copy_from_slice(&total.to_ne_bytes());
    msg[4..6].copy_from_slice(&kind.to_ne_bytes());
    msg[6..8].copy_from_slice(&flags.to_ne_bytes());
    msg[8..12].copy_from_slice(&seq.to_ne_bytes());
    msg
}

/// Splits a receive buffer into (type, seq, payload) tuples.
fn split_messages(buf: &[u8]) -> Vec<(u16, u32, &[u8])> {
    let mut out = Vec::new();
    let mut off = 0;
    while off + NLMSG_HDRLEN <= buf.len() {
        let len = u32::from_ne_bytes(buf[off..off + 4].try_into().unwrap()) as usize;
        if len < NLMSG_HDRLEN || off + len > buf.len() {
            break;
        }
        let kind = u16::from_ne_bytes(buf[off + 4..off + 6].try_into().unwrap());
        let seq = u32::from_ne_bytes(buf[off + 8..off + 12].try_into().unwrap());
        out.push((kind, seq, &buf[off + NLMSG_HDRLEN..off + len]));
        off += align4(len);
    }
    out
}

fn parse_attrs(mut buf: &[u8]) -> Vec<(u16, &[u8])> {
    let mut out = Vec::new();
    while buf.len() >= 4 {
        let len = u16::from_ne_bytes([buf[0], buf[1]]) as usize;
        let ty = u16::from_ne_bytes([buf[2], buf[3]]) & 0x3fff;
        if len < 4 || len > buf.len() {
            break;
        }
        out.push((ty, &buf[4..len]));
        buf = &buf[align4(len).min(buf.len())..];
    }
    out
}

fn parse_link(payload: &[u8]) -> Option<Link> {
    if payload.len() < IFINFOMSG_LEN {
        return None;
    }
    let mut link = Link {
        index: i32::from_ne_bytes(payload[4..8].try_into().ok()?),
        name: String::new(),
        link_type: u16::from_ne_bytes(payload[2..4].try_into().ok()?),
        flags: u32::from_ne_bytes(payload[8..12].try_into().ok()?),
        address: None,
        perm_address: None,
    };
    for (ty, data) in parse_attrs(&payload[IFINFOMSG_LEN..]) {
        match ty {
            IFLA_ADDRESS => link.address = MacAddr::from_slice(data),
            IFLA_PERM_ADDRESS => link.perm_address = MacAddr::from_slice(data),
            IFLA_IFNAME => {
                let end = data.iter().position(|&b| b == 0).unwrap_or(data.len());
                link.name = String::from_utf8_lossy(&data[..end]).into_owned();
            }
            _ => {}
        }
    }
    Some(link)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_aligned_message() {
        let msg = build_message(
            RTM_GETLINK,
            NLM_F_REQUEST,
            7,
            &ifinfomsg(3, 0, 0),
            &[(IFLA_IFNAME, b"lo\0")],
        );
        // header + ifinfomsg + attr(4 + 3 padded to 8)
        assert_eq!(msg.len(), 16 + 16 + 8);
        assert_eq!(u32::from_ne_bytes(msg[0..4].try_into().unwrap()), 40);
        assert_eq!(
            u16::from_ne_bytes(msg[4..6].try_into().unwrap()),
            RTM_GETLINK
        );
        assert_eq!(u32::from_ne_bytes(msg[8..12].try_into().unwrap()), 7);
        assert_eq!(i32::from_ne_bytes(msg[20..24].try_into().unwrap()), 3);
        assert_eq!(u16::from_ne_bytes(msg[32..34].try_into().unwrap()), 7);
        assert_eq!(&msg[36..39], b"lo\0");
    }

    #[test]
    fn parses_link_reply() {
        let body = ifinfomsg(5, IFF_UP, 0);
        let msg = build_message(
            RTM_NEWLINK,
            0,
            1,
            &body,
            &[
                (IFLA_IFNAME, b"eth9\0"),
                (IFLA_ADDRESS, &[0x02, 0, 0, 0, 0, 1]),
                (IFLA_PERM_ADDRESS, &[0x00, 0x1b, 0x21, 1, 2, 3]),
            ],
        );
        let msgs = split_messages(&msg);
        assert_eq!(msgs.len(), 1);
        let link = parse_link(msgs[0].2).unwrap();
        assert_eq!(link.index, 5);
        assert_eq!(link.name, "eth9");
        assert!(link.is_up());
        assert_eq!(link.address.unwrap().to_string(), "02:00:00:00:00:01");
        assert_eq!(link.perm_address.unwrap().to_string(), "00:1b:21:01:02:03");
    }

    #[test]
    fn split_ignores_truncated_data() {
        let msg = build_message(NLMSG_ERROR, 0, 1, &[0u8; 4], &[]);
        let mut buf = msg.clone();
        buf.extend_from_slice(&[0xff; 10]);
        assert_eq!(split_messages(&buf).len(), 1);
        assert!(split_messages(&msg[..10]).is_empty());
    }

    #[test]
    fn split_stops_at_bad_lengths() {
        let good = build_message(RTM_NEWLINK, 0, 1, &ifinfomsg(1, 0, 0), &[]);
        // A length shorter than the header can't be skipped over safely.
        let mut buf = good.clone();
        buf.extend_from_slice(&build_message(RTM_NEWLINK, 0, 2, &[], &[]));
        let short = good.len();
        buf[short..short + 4].copy_from_slice(&8u32.to_ne_bytes());
        let msgs = split_messages(&buf);
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].1, 1);
        // Two good messages in one datagram are both returned, in order.
        let mut two = good.clone();
        two.extend_from_slice(&build_message(NLMSG_ERROR, 0, 3, &[0u8; 4], &[]));
        let msgs = split_messages(&two);
        assert_eq!(
            msgs.iter().map(|m| (m.0, m.1)).collect::<Vec<_>>(),
            [(RTM_NEWLINK, 1), (NLMSG_ERROR, 3)]
        );
    }

    #[test]
    fn attrs_stop_at_bad_lengths() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&8u16.to_ne_bytes());
        buf.extend_from_slice(&IFLA_IFNAME.to_ne_bytes());
        buf.extend_from_slice(b"ab\0\0");
        // Claims 64 bytes but only 8 follow.
        buf.extend_from_slice(&64u16.to_ne_bytes());
        buf.extend_from_slice(&IFLA_ADDRESS.to_ne_bytes());
        buf.extend_from_slice(&[0u8; 4]);
        let attrs = parse_attrs(&buf);
        assert_eq!(attrs, [(IFLA_IFNAME, &b"ab\0\0"[..])]);
        // A length below the attribute header ends parsing too.
        assert!(parse_attrs(&[2, 0, 1, 0, 9, 9, 9, 9]).is_empty());
    }

    #[test]
    fn nested_flag_is_masked_from_attr_type() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&8u16.to_ne_bytes());
        buf.extend_from_slice(&(IFLA_IFNAME | 0x8000).to_ne_bytes());
        buf.extend_from_slice(b"x\0\0\0");
        assert_eq!(parse_attrs(&buf)[0].0, IFLA_IFNAME);
    }

    #[test]
    fn parses_link_without_addresses() {
        // Tunnels and wireguard have no 6 byte address, loopback reports zeros.
        let msg = build_message(
            RTM_NEWLINK,
            0,
            1,
            &ifinfomsg(7, 0, 0),
            &[(IFLA_IFNAME, b"wg0\0"), (IFLA_ADDRESS, &[10, 0, 0, 1])],
        );
        let link = parse_link(split_messages(&msg)[0].2).unwrap();
        assert_eq!(link.name, "wg0");
        assert!(!link.is_up());
        assert_eq!(link.address, None);
        assert_eq!(link.perm_address, None);
        assert!(parse_link(&[0u8; IFINFOMSG_LEN - 1]).is_none());
    }

    #[test]
    fn long_names_are_looked_up_as_altnames() {
        let mut nl = Netlink::open().unwrap();
        // Short enough for an altname, so the kernel answers instead of the name check.
        let err = nl.get_link(&"x".repeat(40)).unwrap_err();
        assert_eq!(err.raw_os_error(), Some(libc::ENODEV));
    }

    #[test]
    fn rejects_bad_names_without_syscall() {
        let mut nl = Netlink::open().unwrap();
        let too_long = "x".repeat(ALTIFNAMSIZ);
        for name in ["", "a/b", "nul\0", &too_long] {
            let err = nl.get_link(name).unwrap_err();
            assert_eq!(err.raw_os_error(), Some(libc::ENODEV));
        }
    }
}

#[cfg(test)]
mod transact_tests {
    use super::*;

    /// A Netlink whose "kernel" is the other end of a datagram socketpair.
    fn fake() -> (Netlink, OwnedFd) {
        let mut fds = [0; 2];
        let rc = unsafe {
            libc::socketpair(
                libc::AF_UNIX,
                libc::SOCK_DGRAM | libc::SOCK_CLOEXEC,
                0,
                fds.as_mut_ptr(),
            )
        };
        assert_eq!(rc, 0);
        let ours = unsafe { OwnedFd::from_raw_fd(fds[0]) };
        let peer = unsafe { OwnedFd::from_raw_fd(fds[1]) };
        // Fail instead of hanging if a reply is never accepted.
        let tv = libc::timeval {
            tv_sec: 2,
            tv_usec: 0,
        };
        let rc = unsafe {
            libc::setsockopt(
                ours.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_RCVTIMEO,
                (&tv as *const libc::timeval).cast(),
                std::mem::size_of::<libc::timeval>() as libc::socklen_t,
            )
        };
        assert_eq!(rc, 0);
        (Netlink { fd: ours, seq: 1 }, peer)
    }

    fn reply(peer: &OwnedFd, msg: &[u8]) {
        let n = unsafe { libc::send(peer.as_raw_fd(), msg.as_ptr().cast(), msg.len(), 0) };
        assert_eq!(n, msg.len() as isize);
    }

    /// Reads the request the "kernel" end received.
    fn request(peer: &OwnedFd) -> Vec<u8> {
        let mut buf = vec![0u8; 4096];
        let n = unsafe { libc::recv(peer.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0) };
        assert!(n > 0);
        buf.truncate(n as usize);
        buf
    }

    fn ack(peer: &OwnedFd, seq: u32, code: i32) {
        let mut body = code.to_ne_bytes().to_vec();
        body.extend_from_slice(&[0u8; NLMSG_HDRLEN]);
        reply(peer, &build_message(NLMSG_ERROR, 0, seq, &body, &[]));
    }

    fn header(msg: &[u8]) -> (u16, u16, u32) {
        (
            u16::from_ne_bytes(msg[4..6].try_into().unwrap()),
            u16::from_ne_bytes(msg[6..8].try_into().unwrap()),
            u32::from_ne_bytes(msg[8..12].try_into().unwrap()),
        )
    }

    #[test]
    fn set_address_sends_ifla_address_and_waits_for_the_ack() {
        let (mut nl, peer) = fake();
        // The ACK is queued first: the request goes out with the next sequence number.
        ack(&peer, 2, 0);
        let mac: MacAddr = "02:11:22:33:44:55".parse().unwrap();
        nl.set_address(7, mac).unwrap();
        let msg = request(&peer);
        assert_eq!(header(&msg), (RTM_NEWLINK, NLM_F_REQUEST | NLM_F_ACK, 2));
        let (_, _, payload) = split_messages(&msg)[0];
        assert_eq!(payload[..IFINFOMSG_LEN], ifinfomsg(7, 0, 0));
        assert_eq!(
            parse_attrs(&payload[IFINFOMSG_LEN..]),
            [(IFLA_ADDRESS, &mac.0[..])]
        );
    }

    #[test]
    fn set_up_only_changes_the_up_flag() {
        for (up, flags) in [(true, IFF_UP), (false, 0)] {
            let (mut nl, peer) = fake();
            ack(&peer, 2, 0);
            nl.set_up(3, up).unwrap();
            let msg = request(&peer);
            assert_eq!(header(&msg), (RTM_NEWLINK, NLM_F_REQUEST | NLM_F_ACK, 2));
            let (_, _, payload) = split_messages(&msg)[0];
            // Only IFF_UP is in the change mask, so other flags are left alone.
            assert_eq!(payload, ifinfomsg(3, flags, IFF_UP));
        }
    }

    #[test]
    fn set_errors_come_from_the_ack() {
        let (mut nl, peer) = fake();
        ack(&peer, 2, -libc::EBUSY);
        let mac: MacAddr = "02:11:22:33:44:55".parse().unwrap();
        let e = nl.set_address(7, mac).unwrap_err();
        assert_eq!(e.raw_os_error(), Some(libc::EBUSY));
    }

    #[test]
    fn get_link_asks_by_name_and_parses_the_reply() {
        let (mut nl, peer) = fake();
        reply(
            &peer,
            &build_message(
                RTM_NEWLINK,
                0,
                2,
                &ifinfomsg(4, IFF_UP, 0),
                &[
                    (IFLA_IFNAME, b"eth9\0"),
                    (IFLA_ADDRESS, &[0x02, 0, 0, 0, 0, 4]),
                ],
            ),
        );
        let link = nl.get_link("eth9").unwrap();
        assert_eq!((link.index, link.name.as_str()), (4, "eth9"));
        let msg = request(&peer);
        assert_eq!(header(&msg), (RTM_GETLINK, NLM_F_REQUEST, 2));
        let (_, _, payload) = split_messages(&msg)[0];
        assert_eq!(
            parse_attrs(&payload[IFINFOMSG_LEN..]),
            [(IFLA_IFNAME, &b"eth9\0"[..])]
        );
    }

    #[test]
    fn get_link_with_an_empty_reply_is_invalid_data() {
        let (mut nl, peer) = fake();
        ack(&peer, 2, 0);
        let e = nl.get_link("eth9").unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidData);
        assert_eq!(e.to_string(), "bad RTM_NEWLINK reply");
    }

    #[test]
    fn reads_replies_larger_than_the_buffer() {
        let (mut nl, peer) = fake();
        // A link with many long altnames easily passes 32 KiB.
        let big = vec![b'x'; 60 * 1024];
        let msg = build_message(
            RTM_NEWLINK,
            0,
            1,
            &ifinfomsg(9, IFF_UP, 0),
            &[
                (IFLA_IFNAME, b"d0\0"),
                (IFLA_ADDRESS, &[0x02, 0, 0, 0, 0, 9]),
                (0x40, &big[..60000]),
            ],
        );
        assert!(msg.len() > 32 * 1024);
        reply(&peer, &msg);
        let payload = nl.transact(&[0u8; NLMSG_HDRLEN]).unwrap();
        let link = parse_link(&payload).unwrap();
        assert_eq!(link.name, "d0");
        assert_eq!(link.address.unwrap().to_string(), "02:00:00:00:00:09");
    }

    #[test]
    fn plain_ack_is_an_empty_payload() {
        let (mut nl, peer) = fake();
        let mut ack = Vec::new();
        ack.extend_from_slice(&0i32.to_ne_bytes());
        ack.extend_from_slice(&[0u8; NLMSG_HDRLEN]);
        reply(&peer, &build_message(NLMSG_ERROR, 0, 1, &ack, &[]));
        assert_eq!(nl.transact(&[0u8; NLMSG_HDRLEN]).unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn odd_error_codes_are_io_errors() {
        // The kernel sends a negative errno. Anything else is a malformed reply.
        for code in [i32::MIN, 5, i32::MAX] {
            let (mut nl, peer) = fake();
            let mut err = code.to_ne_bytes().to_vec();
            err.extend_from_slice(&[0u8; NLMSG_HDRLEN]);
            reply(&peer, &build_message(NLMSG_ERROR, 0, 1, &err, &[]));
            let e = nl.transact(&[0u8; NLMSG_HDRLEN]).unwrap_err();
            assert_eq!(e.raw_os_error(), Some(libc::EIO), "{code}");
        }
    }

    #[test]
    fn short_error_message_is_an_io_error() {
        let (mut nl, peer) = fake();
        reply(&peer, &build_message(NLMSG_ERROR, 0, 1, &[], &[]));
        let e = nl.transact(&[0u8; NLMSG_HDRLEN]).unwrap_err();
        assert_eq!(e.raw_os_error(), Some(libc::EIO));
    }

    #[test]
    fn matching_reply_later_in_a_datagram_is_found() {
        let (mut nl, peer) = fake();
        let mut both = build_message(RTM_NEWLINK, 0, 9, &ifinfomsg(1, 0, 0), &[]);
        both.extend_from_slice(&build_message(
            RTM_NEWLINK,
            0,
            1,
            &ifinfomsg(2, 0, 0),
            &[(IFLA_IFNAME, b"d1\0")],
        ));
        reply(&peer, &both);
        let link = parse_link(&nl.transact(&[0u8; NLMSG_HDRLEN]).unwrap()).unwrap();
        assert_eq!((link.index, link.name.as_str()), (2, "d1"));
    }

    #[test]
    fn receive_errors_are_returned() {
        let (mut nl, _peer) = fake();
        // Nothing is ever sent back, so the receive timeout ends the wait.
        let e = nl.transact(&[0u8; NLMSG_HDRLEN]).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::WouldBlock);
    }

    #[test]
    fn send_errors_are_returned() {
        let (mut nl, peer) = fake();
        drop(peer);
        let e = nl.transact(&[0u8; NLMSG_HDRLEN]).unwrap_err();
        assert!(e.raw_os_error().is_some(), "{e}");
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(64))]

        /// Any error code in a reply to our request is Ok (0) or an errno, never a panic.
        #[test]
        fn any_error_reply_is_handled(code: i32, extra in proptest::collection::vec(0u8.., 0..20)) {
            let (mut nl, peer) = fake();
            let mut err = code.to_ne_bytes().to_vec();
            err.extend(extra);
            reply(&peer, &build_message(NLMSG_ERROR, 0, 1, &err, &[]));
            match nl.transact(&[0u8; NLMSG_HDRLEN]) {
                Ok(payload) => proptest::prop_assert!(code == 0 && payload.is_empty()),
                Err(e) => {
                    let errno = e.raw_os_error().unwrap();
                    proptest::prop_assert!(errno > 0);
                    if code < 0 && code != i32::MIN {
                        proptest::prop_assert_eq!(errno, -code);
                    }
                }
            }
        }
    }

    #[test]
    fn skips_stale_replies_and_reports_errors() {
        let (mut nl, peer) = fake();
        let stale = build_message(RTM_NEWLINK, 0, 7, &ifinfomsg(1, 0, 0), &[]);
        let mut err = Vec::new();
        err.extend_from_slice(&(-libc::EBUSY).to_ne_bytes());
        err.extend_from_slice(&[0u8; NLMSG_HDRLEN]);
        let err = build_message(NLMSG_ERROR, 0, 1, &err, &[]);
        reply(&peer, &stale);
        reply(&peer, &err);
        let e = nl.transact(&[0u8; NLMSG_HDRLEN]).unwrap_err();
        assert_eq!(e.raw_os_error(), Some(libc::EBUSY));
    }
}

#[cfg(test)]
mod props {
    use super::*;
    use proptest::prelude::*;

    fn attrs() -> impl Strategy<Value = Vec<(u16, Vec<u8>)>> {
        prop::collection::vec(
            (0u16..0x4000, prop::collection::vec(any::<u8>(), 0..40)),
            0..8,
        )
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        #[test]
        fn messages_and_attributes_round_trip(
            kind: u16,
            flags: u16,
            seq: u32,
            index: i32,
            ifflags: u32,
            change: u32,
            attrs in attrs(),
        ) {
            let refs: Vec<(u16, &[u8])> = attrs.iter().map(|(t, d)| (*t, d.as_slice())).collect();
            let body = ifinfomsg(index, ifflags, change);
            let msg = build_message(kind, flags, seq, &body, &refs);
            prop_assert_eq!(msg.len() % 4, 0);
            prop_assert_eq!(u16::from_ne_bytes([msg[6], msg[7]]), flags);
            let msgs = split_messages(&msg);
            prop_assert_eq!(msgs.len(), 1);
            let (k, s, payload) = msgs[0];
            prop_assert_eq!((k, s), (kind, seq));
            prop_assert_eq!(&payload[..IFINFOMSG_LEN], &body[..]);
            prop_assert_eq!(parse_attrs(&payload[IFINFOMSG_LEN..]), refs);
        }

        #[test]
        fn link_fields_round_trip(
            index: i32,
            ifflags: u32,
            name in "[a-z0-9._-]{1,15}",
            address: Option<[u8; 6]>,
            perm: Option<[u8; 6]>,
        ) {
            let mut name_attr = name.clone().into_bytes();
            name_attr.push(0);
            let mut refs: Vec<(u16, &[u8])> = vec![(IFLA_IFNAME, &name_attr)];
            if let Some(a) = &address {
                refs.push((IFLA_ADDRESS, a));
            }
            if let Some(p) = &perm {
                refs.push((IFLA_PERM_ADDRESS, p));
            }
            let msg = build_message(RTM_NEWLINK, 0, 1, &ifinfomsg(index, ifflags, 0), &refs);
            let link = parse_link(split_messages(&msg)[0].2).unwrap();
            prop_assert_eq!(link.index, index);
            prop_assert_eq!(link.flags, ifflags);
            prop_assert_eq!(link.is_up(), ifflags & IFF_UP != 0);
            prop_assert_eq!(link.name, name);
            prop_assert_eq!(link.address, address.map(MacAddr));
            prop_assert_eq!(link.perm_address, perm.map(MacAddr));
        }

        #[test]
        fn parsers_never_panic(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
            for (_, _, payload) in split_messages(&bytes) {
                prop_assert!(payload.len() + NLMSG_HDRLEN <= bytes.len());
                let _ = parse_link(payload);
            }
            for (_, data) in parse_attrs(&bytes) {
                prop_assert!(data.len() + 4 <= bytes.len());
            }
            let _ = parse_link(&bytes);
        }

        #[test]
        fn split_finds_every_message(
            parts in prop::collection::vec((any::<u16>(), any::<u32>(), prop::collection::vec(any::<u8>(), 0..30)), 0..6),
        ) {
            let mut buf = Vec::new();
            for (kind, seq, body) in &parts {
                buf.extend(build_message(*kind, 0, *seq, body, &[]));
            }
            let msgs = split_messages(&buf);
            prop_assert_eq!(msgs.len(), parts.len());
            for ((k, s, payload), (kind, seq, body)) in msgs.into_iter().zip(&parts) {
                prop_assert_eq!((k, s), (*kind, *seq));
                // The body is padded to 4 bytes.
                prop_assert_eq!(&payload[..body.len()], &body[..]);
                prop_assert_eq!(payload.len(), align4(body.len()));
            }
        }
    }
}
