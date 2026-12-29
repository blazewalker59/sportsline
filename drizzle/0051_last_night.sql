CREATE TABLE `fantasy_nights` (
	`league_row_id` text NOT NULL,
	`sports_day` text NOT NULL,
	`matchup_period` integer NOT NULL,
	`mine_name` text NOT NULL,
	`opponent_name` text NOT NULL,
	`before` text,
	`after` text NOT NULL,
	`read_at` text NOT NULL,
	PRIMARY KEY(`league_row_id`, `sports_day`),
	FOREIGN KEY (`league_row_id`) REFERENCES `fantasy_leagues`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
ALTER TABLE `viewer_settings` ADD `last_night_dismissed` text;