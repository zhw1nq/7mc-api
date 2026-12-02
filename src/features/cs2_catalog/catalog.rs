use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Cs2Language {
    En,
    ZhCn,
    PtBr,
    Ru,
    EsEs,
    Bg,
    Cs,
    Da,
    Nl,
    Fi,
    Fr,
    De,
    El,
    Hu,
    It,
    Ja,
    Ko,
    EsMx,
    No,
    Pl,
    PtPt,
    Ro,
    Sv,
    Th,
    ZhTw,
    Tr,
    Uk,
    Vi,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Cs2LanguageInfo {
    pub code: &'static str,
    pub name: &'static str,
    pub native_name: &'static str,
}

const LANGUAGE_METADATA: [Cs2LanguageInfo; 28] = [
    Cs2LanguageInfo {
        code: "en",
        name: "English",
        native_name: "English",
    },
    Cs2LanguageInfo {
        code: "zh-CN",
        name: "Simplified Chinese",
        native_name: "简体中文",
    },
    Cs2LanguageInfo {
        code: "pt-BR",
        name: "Portuguese - Brazil",
        native_name: "Português do Brasil",
    },
    Cs2LanguageInfo {
        code: "ru",
        name: "Russian",
        native_name: "Русский",
    },
    Cs2LanguageInfo {
        code: "es-ES",
        name: "Spanish - Spain",
        native_name: "Español",
    },
    Cs2LanguageInfo {
        code: "bg",
        name: "Bulgarian",
        native_name: "Български",
    },
    Cs2LanguageInfo {
        code: "cs",
        name: "Czech",
        native_name: "Čeština",
    },
    Cs2LanguageInfo {
        code: "da",
        name: "Danish",
        native_name: "Dansk",
    },
    Cs2LanguageInfo {
        code: "nl",
        name: "Dutch",
        native_name: "Nederlands",
    },
    Cs2LanguageInfo {
        code: "fi",
        name: "Finnish",
        native_name: "Suomi",
    },
    Cs2LanguageInfo {
        code: "fr",
        name: "French",
        native_name: "Français",
    },
    Cs2LanguageInfo {
        code: "de",
        name: "German",
        native_name: "Deutsch",
    },
    Cs2LanguageInfo {
        code: "el",
        name: "Greek",
        native_name: "Ελληνικά",
    },
    Cs2LanguageInfo {
        code: "hu",
        name: "Hungarian",
        native_name: "Magyar",
    },
    Cs2LanguageInfo {
        code: "it",
        name: "Italian",
        native_name: "Italiano",
    },
    Cs2LanguageInfo {
        code: "ja",
        name: "Japanese",
        native_name: "日本語",
    },
    Cs2LanguageInfo {
        code: "ko",
        name: "Korean",
        native_name: "한국어",
    },
    Cs2LanguageInfo {
        code: "es-MX",
        name: "Spanish - Latin America",
        native_name: "Español (Latinoamérica)",
    },
    Cs2LanguageInfo {
        code: "no",
        name: "Norwegian",
        native_name: "Norsk",
    },
    Cs2LanguageInfo {
        code: "pl",
        name: "Polish",
        native_name: "Polski",
    },
    Cs2LanguageInfo {
        code: "pt-PT",
        name: "Portuguese - Portugal",
        native_name: "Português",
    },
    Cs2LanguageInfo {
        code: "ro",
        name: "Romanian",
        native_name: "Română",
    },
    Cs2LanguageInfo {
        code: "sv",
        name: "Swedish",
        native_name: "Svenska",
    },
    Cs2LanguageInfo {
        code: "th",
        name: "Thai",
        native_name: "ไทย",
    },
    Cs2LanguageInfo {
        code: "zh-TW",
        name: "Traditional Chinese",
        native_name: "繁體中文",
    },
    Cs2LanguageInfo {
        code: "tr",
        name: "Turkish",
        native_name: "Türkçe",
    },
    Cs2LanguageInfo {
        code: "uk",
        name: "Ukrainian",
        native_name: "Українська",
    },
    Cs2LanguageInfo {
        code: "vi",
        name: "Vietnamese",
        native_name: "Tiếng Việt",
    },
];

impl Cs2Language {
    pub const ALL: [Self; 28] = [
        Self::En,
        Self::ZhCn,
        Self::PtBr,
        Self::Ru,
        Self::EsEs,
        Self::Bg,
        Self::Cs,
        Self::Da,
        Self::Nl,
        Self::Fi,
        Self::Fr,
        Self::De,
        Self::El,
        Self::Hu,
        Self::It,
        Self::Ja,
        Self::Ko,
        Self::EsMx,
        Self::No,
        Self::Pl,
        Self::PtPt,
        Self::Ro,
        Self::Sv,
        Self::Th,
        Self::ZhTw,
        Self::Tr,
        Self::Uk,
        Self::Vi,
    ];

    #[must_use]
    pub const fn as_code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::ZhCn => "zh-CN",
            Self::PtBr => "pt-BR",
            Self::Ru => "ru",
            Self::EsEs => "es-ES",
            Self::Bg => "bg",
            Self::Cs => "cs",
            Self::Da => "da",
            Self::Nl => "nl",
            Self::Fi => "fi",
            Self::Fr => "fr",
            Self::De => "de",
            Self::El => "el",
            Self::Hu => "hu",
            Self::It => "it",
            Self::Ja => "ja",
            Self::Ko => "ko",
            Self::EsMx => "es-MX",
            Self::No => "no",
            Self::Pl => "pl",
            Self::PtPt => "pt-PT",
            Self::Ro => "ro",
            Self::Sv => "sv",
            Self::Th => "th",
            Self::ZhTw => "zh-TW",
            Self::Tr => "tr",
            Self::Uk => "uk",
            Self::Vi => "vi",
        }
    }

    #[must_use]
    pub const fn metadata(self) -> Cs2LanguageInfo {
        LANGUAGE_METADATA[self as usize]
    }

    #[must_use]
    pub fn from_code(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        Self::ALL.into_iter().find(|lang| lang.as_code() == trimmed)
    }

    #[must_use]
    pub fn supported_codes_csv() -> String {
        Self::ALL
            .into_iter()
            .map(Self::as_code)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Cs2Category {
    Skins,
    SkinsNotGrouped,
    Stickers,
    StickerSlabs,
    Keychains,
    Collections,
    Crates,
    Keys,
    Collectibles,
    Agents,
    Patches,
    Graffiti,
    MusicKits,
    BaseWeapons,
    Highlights,
    Pets,
    Inventory,
}

impl Cs2Category {
    pub const ALL: [Self; 17] = [
        Self::Skins,
        Self::SkinsNotGrouped,
        Self::Stickers,
        Self::StickerSlabs,
        Self::Keychains,
        Self::Collections,
        Self::Crates,
        Self::Keys,
        Self::Collectibles,
        Self::Agents,
        Self::Patches,
        Self::Graffiti,
        Self::MusicKits,
        Self::BaseWeapons,
        Self::Highlights,
        Self::Pets,
        Self::Inventory,
    ];

    #[must_use]
    pub const fn as_slug(self) -> &'static str {
        match self {
            Self::Skins => "skins",
            Self::SkinsNotGrouped => "skins_not_grouped",
            Self::Stickers => "stickers",
            Self::StickerSlabs => "sticker_slabs",
            Self::Keychains => "keychains",
            Self::Collections => "collections",
            Self::Crates => "crates",
            Self::Keys => "keys",
            Self::Collectibles => "collectibles",
            Self::Agents => "agents",
            Self::Patches => "patches",
            Self::Graffiti => "graffiti",
            Self::MusicKits => "music_kits",
            Self::BaseWeapons => "base_weapons",
            Self::Highlights => "highlights",
            Self::Pets => "pets",
            Self::Inventory => "inventory",
        }
    }

    #[must_use]
    pub fn from_slug(raw: &str) -> Option<Self> {
        let mut normalized = raw.trim().to_ascii_lowercase();
        if let Some(stripped) = normalized.strip_suffix(".json") {
            normalized = stripped.to_owned();
        }
        let snake = normalized.replace('-', "_");
        Self::ALL
            .into_iter()
            .find(|category| category.as_slug() == snake)
    }

    #[must_use]
    pub fn supported_slugs_csv() -> String {
        Self::ALL
            .into_iter()
            .map(Self::as_slug)
            .collect::<Vec<_>>()
            .join(", ")
    }

    #[must_use]
    pub fn lookup_order_for_item_id(id: &str) -> Vec<Self> {
        let lower = id.trim().to_ascii_lowercase();
        let prioritized: &[Self] = if lower.starts_with("skin-") {
            &[Self::Skins, Self::SkinsNotGrouped]
        } else if lower.starts_with("sticker_slab-") {
            &[Self::StickerSlabs]
        } else if lower.starts_with("sticker-") {
            &[Self::Stickers]
        } else if lower.starts_with("keychain-") {
            &[Self::Keychains]
        } else if lower.starts_with("collection-") {
            &[Self::Collections]
        } else if lower.starts_with("crate-") {
            &[Self::Crates]
        } else if lower.starts_with("key-") {
            &[Self::Keys]
        } else if lower.starts_with("collectible-") {
            &[Self::Collectibles]
        } else if lower.starts_with("agent-") {
            &[Self::Agents]
        } else if lower.starts_with("patch-") {
            &[Self::Patches]
        } else if lower.starts_with("graffiti-") {
            &[Self::Graffiti]
        } else if lower.starts_with("music_kit-") {
            &[Self::MusicKits]
        } else if lower.starts_with("base_weapon-") || lower.starts_with("weapon_") {
            &[Self::BaseWeapons]
        } else if lower.starts_with("highlight-") {
            &[Self::Highlights]
        } else if lower.starts_with("pet-") {
            &[Self::Pets]
        } else {
            &[]
        };

        let mut order = Vec::with_capacity(Self::ALL.len());
        order.extend_from_slice(prioritized);
        for cat in Self::ALL {
            if !order.contains(&cat) {
                order.push(cat);
            }
        }
        order
    }
}

#[cfg(test)]
mod tests {
    use super::{Cs2Category, Cs2Language};

    #[test]
    fn language_registry_includes_thai_and_rejects_unknown() {
        assert_eq!(Cs2Language::ALL.len(), 28);
        assert_eq!(Cs2Language::from_code("th"), Some(Cs2Language::Th));
        assert_eq!(Cs2Language::from_code("vi"), Some(Cs2Language::Vi));
        assert_eq!(Cs2Language::from_code("zh-CN"), Some(Cs2Language::ZhCn));
        assert_eq!(Cs2Language::from_code("xx"), None);
    }

    #[test]
    fn category_normalization_handles_hyphens_and_rejects_all() {
        assert_eq!(Cs2Category::ALL.len(), 17);
        assert_eq!(
            Cs2Category::from_slug("skins-not-grouped"),
            Some(Cs2Category::SkinsNotGrouped)
        );
        assert_eq!(
            Cs2Category::from_slug("music-kits.json"),
            Some(Cs2Category::MusicKits)
        );
        assert_eq!(
            Cs2Category::from_slug("sticker_slabs"),
            Some(Cs2Category::StickerSlabs)
        );
        assert_eq!(Cs2Category::from_slug("all"), None);
        assert_eq!(Cs2Category::from_slug("all.json"), None);
    }

    #[test]
    fn item_id_prefix_prioritizes_matching_category() {
        let slab_order = Cs2Category::lookup_order_for_item_id("sticker_slab-123");
        assert_eq!(slab_order[0], Cs2Category::StickerSlabs);

        let skin_order = Cs2Category::lookup_order_for_item_id("skin-65604");
        assert_eq!(skin_order[0], Cs2Category::Skins);
        assert_eq!(skin_order[1], Cs2Category::SkinsNotGrouped);
    }
}
