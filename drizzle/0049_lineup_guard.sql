CREATE TABLE `lineup_guards` (
	`league_row_id` text PRIMARY KEY NOT NULL,
	`read` text NOT NULL,
	`told` text,
	FOREIGN KEY (`league_row_id`) REFERENCES `fantasy_leagues`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
ALTER TABLE `push_subscriptions` ADD `time_zone` text;