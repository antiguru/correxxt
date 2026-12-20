-- Run sqlite3 in the fixture directory. Set forum_limit to 2 for the witness.
CREATE TABLE people(person INTEGER PRIMARY KEY, country INTEGER);
CREATE TABLE forums(forum INTEGER PRIMARY KEY, created INTEGER);
CREATE TABLE memberships(forum INTEGER, person INTEGER);
CREATE TABLE posts(post INTEGER PRIMARY KEY, forum INTEGER, person INTEGER, day INTEGER);
.mode list
.separator |
.import --skip 1 people.tbl people
.import --skip 1 forums.tbl forums
.import --skip 1 memberships.tbl memberships
.import --skip 1 posts.tbl posts
.separator " "
.parameter init
.parameter set :forum_limit 32
CREATE TEMP TABLE picked AS
SELECT f.forum, count(DISTINCT m.person) AS members
FROM forums f JOIN memberships m USING(forum) JOIN people p USING(person)
WHERE f.created > 40 AND p.country = 1
GROUP BY f.forum ORDER BY members DESC, f.forum LIMIT :forum_limit;
CREATE TEMP VIEW eligible AS
SELECT DISTINCT m.person FROM memberships m JOIN picked USING(forum);
CREATE TEMP VIEW scores AS
SELECT p.person, count(*) AS posts
FROM posts p JOIN picked USING(forum) JOIN eligible USING(person)
WHERE p.day >= 70 GROUP BY p.person;
SELECT 'F', forum, members FROM picked ORDER BY members DESC, forum;
SELECT 'M', coalesce(sum(posts), 0) FROM scores;
SELECT 'P', person, posts FROM scores ORDER BY posts DESC, person LIMIT 20;
