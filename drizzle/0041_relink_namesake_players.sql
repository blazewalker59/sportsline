-- Legs were matched to a Player by name alone, so a name two Players share
-- (the NFL's two Justin Jeffersons) could go to the wrong one. Match each
-- Leg on a shared name again as kalshi/matching.ts now does: the only
-- namesake on the Leg's team, else the only one on its Game's teams, else
-- none. Progress is read from the box score per request, so it follows.
UPDATE `prediction_legs` SET `player_id` = coalesce(
  (
    SELECT CASE WHEN count(*) = 1 THEN min(q.`id`) END
    FROM `players` p
    JOIN `players` q ON q.`league` = p.`league` AND q.`name` = p.`name`
    WHERE p.`id` = `prediction_legs`.`player_id`
      AND q.`team_id` = `prediction_legs`.`team_id`
  ),
  (
    SELECT CASE WHEN count(*) = 1 THEN min(q.`id`) END
    FROM `players` p
    JOIN `players` q ON q.`league` = p.`league` AND q.`name` = p.`name`
    JOIN `games` g ON g.`id` = `prediction_legs`.`game_id`
    WHERE p.`id` = `prediction_legs`.`player_id`
      AND q.`team_id` IN (g.`home_team_id`, g.`away_team_id`)
  )
)
WHERE `player_id` IN (
  SELECT p.`id` FROM `players` p
  JOIN `players` q ON q.`league` = p.`league` AND q.`name` = p.`name`
    AND q.`id` <> p.`id`
);
--> statement-breakpoint
-- Fantasy's name matches had the same flaw, and a league's matches are
-- reused: forget those on a shared name so the next sync matches them by
-- team (fantasy/sync.ts).
UPDATE `fantasy_players` SET `player_id` = NULL
WHERE `player_id` IN (
  SELECT p.`id` FROM `players` p
  JOIN `players` q ON q.`league` = p.`league` AND q.`name` = p.`name`
    AND q.`id` <> p.`id`
);
