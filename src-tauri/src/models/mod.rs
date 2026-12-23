pub mod alerts;
pub mod crawl_config;
pub mod crawl_result;
pub mod link_analysis;
pub mod maintenance;
pub mod project;
pub mod redirects;
pub mod schedule;
pub mod seo;

pub use alerts::{
    AlertSettings, NewErrors, NewFailedCheck, ALERT_CHANNEL_DESKTOP, ALERT_CHANNEL_TELEGRAM,
};
pub use crawl_config::{CrawlConfig, ProxyConfig, SiteAuth};
pub use crawl_result::{
    ChangedUrl, ComparePageResult, CrawlProgress, CrawlResult, CrawlSnapshot, DashboardStats,
    DuplicateGroup, DuplicateGroupUrl, FetchErrorInfo, FetchErrorKind, FilterOptions, IssueCount,
    KeywordAggregate, PageDetail, PageLink, PaginatedResults, RedirectHop, RedirectRecord,
    ResultsFilter, RetryInfo, SiteTreeFullNode, SiteTreeNode, SiteTreeStreamNode, SnapshotStats,
    StatusBucket, UrlFieldDiff,
};
pub use link_analysis::{
    AnchorAgg, AnchorQuality, BrokenInternalLink, DepthBucket, DomainAgg, InternalLinking,
    LinkAnalysis, OrphanPage, RankedUrl,
};
pub use maintenance::{CacheClearReport, StorageUsage};
pub use project::{CreateProjectRequest, Project, RenameProjectRequest};
pub use redirects::{RedirectChain, RedirectHopRow, RedirectSummary};
pub use schedule::{CreateScheduledJobRequest, ScheduledJob, UpdateScheduledJobRequest};
pub use seo::{
    GradeCount, HealthPoint, HealthScore, SeoCategoryAvg, SeoIssueCount, SeoIssuePage,
    SeoIssuePageResult, SeoOverview, WorstPage,
};
