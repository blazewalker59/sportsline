CREATE TABLE `timeline_changes` (
	`seq` integer PRIMARY KEY AUTOINCREMENT NOT NULL,
	`kind` text NOT NULL,
	`target_id` text NOT NULL,
	`game_id` text NOT NULL,
	`sports_day` text NOT NULL,
	`changed_at` text NOT NULL
);
--> statement-breakpoint
CREATE INDEX `timeline_changes_changed_at_idx` ON `timeline_changes` (`changed_at`);