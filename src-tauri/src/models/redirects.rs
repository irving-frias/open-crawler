use serde::{Deserialize, Serialize};

/// One hop of a captured redirect chain (`page_redirects` row).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedirectHopRow {
    pub from_url: String,
    pub to_url: String,
    pub status_code: u16,
    pub hop_index: u32,
}

/// Full redirect chain captured for one crawled page, plus derived flags used
/// by the redirects report and its filters.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedirectChain {
    pub page_id: String,
    /// Final URL reached after following every hop (the crawled page URL).
    pub page_url: String,
    pub final_status: Option<u16>,
    pub title: Option<String>,
    pub hops: Vec<RedirectHopRow>,
    /// More than one hop: the URL redirects in a chain.
    pub is_chain: bool,
    /// A hop points back to a URL already visited by the chain.
    pub is_loop: bool,
    /// At least one hop is not a permanent redirect (301/308).
    pub is_temporary: bool,
    /// The final target failed (HTTP >= 400) and was not blocked.
    pub has_broken_target: bool,
}

/// Project-level counters for the redirects report. A redirected page is
/// classified as permanent when every hop is 301/308, temporary otherwise.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedirectSummary {
    pub total_redirected: u32,
    pub total_hops: u32,
    pub permanent: u32,
    pub temporary: u32,
    pub chains: u32,
    pub loops: u32,
    pub broken_targets: u32,
}
