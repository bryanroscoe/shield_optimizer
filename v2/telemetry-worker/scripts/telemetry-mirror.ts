// Copies the production telemetry tables into a local SQLite file, so analysis
// queries run against the copy instead of D1.
//
//   export CLOUDFLARE_API_TOKEN="$(cat ~/.config/cloudflare/api-token)"
//   export CLOUDFLARE_ACCOUNT_ID=<account id>
//   node scripts/telemetry-mirror.ts /path/outside/the/repo/telemetry.sqlite
//   sqlite3 /path/outside/the/repo/telemetry.sqlite "SELECT kind, COUNT(*) FROM events GROUP BY kind"
//
// Why: D1 bills every row a query scans, and the free plan stops all reads for
// the rest of the UTC day after 5,000,000. One aggregate over `events` scans
// the whole table (about 50,000 rows), so a hundred exploratory queries is the
// day's budget, and once it is gone ingest fails too. On 2026-12-07 that is
// what happened. This script reads only the rows it copies: `events` by id
// range and the daily tables by day range, both primary-key seeks. A first run
// reads about as many rows as one full scan; a rerun on the same file reads
// only what arrived since, plus `agg_device_installs`, which has no cheap
// increment and is copied whole.
//
// The copy holds raw events (install ids, messages, log excerpts). Keep it
// outside the repository, and delete it when the analysis is done. Each run
// drops local events the server has already purged, but it cannot see a
// deletion request carried out on the server, so don't keep the file around.
//
// Prints the D1 rows read, as the API reports them. Needs Node 22.18+.

import { chmodSync, readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";

const PAGE = 1000;
const MIRRORED = ["events", "agg_device_daily", "agg_error_daily", "agg_device_installs"] as const;

const out = process.argv[2];
const token = process.env.CLOUDFLARE_API_TOKEN;
const account = process.env.CLOUDFLARE_ACCOUNT_ID;
if (!out || out.startsWith("-") || !token || !account) {
  console.error("Usage: CLOUDFLARE_API_TOKEN=... CLOUDFLARE_ACCOUNT_ID=... node scripts/telemetry-mirror.ts <file.sqlite>");
  process.exit(2);
}
const databaseId = process.env.ATV_TELEMETRY_D1_ID ?? committedDatabaseId();

function committedDatabaseId(): string {
  const toml = readFileSync(fileURLToPath(new URL("../wrangler.toml", import.meta.url)), "utf8");
  const id = /^database_id\s*=\s*"([0-9a-f-]{36})"/m.exec(toml)?.[1];
  if (!id) throw new Error("no database_id in wrangler.toml; set ATV_TELEMETRY_D1_ID");
  return id;
}

type Row = Record<string, string | number | null>;
let rowsRead = 0;

async function d1(sql: string, params: (string | number)[] = []): Promise<Row[]> {
  const res = await fetch(`https://api.cloudflare.com/client/v4/accounts/${account}/d1/database/${databaseId}/query`, {
    method: "POST",
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    body: JSON.stringify({ sql, params }),
  });
  const body = (await res.json()) as {
    success: boolean;
    errors?: { message: string }[];
    result?: { results: Row[]; meta: { rows_read: number } }[];
  };
  if (!res.ok || !body.success || !body.result?.[0]) {
    throw new Error(`D1 ${res.status}: ${body.errors?.map((e) => e.message).join("; ") ?? "no result"}`);
  }
  rowsRead += body.result[0].meta.rows_read;
  return body.result[0].results;
}

process.umask(0o077);
const db = new DatabaseSync(out);
chmodSync(out, 0o600);
db.exec("CREATE TABLE IF NOT EXISTS _mirror_schema (name TEXT PRIMARY KEY, sql TEXT NOT NULL)");

// A migration that changes a mirrored table makes the local copy start over.
const remote = new Map(
  (await d1(`SELECT name, sql FROM sqlite_master WHERE type = 'table' AND name IN (${MIRRORED.map(() => "?").join(",")})`, [...MIRRORED]))
    .map((r) => [String(r.name), String(r.sql)]),
);
for (const name of MIRRORED) {
  const sql = remote.get(name);
  if (!sql) throw new Error(`table ${name} is not in the remote database`);
  const local = db.prepare("SELECT sql FROM _mirror_schema WHERE name = ?").get(name) as { sql: string } | undefined;
  if (local?.sql !== sql) {
    db.exec(`DROP TABLE IF EXISTS ${name}`);
    db.exec(sql);
    db.prepare("INSERT OR REPLACE INTO _mirror_schema (name, sql) VALUES (?, ?)").run(name, sql);
  }
}

function insert(table: string, rows: Row[]): void {
  if (rows.length === 0) return;
  const cols = Object.keys(rows[0] ?? {});
  const stmt = db.prepare(`INSERT OR REPLACE INTO ${table} (${cols.join(",")}) VALUES (${cols.map(() => "?").join(",")})`);
  db.exec("BEGIN");
  for (const r of rows) stmt.run(...cols.map((c) => r[c] ?? null));
  db.exec("COMMIT");
}

// events: append by id, then drop what the server has purged. Each query must be
// a lone MIN/MAX or an ORDER BY id LIMIT, which SQLite answers from the rowid;
// `SELECT MIN(id), MAX(id)` in one query scans the whole table.
const lo = (await d1("SELECT id FROM events ORDER BY id LIMIT 1"))[0]?.id ?? null;
let after = Number((db.prepare("SELECT COALESCE(MAX(id), 0) AS m FROM events").get() as { m: number }).m);
let copied = 0;
for (;;) {
  const page = await d1(`SELECT * FROM events WHERE id > ?1 ORDER BY id LIMIT ${PAGE}`, [after]);
  insert("events", page);
  copied += page.length;
  if (page.length < PAGE) break;
  after = Number(page[page.length - 1]?.id);
}
const purged = lo == null ? db.prepare("DELETE FROM events").run() : db.prepare("DELETE FROM events WHERE id < ?").run(lo);
// The server clears an excerpt early when the storage budget is tight; follow the 30-day rule here.
db.exec("UPDATE events SET log_excerpt = NULL WHERE log_excerpt IS NOT NULL AND received_at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-30 days')");
console.error(`events: ${copied} new, ${purged.changes} purged locally`);

// Daily tables: today's and yesterday's rows still change, so re-copy from the
// last local day on. `day` leads both primary keys.
for (const table of ["agg_device_daily", "agg_error_daily"] as const) {
  const last = (db.prepare(`SELECT MAX(day) AS d FROM ${table}`).get() as { d: string | null }).d;
  const from = last ? new Date(Date.parse(`${last}T00:00:00Z`) - 86_400_000).toISOString().slice(0, 10) : "";
  const rows = await d1(`SELECT * FROM ${table} WHERE day >= ?1`, [from]);
  db.prepare(`DELETE FROM ${table} WHERE day >= ?`).run(from);
  insert(table, rows);
  // The storage budget may delete the oldest aggregate days; drop them here too.
  const first = (await d1(`SELECT day FROM ${table} ORDER BY day LIMIT 1`))[0]?.day ?? null;
  if (first == null) db.exec(`DELETE FROM ${table}`);
  else db.prepare(`DELETE FROM ${table} WHERE day < ?`).run(first);
  console.error(`${table}: ${rows.length} rows from ${from || "the start"}`);
}

const installs = await d1("SELECT * FROM agg_device_installs");
db.exec("DELETE FROM agg_device_installs");
insert("agg_device_installs", installs);
console.error(`agg_device_installs: ${installs.length} rows`);

db.close();
console.error(`D1 rows read: ${rowsRead} (free plan: 5,000,000 a day for the whole account)`);
