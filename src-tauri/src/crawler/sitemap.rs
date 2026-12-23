use flate2::read::GzDecoder;
use futures::StreamExt;
use quick_xml::events::Event;
use quick_xml::Reader;
use std::io::Read;
use tracing::{info, warn};

use crate::crawler::client_with_proxy;
use crate::crawler::fetcher::send_with_redirects;
use crate::error::AppError;
use crate::models::{ProxyConfig, SiteAuth};

/// Hard cap for a sitemap body, both compressed and decompressed (10 MB).
pub const MAX_SITEMAP_BYTES: usize = 10 * 1024 * 1024;
/// Cap on URLs collected across a whole discovery run.
pub const MAX_SITEMAP_URLS: usize = 500_000;
/// Cap on sitemap files fetched across a whole discovery run.
pub const MAX_SITEMAPS: usize = 1_000;

#[derive(Debug, Clone)]
pub struct SitemapUrl {
    pub loc: String,
    pub lastmod: Option<String>,
    pub changefreq: Option<String>,
    pub priority: Option<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct SitemapResult {
    pub urls: Vec<SitemapUrl>,
    pub sitemaps_checked: Vec<String>,
}

pub struct SitemapParser {
    client: reqwest::Client,
    cookies: Vec<String>,
    site_auth: Option<SiteAuth>,
}

impl SitemapParser {
    /// Reuses the shared `client` when no proxy is configured; otherwise a
    /// dedicated client (proxies are client-level in reqwest) is built.
    pub fn new(
        client: Option<reqwest::Client>,
        user_agent: &str,
        cookies: Vec<String>,
        site_auth: Option<SiteAuth>,
        proxy: Option<&ProxyConfig>,
    ) -> Result<Self, AppError> {
        let client = match client {
            Some(shared) if proxy.is_none() => shared,
            _ => client_with_proxy(proxy)?
                .user_agent(user_agent)
                .timeout(std::time::Duration::from_secs(15))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
        };
        Ok(Self {
            client,
            cookies,
            site_auth,
        })
    }

    pub async fn discover(&self, origin: &str) -> SitemapResult {
        let mut result = SitemapResult::default();

        // 1. Try robots.txt first
        let robots_url = format!("{}/robots.txt", origin);
        if let Ok(content) = self.fetch_text(&robots_url).await {
            for line in content.lines() {
                let trimmed = line.trim();
                if trimmed.to_lowercase().starts_with("sitemap:") {
                    let url = trimmed["sitemap:".len()..].trim().to_string();
                    if !url.is_empty() {
                        info!("Found sitemap in robots.txt: {}", url);
                        self.parse_sitemap_recursive(&url, &mut result, 0).await;
                    }
                }
            }
        }

        // 2. If no sitemaps found in robots.txt, try /sitemap.xml
        if result.urls.is_empty() {
            let default_url = format!("{}/sitemap.xml", origin);
            info!("Trying default sitemap: {}", default_url);
            self.parse_sitemap_recursive(&default_url, &mut result, 0)
                .await;
        }

        info!(
            "Sitemap discovery complete: {} URLs from {} sitemaps",
            result.urls.len(),
            result.sitemaps_checked.len()
        );
        result
    }

    async fn parse_sitemap_recursive(&self, url: &str, result: &mut SitemapResult, depth: u32) {
        if depth > 5 {
            warn!("Sitemap recursion depth exceeded for: {}", url);
            return;
        }
        if result.sitemaps_checked.len() >= MAX_SITEMAPS {
            warn!("Sitemap limit reached ({MAX_SITEMAPS}); skipping: {}", url);
            return;
        }
        let Ok(parsed_url) = url::Url::parse(url) else {
            warn!("Skipping invalid sitemap URL: {}", url);
            return;
        };
        if !matches!(parsed_url.scheme(), "http" | "https") {
            warn!("Skipping non-http sitemap URL: {}", url);
            return;
        }

        if result.sitemaps_checked.contains(&url.to_string()) {
            return;
        }

        let bytes = match self.fetch_bytes(url).await {
            Ok(b) => b,
            Err(e) => {
                warn!("Failed to fetch sitemap {}: {}", url, e);
                return;
            }
        };

        result.sitemaps_checked.push(url.to_string());

        let content = match String::from_utf8(bytes) {
            Ok(s) => s,
            Err(e) => {
                warn!("Sitemap not valid UTF-8 {}: {}", url, e);
                return;
            }
        };

        if Self::is_sitemap_index(&content) {
            let remaining_maps = MAX_SITEMAPS.saturating_sub(result.sitemaps_checked.len());
            let child_sitemaps = Self::parse_sitemap_index(&content, remaining_maps);
            info!(
                "Sitemap index {} contains {} child sitemaps",
                url,
                child_sitemaps.len()
            );
            for child in child_sitemaps {
                if result.sitemaps_checked.len() >= MAX_SITEMAPS {
                    break;
                }
                Box::pin(self.parse_sitemap_recursive(&child, result, depth + 1)).await;
            }
        } else {
            let remaining_urls = MAX_SITEMAP_URLS.saturating_sub(result.urls.len());
            if remaining_urls == 0 {
                warn!(
                    "Sitemap URL limit reached ({MAX_SITEMAP_URLS}); skipping {}",
                    url
                );
                return;
            }
            let urls = Self::parse_sitemap_urls(&content, remaining_urls);
            info!("Sitemap {} contains {} URLs", url, urls.len());
            result.urls.extend(urls);
        }
    }

    fn is_sitemap_index(content: &str) -> bool {
        content.contains("<sitemapindex") || content.contains("<sitemap>")
    }

    fn parse_sitemap_index(content: &str, max_entries: usize) -> Vec<String> {
        let mut reader = Reader::from_str(content);
        let mut urls = Vec::new();
        let mut in_loc = false;
        let mut buf = Vec::new();

        if max_entries == 0 {
            return urls;
        }
        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(ref e)) => {
                    if e.name().as_ref() == b"loc" {
                        in_loc = true;
                    }
                }
                Ok(Event::Text(ref e)) => {
                    if in_loc {
                        if let Ok(text) = std::str::from_utf8(&e.clone().into_inner()) {
                            urls.push(text.trim().to_string());
                            if urls.len() >= max_entries {
                                break;
                            }
                        }
                    }
                }
                Ok(Event::End(ref e)) => {
                    if e.name().as_ref() == b"loc" {
                        in_loc = false;
                    }
                }
                Ok(Event::Eof) => break,
                Err(_) => break,
                _ => {}
            }
            buf.clear();
        }
        urls
    }

    fn parse_sitemap_urls(content: &str, max_urls: usize) -> Vec<SitemapUrl> {
        let mut reader = Reader::from_str(content);
        let mut urls = Vec::new();
        let mut current = SitemapUrl {
            loc: String::new(),
            lastmod: None,
            changefreq: None,
            priority: None,
        };
        let mut in_tag: Option<String> = None;
        let mut buf = Vec::new();

        if max_urls == 0 {
            return urls;
        }
        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(ref e)) => {
                    let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                    match name.as_str() {
                        "url" | "sitemap" => {
                            current = SitemapUrl {
                                loc: String::new(),
                                lastmod: None,
                                changefreq: None,
                                priority: None,
                            };
                        }
                        "loc" | "lastmod" | "changefreq" | "priority" => {
                            in_tag = Some(name);
                        }
                        _ => {}
                    }
                }
                Ok(Event::Text(ref e)) => {
                    if let Some(ref tag) = in_tag {
                        if let Ok(text) = std::str::from_utf8(&e.clone().into_inner()) {
                            let val = text.trim().to_string();
                            match tag.as_str() {
                                "loc" => current.loc = val,
                                "lastmod" => current.lastmod = Some(val),
                                "changefreq" => current.changefreq = Some(val),
                                "priority" => {
                                    current.priority = val.parse().ok();
                                }
                                _ => {}
                            }
                        }
                    }
                }
                Ok(Event::End(ref e)) => {
                    let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                    match name.as_str() {
                        "url" | "sitemap" => {
                            if !current.loc.is_empty() {
                                urls.push(current.clone());
                                if urls.len() >= max_urls {
                                    break;
                                }
                            }
                        }
                        "loc" | "lastmod" | "changefreq" | "priority" => {
                            in_tag = None;
                        }
                        _ => {}
                    }
                }
                Ok(Event::Eof) => break,
                Err(_) => break,
                _ => {}
            }
            buf.clear();
        }
        urls
    }

    async fn fetch_text(&self, url: &str) -> Result<String, AppError> {
        let bytes = self.fetch_bytes(url).await?;
        Ok(String::from_utf8_lossy(&bytes).to_string())
    }

    async fn fetch_bytes(&self, url: &str) -> Result<Vec<u8>, AppError> {
        let parsed = url::Url::parse(url)?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(AppError::Crawl(format!(
                "Unsupported sitemap URL scheme: {}",
                parsed.scheme()
            )));
        }
        let (response, _) =
            send_with_redirects(&self.client, &parsed, &[], &self.cookies, &self.site_auth).await?;
        let response = response.error_for_status()?;

        let is_gzip = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .map(|ct| ct.contains("gzip") || ct.contains("x-gzip"))
            .unwrap_or(false);

        if let Some(len) = response.content_length() {
            if len > MAX_SITEMAP_BYTES as u64 {
                return Err(AppError::Crawl(format!(
                    "Sitemap too large: {len} bytes (limit {MAX_SITEMAP_BYTES})"
                )));
            }
        }
        let mut bytes: Vec<u8> = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            if bytes.len() + chunk.len() > MAX_SITEMAP_BYTES {
                return Err(AppError::Crawl(format!(
                    "Sitemap exceeds {MAX_SITEMAP_BYTES} bytes"
                )));
            }
            bytes.extend_from_slice(&chunk);
        }

        if is_gzip {
            decode_gzip_capped(&bytes, MAX_SITEMAP_BYTES)
        } else {
            Ok(bytes)
        }
    }

    pub fn urls_as_strings(sitemap_urls: &[SitemapUrl]) -> Vec<String> {
        sitemap_urls.iter().map(|u| u.loc.clone()).collect()
    }
}

/// Decompresses a gzip body with a hard output cap so a tiny compressed
/// "sitemap bomb" cannot expand into gigabytes in memory.
fn decode_gzip_capped(data: &[u8], max: usize) -> Result<Vec<u8>, AppError> {
    let decoder = GzDecoder::new(data);
    let mut decoded = Vec::new();
    let mut limited = decoder.take(max as u64 + 1);
    limited.read_to_end(&mut decoded)?;
    if decoded.len() > max {
        return Err(AppError::Crawl(format!(
            "Decompressed sitemap exceeds {max} bytes"
        )));
    }
    Ok(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;

    #[test]
    fn decode_gzip_capped_accepts_small_and_rejects_bombs() {
        let payload = vec![b'a'; 4096];
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&payload).unwrap();
        let compressed = encoder.finish().unwrap();

        let ok = decode_gzip_capped(&compressed, 8192).unwrap();
        assert_eq!(ok, payload);

        let err = decode_gzip_capped(&compressed, 1024).unwrap_err();
        assert!(err.to_string().contains("Decompressed sitemap exceeds"));
    }

    #[test]
    fn parse_sitemap_urls_respects_limit() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
  <url><loc>https://example.com/a</loc></url>
  <url><loc>https://example.com/b</loc></url>
  <url><loc>https://example.com/c</loc></url>
</urlset>"#;
        assert_eq!(SitemapParser::parse_sitemap_urls(xml, 2).len(), 2);
        assert_eq!(SitemapParser::parse_sitemap_urls(xml, 10).len(), 3);
        assert!(SitemapParser::parse_sitemap_urls(xml, 0).is_empty());
    }

    #[test]
    fn parse_sitemap_index_respects_limit() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<sitemapindex xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
  <sitemap><loc>https://example.com/s1.xml</loc></sitemap>
  <sitemap><loc>https://example.com/s2.xml</loc></sitemap>
  <sitemap><loc>https://example.com/s3.xml</loc></sitemap>
</sitemapindex>"#;
        let entries = SitemapParser::parse_sitemap_index(xml, 2);
        assert_eq!(
            entries,
            vec![
                "https://example.com/s1.xml".to_string(),
                "https://example.com/s2.xml".to_string()
            ]
        );
        assert_eq!(SitemapParser::parse_sitemap_index(xml, 10).len(), 3);
        assert!(SitemapParser::parse_sitemap_index(xml, 0).is_empty());
    }
}
