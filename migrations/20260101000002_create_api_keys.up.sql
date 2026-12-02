CREATE TABLE IF NOT EXISTS `api_keys` (
    `id` VARCHAR(36) NOT NULL,
    `name` VARCHAR(100) NOT NULL,
    `prefix` VARCHAR(32) NOT NULL,
    `key_hash` VARCHAR(64) NOT NULL,
    `scopes` JSON NOT NULL,
    `rate_limit_per_minute` INT NOT NULL DEFAULT 60,
    `last_used_at` TIMESTAMP NULL,
    `expires_at` TIMESTAMP NULL,
    `is_active` BOOLEAN NOT NULL DEFAULT TRUE,
    `created_by` VARCHAR(100) NULL,
    `created_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    `updated_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    PRIMARY KEY (`id`),
    UNIQUE KEY `UQ_api_keys_key_hash` (`key_hash`),
    KEY `IDX_api_keys_prefix` (`prefix`),
    KEY `IDX_api_keys_active_hash` (`is_active`, `key_hash`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
