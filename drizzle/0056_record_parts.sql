CREATE TABLE `record_entries` (
	`prediction_id` text PRIMARY KEY NOT NULL,
	`viewer_id` text NOT NULL,
	`part` integer NOT NULL,
	FOREIGN KEY (`prediction_id`) REFERENCES `predictions`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`viewer_id`) REFERENCES `user`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
CREATE INDEX `record_entries_viewer_idx` ON `record_entries` (`viewer_id`,`part`);--> statement-breakpoint
CREATE TABLE `record_parts` (
	`viewer_id` text NOT NULL,
	`part` integer NOT NULL,
	`rev` text NOT NULL,
	`count` integer NOT NULL,
	`data` text NOT NULL,
	PRIMARY KEY(`viewer_id`, `part`),
	FOREIGN KEY (`viewer_id`) REFERENCES `user`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
CREATE TRIGGER `record_prediction_changed` AFTER UPDATE OF `id`, `market_ticker`, `kind`, `title`, `contracts`, `cost`, `status`, `result`, `pnl`, `sold`, `opened_at`, `traded_at`, `settled_at` ON `predictions`
BEGIN
	DELETE FROM `record_entries` WHERE `prediction_id` = old.`id`;
END;
--> statement-breakpoint
CREATE TRIGGER `record_prediction_gone` AFTER DELETE ON `predictions`
BEGIN
	DELETE FROM `record_parts` WHERE `viewer_id` = old.`viewer_id`;
	DELETE FROM `record_entries` WHERE `viewer_id` = old.`viewer_id`;
END;
--> statement-breakpoint
CREATE TRIGGER `record_leg_added` AFTER INSERT ON `prediction_legs`
BEGIN
	DELETE FROM `record_entries` WHERE `prediction_id` = new.`prediction_id`;
END;
--> statement-breakpoint
CREATE TRIGGER `record_leg_changed` AFTER UPDATE OF `prediction_id`, `position`, `market_ticker`, `event_ticker`, `side`, `title`, `player_id` ON `prediction_legs`
BEGIN
	DELETE FROM `record_entries` WHERE `prediction_id` IN (old.`prediction_id`, new.`prediction_id`);
END;
--> statement-breakpoint
CREATE TRIGGER `record_leg_gone` AFTER DELETE ON `prediction_legs`
BEGIN
	DELETE FROM `record_entries` WHERE `prediction_id` = old.`prediction_id`;
END;
--> statement-breakpoint
CREATE TRIGGER `record_result_changed` AFTER UPDATE OF `result` ON `kalshi_markets`
WHEN old.`result` IN ('yes', 'no', 'scalar') AND new.`result` IS NOT old.`result`
BEGIN
	DELETE FROM `record_parts`;
	DELETE FROM `record_entries`;
END;
--> statement-breakpoint
CREATE TRIGGER `record_result_gone` AFTER DELETE ON `kalshi_markets`
WHEN old.`result` IN ('yes', 'no', 'scalar')
BEGIN
	DELETE FROM `record_parts`;
	DELETE FROM `record_entries`;
END;
