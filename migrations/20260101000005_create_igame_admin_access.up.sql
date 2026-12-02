CREATE TABLE IF NOT EXISTS `igame_admin_groups` (
    `id` VARCHAR(36) NOT NULL,
    `name` VARCHAR(100) NOT NULL,
    `slug` VARCHAR(100) NOT NULL,
    `permissions` JSON NOT NULL,
    `server_scopes` JSON NOT NULL,
    `immunity` INT UNSIGNED NOT NULL DEFAULT 0,
    `created_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    `updated_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    PRIMARY KEY (`id`),
    UNIQUE KEY `IDX_igame_admin_groups_slug` (`slug`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS `igame_admins` (
    `id` VARCHAR(36) NOT NULL,
    `portal_user_id` VARCHAR(36) NULL,
    `steam_id64` VARCHAR(20) NOT NULL,
    `name` VARCHAR(255) NOT NULL,
    `permissions` JSON NOT NULL,
    `server_scopes` JSON NOT NULL,
    `immunity` INT UNSIGNED NOT NULL DEFAULT 0,
    `group_id` VARCHAR(36) NULL,
    `expires_at` TIMESTAMP NULL,
    `revoked_at` TIMESTAMP NULL,
    `revoked_reason` VARCHAR(255) NULL,
    `created_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    `updated_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    PRIMARY KEY (`id`),
    UNIQUE KEY `IDX_igame_admins_steam_id64` (`steam_id64`),
    KEY `IDX_igame_admins_portal_user_id` (`portal_user_id`),
    KEY `IDX_igame_admins_expires_at` (`expires_at`),
    KEY `IDX_igame_admins_group_id` (`group_id`),
    CONSTRAINT `FK_igame_admins_group_id` FOREIGN KEY (`group_id`) REFERENCES `igame_admin_groups` (`id`) ON DELETE SET NULL ON UPDATE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
