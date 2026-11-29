CREATE TABLE IF NOT EXISTS `igame_vipcore_models` (
    `id` VARCHAR(36) NOT NULL,
    `steam_id` VARCHAR(32) NOT NULL,
    `model_ct` VARCHAR(64) NULL,
    `model_t` VARCHAR(64) NULL,
    `last_selected_at` TIMESTAMP NULL,
    `created_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    `updated_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    PRIMARY KEY (`id`),
    UNIQUE KEY `IDX_igame_vipcore_models_steam_id` (`steam_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
