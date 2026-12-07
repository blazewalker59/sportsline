CREATE TABLE `live_activity_settings` (
	`viewer_id` text PRIMARY KEY NOT NULL,
	`mode` text DEFAULT 'auto' NOT NULL,
	`pinned_game_id` text,
	`pinned_league_row_id` text,
	`style` text DEFAULT 'hero' NOT NULL,
	`updated_at` text NOT NULL,
	FOREIGN KEY (`viewer_id`) REFERENCES `user`(`id`) ON UPDATE no action ON DELETE cascade
);
