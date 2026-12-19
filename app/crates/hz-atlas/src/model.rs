use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Deploy {
    #[default]
    Hardlink,
    Copy,
    Symlink,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AtlasBuild {
    pub id: String,
    pub exe_version: String,
    #[serde(default)]
    pub exe_sha256: Option<String>,
    pub hooks: Vec<String>,
    #[serde(default)]
    pub deploy: Deploy,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Atlas {
    pub schema: u8,
    pub game: String,
    pub issued_at: String,
    pub builds: Vec<AtlasBuild>,
}
