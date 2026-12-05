CREATE TABLE IF NOT EXISTS `igame_weapon_skins` (
    `id` VARCHAR(36) NOT NULL,
    `steam_id64` VARCHAR(20) NOT NULL,
    `team` TINYINT UNSIGNED NOT NULL,
    `weapon_defindex` SMALLINT UNSIGNED NOT NULL,
    `paint_id` INT UNSIGNED NOT NULL,
    `wear` DOUBLE NOT NULL DEFAULT 0.000001,
    `seed` SMALLINT UNSIGNED NOT NULL DEFAULT 0,
    `nametag` VARCHAR(128) NULL,
    `stattrak` BOOLEAN NOT NULL DEFAULT FALSE,
    `stattrak_count` INT UNSIGNED NOT NULL DEFAULT 0,
    `created_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    `updated_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    PRIMARY KEY (`id`),
    UNIQUE KEY `UQ_igame_weapon_skins_owner` (`steam_id64`, `team`, `weapon_defindex`),
    KEY `IDX_igame_weapon_skins_steam_id64` (`steam_id64`),
    CONSTRAINT `CHK_igame_weapon_skins_team` CHECK (`team` IN (2, 3)),
    CONSTRAINT `CHK_igame_weapon_skins_wear` CHECK (`wear` >= 0 AND `wear` <= 1),
    CONSTRAINT `CHK_igame_weapon_skins_seed` CHECK (`seed` <= 1000)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS `igame_weapon_stickers` (
    `id` VARCHAR(36) NOT NULL,
    `skin_id` VARCHAR(36) NOT NULL,
    `slot` TINYINT UNSIGNED NOT NULL,
    `sticker_id` INT UNSIGNED NOT NULL,
    `schema_id` INT UNSIGNED NOT NULL DEFAULT 1337,
    `offset_x` FLOAT NOT NULL DEFAULT 0,
    `offset_y` FLOAT NOT NULL DEFAULT 0,
    `wear` FLOAT NOT NULL DEFAULT 0,
    `scale` FLOAT NOT NULL DEFAULT 1,
    `rotation` FLOAT NOT NULL DEFAULT 0,
    `created_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    `updated_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    PRIMARY KEY (`id`),
    UNIQUE KEY `UQ_igame_weapon_stickers_skin_slot` (`skin_id`, `slot`),
    CONSTRAINT `CHK_igame_weapon_stickers_slot` CHECK (`slot` <= 5),
    CONSTRAINT `FK_igame_weapon_stickers_skin_id` FOREIGN KEY (`skin_id`) REFERENCES `igame_weapon_skins` (`id`) ON DELETE CASCADE ON UPDATE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS `igame_weapon_keychains` (
    `id` VARCHAR(36) NOT NULL,
    `skin_id` VARCHAR(36) NOT NULL,
    `keychain_id` INT UNSIGNED NOT NULL,
    `offset_x` FLOAT NOT NULL DEFAULT 0,
    `offset_y` FLOAT NOT NULL DEFAULT 0,
    `offset_z` FLOAT NOT NULL DEFAULT 0,
    `seed` INT UNSIGNED NOT NULL DEFAULT 0,
    `created_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    `updated_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    PRIMARY KEY (`id`),
    UNIQUE KEY `UQ_igame_weapon_keychains_skin_id` (`skin_id`),
    CONSTRAINT `FK_igame_weapon_keychains_skin_id` FOREIGN KEY (`skin_id`) REFERENCES `igame_weapon_skins` (`id`) ON DELETE CASCADE ON UPDATE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
