CREATE TABLE `live_activity_phones` (
	`token_id` text PRIMARY KEY NOT NULL,
	`viewer_id` text NOT NULL,
	`environment` text NOT NULL,
	`start_token` text NOT NULL,
	`frequent_updates` integer NOT NULL,
	`ios` integer NOT NULL,
	`updated_at` text NOT NULL,
	FOREIGN KEY (`token_id`) REFERENCES `api_tokens`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`viewer_id`) REFERENCES `user`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
CREATE INDEX `live_activity_phones_viewer_idx` ON `live_activity_phones` (`viewer_id`);--> statement-breakpoint
CREATE UNIQUE INDEX `live_activity_phones_start_idx` ON `live_activity_phones` (`start_token`);--> statement-breakpoint
CREATE TABLE `live_activity_switch` (
	`viewer_id` text PRIMARY KEY NOT NULL,
	`turned_on_at` text NOT NULL
);
