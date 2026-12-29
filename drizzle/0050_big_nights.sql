CREATE TABLE `fantasy_big_nights` (
	`id` text PRIMARY KEY NOT NULL,
	`viewer_id` text NOT NULL,
	`league_row_id` text NOT NULL,
	`game_id` text NOT NULL,
	`sports_day` text NOT NULL,
	`espn_id` integer NOT NULL,
	`player_id` text NOT NULL,
	`player` text NOT NULL,
	`night` text NOT NULL,
	`alert` text NOT NULL,
	`found_at` text NOT NULL,
	`checked_at` text NOT NULL,
	`gone_at` text,
	`dismissed_at` text,
	FOREIGN KEY (`viewer_id`) REFERENCES `user`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`league_row_id`) REFERENCES `fantasy_leagues`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
CREATE INDEX `fantasy_big_nights_viewer_idx` ON `fantasy_big_nights` (`viewer_id`,`sports_day`);