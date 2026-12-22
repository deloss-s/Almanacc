-- Whether the tasks of a list are shown, like the events of a calendar.
ALTER TABLE task_lists ADD COLUMN visible INTEGER NOT NULL DEFAULT 1;
