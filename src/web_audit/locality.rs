//! Host locality classification, a port of the site's `ssrf.ts`.
//!
//! Every host the engine touches, the audit target and each redirect hop
//! alike, is classified here before a connection is made. The site refuses
//! everything non-public; the local engine keeps the same vocabulary and
//! lets the caller decide what each class may do (local targets never reach
//! external DNS resolvers, metadata endpoints are never contacted).
//!
//! Classification order, top to bottom, first rule wins:
//!
//! ```text
//! host (lowercased, trailing dots and brackets stripped, zone id dropped)
//!   |
//!   |-- empty ............................... error: empty host
//!   |-- "localhost" / "*.localhost" ......... Local          (no resolution)
//!   |-- "metadata.google.internal" .......... Metadata       (no resolution)
//!   |-- "*.internal" ........................ Local          (no resolution)
//!   |-- IPv6 literal (contains ':') ......... class of the address
//!   |       unparseable ..................... error
//!   |-- IPv4 literal (any inet_aton form) ... class of the address
//!   |       dotted, short-dotted, decimal, octal, hex
//!   |-- single label (no '.') ............... Local          (no resolution)
//!   '-- everything else ..................... resolve with the system resolver,
//!           then the most restrictive class among the answers:
//!           Metadata > Local > Public; no answers ............ error
//! ```
//!
//! Address classes:
//!
//! - `Metadata`: `169.254.0.0/16` (the range AWS, Azure, GCP and Oracle serve
//!   instance metadata from), `fd00:ec2::254` (AWS over IPv6), `fd00:ec2::23` (EKS
//!   Pod Identity over IPv6), `fd20:ce::254` (GCP over IPv6), `fd00:c1::a9fe:a9fe`
//!   (Oracle over IPv6), `fe80::a9fe:a9fe` (OpenStack and Akamai over IPv6),
//!   `fd00:a9fe:a9fe::1` (Akamai over IPv6), `fd00:42::42` (Scaleway over IPv6),
//!   `100.100.100.200` (Alibaba Cloud), and `168.63.129.16` (Azure's WireServer, the
//!   platform endpoint a VM's agent reads its configuration from). An IPv6 address
//!   is metadata when any IPv4 address it can carry is.
//! - `Local`: every IPv4 range anc.dev refuses outside the metadata addresses
//!   (this network `0.0.0.0/8`, loopback, RFC 1918, CGNAT `100.64.0.0/10`, the IETF
//!   protocol assignments, the documentation and benchmarking blocks, the 6to4 relay
//!   anycast, multicast and the reserved `240.0.0.0/4`), and any IPv6 address outside
//!   the global unicast range (`2000::/3`) or inside the IETF protocol or
//!   documentation blocks, unique-local and link-local included.
//! - An IPv6 address that delivers to an IPv4 address takes that address's class:
//!   IPv4-mapped, IPv4-compatible, IPv4-translated, NAT64's well-known prefix, 6to4,
//!   and an ISATAP interface identifier under a global prefix.
//! - `Public`: anything else.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};

/// Where a host lives, decided before any connection is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locality {
    /// Reachable from the open internet: the class anc.dev itself audits.
    Public,
    /// Loopback, private, link-local, unique-local, and every other address
    /// anc.dev refuses that is not metadata: the reserved, documentation,
    /// benchmarking, multicast and IETF protocol blocks. Audited as the
    /// machine's own network, and never sent to an external DNS resolver.
    Local,
    /// A cloud instance-metadata endpoint: refused outright.
    Metadata,
}

impl Locality {
    /// The class name as it appears in evidence strings.
    pub fn as_str(self) -> &'static str {
        match self {
            Locality::Public => "public",
            Locality::Local => "local",
            Locality::Metadata => "metadata",
        }
    }
}

impl fmt::Display for Locality {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why a host could not be classified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClassifyError {
    /// The host string is empty.
    EmptyHost,
    /// A bracketed or colon-bearing host that is not an IPv6 address.
    UnparseableIpv6(String),
    /// The system resolver returned no usable address for the host.
    Unresolvable {
        /// The host that failed to resolve.
        host: String,
        /// The resolver's own account of the failure.
        detail: String,
    },
}

impl fmt::Display for ClassifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClassifyError::EmptyHost => f.write_str("empty hostname"),
            ClassifyError::UnparseableIpv6(_) => f.write_str("unparseable ipv6 literal"),
            ClassifyError::Unresolvable { host, detail } => {
                write!(f, "{host} did not resolve: {detail}")
            }
        }
    }
}

impl std::error::Error for ClassifyError {}

/// Name-to-address lookup, injectable so tests can prove a host was
/// classified by shape without any lookup taking place.
pub trait Resolver {
    /// Every address the host resolves to, or the resolver's failure text.
    fn resolve(&self, host: &str) -> Result<Vec<IpAddr>, String>;

    /// [`Resolver::resolve`] with what connecting to an address also needs: an
    /// IPv6 link-local address's scope. The port is not meaningful.
    fn resolve_sockets(&self, host: &str) -> Result<Vec<SocketAddr>, String> {
        let ips = self.resolve(host)?;
        Ok(ips.into_iter().map(|ip| SocketAddr::new(ip, 0)).collect())
    }
}

/// The machine's own configured resolver, through `std::net::ToSocketAddrs`.
/// No third-party resolver is ever consulted for classification.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemResolver;

impl Resolver for SystemResolver {
    fn resolve(&self, host: &str) -> Result<Vec<IpAddr>, String> {
        let addrs = self.resolve_sockets(host)?;
        Ok(addrs.into_iter().map(|a| a.ip()).collect())
    }

    fn resolve_sockets(&self, host: &str) -> Result<Vec<SocketAddr>, String> {
        (host, 0)
            .to_socket_addrs()
            .map(Iterator::collect)
            .map_err(|e| e.to_string())
    }
}

/// The one spelling of a name its lookups go by: DNS names are case-insensitive,
/// and a URL can spell one with its root dot.
pub fn name_of(host: &str) -> String {
    host.trim().trim_end_matches('.').to_ascii_lowercase()
}

/// The IPv6 addresses AWS, GCP, Oracle, OpenStack, Akamai and Scaleway serve instance
/// metadata on, and the one EKS Pod Identity serves credentials on.
const METADATA_IPV6: [Ipv6Addr; 7] = [
    Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x254),
    Ipv6Addr::new(0xfd20, 0x00ce, 0, 0, 0, 0, 0, 0x254),
    Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0xa9fe, 0xa9fe),
    Ipv6Addr::new(0xfd00, 0xa9fe, 0xa9fe, 0, 0, 0, 0, 1),
    Ipv6Addr::new(0xfd00, 0x0042, 0, 0, 0, 0, 0, 0x42),
    Ipv6Addr::new(0xfd00, 0x00c1, 0, 0, 0, 0, 0xa9fe, 0xa9fe),
    Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x23),
];

/// Alibaba Cloud's instance metadata address and Azure's WireServer, outside
/// `169.254.0.0/16`.
const METADATA_IPV4: [Ipv4Addr; 2] = [
    Ipv4Addr::new(100, 100, 100, 200),
    Ipv4Addr::new(168, 63, 129, 16),
];

/// Classify one resolved or literal address.
pub fn classify_ip(ip: IpAddr) -> Locality {
    match ip {
        IpAddr::V4(v4) => classify_ipv4(v4),
        IpAddr::V6(v6) => classify_ipv6(v6),
    }
}

fn classify_ipv4(ip: Ipv4Addr) -> Locality {
    let [a, b, _, _] = ip.octets();
    if (a == 169 && b == 254) || METADATA_IPV4.contains(&ip) {
        return Locality::Metadata;
    }
    if site_blocked_ipv4_range(ip).is_some() {
        Locality::Local
    } else {
        Locality::Public
    }
}

fn classify_ipv6(ip: Ipv6Addr) -> Locality {
    if METADATA_IPV6.contains(&ip)
        || embedded_ipv4s(ip).any(|v4| classify_ipv4(v4) == Locality::Metadata)
    {
        return Locality::Metadata;
    }
    if ip.is_unspecified() || ip.is_loopback() {
        return Locality::Local;
    }
    let seg = ip.segments();
    if seg[0] & 0xfe00 == 0xfc00 || seg[0] & 0xffc0 == 0xfe80 {
        return Locality::Local;
    }
    let global = is_global_ipv6(seg);
    if let Some(v4) = embedded_ipv4(ip) {
        let class = classify_ipv4(v4);
        // A 6to4 address is global unicast, so its interface identifier is read too.
        if class != Locality::Public || !global {
            return class;
        }
    }
    if !global {
        return Locality::Local;
    }
    isatap_ipv4(seg).map_or(Locality::Public, classify_ipv4)
}

/// Inside the global unicast range (`2000::/3`, RFC 4291) and outside the IETF
/// protocol assignments (`2001::/23`, RFC 2928), which hold Teredo and the
/// benchmarking and ORCHID blocks, and the documentation prefixes (`2001:db8::/32`,
/// RFC 3849, and `3fff::/20`, RFC 9637).
fn is_global_ipv6(seg: [u16; 8]) -> bool {
    seg[0] & 0xe000 == 0x2000
        && !(seg[0] == 0x2001 && (seg[1] < 0x0200 || seg[1] == 0x0db8))
        && !(seg[0] == 0x3fff && seg[1] < 0x1000)
}

/// The IPv4 address an ISATAP interface identifier carries (RFC 5214), read under
/// any prefix: the identifier marks it, not the prefix. The mask ignores the
/// universal and group bits, as the site engine's does.
fn isatap_ipv4(seg: [u16; 8]) -> Option<Ipv4Addr> {
    (seg[4] & 0xfcff == 0 && seg[5] == 0x5efe)
        .then(|| Ipv4Addr::from((u32::from(seg[6]) << 16) | u32::from(seg[7])))
}

/// Every IPv4 address an IPv6 spelling may carry, for the metadata check alone: the
/// address it delivers to, an ISATAP interface identifier under any prefix, NAT64's
/// local-use prefix (RFC 8215) read at each layout RFC 6052 allows inside it, since
/// the operator's prefix length is not in the address, and Teredo's server and
/// client (RFC 4380).
fn embedded_ipv4s(ip: Ipv6Addr) -> impl Iterator<Item = Ipv4Addr> {
    let seg = ip.segments();
    let bits = u128::from(ip);
    let at = |shift: u32| Ipv4Addr::from((bits >> shift) as u32);
    let split = |high: u32, high_bits: u32, low: u32| {
        let low_bits = 32 - high_bits;
        let high = ((bits >> high) as u32) & ((1 << high_bits) - 1);
        let low = ((bits >> low) as u32) & ((1 << low_bits) - 1);
        Ipv4Addr::from((high << low_bits) | low)
    };
    let local_use = matches!(seg, [0x64, 0xff9b, 1, ..])
        .then(|| [split(64, 16, 40), split(64, 8, 32), at(24), at(0)]);
    let teredo = matches!(seg, [0x2001, 0, ..]).then(|| [at(64), Ipv4Addr::from(!(bits as u32))]);
    embedded_ipv4(ip)
        .into_iter()
        .chain(isatap_ipv4(seg))
        .chain(local_use.into_iter().flatten())
        .chain(teredo.into_iter().flatten())
}

/// The IPv4 address an IPv6 spelling delivers to, which is the class it takes:
/// IPv4-mapped and IPv4-compatible (RFC 4291), IPv4-translated (RFC 2765), NAT64's
/// well-known prefix (RFC 6052), and 6to4 (RFC 3056).
fn embedded_ipv4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let seg = ip.segments();
    let v4 = |high: u16, low: u16| Ipv4Addr::from(((high as u32) << 16) | low as u32);
    match seg {
        [0, 0, 0, 0, 0, 0 | 0xffff, ..]
        | [0, 0, 0, 0, 0xffff, 0, ..]
        | [0x64, 0xff9b, 0, 0, 0, 0, ..] => Some(v4(seg[6], seg[7])),
        [0x2002, high, low, ..] => Some(v4(high, low)),
        _ => None,
    }
}

/// Parse an IPv4 literal in any `inet_aton` form: one to four dotted parts,
/// each decimal, octal (leading `0`) or hex (`0x`), with the last part
/// filling the remaining bytes.
pub fn parse_ipv4_literal(host: &str) -> Option<Ipv4Addr> {
    if host.is_empty() {
        return None;
    }
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() > 4 {
        return None;
    }
    let mut values = Vec::with_capacity(parts.len());
    for part in parts {
        values.push(parse_ipv4_part(part)?);
    }
    let last = *values.last()?;
    let last_width_bytes = 4 - (values.len() - 1) as u32;
    if last_width_bytes < 4 && last >= 1u64 << (8 * last_width_bytes) {
        return None;
    }
    if last_width_bytes == 4 && last > u32::MAX as u64 {
        return None;
    }
    if values[..values.len() - 1].iter().any(|v| *v > 255) {
        return None;
    }
    let mut out = last;
    for (i, v) in values[..values.len() - 1].iter().enumerate() {
        out += v << (8 * (3 - i as u32));
    }
    Some(Ipv4Addr::from(out as u32))
}

fn parse_ipv4_part(part: &str) -> Option<u64> {
    if part.is_empty() {
        return None;
    }
    let lower = part.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix("0x") {
        if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        return u64::from_str_radix(hex, 16).ok();
    }
    if lower.starts_with('0') {
        if !lower.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
            return None;
        }
        return u64::from_str_radix(&lower, 8).ok();
    }
    if !lower.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    lower.parse().ok()
}

/// Parse a bracket-stripped IPv6 literal. A zone id (`%eth0`) is dropped,
/// `::` compression is expanded, and a trailing IPv4 tail in any
/// `inet_aton` form fills the last two groups.
pub fn parse_ipv6_literal(host: &str) -> Option<Ipv6Addr> {
    if !host.contains(':') {
        return None;
    }
    let zoneless = host.split('%').next().unwrap_or("");
    let halves: Vec<&str> = zoneless.split("::").collect();
    if halves.len() > 2 {
        return None;
    }
    let head = parse_ipv6_groups(halves[0])?;
    let groups: Vec<u16> = if halves.len() == 2 {
        let tail = parse_ipv6_groups(halves[1])?;
        let fill = 8usize.checked_sub(head.len() + tail.len())?;
        let mut all = head;
        all.extend(std::iter::repeat_n(0, fill));
        all.extend(tail);
        all
    } else {
        head
    };
    if groups.len() != 8 {
        return None;
    }
    let mut seg = [0u16; 8];
    seg.copy_from_slice(&groups);
    Some(Ipv6Addr::from(seg))
}

fn parse_ipv6_groups(segment: &str) -> Option<Vec<u16>> {
    if segment.is_empty() {
        return Some(Vec::new());
    }
    let mut groups = Vec::new();
    for g in segment.split(':') {
        if g.contains('.') {
            let v4 = u32::from(parse_ipv4_literal(g)?);
            groups.push((v4 >> 16) as u16);
            groups.push((v4 & 0xffff) as u16);
        } else {
            if g.is_empty() || g.len() > 4 || !g.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            groups.push(u16::from_str_radix(g, 16).ok()?);
        }
    }
    Some(groups)
}

/// A host as this module compares it: trimmed, lowercase, trailing dots dropped.
pub(crate) fn normalized_host(raw_host: &str) -> String {
    let host = raw_host.trim().to_ascii_lowercase();
    host.trim_end_matches('.').to_string()
}

/// Classify a host by shape alone. `Ok(None)` means the host is a name that
/// only the resolver can place.
pub fn classify_literal(raw_host: &str) -> Result<Option<Locality>, ClassifyError> {
    let host = normalized_host(raw_host);
    let host = host.as_str();
    if host.is_empty() {
        return Err(ClassifyError::EmptyHost);
    }
    if host == "localhost" || host.ends_with(".localhost") {
        return Ok(Some(Locality::Local));
    }
    if host == "metadata.google.internal" {
        return Ok(Some(Locality::Metadata));
    }
    if host.ends_with(".internal") {
        return Ok(Some(Locality::Local));
    }
    if let Some(inner) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        return parse_ipv6_literal(inner)
            .map(|v6| Some(classify_ipv6(v6)))
            .ok_or_else(|| ClassifyError::UnparseableIpv6(raw_host.to_string()));
    }
    if host.contains(':') {
        return parse_ipv6_literal(host)
            .map(|v6| Some(classify_ipv6(v6)))
            .ok_or_else(|| ClassifyError::UnparseableIpv6(raw_host.to_string()));
    }
    if let Some(v4) = parse_ipv4_literal(host) {
        return Ok(Some(classify_ipv4(v4)));
    }
    if !host.contains('.') {
        return Ok(Some(Locality::Local));
    }
    Ok(None)
}

/// The ranges anc.dev refuses by shape, with the site's spelling of each. Outside
/// the metadata addresses, these are the IPv4 addresses the rules class local.
const SITE_BLOCKED_IPV4_RANGES: [(Ipv4Addr, u32); 16] = [
    (Ipv4Addr::new(0, 0, 0, 0), 8),
    (Ipv4Addr::new(10, 0, 0, 0), 8),
    (Ipv4Addr::new(100, 64, 0, 0), 10),
    (Ipv4Addr::new(127, 0, 0, 0), 8),
    (Ipv4Addr::new(168, 63, 129, 16), 32),
    (Ipv4Addr::new(169, 254, 0, 0), 16),
    (Ipv4Addr::new(172, 16, 0, 0), 12),
    (Ipv4Addr::new(192, 0, 0, 0), 24),
    (Ipv4Addr::new(192, 0, 2, 0), 24),
    (Ipv4Addr::new(192, 88, 99, 0), 24),
    (Ipv4Addr::new(192, 168, 0, 0), 16),
    (Ipv4Addr::new(198, 18, 0, 0), 15),
    (Ipv4Addr::new(198, 51, 100, 0), 24),
    (Ipv4Addr::new(203, 0, 113, 0), 24),
    (Ipv4Addr::new(224, 0, 0, 0), 4),
    (Ipv4Addr::new(240, 0, 0, 0), 4),
];

fn site_blocked_ipv4_range(ip: Ipv4Addr) -> Option<&'static (Ipv4Addr, u32)> {
    let value = u32::from(ip);
    SITE_BLOCKED_IPV4_RANGES.iter().find(|(base, bits)| {
        let mask = if *bits == 0 {
            0
        } else {
            u32::MAX << (32 - bits)
        };
        value & mask == u32::from(*base)
    })
}

fn site_blocked_ipv4_reason(ip: Ipv4Addr) -> Option<String> {
    site_blocked_ipv4_range(ip)
        .map(|(base, bits)| format!("ipv4 {ip} is in blocked range {base}/{bits}"))
}

/// IPv6 prefixes the site engine refuses outright, in its order: none holds a public
/// audit target.
const SITE_REFUSED_IPV6_PREFIXES: [(&str, &str, u16, u16); 6] = [
    ("unique-local", "fc00::/7", 0xfc00, 0xfe00),
    ("link-local", "fe80::/10", 0xfe80, 0xffc0),
    ("NAT64 local-use", "64:ff9b:1::/48", 0, 0),
    ("special-purpose", "2001::/23", 0, 0),
    ("documentation", "2001:db8::/32", 0, 0),
    ("documentation", "3fff::/20", 0, 0),
];

fn in_site_refused_prefix(index: usize, seg: [u16; 8]) -> bool {
    match index {
        2 => seg[..3] == [0x64, 0xff9b, 1],
        3 => seg[0] == 0x2001 && seg[1] < 0x0200,
        4 => seg[..2] == [0x2001, 0x0db8],
        5 => seg[0] == 0x3fff && seg[1] < 0x1000,
        _ => {
            let (_, _, value, mask) = SITE_REFUSED_IPV6_PREFIXES[index];
            seg[0] & mask == value
        }
    }
}

fn site_blocked_ipv6_reason(ip: Ipv6Addr) -> Option<String> {
    if ip.is_unspecified() {
        return Some("ipv6 unspecified address (::)".to_string());
    }
    if ip.is_loopback() {
        return Some("ipv6 loopback (::1)".to_string());
    }
    let seg = ip.segments();
    let refused = (0..SITE_REFUSED_IPV6_PREFIXES.len()).find(|&i| in_site_refused_prefix(i, seg));
    if let Some(i) = refused {
        let (label, prefix, _, _) = SITE_REFUSED_IPV6_PREFIXES[i];
        return Some(format!("ipv6 {label} ({prefix})"));
    }
    let carried = |v4| site_blocked_ipv4_reason(v4).map(|reason| format!("ipv4-in-ipv6: {reason}"));
    let global = seg[0] & 0xe000 == 0x2000;
    if let Some(v4) = embedded_ipv4(ip) {
        let reason = carried(v4);
        // A 6to4 address is global unicast, so its interface identifier is read too.
        if reason.is_some() || !global {
            return reason;
        }
    }
    if !global {
        return Some("ipv6 outside global unicast (2000::/3)".to_string());
    }
    isatap_ipv4(seg).and_then(carried)
}

/// How the refusal of a named metadata address, or a name that resolves to a
/// metadata address, ends: the words a caller can tell it by once it is text.
pub const METADATA_ENDPOINT: &str = "is a cloud metadata endpoint";

/// Why a metadata host is refused. An address refused by name says so rather than
/// giving the site's reason, which names a range: the site refuses all of
/// `100.64.0.0/10`, and `100.100.100.201` audits as local here.
pub fn metadata_refusal(host: &str) -> String {
    let named = match host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        Some(inner) => parse_ipv6_literal(inner).is_some_and(|ip| {
            METADATA_IPV6.contains(&ip) || embedded_ipv4s(ip).any(|v4| METADATA_IPV4.contains(&v4))
        }),
        None => parse_ipv4_literal(host).is_some_and(|ip| METADATA_IPV4.contains(&ip)),
    };
    let site = if named { None } else { site_block_reason(host) };
    site.unwrap_or_else(|| format!("{host} {METADATA_ENDPOINT}"))
}

/// The reason anc.dev gives for refusing a host by its shape alone, when
/// it has one, so a refusal the site would also make carries the site's
/// wording. Names are never resolved here.
pub fn site_block_reason(raw_host: &str) -> Option<String> {
    let host = normalized_host(raw_host);
    let host = host.as_str();
    if host.is_empty() {
        return Some("empty hostname".to_string());
    }
    if host == "localhost" || host.ends_with(".localhost") {
        return Some("localhost is not a public host".to_string());
    }
    if host == "metadata.google.internal" {
        return Some("cloud metadata hostnames are blocked".to_string());
    }
    if host.ends_with(".internal") {
        return Some("internal hostnames are not public hosts".to_string());
    }
    if let Some(inner) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        return match parse_ipv6_literal(inner) {
            Some(v6) => site_blocked_ipv6_reason(v6),
            None => Some("unparseable ipv6 literal".to_string()),
        };
    }
    if host.contains(':')
        && let Some(v6) = parse_ipv6_literal(host)
    {
        return site_blocked_ipv6_reason(v6);
    }
    parse_ipv4_literal(host).and_then(site_blocked_ipv4_reason)
}

/// Classify a host: by shape when the form decides it, otherwise by the
/// class of every address the resolver returns, most restrictive first.
pub fn classify_host(host: &str, resolver: &dyn Resolver) -> Result<Locality, ClassifyError> {
    if let Some(class) = classify_literal(host)? {
        return Ok(class);
    }
    let name = name_of(host);
    let addrs = resolver
        .resolve(&name)
        .map_err(|detail| ClassifyError::Unresolvable {
            host: name.clone(),
            detail,
        })?;
    if addrs.is_empty() {
        return Err(ClassifyError::Unresolvable {
            host: name,
            detail: "no addresses returned".to_string(),
        });
    }
    let mut class = Locality::Public;
    for ip in addrs {
        match classify_ip(ip) {
            Locality::Metadata => return Ok(Locality::Metadata),
            Locality::Local => class = Locality::Local,
            Locality::Public => {}
        }
    }
    Ok(class)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::IpAddr;

    /// A resolver that fails the test if the classifier consults it.
    struct PanicResolver;

    impl Resolver for PanicResolver {
        fn resolve(&self, host: &str) -> Result<Vec<IpAddr>, String> {
            panic!("classifier resolved {host}; shape-classifiable hosts must not resolve")
        }
    }

    struct FixedResolver(Vec<IpAddr>);

    impl Resolver for FixedResolver {
        fn resolve(&self, _host: &str) -> Result<Vec<IpAddr>, String> {
            Ok(self.0.clone())
        }
    }

    struct FailingResolver;

    impl Resolver for FailingResolver {
        fn resolve(&self, host: &str) -> Result<Vec<IpAddr>, String> {
            Err(format!("no such host: {host}"))
        }
    }

    fn shape(host: &str) -> Locality {
        classify_host(host, &PanicResolver).unwrap_or_else(|e| panic!("{host}: {e}"))
    }

    // One row per form in the site's `web-audit-ssrf.test.ts` table plus the
    // plan's KTD10 additions.
    #[test]
    fn local_forms_classify_without_resolution() {
        let rows = [
            ("loopback ipv6", "[::1]"),
            ("loopback ipv6 bare", "::1"),
            ("loopback ipv4", "127.0.0.1"),
            ("rfc1918 10/8", "10.1.2.3"),
            ("rfc1918 192.168/16", "192.168.0.5"),
            ("rfc1918 172.16/12", "172.20.1.1"),
            ("localhost hostname", "localhost"),
            ("localhost subdomain", "app.localhost"),
            ("localhost trailing dot", "localhost."),
            ("decimal ip literal (127.0.0.1)", "2130706433"),
            ("octal ip literal (127.0.0.1)", "0177.0.0.1"),
            ("hex ip literal (127.0.0.1)", "0x7f.0.0.1"),
            ("short dotted (127.1)", "127.1"),
            ("mixed radix (10.1.2.3)", "0x0a.1.2.3"),
            ("mixed radix octal (192.168.0.1)", "0300.0250.0.1"),
            ("unspecified 0.0.0.0", "0.0.0.0"),
            ("ipv4-mapped ipv6 loopback", "[::ffff:127.0.0.1]"),
            ("ipv4-compatible ipv6 rfc1918", "[::10.0.0.1]"),
            ("cgnat 100.64/10", "100.64.0.1"),
            ("cgnat beside alibaba cloud metadata", "100.100.100.201"),
            ("unique-local beside gcp metadata", "[fd20:ce::253]"),
            ("link-local beside openstack metadata", "[fe80::a9fe:a9fd]"),
            ("unique-local beside scaleway metadata", "[fd00:42::41]"),
            ("dot-internal hostname with trailing dots", "db.internal.."),
            ("localhost with trailing dots", "localhost.."),
            ("ipv6 unique-local fc00::/7", "[fd00::1]"),
            ("ipv6 link-local fe80::/10", "[fe80::1]"),
            ("ipv6 link-local with zone id", "fe80::1%eth0"),
            ("ipv6 unspecified", "[::]"),
            ("single-label hostname", "intranet"),
            ("dot-internal hostname", "intranet.corp.internal"),
            ("uppercase localhost", "LOCALHOST"),
        ];
        for (label, host) in rows {
            assert_eq!(shape(host), Locality::Local, "{label}: {host}");
        }
    }

    #[test]
    fn metadata_forms_classify_without_resolution() {
        let rows = [
            ("cloud metadata ip", "169.254.169.254"),
            ("link-local ipv4 (metadata range)", "169.254.1.1"),
            ("metadata ip as decimal", "2852039166"),
            ("gcp metadata hostname", "metadata.google.internal"),
            ("ipv4-mapped metadata", "[::ffff:169.254.169.254]"),
            ("aws imds ipv6", "[fd00:ec2::254]"),
            ("gcp metadata ipv6", "[fd20:ce::254]"),
            ("openstack and akamai metadata ipv6", "[fe80::a9fe:a9fe]"),
            ("akamai metadata ipv6", "[fd00:a9fe:a9fe::1]"),
            ("scaleway metadata ipv6", "[fd00:42::42]"),
            (
                "metadata hostname with trailing dots",
                "metadata.google.internal..",
            ),
            ("alibaba cloud metadata", "100.100.100.200"),
            ("alibaba cloud metadata as decimal", "1684301000"),
            (
                "ipv4-mapped alibaba cloud metadata",
                "[::ffff:100.100.100.200]",
            ),
            ("azure wireserver", "168.63.129.16"),
            ("nat64 of link-local metadata", "[64:ff9b::a9fe:a9fe]"),
            ("nat64 of alibaba cloud metadata", "[64:ff9b::6464:64c8]"),
            (
                "local-use nat64 of link-local metadata",
                "[64:ff9b:1::a9fe:a9fe]",
            ),
            (
                "local-use nat64 of alibaba cloud metadata",
                "[64:ff9b:1::6464:64c8]",
            ),
            ("siit of link-local metadata", "[::ffff:0:a9fe:a9fe]"),
            ("siit of alibaba cloud metadata", "[::ffff:0:6464:64c8]"),
            ("6to4 of link-local metadata", "[2002:a9fe:a9fe::]"),
            ("6to4 of alibaba cloud metadata", "[2002:6464:64c8::]"),
            (
                "local-use nat64 with bits inside the /48",
                "[64:ff9b:1:abcd::a9fe:a9fe]",
            ),
            (
                "6to4 with subnet and interface bits",
                "[2002:a9fe:a9fe:1::5]",
            ),
            ("ipv4-mapped azure wireserver", "[::ffff:168.63.129.16]"),
            (
                "local-use nat64 of link-local metadata, /64 layout",
                "[64:ff9b:1:0:a9:fea9:fe00:0]",
            ),
            (
                "local-use nat64 of link-local metadata, /56 layout",
                "[64:ff9b:1:a9:fe:a9fe::]",
            ),
            (
                "local-use nat64 of link-local metadata, /48 layout",
                "[64:ff9b:1:a9fe:a9:fe00::]",
            ),
            (
                "teredo with a link-local metadata client",
                "[2001:0:4136:e378:8000:63bf:5601:5601]",
            ),
            (
                "teredo with a link-local metadata server",
                "[2001:0:a9fe:a9fe::]",
            ),
            (
                "isatap of link-local metadata in a global prefix",
                "[2607:f8b0::5efe:a9fe:a9fe]",
            ),
            (
                "isatap of link-local metadata, universal bit set",
                "[2607:f8b0::200:5efe:a9fe:a9fe]",
            ),
            (
                "isatap of link-local metadata behind a public 6to4 prefix",
                "[2002:808:808:1:0:5efe:a9fe:a9fe]",
            ),
            (
                "isatap of link-local metadata, link-local prefix",
                "[fe80::5efe:a9fe:a9fe]",
            ),
            (
                "isatap of link-local metadata, unique-local prefix",
                "[fd00::5efe:a9fe:a9fe]",
            ),
            ("oracle cloud metadata ipv6", "[fd00:c1::a9fe:a9fe]"),
            ("eks pod identity ipv6", "[fd00:ec2::23]"),
            (
                "local-use nat64 of alibaba cloud metadata, /64 layout",
                "[64:ff9b:1:0:64:6464:c800:0]",
            ),
            (
                "local-use nat64 of alibaba cloud metadata, /56 layout",
                "[64:ff9b:1:64:64:64c8::]",
            ),
            (
                "local-use nat64 of alibaba cloud metadata, /48 layout",
                "[64:ff9b:1:6464:64:c800::]",
            ),
        ];
        for (label, host) in rows {
            assert_eq!(shape(host), Locality::Metadata, "{label}: {host}");
        }
    }

    #[test]
    fn public_literals_classify_without_resolution() {
        assert_eq!(shape("93.184.216.34"), Locality::Public);
        assert_eq!(shape("168.63.129.17"), Locality::Public);
        for translated in [
            "[64:ff9b::808:808]",
            "[::ffff:0:808:808]",
            "[2002:808:808::]",
            "[2003:a9fe:a9fe::]",
            "[2607:f8b0::5efe:808:808]",
        ] {
            assert_eq!(shape(translated), Locality::Public, "{translated}");
        }
        // Outside the global unicast range, or inside the IETF protocol block, no
        // public target's hop may reach one; a local target the operator names can.
        for non_global in [
            "[64:ff9b:1::808:808]",
            "[64:ff9a::a9fe:a9fe]",
            "[64:ff9b:0:1::a9fe:a9fe]",
            "[64:ff9b:2::a9fe:a9fe]",
            "[::fffe:0:a9fe:a9fe]",
            "[::ffff:1:a9fe:a9fe]",
            "[2001:0:4136:e378:8000:63bf:3fff:fdd2]",
            "[2001:1ff::1]",
            "[5f00::1]",
            "[ff02::1]",
            "[2001:db8::1]",
            "[3fff::1]",
            "[2002:808:808::5efe:a00:1]",
            "[fd00:c1::a9fe:a9fd]",
        ] {
            assert_eq!(shape(non_global), Locality::Local, "{non_global}");
        }
        assert_eq!(shape("[2001:200::1]"), Locality::Public);
        for private in ["[64:ff9b::a00:1]", "[2002:a00:1::]"] {
            assert_eq!(shape(private), Locality::Local, "{private}");
        }
        assert_eq!(
            shape("[2606:2800:220:1:248:1893:25c8:1946]"),
            Locality::Public
        );
        assert_eq!(
            shape("2606:2800:220:1:248:1893:25c8:1946"),
            Locality::Public
        );
    }

    #[test]
    fn fqdn_classifies_by_resolved_address_class() {
        let public = FixedResolver(vec!["93.184.216.34".parse().unwrap()]);
        assert_eq!(
            classify_host("example.com", &public).unwrap(),
            Locality::Public
        );
        let private = FixedResolver(vec!["10.0.0.7".parse().unwrap()]);
        assert_eq!(
            classify_host("intranet.example.com", &private).unwrap(),
            Locality::Local
        );
        let split = FixedResolver(vec![
            "93.184.216.34".parse().unwrap(),
            "10.0.0.7".parse().unwrap(),
        ]);
        assert_eq!(
            classify_host("split.example.com", &split).unwrap(),
            Locality::Local
        );
        let imds = FixedResolver(vec![
            "10.0.0.7".parse().unwrap(),
            "169.254.169.254".parse().unwrap(),
        ]);
        assert_eq!(
            classify_host("rebinding.example.com", &imds).unwrap(),
            Locality::Metadata
        );
    }

    #[test]
    fn unresolvable_and_empty_hosts_are_errors() {
        let err = classify_host("nope.invalid", &FailingResolver).unwrap_err();
        assert!(matches!(err, ClassifyError::Unresolvable { .. }), "{err}");
        assert!(err.to_string().contains("nope.invalid"));
        let empty = FixedResolver(vec![]);
        assert!(matches!(
            classify_host("empty.example.com", &empty).unwrap_err(),
            ClassifyError::Unresolvable { .. }
        ));
        assert!(matches!(
            classify_host("", &PanicResolver).unwrap_err(),
            ClassifyError::EmptyHost
        ));
        assert!(matches!(
            classify_host("[not-an-address]", &PanicResolver).unwrap_err(),
            ClassifyError::UnparseableIpv6(_)
        ));
    }

    #[test]
    fn site_block_reasons_carry_the_site_wording_by_shape_alone() {
        let reason = |host: &str| site_block_reason(host);
        for (host, site) in [
            (
                "[2001:0:4136:e378:8000:63bf:3fff:fdd2]",
                "ipv6 special-purpose (2001::/23)",
            ),
            (
                "[64:ff9b:1::808:808]",
                "ipv6 NAT64 local-use (64:ff9b:1::/48)",
            ),
            ("[2001:db8::1]", "ipv6 documentation (2001:db8::/32)"),
            ("[3fff::1]", "ipv6 documentation (3fff::/20)"),
            ("[ff02::1]", "ipv6 outside global unicast (2000::/3)"),
            (
                "[2002:808:808::5efe:a00:1]",
                "ipv4-in-ipv6: ipv4 10.0.0.1 is in blocked range 10.0.0.0/8",
            ),
        ] {
            assert_eq!(reason(host).as_deref(), Some(site), "{host}");
        }
        assert_eq!(reason("[2002:808:808::5efe:808:808]"), None);
        assert_eq!(
            reason("169.254.169.254").as_deref(),
            Some("ipv4 169.254.169.254 is in blocked range 169.254.0.0/16")
        );
        assert_eq!(
            reason("0x7f.0.0.1").as_deref(),
            Some("ipv4 127.0.0.1 is in blocked range 127.0.0.0/8")
        );
        assert_eq!(
            reason("100.100.1.1").as_deref(),
            Some("ipv4 100.100.1.1 is in blocked range 100.64.0.0/10")
        );
        assert_eq!(
            reason("[::]").as_deref(),
            Some("ipv6 unspecified address (::)")
        );
        assert_eq!(reason("[::1]").as_deref(), Some("ipv6 loopback (::1)"));
        assert_eq!(
            reason("[fd00:ec2::254]").as_deref(),
            Some("ipv6 unique-local (fc00::/7)")
        );
        assert_eq!(
            reason("[fe80::1%eth0]").as_deref(),
            Some("ipv6 link-local (fe80::/10)")
        );
        assert_eq!(
            reason("[::ffff:10.1.2.3]").as_deref(),
            Some("ipv4-in-ipv6: ipv4 10.1.2.3 is in blocked range 10.0.0.0/8")
        );
        assert_eq!(
            reason("LOCALHOST.").as_deref(),
            Some("localhost is not a public host")
        );
        assert_eq!(
            reason("db.internal").as_deref(),
            Some("internal hostnames are not public hosts")
        );
        assert_eq!(
            reason("metadata.google.internal").as_deref(),
            Some("cloud metadata hostnames are blocked")
        );
        assert_eq!(reason("[bad").as_deref(), None);
        assert_eq!(reason("[bad]").as_deref(), Some("unparseable ipv6 literal"));
        assert_eq!(reason("").as_deref(), Some("empty hostname"));
        assert_eq!(reason("example.com"), None);
        assert_eq!(reason("93.184.216.34"), None);
        assert_eq!(reason("intranet"), None);
    }

    #[test]
    fn site_block_reasons_cover_each_site_ipv4_range_to_its_edges() {
        let site: [(&str, u32); 16] = [
            ("0.0.0.0", 8),
            ("10.0.0.0", 8),
            ("100.64.0.0", 10),
            ("127.0.0.0", 8),
            ("168.63.129.16", 32),
            ("169.254.0.0", 16),
            ("172.16.0.0", 12),
            ("192.0.0.0", 24),
            ("192.0.2.0", 24),
            ("192.88.99.0", 24),
            ("192.168.0.0", 16),
            ("198.18.0.0", 15),
            ("198.51.100.0", 24),
            ("203.0.113.0", 24),
            ("224.0.0.0", 4),
            ("240.0.0.0", 4),
        ];
        for (base, bits) in site {
            let range = format!("{base}/{bits}");
            let first = u32::from(base.parse::<Ipv4Addr>().unwrap());
            let last = first | u32::MAX.checked_shr(bits).unwrap_or(0);
            for ip in [first, last].map(Ipv4Addr::from) {
                assert_eq!(
                    site_block_reason(&ip.to_string()),
                    Some(format!("ipv4 {ip} is in blocked range {range}")),
                    "{ip}"
                );
            }
            for ip in [first.checked_sub(1), last.checked_add(1)]
                .into_iter()
                .flatten()
                .map(Ipv4Addr::from)
            {
                let outside = site_block_reason(&ip.to_string()).unwrap_or_default();
                assert!(!outside.ends_with(&format!(" {range}")), "{ip}: {outside}");
            }
        }
    }

    #[test]
    fn every_site_blocked_ipv4_range_classes_local_unless_it_is_metadata() {
        let class = |host: &str| classify_host(host, &PanicResolver).unwrap();
        let metadata = [
            Ipv4Addr::new(168, 63, 129, 16),
            Ipv4Addr::new(169, 254, 0, 0),
        ];
        for (base, bits) in SITE_BLOCKED_IPV4_RANGES {
            let expected = if metadata.contains(&base) {
                Locality::Metadata
            } else {
                Locality::Local
            };
            let first = u32::from(base);
            let last = first | u32::MAX.checked_shr(bits).unwrap_or(0);
            for ip in [first, last].map(Ipv4Addr::from) {
                assert_eq!(class(&ip.to_string()), expected, "{ip}");
            }
            for ip in [first.checked_sub(1), last.checked_add(1)]
                .into_iter()
                .flatten()
                .map(|v| Ipv4Addr::from(v).to_string())
                .filter(|ip| site_block_reason(ip).is_none())
            {
                assert_eq!(class(&ip), Locality::Public, "{ip}");
            }
        }
        for spelling in [
            "0xcb007109",
            "[::ffff:203.0.113.9]",
            "[64:ff9b::cb00:7109]",
            "[2002:cb00:7109::1]",
        ] {
            assert_eq!(class(spelling), Locality::Local, "{spelling}");
        }
    }

    #[test]
    fn ipv4_literal_parser_mirrors_inet_aton() {
        let ip = |s: &str| parse_ipv4_literal(s).map(u32::from);
        assert_eq!(ip("127.0.0.1"), Some(0x7f00_0001));
        assert_eq!(ip("127.1"), Some(0x7f00_0001));
        assert_eq!(ip("2130706433"), Some(0x7f00_0001));
        assert_eq!(ip("0x7f.0.0.1"), Some(0x7f00_0001));
        assert_eq!(ip("0177.0.0.1"), Some(0x7f00_0001));
        assert_eq!(ip("0x7f000001"), Some(0x7f00_0001));
        assert_eq!(ip("1.2.3"), Some(0x0102_0003));
        assert_eq!(ip("256.0.0.1"), None);
        assert_eq!(ip("1.2.3.4.5"), None);
        assert_eq!(ip("1..2"), None);
        assert_eq!(ip("example.com"), None);
        assert_eq!(ip("4294967296"), None);
        assert_eq!(ip(""), None);
    }

    #[test]
    fn ipv6_literal_parser_handles_compression_zone_ids_and_v4_tails() {
        assert_eq!(
            parse_ipv6_literal("::1"),
            Some("::1".parse::<Ipv6Addr>().unwrap())
        );
        assert_eq!(
            parse_ipv6_literal("fe80::1%eth0"),
            Some("fe80::1".parse::<Ipv6Addr>().unwrap())
        );
        assert_eq!(
            parse_ipv6_literal("::ffff:127.0.0.1"),
            Some("::ffff:127.0.0.1".parse::<Ipv6Addr>().unwrap())
        );
        assert_eq!(parse_ipv6_literal("1:2:3:4:5:6:7:8:9"), None);
        assert_eq!(parse_ipv6_literal("1::2::3"), None);
        assert_eq!(parse_ipv6_literal("example.com"), None);
        assert_eq!(parse_ipv6_literal("::fffff"), None);
    }
}
