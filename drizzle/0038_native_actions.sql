CREATE TABLE `api_idempotency` (
	`token_id` text NOT NULL,
	`key` text NOT NULL,
	`viewer_id` text NOT NULL,
	`request` text NOT NULL,
	`body_hash` text NOT NULL,
	`status` text NOT NULL,
	`response_status` integer,
	`response_body` text,
	`created_at` text NOT NULL,
	PRIMARY KEY(`token_id`, `key`),
	FOREIGN KEY (`viewer_id`) REFERENCES `user`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
CREATE INDEX `api_idempotency_created_idx` ON `api_idempotency` (`created_at`);--> statement-breakpoint
CREATE TABLE `cash_out_quotes` (
	`id` text PRIMARY KEY NOT NULL,
	`viewer_id` text NOT NULL,
	`prediction_id` text NOT NULL,
	`cash_out_id` text NOT NULL,
	`count` real NOT NULL,
	`cents` integer NOT NULL,
	`limit_cents` integer NOT NULL,
	`created_at` text NOT NULL,
	`expires_at` text NOT NULL,
	FOREIGN KEY (`viewer_id`) REFERENCES `user`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
ALTER TABLE `cash_outs` ADD `device_token_id` text;--> statement-breakpoint
ALTER TABLE `cash_outs` ADD `device_name` text;--> statement-breakpoint
ALTER TABLE `fantasy_moves` ADD `device_token_id` text;--> statement-breakpoint
ALTER TABLE `fantasy_moves` ADD `device_name` text;--> statement-breakpoint
ALTER TABLE `trade_proposals` ADD `device_token_id` text;--> statement-breakpoint
ALTER TABLE `trade_proposals` ADD `device_name` text;--> statement-breakpoint
-- Mac apps signed in so far gain `account` (Follows, Reactions, Read Marker, League order), the new default for device tokens.
UPDATE `api_tokens` SET `scopes` = '["read","account"]' WHERE `kind` = 'device' AND `scopes` = '["read"]';
