-- Run sqlite3 in the directory containing shipments.tbl. The output is the
-- independent reference for shipment-rollup.rex, not a timed workload.
CREATE TABLE shipments(day INT, flag TEXT, state TEXT, units INT, cents INT, disc INT, tax INT);
.mode list
.separator |
.import shipments.tbl shipments
.separator " "
SELECT flag, state, count(*), sum(units), sum(cents),
       sum(cents * (10000-disc)), sum(cents * (10000-disc) * (10000+tax)), sum(disc)
FROM shipments WHERE day <= 270
GROUP BY flag, state ORDER BY flag, state;
