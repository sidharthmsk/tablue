-- Date and time fields (#105): a timestamptz column, shown in the field's time
-- zone.
ALTER TABLE tabula.fields DROP CONSTRAINT fields_type_check;
ALTER TABLE tabula.fields ADD CONSTRAINT fields_type_check CHECK (type IN (
  'text', 'longText', 'number', 'currency', 'singleSelect', 'date', 'dateTime',
  'checkbox', 'link', 'user', 'email', 'phone', 'url', 'attachment', 'multiSelect'));

-- Text to an instant. An offset or Z is kept; a date, or a date and time
-- without one, is read in `zone`. NULL when it isn't a date and time.
CREATE FUNCTION tabula.to_timestamptz_or_null(v text, zone text) RETURNS timestamptz
LANGUAGE plpgsql STABLE AS $$
BEGIN
  v := btrim(v);
  IF v !~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}([T ][0-9]{1,2}:[0-9]{2}(:[0-9]{2}(\.[0-9]+)?)?)?' THEN
    RETURN NULL;
  END IF;
  IF v ~ '[T ][0-9:.]+ ?(Z|z|[+-][0-9]{2}(:?[0-9]{2})?)$' THEN
    RETURN v::timestamptz;
  END IF;
  RETURN v::timestamp AT TIME ZONE zone;
EXCEPTION WHEN others THEN
  RETURN NULL;
END $$;
