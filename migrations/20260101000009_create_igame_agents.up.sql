CREATE TABLE IF NOT EXISTS `igame_agents` (
    `id` VARCHAR(36) NOT NULL,
    `steam_id64` VARCHAR(20) NOT NULL,
    `team` TINYINT UNSIGNED NOT NULL,
    `agent_defindex` INT UNSIGNED NOT NULL,
    `created_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    `updated_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    PRIMARY KEY (`id`),
    UNIQUE KEY `UQ_igame_agents_owner` (`steam_id64`, `team`),
    CONSTRAINT `CHK_igame_agents_team` CHECK (`team` IN (2, 3))
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS `igame_agent_patches` (
    `id` VARCHAR(36) NOT NULL,
    `steam_id64` VARCHAR(20) NOT NULL,
    `team` TINYINT UNSIGNED NOT NULL,
    `slot` TINYINT UNSIGNED NOT NULL,
    `patch_id` INT UNSIGNED NOT NULL,
    `created_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    `updated_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    PRIMARY KEY (`id`),
    UNIQUE KEY `UQ_igame_agent_patches_owner_slot` (`steam_id64`, `team`, `slot`),
    KEY `IDX_igame_agent_patches_steam_id64` (`steam_id64`),
    CONSTRAINT `CHK_igame_agent_patches_team` CHECK (`team` IN (2, 3)),
    CONSTRAINT `CHK_igame_agent_patches_slot` CHECK (`slot` <= 4)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
