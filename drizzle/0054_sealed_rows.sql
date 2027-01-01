CREATE TABLE `data_keys` (
	`owner` text PRIMARY KEY NOT NULL,
	`wrapped` text NOT NULL,
	`key_id` text NOT NULL,
	`state` text NOT NULL,
	`created_at` text NOT NULL,
	`updated_at` text NOT NULL
);
--> statement-breakpoint
CREATE TABLE `plain_rows` (
	`table_name` text NOT NULL,
	`row_key` text NOT NULL,
	`viewer_id` text,
	`row` text NOT NULL,
	`saved_at` text NOT NULL,
	PRIMARY KEY(`table_name`, `row_key`),
	FOREIGN KEY (`viewer_id`) REFERENCES `user`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
CREATE INDEX `plain_rows_viewer_idx` ON `plain_rows` (`viewer_id`);