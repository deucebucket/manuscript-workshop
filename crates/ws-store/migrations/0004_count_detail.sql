-- Richer counts: JSON detail (per-sub-item values or a label sequence);
-- `value` stays the total, so older readers keep working.
ALTER TABLE page_measurements ADD COLUMN data TEXT;
