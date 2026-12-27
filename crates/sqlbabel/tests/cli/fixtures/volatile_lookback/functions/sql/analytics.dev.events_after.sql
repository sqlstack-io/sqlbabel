FUNCTION (
  arguments (floor_id NUMBER(38,0)),
  returns table (event_id NUMBER(38,0)),
);
SELECT event_id FROM events WHERE event_id > floor_id
