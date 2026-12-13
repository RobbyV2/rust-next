use std::net::{IpAddr, SocketAddr};

use anyhow::{Context, ensure};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request};
use tower_governor::{GovernorError, key_extractor::KeyExtractor};

/// An IPv4 or IPv6 CIDR network block (e.g. `10.0.0.0/8`, `127.0.0.1/32`, `::1/128`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cidr {
    network: IpAddr,
    prefix_len: u8,
}

impl Cidr {
    pub fn parse(raw: &str) -> anyhow::Result<Self> {
        let raw = raw.trim();
        let (ip_str, prefix_str) = match raw.split_once('/') {
            Some((ip, prefix)) => (ip, Some(prefix)),
            None => (raw, None),
        };
        let ip: IpAddr = ip_str
            .parse()
            .with_context(|| format!("invalid IP address in TRUSTED_PROXIES: '{raw}'"))?;
        let max_bits = match ip {
            IpAddr::V4(_) => 32,
            IpAddr::V6(_) => 128,
        };
        let prefix_len = match prefix_str {
            Some(p) => p
                .parse::<u8>()
                .with_context(|| format!("invalid CIDR prefix in TRUSTED_PROXIES: '{raw}'"))?,
            None => max_bits,
        };
        ensure!(
            prefix_len <= max_bits,
            "CIDR prefix /{prefix_len} out of range for '{raw}'"
        );
        Ok(Self {
            network: ip,
            prefix_len,
        })
    }

    pub fn contains(&self, addr: IpAddr) -> bool {
        match (self.network, addr) {
            (IpAddr::V4(net), IpAddr::V4(ip)) => {
                if self.prefix_len == 0 {
                    return true;
                }
                let mask = u32::MAX << (32 - self.prefix_len);
                (u32::from(net) & mask) == (u32::from(ip) & mask)
            }
            (IpAddr::V6(net), IpAddr::V6(ip)) => {
                if self.prefix_len == 0 {
                    return true;
                }
                let mask = u128::MAX << (128 - self.prefix_len);
                (u128::from(net) & mask) == (u128::from(ip) & mask)
            }
            _ => false,
        }
    }
}

/// Trusted reverse-proxy policy enforced by construction.
///
/// By default (`None`), forwarded headers (`X-Forwarded-For`, `CF-Connecting-IP`,
/// `X-Real-IP`) are completely ignored so clients cannot spoof their IP.
/// When configured with proxy CIDRs, headers are only consulted if the direct TCP
/// peer IP belongs to a trusted proxy, walking `X-Forwarded-For` right-to-left.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum TrustedProxies {
    #[default]
    None,
    AllowList(Vec<Cidr>),
}

impl TrustedProxies {
    pub fn from_env(raw: Option<&str>) -> anyhow::Result<Self> {
        let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(Self::None);
        };
        let cidrs: Vec<Cidr> = raw
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(Cidr::parse)
            .collect::<anyhow::Result<_>>()?;
        if cidrs.is_empty() {
            Ok(Self::None)
        } else {
            Ok(Self::AllowList(cidrs))
        }
    }

    pub fn is_trusted(&self, ip: IpAddr) -> bool {
        match self {
            Self::None => false,
            Self::AllowList(cidrs) => cidrs.iter().any(|c| c.contains(ip)),
        }
    }

    /// Resolves the effective client IP given the direct TCP peer IP and request headers.
    pub fn resolve_client_ip(&self, peer_ip: IpAddr, headers: &HeaderMap) -> IpAddr {
        if !self.is_trusted(peer_ip) {
            return peer_ip;
        }

        // Cloudflare sets a single verified client IP when proxying.
        if let Some(ip) = header_ip(headers, "cf-connecting-ip") {
            return ip;
        }

        // Walk X-Forwarded-For from right to left, skipping trusted proxy hops so
        // an attacker-prepended left-most value cannot spoof the client IP.
        if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            for candidate in xff.rsplit(',').map(str::trim) {
                if let Ok(ip) = candidate.parse::<IpAddr>()
                    && !self.is_trusted(ip)
                {
                    return ip;
                }
            }
        }

        if let Some(ip) = header_ip(headers, "x-real-ip") {
            return ip;
        }

        peer_ip
    }
}

fn header_ip(headers: &HeaderMap, name: &str) -> Option<IpAddr> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .and_then(|s| s.parse::<IpAddr>().ok())
}

/// `tower_governor` key extractor that resolves the real client IP beneath
/// configured [`TrustedProxies`], falling back to the TCP peer IP.
#[derive(Debug, Clone)]
pub struct ClientIpKeyExtractor {
    trusted_proxies: TrustedProxies,
}

impl ClientIpKeyExtractor {
    pub fn new(trusted_proxies: TrustedProxies) -> Self {
        Self { trusted_proxies }
    }
}

impl KeyExtractor for ClientIpKeyExtractor {
    type Key = IpAddr;

    fn extract<T>(&self, req: &Request<T>) -> Result<Self::Key, GovernorError> {
        let peer_ip = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ci| ci.0.ip())
            .ok_or(GovernorError::UnableToExtractKey)?;

        Ok(self
            .trusted_proxies
            .resolve_client_ip(peer_ip, req.headers()))
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use axum::http::HeaderValue;

    use super::*;

    fn headers_with(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (k, v) in pairs {
            map.insert(
                axum::http::HeaderName::from_bytes(k.as_bytes()).expect("name"),
                HeaderValue::from_str(v).expect("val"),
            );
        }
        map
    }

    #[test]
    fn default_ignores_spoofed_forwarded_headers() {
        let policy = TrustedProxies::None;
        let peer = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 5));
        let headers = headers_with(&[
            ("x-forwarded-for", "1.2.3.4"),
            ("cf-connecting-ip", "5.6.7.8"),
        ]);
        assert_eq!(policy.resolve_client_ip(peer, &headers), peer);
    }

    #[test]
    fn untrusted_peer_cannot_spoof_even_when_proxies_configured() {
        let policy = TrustedProxies::from_env(Some("10.0.0.0/8, 127.0.0.1")).expect("cidrs");
        let attacker = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 9));
        let headers = headers_with(&[("x-forwarded-for", "1.1.1.1")]);
        assert_eq!(policy.resolve_client_ip(attacker, &headers), attacker);
    }

    #[test]
    fn trusted_proxy_extracts_rightmost_untrusted_hop() {
        let policy = TrustedProxies::from_env(Some("10.0.0.0/8, 172.16.0.0/12")).expect("cidrs");
        let proxy_peer = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5));
        let headers = headers_with(&[("x-forwarded-for", "9.9.9.9, 198.51.100.42, 172.16.0.10")]);
        assert_eq!(
            policy.resolve_client_ip(proxy_peer, &headers),
            IpAddr::V4(Ipv4Addr::new(198, 51, 100, 42))
        );
    }

    #[test]
    fn trusted_proxy_prefers_cf_connecting_ip() {
        let policy = TrustedProxies::from_env(Some("127.0.0.1")).expect("cidrs");
        let proxy_peer = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let headers = headers_with(&[
            ("cf-connecting-ip", "203.0.113.77"),
            ("x-forwarded-for", "1.2.3.4"),
        ]);
        assert_eq!(
            policy.resolve_client_ip(proxy_peer, &headers),
            IpAddr::V4(Ipv4Addr::new(203, 0, 113, 77))
        );
    }
}
