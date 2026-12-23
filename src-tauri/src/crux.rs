use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::pagespeed::{PagespeedRetryPolicy, RawPagespeedResponse};

/// One Chrome UX Report (field data) record: p75 of the Core Web Vitals
/// over the last 28 days, for one URL or its origin, on phones.
///
/// The CrUX API only reports *field* data (real Chrome users), unlike the
/// PageSpeed Insights API, which also reports *lab* data from Lighthouse.
/// A record may lack a metric (e.g. no interactions measured yet), so every
/// p75 is `Option`. CLS comes back as a string ("0.04") because it is
/// unitless; it is parsed to `f64` here so the frontend never has to.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CruxRecord {
    /// "url" when the data is for the exact URL, "origin" when it fell
    /// back to the origin aggregate.
    pub level: String,
    pub origin: String,
    /// Set only when `level == "url"`.
    pub url: Option<String>,
    pub lcp_p75_ms: Option<u32>,
    pub inp_p75_ms: Option<u32>,
    pub cls_p75: Option<f64>,
    /// Collection window, ISO dates ("2026-11-01"). The API always covers
    /// 28 days; the dates are shown in the UI so the user knows how fresh
    /// the sample is.
    pub collection_start: Option<String>,
    pub collection_end: Option<String>,
    /// True when this record came from the local cache instead of the API.
    #[serde(default)]
    pub cached: bool,
}

/// How long a stored origin record is trusted before the API is called
/// again: 7 days. CrUX data is a 28-day rolling window refreshed weekly,
/// so a daily refresh would only burn quota; a week keeps the sample
/// fresh without re-querying on every page view.
pub const CRUX_CACHE_TTL_DAYS: i64 = 7;

const CRUX_ENDPOINT: &str = "https://chromeuxreport.googleapis.com/v1/records:queryRecord";

/// The only metrics T31 asks for: the three Core Web Vitals. Asking for
/// no `metrics` field would return everything (FCP, TTFB, RTT, ...), which
/// this task does not need.
const CRUX_METRICS: [&str; 3] = [
    "largest_contentful_paint",
    "interaction_to_next_paint",
    "cumulative_layout_shift",
];

/// What to query: one exact URL, or a whole origin (scheme + host).
#[derive(Debug, Clone)]
pub enum CruxTarget {
    Url(String),
    Origin(String),
}

/// Origin (scheme + host) of `url`, e.g. "https://example.com".
/// The CrUX API wants the origin without a path, query or trailing slash.
pub fn origin_of(url: &str) -> Result<String, AppError> {
    let parsed =
        url::Url::parse(url).map_err(|e| AppError::Crux(format!("URL inválida para CrUX: {e}")))?;
    Ok(parsed.origin().ascii_serialization())
}

/// Body of a `queryRecord` request for `target`, phones only (see
/// [`CruxRecord`]: T31 covers the mobile form factor).
fn build_request_body(target: &CruxTarget) -> String {
    let identifier = match target {
        CruxTarget::Url(url) => format!("\"url\": {}", serde_json::to_string(url).unwrap()),
        CruxTarget::Origin(origin) => {
            format!("\"origin\": {}", serde_json::to_string(origin).unwrap())
        }
    };
    let metrics: Vec<String> = CRUX_METRICS
        .iter()
        .map(|m| serde_json::to_string(m).unwrap())
        .collect();
    format!(
        "{{{identifier}, \"formFactor\": \"PHONE\", \"metrics\": [{}]}}",
        metrics.join(", ")
    )
}

fn crux_date(date: &serde_json::Value) -> Option<String> {
    let year = date.get("year")?.as_u64()?;
    let month = date.get("month")?.as_u64()?;
    let day = date.get("day")?.as_u64()?;
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

fn p75_ms(metrics: &serde_json::Value, name: &str) -> Option<u32> {
    metrics
        .pointer(&format!("/{name}/percentiles/p75"))
        .and_then(|v| v.as_u64())
        .and_then(|v| u32::try_from(v).ok())
}

fn p75_cls(metrics: &serde_json::Value) -> Option<f64> {
    metrics
        .pointer("/cumulative_layout_shift/percentiles/p75")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
}

/// Parses one `queryRecord` response. A 404 means "no CrUX data for this
/// identifier" — that is `Ok(None)`, not an error: the caller falls back
/// to the origin (or to the no-data UI). Any other non-2xx status becomes
/// an `AppError::Crux` carrying the API's own error message when present.
fn parse_crux_response(
    status: u16,
    body: &str,
    target: &CruxTarget,
) -> Result<Option<CruxRecord>, AppError> {
    let json: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| AppError::Crux(format!("CrUX invalid JSON: {e}")))?;

    if status == 404 {
        return Ok(None);
    }
    if !(200..300).contains(&status) {
        let msg = json
            .pointer("/error/message")
            .and_then(|v| v.as_str())
            .unwrap_or(body);
        return Err(AppError::Crux(format!("CrUX API error ({status}): {msg}")));
    }

    let record = &json["record"];
    let metrics = &record["metrics"];
    let (level, origin, url) = match target {
        CruxTarget::Url(u) => ("url".to_string(), origin_of(u)?, Some(u.clone())),
        CruxTarget::Origin(o) => ("origin".to_string(), o.clone(), None),
    };
    let collection = &record["collectionPeriod"];
    Ok(Some(CruxRecord {
        level,
        origin,
        url,
        lcp_p75_ms: p75_ms(metrics, "largest_contentful_paint"),
        inp_p75_ms: p75_ms(metrics, "interaction_to_next_paint"),
        cls_p75: p75_cls(metrics),
        collection_start: collection.get("firstDate").and_then(crux_date),
        collection_end: collection.get("lastDate").and_then(crux_date),
        cached: false,
    }))
}

/// Queries one CrUX identifier through `transport`, retrying 429 / 5xx /
/// transport failures with backoff (see [`PagespeedRetryPolicy`], shared
/// with the PageSpeed client — same Google APIs, same quota behaviour).
/// Returns `Ok(None)` when the API has no data for the identifier (404);
/// that is the signal to fall back to the origin, not a failure.
async fn query_with_transport<F, Fut>(
    transport: F,
    target: &CruxTarget,
    api_key: &str,
    endpoint: &str,
    policy: PagespeedRetryPolicy,
) -> Result<Option<CruxRecord>, AppError>
where
    F: Fn(String, String) -> Fut,
    Fut: std::future::Future<Output = Result<RawPagespeedResponse, AppError>>,
{
    let encoded_key: String = url::form_urlencoded::byte_serialize(api_key.as_bytes()).collect();
    let request_url = format!("{endpoint}?key={encoded_key}");
    let request_body = build_request_body(target);
    let is_retryable = |status: u16| status == 429 || (500..600).contains(&status);
    let mut attempt: u32 = 0;
    loop {
        match transport(request_url.clone(), request_body.clone()).await {
            Ok(raw) => match parse_crux_response(raw.status, &raw.body, target) {
                Ok(record) => return Ok(record),
                Err(err) => {
                    if !is_retryable(raw.status) || attempt + 1 >= policy.max_attempts {
                        return Err(err);
                    }
                    tokio::time::sleep(policy.delay(attempt, raw.retry_after_secs)).await;
                }
            },
            Err(err) => {
                if attempt + 1 >= policy.max_attempts {
                    return Err(err);
                }
                tokio::time::sleep(policy.delay(attempt, None)).await;
            }
        }
        attempt += 1;
    }
}

/// Queries the CrUX API for `target` (URL or origin) with the real HTTP
/// client. `Ok(None)` means the API has no field data for it.
pub async fn query_crux(
    client: &reqwest::Client,
    target: &CruxTarget,
    api_key: &str,
) -> Result<Option<CruxRecord>, AppError> {
    let client = client.clone();
    query_with_transport(
        move |request_url, request_body| {
            let client = client.clone();
            async move {
                let resp = client
                    .post(&request_url)
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(request_body)
                    .timeout(std::time::Duration::from_secs(30))
                    .send()
                    .await
                    .map_err(|e| {
                        // Strip the request URL: it carries the API key.
                        AppError::Crux(format!("CrUX request failed: {}", e.without_url()))
                    })?;
                let status = resp.status().as_u16();
                let retry_after_secs = resp
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.trim().parse::<u64>().ok());
                let body = resp.text().await.map_err(|e| {
                    // Strip the request URL: it carries the API key.
                    AppError::Crux(format!("CrUX read failed: {}", e.without_url()))
                })?;
                Ok(RawPagespeedResponse {
                    status,
                    retry_after_secs,
                    body,
                })
            }
        },
        target,
        api_key,
        CRUX_ENDPOINT,
        PagespeedRetryPolicy::default(),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    fn crux_json() -> String {
        r#"{"record":{"key":{"formFactor":"PHONE","origin":"https://web.dev"},"metrics":{"largest_contentful_paint":{"histogram":[{"start":0,"end":2500,"density":0.78}],"percentiles":{"p75":2214}},"interaction_to_next_paint":{"percentiles":{"p75":183}},"cumulative_layout_shift":{"percentiles":{"p75":"0.04"}}},"collectionPeriod":{"firstDate":{"year":2026,"month":10,"day":5},"lastDate":{"year":2026,"month":11,"day":1}}}}"#.to_string()
    }

    fn ok_response() -> RawPagespeedResponse {
        RawPagespeedResponse {
            status: 200,
            retry_after_secs: None,
            body: crux_json(),
        }
    }

    fn status_response(status: u16) -> RawPagespeedResponse {
        RawPagespeedResponse {
            status,
            retry_after_secs: None,
            body: r#"{"error":{"message":"chrome ux report data not found"}}"#.to_string(),
        }
    }

    /// Policy with ~zero sleeps so retry tests run in milliseconds.
    fn fast_policy() -> PagespeedRetryPolicy {
        PagespeedRetryPolicy {
            max_attempts: 4,
            base_delay_ms: 1,
            max_delay_ms: 5,
            retry_after_max_secs: 60,
        }
    }

    fn scripted_transport(
        scripted: Vec<Result<RawPagespeedResponse, AppError>>,
        calls: Arc<AtomicUsize>,
    ) -> impl Fn(
        String,
        String,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<RawPagespeedResponse, AppError>> + Send>,
    > {
        let queue = Arc::new(Mutex::new(VecDeque::from(scripted)));
        move |_url: String, _body: String| {
            let queue = queue.clone();
            let calls = calls.clone();
            Box::pin(async move {
                calls.fetch_add(1, Ordering::SeqCst);
                queue
                    .lock()
                    .unwrap()
                    .pop_front()
                    .unwrap_or_else(|| Err(AppError::Crux("script exhausted".to_string())))
            })
        }
    }

    #[test]
    fn origin_of_strips_path_query_and_trailing_slash() {
        assert_eq!(
            origin_of("https://example.com/foo/bar?x=1").unwrap(),
            "https://example.com"
        );
        assert_eq!(
            origin_of("http://sub.example.com:8080/").unwrap(),
            "http://sub.example.com:8080"
        );
        assert!(origin_of("not a url").is_err());
    }

    #[test]
    fn request_body_targets_url_or_origin_with_phone_and_metrics() {
        let url_body = build_request_body(&CruxTarget::Url("https://x.com/a".to_string()));
        assert!(url_body.contains("\"url\": \"https://x.com/a\""));
        assert!(url_body.contains("\"formFactor\": \"PHONE\""));
        assert!(url_body.contains("largest_contentful_paint"));
        assert!(url_body.contains("interaction_to_next_paint"));
        assert!(url_body.contains("cumulative_layout_shift"));
        let origin_body = build_request_body(&CruxTarget::Origin("https://x.com".to_string()));
        assert!(origin_body.contains("\"origin\": \"https://x.com\""));
        assert!(!origin_body.contains("\"url\""));
    }

    #[tokio::test]
    async fn parses_p75s_and_collection_period() {
        let calls = Arc::new(AtomicUsize::new(0));
        let transport = scripted_transport(vec![Ok(ok_response())], calls.clone());
        let record = query_with_transport(
            transport,
            &CruxTarget::Url("https://web.dev/page".to_string()),
            "key",
            CRUX_ENDPOINT,
            fast_policy(),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(record.level, "url");
        assert_eq!(record.origin, "https://web.dev");
        assert_eq!(record.url.as_deref(), Some("https://web.dev/page"));
        assert_eq!(record.lcp_p75_ms, Some(2214));
        assert_eq!(record.inp_p75_ms, Some(183));
        assert_eq!(record.cls_p75, Some(0.04));
        assert_eq!(record.collection_start.as_deref(), Some("2026-10-05"));
        assert_eq!(record.collection_end.as_deref(), Some("2026-11-01"));
        assert!(!record.cached);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn missing_metric_is_none_not_error() {
        let body = r#"{"record":{"key":{"formFactor":"PHONE","origin":"https://x.com"},"metrics":{"largest_contentful_paint":{"percentiles":{"p75":3000}}},"collectionPeriod":{"firstDate":{"year":2026,"month":10,"day":5},"lastDate":{"year":2026,"month":11,"day":1}}}}"#;
        let calls = Arc::new(AtomicUsize::new(0));
        let transport = scripted_transport(
            vec![Ok(RawPagespeedResponse {
                status: 200,
                retry_after_secs: None,
                body: body.to_string(),
            })],
            calls.clone(),
        );
        let record = query_with_transport(
            transport,
            &CruxTarget::Origin("https://x.com".to_string()),
            "key",
            CRUX_ENDPOINT,
            fast_policy(),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(record.level, "origin");
        assert_eq!(record.lcp_p75_ms, Some(3000));
        assert_eq!(record.inp_p75_ms, None);
        assert_eq!(record.cls_p75, None);
    }

    #[tokio::test]
    async fn not_found_is_none_not_error() {
        let calls = Arc::new(AtomicUsize::new(0));
        let transport = scripted_transport(vec![Ok(status_response(404))], calls.clone());
        let record = query_with_transport(
            transport,
            &CruxTarget::Url("https://x.com/rare".to_string()),
            "key",
            CRUX_ENDPOINT,
            fast_policy(),
        )
        .await
        .unwrap();
        assert!(record.is_none(), "404 means no data, not a failure");
        assert_eq!(calls.load(Ordering::SeqCst), 1, "404 is not retried");
    }

    #[tokio::test]
    async fn retries_429_then_succeeds() {
        let calls = Arc::new(AtomicUsize::new(0));
        let transport = scripted_transport(
            vec![
                Ok(status_response(429)),
                Ok(status_response(429)),
                Ok(ok_response()),
            ],
            calls.clone(),
        );
        let record = query_with_transport(
            transport,
            &CruxTarget::Origin("https://web.dev".to_string()),
            "key",
            CRUX_ENDPOINT,
            fast_policy(),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(record.lcp_p75_ms, Some(2214));
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn client_errors_are_not_retried() {
        let calls = Arc::new(AtomicUsize::new(0));
        let transport = scripted_transport(
            vec![Ok(status_response(403)), Ok(ok_response())],
            calls.clone(),
        );
        let err = query_with_transport(
            transport,
            &CruxTarget::Origin("https://x.com".to_string()),
            "key",
            CRUX_ENDPOINT,
            fast_policy(),
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("403"), "error was: {err}");
        assert_eq!(calls.load(Ordering::SeqCst), 1, "403 is not retried");
    }
}
