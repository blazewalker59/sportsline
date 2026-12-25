CREATE TABLE `lineup_changes` (
	`id` text PRIMARY KEY NOT NULL,
	`viewer_id` text NOT NULL,
	`league_row_id` text NOT NULL,
	`period` text NOT NULL,
	`lands_on` text NOT NULL,
	`moves` text NOT NULL,
	`request` text NOT NULL,
	`status` text NOT NULL,
	`reason` text,
	`device_token_id` text,
	`device_name` text,
	`created_at` text NOT NULL,
	`updated_at` text NOT NULL,
	FOREIGN KEY (`viewer_id`) REFERENCES `user`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`league_row_id`) REFERENCES `fantasy_leagues`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
CREATE INDEX `lineup_changes_viewer_idx` ON `lineup_changes` (`viewer_id`,`created_at`);--> statement-breakpoint
CREATE INDEX `lineup_changes_league_idx` ON `lineup_changes` (`league_row_id`,`status`);--> statement-breakpoint
CREATE UNIQUE INDEX `lineup_changes_sending_idx` ON `lineup_changes` (`league_row_id`) WHERE "lineup_changes"."status" = 'sending';