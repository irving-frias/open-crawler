//! Guards for URLs fetched on behalf of the UI (favicon discovery, package
//! downloads) where the target is not the crawl subject itself.
//!
//! The crawler intentionally crawls private/staging hosts, so its fetcher is
//! not restricted. These helpers protect auxiliary commands from being abused
//! as a generic SSRF primitive:
//! - [`validate_public_http_url`]: only public internet addresses (favicons).
//! - [`validate_transfer_http_url`]: public or LAN-private addresses, because
//!   package transfers run over WiFi between devices; loopback, link-local
//!   (cloud metadata), unspecified, multicast and reserved ranges stay blocked.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::Url;

use crate::error::AppError;

/// True when `ip` is a globally routable unicast address (not private,
/// loopback, link-local, CGNAT, multicast, documentation, benchmark or
/// reserved). IPv4-mapped/compatible and NAT64 IPv6 addresses are checked
/// against the embedded IPv4 address.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => is_public_ipv6(v6),
    }
}

/// True for LAN-private addresses a package transfer runs over (RFC 1918 and
/// IPv6 unique-local). Loopback and link-local are deliberately excluded.
pub fn is_lan_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private(),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return v4.is_private();
            }
            if let Some(segs) = nat64_segments(v6) {
                let v4 = Ipv4Addr::new(
                    (segs[0] >> 8) as u8,
                    segs[0] as u8,
                    (segs[1] >> 8) as u8,
                    segs[1] as u8,
                );
                return v4.is_private();
            }
            v6.is_unique_local()
        }
    }
}

fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    if ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast()
        || ip.is_documentation()
    {
        return false;
    }
    // Carrier-grade NAT (100.64.0.0/10)
    if o[0] == 100 && (o[1] & 0xc0) == 64 {
        return false;
    }
    // IETF protocol assignments (192.0.0.0/24)
    if o[0] == 192 && o[1] == 0 && o[2] == 0 {
        return false;
    }
    // Benchmarking (198.18.0.0/15)
    if o[0] == 198 && (o[1] & 0xfe) == 18 {
        return false;
    }
    // Reserved (240.0.0.0/4, includes limited broadcast)
    if o[0] >= 240 {
        return false;
    }
    true
}

fn nat64_segments(ip: Ipv6Addr) -> Option<[u16; 2]> {
    let segs = ip.segments();
    // 64:ff9b::/96 embeds an IPv4 address in the last 32 bits.
    if segs[0] == 0x0064 && segs[1] == 0xff9b && segs[2..6].iter().all(|s| *s == 0) {
        Some([segs[6], segs[7]])
    } else {
        None
    }
}

fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_ipv4(v4);
    }
    if let Some(segs) = nat64_segments(ip) {
        let v4 = Ipv4Addr::new(
            (segs[0] >> 8) as u8,
            segs[0] as u8,
            (segs[1] >> 8) as u8,
            segs[1] as u8,
        );
        return is_public_ipv4(v4);
    }
    if ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_unique_local()
        || ip.is_unicast_link_local()
    {
        return false;
    }
    // Documentation prefix (2001:db8::/32)
    let segs = ip.segments();
    if segs[0] == 0x2001 && segs[1] == 0x0db8 {
        return false;
    }
    // IPv4-compatible (::a.b.c.d) embeds an IPv4 address.
    if let Some(v4) = ip.to_ipv4() {
        return is_public_ipv4(v4);
    }
    true
}

async fn validate_http_url<F>(url: &str, allow_ip: F) -> Result<Url, AppError>
where
    F: Fn(IpAddr) -> bool + Copy,
{
    let parsed = Url::parse(url)?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(AppError::Crawl(format!(
            "URL scheme '{}' is not allowed (only http and https)",
            parsed.scheme()
        )));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AppError::Crawl(
            "URLs with embedded credentials are not allowed".to_string(),
        ));
    }
    let Some(host) = parsed.host() else {
        return Err(AppError::Crawl("URL has no host".to_string()));
    };

    let ips: Vec<IpAddr> = match host {
        url::Host::Ipv4(ip) => vec![IpAddr::V4(ip)],
        url::Host::Ipv6(ip) => vec![IpAddr::V6(ip)],
        url::Host::Domain(domain) => {
            let port = parsed.port_or_known_default().unwrap_or(80);
            let resolved = tokio::net::lookup_host((domain, port))
                .await
                .map_err(|e| AppError::Crawl(format!("could not resolve host '{domain}': {e}")))?;
            resolved.map(|addr| addr.ip()).collect()
        }
    };

    if ips.is_empty() {
        return Err(AppError::Crawl(format!(
            "host '{}' did not resolve to any address",
            parsed.host_str().unwrap_or("")
        )));
    }
    if let Some(blocked) = ips.iter().find(|ip| !allow_ip(**ip)) {
        return Err(AppError::Crawl(format!(
            "URL host '{}' resolves to a disallowed address ({blocked})",
            parsed.host_str().unwrap_or("")
        )));
    }
    Ok(parsed)
}

/// Validates that `url` is an http(s) URL whose host resolves only to public
/// internet addresses. Used by auxiliary lookups such as favicon discovery.
pub async fn validate_public_http_url(url: &str) -> Result<Url, AppError> {
    validate_http_url(url, is_public_ip).await
}

/// Validates a package download URL. Public and LAN-private hosts are allowed
/// (the transfer feature works between devices on the same network), while
/// loopback, link-local/cloud-metadata, unspecified, multicast and reserved
/// addresses are rejected.
pub async fn validate_transfer_http_url(url: &str) -> Result<Url, AppError> {
    validate_http_url(url, |ip| is_public_ip(ip) || is_lan_private_ip(ip)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn public_ip_classification() {
        for allowed in [
            "93.184.216.34",
            "1.1.1.1",
            "8.8.8.8",
            "2606:4700:4700::1111",
            "2001:4860:4860::8888",
        ] {
            assert!(is_public_ip(ip(allowed)), "{allowed} should be public");
        }

        for blocked in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "192.0.2.1",
            "198.18.0.1",
            "240.0.0.1",
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "fd12:3456::1",
            "ff02::1",
            "2001:db8::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::169.254.169.254",
        ] {
            assert!(!is_public_ip(ip(blocked)), "{blocked} should be blocked");
        }
    }

    #[test]
    fn lan_private_classification() {
        for allowed in [
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "fd12:3456::1",
            "::ffff:192.168.0.2",
        ] {
            assert!(
                is_lan_private_ip(ip(allowed)),
                "{allowed} should be LAN-private"
            );
        }
        for blocked in [
            "127.0.0.1",
            "169.254.169.254",
            "0.0.0.0",
            "93.184.216.34",
            "::1",
            "fe80::1",
            "ff02::1",
        ] {
            assert!(
                !is_lan_private_ip(ip(blocked)),
                "{blocked} should not be LAN-private"
            );
        }
    }

    #[tokio::test]
    async fn public_url_validation_rejects_non_public_targets() {
        for url in [
            "file:///etc/passwd",
            "ftp://example.com/file",
            "javascript:alert(1)",
            "http://127.0.0.1/",
            "http://localhost:45231/",
            "http://[::1]/",
            "http://10.0.0.5/admin",
            "http://192.168.1.1/",
            "http://169.254.169.254/latest/meta-data/",
            "http://100.64.0.1/",
            "http://[::ffff:127.0.0.1]/",
            "http://user:pass@93.184.216.34/",
        ] {
            assert!(
                validate_public_http_url(url).await.is_err(),
                "{url} must be rejected"
            );
        }
        assert!(validate_public_http_url("https://93.184.216.34/")
            .await
            .is_ok());
        assert!(validate_public_http_url("http://[2606:4700:4700::1111]/")
            .await
            .is_ok());
    }

    #[tokio::test]
    async fn transfer_url_validation_allows_lan_but_blocks_metadata_and_loopback() {
        assert!(
            validate_transfer_http_url("http://192.168.1.20:45231/dl/tok/f.ocproj")
                .await
                .is_ok()
        );
        assert!(
            validate_transfer_http_url("http://10.0.0.7:45231/dl/tok/f.ocproj")
                .await
                .is_ok()
        );
        assert!(
            validate_transfer_http_url("https://93.184.216.34/dl/tok/f.ocproj")
                .await
                .is_ok()
        );

        for url in [
            "http://127.0.0.1:45231/dl/tok/f.ocproj",
            "http://169.254.169.254/latest/meta-data/",
            "http://[fe80::1]/",
            "http://0.0.0.0/",
            "file:///etc/passwd",
            "http://[::ffff:169.254.169.254]/",
        ] {
            assert!(
                validate_transfer_http_url(url).await.is_err(),
                "{url} must be rejected"
            );
        }
    }
}
