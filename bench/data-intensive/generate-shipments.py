"""Generate deterministic shipment rows and an independent SQLite reference."""
import argparse
import hashlib
from pathlib import Path
import sqlite3

p=argparse.ArgumentParser(description=__doc__)
p.add_argument("--rows", type=int, default=150_000)
p.add_argument("--output", type=Path, required=True)
a=p.parse_args()
if not 1000 <= a.rows <= 1_000_000:
    p.error("--rows must be 1,000 through 1,000,000")
a.output.mkdir()
with sqlite3.connect(":memory:") as db, (a.output/"shipments.tbl").open("xb") as data:
    db.execute("CREATE TABLE shipments (day INT, flag TEXT, state TEXT, units INT, cents INT, disc INT, tax INT)")
    def shipments():
        for i in range(a.rows):
            row=(i*17%365+1, "ANR"[i%3], "FO"[i//3%2], 1+i*41%50,
                 100+i*7919%99001, i*37%1001, i*67%801)
            data.write(("|".join(map(str,row))+"\n").encode("ascii"))
            yield row
    db.executemany("INSERT INTO shipments VALUES (?, ?, ?, ?, ?, ?, ?)", shipments())
    result=db.execute("""
        SELECT flag, state, count(*), sum(units), sum(cents),
               sum(cents*(10000-disc)), sum(cents*(10000-disc)*(10000+tax)), sum(disc)
        FROM shipments WHERE day <= 270
        GROUP BY flag, state ORDER BY flag, state
    """)
    (a.output/"expected.txt").write_bytes("".join(" ".join(map(str,row))+"\n" for row in result).encode("ascii"))
for name in ("shipments.tbl","expected.txt"):
    with (a.output/name).open("rb") as f:
        print(name,hashlib.file_digest(f,"sha256").hexdigest())
