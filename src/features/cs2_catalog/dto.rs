use garde::Validate;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::features::cs2_catalog::catalog::Cs2LanguageInfo;

#[derive(Debug, Deserialize, IntoParams)]
pub struct Cs2LanguageParam {
    pub language: String,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct Cs2CategoryParam {
    pub language: String,
    pub category: String,
}

#[derive(Debug, Deserialize, Validate, IntoParams)]
pub struct Cs2ItemParam {
    #[garde(skip)]
    pub language: String,
    #[garde(length(min = 1, max = 128))]
    pub id: String,
}

#[derive(Debug, Default, Deserialize, Validate, IntoParams)]
pub struct Cs2Query {
    #[garde(length(max = 16))]
    pub refresh: Option<String>,
    #[garde(length(max = 128))]
    pub search: Option<String>,
}

#[derive(Debug, Default, Deserialize, Validate, IntoParams)]
pub struct Cs2PurgeQuery {
    #[garde(length(max = 16))]
    pub language: Option<String>,
}

#[derive(Debug, Default, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Cs2SyncRequest {
    #[garde(length(max = 28), inner(length(min = 1, max = 16)))]
    pub languages: Option<Vec<String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Cs2LanguageStatus {
    pub code: String,
    pub name: String,
    pub native_name: String,
    pub cached_categories: Vec<String>,
    pub total_cached_categories: usize,
    pub is_fully_cached: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Cs2SyncFailure {
    pub language: String,
    pub category: String,
    pub error: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Cs2SyncJobStatus {
    pub status: String,
    pub languages: Vec<String>,
    pub total_categories: usize,
    pub completed_categories: usize,
    pub updated: usize,
    pub not_modified: usize,
    pub failed: usize,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub failures: Vec<Cs2SyncFailure>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Cs2StatusResponse {
    pub total_languages: usize,
    pub total_categories_per_language: usize,
    pub fully_cached_languages: usize,
    pub languages: Vec<Cs2LanguageStatus>,
    pub sync_job: Option<Cs2SyncJobStatus>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Cs2PurgeResponse {
    pub deleted_redis_keys: u64,
    pub deleted_files: u64,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Cs2LanguagesResponse {
    pub total: usize,
    pub languages: Vec<Cs2LanguageInfo>,
}
