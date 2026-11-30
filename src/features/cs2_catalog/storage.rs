use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tokio::fs;

use crate::features::cs2_catalog::catalog::{Cs2Category, Cs2Language};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cs2DatasetMeta {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub byte_size: usize,
    pub synced_at: String,
}

#[derive(Clone)]
pub struct Cs2DiskStorage {
    base_dir: PathBuf,
}

impl Cs2DiskStorage {
    #[must_use]
    pub fn new(base_dir: &str) -> Self {
        Self {
            base_dir: PathBuf::from(base_dir),
        }
    }

    fn dataset_path(&self, language: Cs2Language, category: Cs2Category) -> PathBuf {
        self.base_dir
            .join(language.as_code())
            .join(format!("{}.json", category.as_slug()))
    }

    fn meta_path(&self, language: Cs2Language, category: Cs2Category) -> PathBuf {
        self.base_dir
            .join(language.as_code())
            .join(format!("{}.meta.json", category.as_slug()))
    }

    fn language_dir(&self, language: Cs2Language) -> PathBuf {
        self.base_dir.join(language.as_code())
    }

    pub async fn read_raw(&self, language: Cs2Language, category: Cs2Category) -> Option<Vec<u8>> {
        let path = self.dataset_path(language, category);
        fs::read(&path).await.ok()
    }

    pub async fn read_meta(
        &self,
        language: Cs2Language,
        category: Cs2Category,
    ) -> Option<Cs2DatasetMeta> {
        let path = self.meta_path(language, category);
        let bytes = fs::read(&path).await.ok()?;
        sonic_rs::from_slice(&bytes).ok()
    }

    pub async fn write_atomic(
        &self,
        language: Cs2Language,
        category: Cs2Category,
        bytes: &[u8],
    ) -> std::io::Result<()> {
        let dir = self.language_dir(language);
        fs::create_dir_all(&dir).await?;

        let final_path = self.dataset_path(language, category);
        let tmp_path = dir.join(format!("{}.json.tmp", category.as_slug()));

        fs::write(&tmp_path, bytes).await?;
        fs::rename(&tmp_path, &final_path).await
    }

    pub async fn write_meta_atomic(
        &self,
        language: Cs2Language,
        category: Cs2Category,
        meta: &Cs2DatasetMeta,
    ) -> std::io::Result<()> {
        let dir = self.language_dir(language);
        fs::create_dir_all(&dir).await?;

        let final_path = self.meta_path(language, category);
        let tmp_path = dir.join(format!("{}.meta.json.tmp", category.as_slug()));
        let bytes = sonic_rs::to_vec(meta)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;

        fs::write(&tmp_path, bytes).await?;
        fs::rename(&tmp_path, &final_path).await
    }

    pub async fn exists(&self, language: Cs2Language, category: Cs2Category) -> bool {
        let path = self.dataset_path(language, category);
        fs::try_exists(path).await.unwrap_or(false)
    }

    pub async fn cached_categories_for_language(&self, language: Cs2Language) -> Vec<String> {
        let mut out = Vec::new();
        for cat in Cs2Category::ALL {
            if self.exists(language, cat).await {
                out.push(cat.as_slug().to_owned());
            }
        }
        out
    }

    pub async fn purge_language(&self, language: Cs2Language) -> u64 {
        let mut deleted = 0_u64;
        for cat in Cs2Category::ALL {
            if fs::remove_file(self.dataset_path(language, cat))
                .await
                .is_ok()
            {
                deleted = deleted.saturating_add(1);
            }
            let _ = fs::remove_file(self.meta_path(language, cat)).await;
        }
        deleted
    }

    pub async fn purge_all(&self) -> u64 {
        let mut deleted = 0_u64;
        for lang in Cs2Language::ALL {
            deleted = deleted.saturating_add(self.purge_language(lang).await);
        }
        deleted
    }
}
