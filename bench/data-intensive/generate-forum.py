"""Generate the fixture and compute exact expected output independently in SQLite."""

import argparse
from collections import Counter
import hashlib
from pathlib import Path
import sqlite3

DDL = """
CREATE TABLE people(person INTEGER PRIMARY KEY, country INTEGER);
CREATE TABLE forums(forum INTEGER PRIMARY KEY, created INTEGER);
CREATE TABLE memberships(forum INTEGER, person INTEGER);
CREATE TABLE posts(post INTEGER PRIMARY KEY, forum INTEGER, person INTEGER, day INTEGER);
"""

WITH = """
WITH picked AS (
  SELECT f.forum, count(DISTINCT m.person) AS members
  FROM forums f JOIN memberships m USING(forum) JOIN people p USING(person)
  WHERE f.created > 40 AND p.country = 1
  GROUP BY f.forum ORDER BY members DESC, f.forum
  LIMIT :forum_limit
),
eligible AS (
  SELECT DISTINCT m.person
  FROM memberships m JOIN picked USING(forum)
),
scores AS (
  SELECT p.person, count(*) AS posts
  FROM posts p JOIN picked USING(forum) JOIN eligible USING(person)
  WHERE p.day >= 70
  GROUP BY p.person
)
"""

WITNESS = {
    "people": [(1, 1), (2, 1), (3, 2), (4, 1), (5, 1)],
    "forums": [(1, 100), (2, 100), (3, 100), (4, 40)],
    "memberships": [
        (1, 1), (1, 1), (1, 2), (1, 3),
        (2, 1), (2, 2), (3, 4), (3, 5), (4, 1), (4, 2), (4, 3),
    ],
    "posts": [
        (1, 1, 1, 70), (2, 2, 1, 80), (3, 1, 2, 90), (4, 2, 2, 100),
        (5, 2, 3, 70), (6, 3, 1, 70), (7, 1, 4, 70),
        (8, 1, 1, 69), (9, 4, 2, 70),
    ],
}
WITNESS_OUT = b"F 1 2\nF 2 2\nM 5\nP 1 2\nP 2 2\nP 3 1\n"


class Random:
    """Fixed, explicitly specified integer PRNG; independent of Python's random API."""

    def __init__(self, seed: int):
        self.state = seed

    def below(self, n: int) -> int:
        self.state = (1664525 * self.state + 1013904223) & 0xFFFF_FFFF
        return (self.state >> 8) % n


def sample(person_count: int, forum_count: int, post_count: int) -> dict[str, list]:
    rng = Random(0x32424111)
    people = [(p, 1 if rng.below(100) < 62 else 2 + rng.below(4)) for p in range(1, person_count + 1)]
    forums = [(f, 80 + f % 40 if f <= 16 else 1 + rng.below(130)) for f in range(1, forum_count + 1)]
    members = []
    for person in range(1, person_count + 1):
        # Roughly half the population belongs to the head forum; the tail is sparse.
        if rng.below(2) == 0:
            members.append((1, person))
        for _ in range(2):
            members.append((2 + rng.below(15), person))
        for _ in range(3):
            members.append((17 + rng.below(forum_count - 16), person))
        if person % 11 == 0:
            members.append(members[-1])
    posts = []
    for post in range(1, post_count + 1):
        band = rng.below(100)
        if band < 47:
            forum = 1
        elif band < 75:
            forum = 2 + rng.below(15)
        else:
            forum = 17 + rng.below(forum_count - 16)
        person = 1 + rng.below(64 if rng.below(100) < 22 else person_count)
        posts.append((post, forum, person, 1 + rng.below(160)))
    return {"people": people, "forums": forums, "memberships": members, "posts": posts}


def reference(tables: dict[str, list], forum_limit: int, person_limit: int) -> tuple[bytes, int]:
    args = {"forum_limit": forum_limit, "person_limit": person_limit}
    with sqlite3.connect(":memory:") as db:
        db.executescript(DDL)
        for table, rows in tables.items():
            marks = ",".join("?" for _ in rows[0])
            db.executemany(f"INSERT INTO {table} VALUES ({marks})", rows)
        picked = list(db.execute(WITH + "SELECT forum, members FROM picked ORDER BY members DESC, forum", args))
        matched = db.execute(WITH + "SELECT coalesce(sum(posts), 0) FROM scores", args).fetchone()[0]
        ranking = list(db.execute(WITH + "SELECT person, posts FROM scores ORDER BY posts DESC, person LIMIT :person_limit", args))
        # A deliberately wrong reference multiplies a post by its author's membership
        # count across the selected forums. The witness must distinguish this.
        duplicate_preserving = WITH.replace("SELECT DISTINCT m.person", "SELECT m.person")
        wrong_matched = db.execute(duplicate_preserving + "SELECT coalesce(sum(posts), 0) FROM scores", args).fetchone()[0]
    lines = [f"F {f} {size}\n" for f, size in picked]
    lines.append(f"M {matched}\n")
    lines.extend(f"P {p} {count}\n" for p, count in ranking)
    return "".join(lines).encode("ascii"), wrong_matched


def write(output: Path, tables: dict[str, list], forum_limit: int, person_limit: int, witness: bool) -> None:
    expected, wrong_matched = reference(tables, forum_limit, person_limit)
    if witness:
        assert forum_limit == 2 and person_limit == 20
        assert expected == WITNESS_OUT and wrong_matched == 11, (expected, wrong_matched)
    output.mkdir()
    for table, rows in tables.items():
        with (output / f"{table}.tbl").open("xb") as f:
            f.write(f"{len(rows)}\n".encode("ascii"))
            f.writelines(("|".join(map(str, row)) + "\n").encode("ascii") for row in rows)
    (output / "expected.txt").write_bytes(expected)
    for path in sorted(output.iterdir()):
        with path.open("rb") as f:
            print(path.name, hashlib.file_digest(f, "sha256").hexdigest())
    counts = Counter(forum for _, forum, _, _ in tables["posts"])
    print(f"{len(tables['posts'])} posts; {counts[1]} in forum 1; wrong no-dedup total {wrong_matched}")


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--output", required=True, type=Path)
    p.add_argument("--people", type=int, default=12_000)
    p.add_argument("--forums", type=int, default=300)
    p.add_argument("--posts", type=int, default=240_000)
    p.add_argument("--forum-limit", type=int, default=32)
    p.add_argument("--person-limit", type=int, default=20)
    p.add_argument("--witness", action="store_true")
    a = p.parse_args()
    if a.witness:
        write(a.output, WITNESS, 2, 20, True)
    else:
        if not 64 <= a.people <= 250_000:
            p.error("--people must be from 64 to 250000")
        if not 17 <= a.forums <= 10_000:
            p.error("--forums must be from 17 to 10000")
        if not 1 <= a.posts <= 2_000_000:
            p.error("--posts must be from 1 to 2000000")
        if not 1 <= a.forum_limit <= min(256, a.forums) or not 1 <= a.person_limit <= 256:
            p.error("invalid forum/person top-k limits (1 through 256)")
        write(a.output, sample(a.people, a.forums, a.posts), a.forum_limit, a.person_limit, False)


if __name__ == "__main__":
    main()
