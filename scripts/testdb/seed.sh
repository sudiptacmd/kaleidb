#!/usr/bin/env bash
# Load a small, realistic dataset into every running test engine.
# Idempotent: each engine's objects are dropped and recreated.
# Usage: scripts/testdb/seed.sh [engine...]     (default: every running engine)
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=env.sh
. "$SCRIPT_DIR/env.sh"

SEED_DIR="$KDB_TEST_HOME/seed"

seed_postgres() {
  kdb_have psql || { kdb_warn "postgres: psql not installed, skipping seed"; return 1; }
  PGPASSWORD=kaleidb psql -X -q -v ON_ERROR_STOP=1 -h 127.0.0.1 -p "$KDB_PG_PORT" -U kaleidb -d kaleidb <<'SQL'
BEGIN;
DROP VIEW IF EXISTS user_order_summary;
DROP TABLE IF EXISTS order_items, orders, team_members, teams, products, users CASCADE;

CREATE TABLE users (
  id           bigint PRIMARY KEY,
  uuid         uuid NOT NULL,
  email        text NOT NULL UNIQUE,
  name         text,
  age          integer,
  balance      numeric(12,2),
  external_ref bigint,               -- above 2^53, to test precision handling
  profile      jsonb,
  avatar       bytea,
  created_at   timestamptz NOT NULL,
  last_login   timestamp
);
INSERT INTO users
SELECT g,
  md5('user-' || g)::uuid,
  'user' || g || '@example.test',
  CASE WHEN g % 7 = 0 THEN NULL ELSE 'User ' || g END,
  CASE WHEN g % 5 = 0 THEN NULL ELSE 18 + (g * 3) % 60 END,
  round((g * 13.37)::numeric % 1000, 2),
  9007199254740992 + g,
  jsonb_build_object(
    'plan', CASE WHEN g % 3 = 0 THEN 'pro' ELSE 'free' END,
    'tags', jsonb_build_array('t' || (g % 4), 'r' || (g % 5)),
    'newsletter', g % 2 = 0),
  decode(lpad(to_hex(g), 8, '0'), 'hex'),
  now() - make_interval(days => g),
  CASE WHEN g % 4 = 0 THEN NULL ELSE (now() - make_interval(hours => g))::timestamp END
FROM generate_series(1, 120) AS g;

CREATE TABLE teams (
  id      integer PRIMARY KEY,
  name    text NOT NULL,
  founded date
);
INSERT INTO teams VALUES
  (1, 'Platform', '2021-03-01'), (2, 'Growth', '2022-07-15'), (3, 'Data', '2023-01-10'),
  (4, 'Mobile', NULL), (5, 'Security', '2020-11-02'), (6, 'Support', '2024-05-20');

CREATE TABLE team_members (
  team_id   integer NOT NULL REFERENCES teams (id),
  user_id   bigint NOT NULL REFERENCES users (id),
  role      text,
  joined_at timestamptz,
  PRIMARY KEY (team_id, user_id)
);
INSERT INTO team_members
SELECT t, u,
  CASE WHEN (t + u) % 3 = 0 THEN 'lead' ELSE 'member' END,
  now() - make_interval(days => (t * u) % 400)
FROM generate_series(1, 6) AS t CROSS JOIN generate_series(1, 120) AS u
WHERE (t + u) % 4 = 0;

CREATE TABLE products (
  id         integer PRIMARY KEY,
  sku        text NOT NULL UNIQUE,
  name       text NOT NULL,
  category   text,
  price      numeric(10,2) NOT NULL,
  attributes jsonb
);
INSERT INTO products
SELECT p,
  'SKU-' || lpad(p::text, 4, '0'),
  'Product ' || p,
  (ARRAY['books', 'garden', 'tools', 'toys', 'food'])[1 + p % 5],
  round((p * 7.25)::numeric % 200 + 1, 2),
  jsonb_build_object('weight_g', 100 + p * 10,
                     'color', CASE WHEN p % 2 = 0 THEN 'red' ELSE NULL END)
FROM generate_series(1, 30) AS p;

CREATE TABLE orders (
  id       bigint PRIMARY KEY,
  user_id  bigint NOT NULL REFERENCES users (id),
  status   text NOT NULL,
  total    numeric(12,2) NOT NULL DEFAULT 0,
  placed_at timestamp NOT NULL,
  shipping jsonb,
  note     text
);
INSERT INTO orders
SELECT o,
  (o * 7) % 120 + 1,
  (ARRAY['pending', 'paid', 'shipped', 'cancelled'])[1 + o % 4],
  0,
  (now() - make_interval(days => (o * 3) % 300))::timestamp,
  CASE WHEN o % 3 = 0 THEN NULL
       ELSE jsonb_build_object('city', 'City' || (o % 9), 'zip', lpad((10000 + o)::text, 5, '0')) END,
  CASE WHEN o % 4 = 0 THEN NULL ELSE 'order ' || o END
FROM generate_series(1, 150) AS o;

CREATE TABLE order_items (
  id         bigserial PRIMARY KEY,
  order_id   bigint NOT NULL REFERENCES orders (id),
  product_id integer NOT NULL REFERENCES products (id),
  quantity   integer NOT NULL,
  unit_price numeric(10,2) NOT NULL
);
INSERT INTO order_items (order_id, product_id, quantity, unit_price)
SELECT ((i - 1) % 150) + 1, p.id, 1 + i % 4, p.price
FROM generate_series(1, 180) AS i
JOIN products p ON p.id = (i * 7) % 30 + 1;

UPDATE orders o SET total = s.amount
FROM (SELECT order_id, sum(quantity * unit_price) AS amount FROM order_items GROUP BY order_id) s
WHERE s.order_id = o.id;

CREATE INDEX orders_user_id_idx ON orders (user_id);
CREATE INDEX orders_status_placed_idx ON orders (status, placed_at);
CREATE INDEX users_profile_gin ON users USING gin (profile);

CREATE VIEW user_order_summary AS
SELECT u.id AS user_id, u.email,
       count(o.id) AS order_count,
       coalesce(sum(o.total), 0) AS total_spent
FROM users u LEFT JOIN orders o ON o.user_id = u.id
GROUP BY u.id, u.email;
COMMIT;
SQL
  kdb_log "postgres: seeded kaleidb (users, teams, team_members, products, orders, order_items, view user_order_summary)"
}

seed_mariadb() {
  kdb_have mariadb || { kdb_warn "mariadb: client not installed, skipping seed"; return 1; }
  MYSQL_PWD=kaleidb mariadb --no-defaults -h 127.0.0.1 -P "$KDB_MARIADB_PORT" -u kaleidb kaleidb <<'SQL'
SET FOREIGN_KEY_CHECKS = 0;
DROP VIEW IF EXISTS user_order_summary;
DROP TABLE IF EXISTS order_items, orders, team_members, teams, products, users;
SET FOREIGN_KEY_CHECKS = 1;

CREATE TABLE users (
  id           BIGINT PRIMARY KEY,
  uuid         CHAR(36) NOT NULL,
  email        VARCHAR(255) NOT NULL UNIQUE,
  name         VARCHAR(100),
  age          INT,
  balance      DECIMAL(12,2),
  external_ref BIGINT,
  profile      JSON,
  avatar       BLOB,
  created_at   DATETIME(3) NOT NULL,
  last_login   DATETIME NULL,
  INDEX users_created_idx (created_at)
) ENGINE=InnoDB;
-- seq_1_to_N is MariaDB's built-in generate_series equivalent.
INSERT INTO users (id, uuid, email, name, age, balance, external_ref, profile, avatar, created_at, last_login)
SELECT g.n, UUID(), CONCAT('user', g.n, '@example.test'),
  IF(g.n % 7 = 0, NULL, CONCAT('User ', g.n)),
  IF(g.n % 5 = 0, NULL, 18 + (g.n * 3) % 60),
  ROUND(MOD(g.n * 13.37, 1000), 2),
  9007199254740992 + g.n,
  JSON_OBJECT('plan', IF(g.n % 3 = 0, 'pro', 'free'),
              'tags', JSON_ARRAY(CONCAT('t', g.n % 4), CONCAT('r', g.n % 5)),
              'newsletter', g.n % 2 = 0),
  UNHEX(LPAD(HEX(g.n), 8, '0')),
  NOW(3) - INTERVAL g.n DAY,
  IF(g.n % 4 = 0, NULL, NOW() - INTERVAL g.n HOUR)
FROM (SELECT seq AS n FROM seq_1_to_120) g;

CREATE TABLE teams (
  id      INT PRIMARY KEY,
  name    VARCHAR(64) NOT NULL,
  founded DATE
) ENGINE=InnoDB;
INSERT INTO teams VALUES
  (1, 'Platform', '2021-03-01'), (2, 'Growth', '2022-07-15'), (3, 'Data', '2023-01-10'),
  (4, 'Mobile', NULL), (5, 'Security', '2020-11-02'), (6, 'Support', '2024-05-20');

CREATE TABLE team_members (
  team_id   INT NOT NULL,
  user_id   BIGINT NOT NULL,
  role      VARCHAR(16),
  joined_at DATETIME,
  PRIMARY KEY (team_id, user_id),
  FOREIGN KEY (team_id) REFERENCES teams (id),
  FOREIGN KEY (user_id) REFERENCES users (id)
) ENGINE=InnoDB;
INSERT INTO team_members (team_id, user_id, role, joined_at)
SELECT t.n, u.n, IF((t.n + u.n) % 3 = 0, 'lead', 'member'), NOW() - INTERVAL MOD(t.n * u.n, 400) DAY
FROM (SELECT seq AS n FROM seq_1_to_6) t
JOIN (SELECT seq AS n FROM seq_1_to_120) u ON MOD(t.n + u.n, 4) = 0;

CREATE TABLE products (
  id         INT PRIMARY KEY,
  sku        VARCHAR(32) NOT NULL UNIQUE,
  name       VARCHAR(128) NOT NULL,
  category   VARCHAR(32),
  price      DECIMAL(10,2) NOT NULL,
  attributes JSON
) ENGINE=InnoDB;
INSERT INTO products (id, sku, name, category, price, attributes)
SELECT p.n, CONCAT('SKU-', LPAD(p.n, 4, '0')), CONCAT('Product ', p.n),
  ELT(1 + p.n % 5, 'books', 'garden', 'tools', 'toys', 'food'),
  ROUND(MOD(p.n * 7.25, 200) + 1, 2),
  JSON_OBJECT('weight_g', 100 + p.n * 10, 'color', IF(p.n % 2 = 0, 'red', NULL))
FROM (SELECT seq AS n FROM seq_1_to_30) p;

CREATE TABLE orders (
  id        BIGINT PRIMARY KEY,
  user_id   BIGINT NOT NULL,
  status    VARCHAR(16) NOT NULL,
  total     DECIMAL(12,2) NOT NULL DEFAULT 0,
  placed_at DATETIME NOT NULL,
  shipping  JSON,
  note      VARCHAR(255),
  INDEX orders_user_id_idx (user_id),
  INDEX orders_status_placed_idx (status, placed_at),
  FOREIGN KEY (user_id) REFERENCES users (id)
) ENGINE=InnoDB;
INSERT INTO orders (id, user_id, status, total, placed_at, shipping, note)
SELECT o.n, MOD(o.n * 7, 120) + 1,
  ELT(1 + o.n % 4, 'pending', 'paid', 'shipped', 'cancelled'),
  0,
  NOW() - INTERVAL MOD(o.n * 3, 300) DAY,
  IF(o.n % 3 = 0, NULL,
     JSON_OBJECT('city', CONCAT('City', o.n % 9), 'zip', LPAD(10000 + o.n, 5, '0'))),
  IF(o.n % 4 = 0, NULL, CONCAT('order ', o.n))
FROM (SELECT seq AS n FROM seq_1_to_150) o;

CREATE TABLE order_items (
  id         BIGINT AUTO_INCREMENT PRIMARY KEY,
  order_id   BIGINT NOT NULL,
  product_id INT NOT NULL,
  quantity   INT NOT NULL,
  unit_price DECIMAL(10,2) NOT NULL,
  FOREIGN KEY (order_id) REFERENCES orders (id),
  FOREIGN KEY (product_id) REFERENCES products (id)
) ENGINE=InnoDB;
INSERT INTO order_items (order_id, product_id, quantity, unit_price)
SELECT MOD(i.n - 1, 150) + 1, p.id, 1 + MOD(i.n, 4), p.price
FROM (SELECT seq AS n FROM seq_1_to_180) i
JOIN products p ON p.id = MOD(i.n * 7, 30) + 1;

UPDATE orders o
JOIN (SELECT order_id, SUM(quantity * unit_price) AS amount FROM order_items GROUP BY order_id) s
  ON s.order_id = o.id
SET o.total = s.amount;

CREATE VIEW user_order_summary AS
SELECT u.id AS user_id, u.email,
       COUNT(o.id) AS order_count,
       COALESCE(SUM(o.total), 0) AS total_spent
FROM users u LEFT JOIN orders o ON o.user_id = u.id
GROUP BY u.id, u.email;
SQL
  kdb_log "mariadb: seeded kaleidb (same schema as postgres, plus view user_order_summary)"
}

seed_valkey() {
  local cli i
  cli="$(kdb_valkey_cli_bin)"
  [ -n "$cli" ] || { kdb_warn "valkey: valkey-cli not installed, skipping seed"; return 1; }
  {
    echo "FLUSHDB"
    echo 'SET app:greeting "hello from kaleidb"'
    echo 'SET cache:user:1:json "{\"id\":1,\"name\":\"Ada\",\"roles\":[\"admin\"]}" EX 3600'
    echo 'SET counter:page_views 4096'
    for i in $(seq 1 20); do
      echo "HSET user:$i:profile name user$i email user$i@example.test age $((20 + i)) active 1"
    done
    echo "RPUSH queue:emails msg-1 msg-2 msg-3"
    echo "SADD tags:post:1 rust db ui"
    echo "ZADD leaderboard 100 alice 90 bob 75 carol"
    echo 'XADD events:orders * action created order_id 1001'
    echo 'XADD events:orders * action paid order_id 1001'
  } | "$cli" -h 127.0.0.1 -p "$KDB_VALKEY_PORT" >/dev/null
  kdb_log "valkey: seeded db 0 (strings, JSON with TTL, hashes, list, set, zset, stream)"
}

seed_mongo() {
  kdb_have mongosh || { kdb_warn "mongo: mongosh not installed, skipping seed"; return 1; }
  local js="$SEED_DIR/mongo-seed.js"
  cat >"$js" <<'JS'
const app = db.getSiblingDB("app");
app.dropDatabase();

const users = [];
for (let i = 1; i <= 60; i++) {
  users.push({
    _id: new ObjectId(),
    email: `user${i}@example.test`,
    name: `User ${i}`,
    age: 20 + ((i * 7) % 50),
    active: i % 3 !== 0,
    tags: [`t${i % 4}`, `r${i % 5}`],
    profile: {
      plan: i % 3 === 0 ? "pro" : "free",
      prefs: { theme: i % 2 ? "dark" : "light", notify: { email: true, sms: i % 4 === 0 } },
    },
    addresses: [
      { kind: "home", city: `City${i % 6}`, zip: `${10000 + i}` },
      ...(i % 2 === 0 ? [{ kind: "work", city: `Office${i % 3}` }] : []),
    ],
    balance: NumberDecimal(`${((i * 13.37) % 1000).toFixed(2)}`),
    bigCounter: NumberLong("9007199254740993"),
    createdAt: new Date(Date.UTC(2024, 0, 1) + i * 86400000),
    lastSeen: i % 5 === 0 ? null : new Date(Date.UTC(2026, 0, 1) + i * 3600000),
  });
}
app.users.insertMany(users);
app.users.createIndex({ email: 1 }, { unique: true });

const types = ["login", "view", "purchase"];
const events = [];
for (let i = 0; i < 120; i++) {
  events.push({
    userId: users[i % users.length]._id,
    type: types[i % 3],
    ts: new Date(Date.UTC(2026, 0, 1) + i * 600000),
    payload: i % 3 === 2
      ? { amount: NumberDecimal((i * 1.5).toFixed(2)), sku: `SKU-${i % 30}` }
      : { path: `/page/${i % 12}` },
  });
}
app.events.insertMany(events);
app.events.createIndex({ userId: 1, ts: -1 });

print(`app.users=${app.users.countDocuments()} app.events=${app.events.countDocuments()}`);
JS
  mongosh --quiet "mongodb://127.0.0.1:$KDB_MONGO_PORT/app" "$js"
  kdb_log "mongo: seeded db app (users, events)"
}

seed_qdrant() {
  local base="$KALEIDB_TEST_QDRANT" points="$SEED_DIR/qdrant-points.json"
  kdb_have curl || { kdb_warn "qdrant: curl not installed, skipping seed"; return 1; }
  # 40 points in 4 clusters: cluster c is high on dimensions d where d % 4 == c.
  awk 'BEGIN {
    srand(42);
    printf "{\"points\":[";
    for (i = 0; i < 40; i++) {
      c = i % 4;
      if (i > 0) printf ",";
      printf "{\"id\":%d,\"vector\":[", i + 1;
      for (d = 0; d < 8; d++) {
        v = ((d % 4 == c) ? 0.9 : 0.0) + (rand() - 0.5) * 0.2;
        printf "%s%.4f", (d > 0 ? "," : ""), v;
      }
      printf "],\"payload\":{\"cluster\":%d,\"title\":\"doc-%d\"}}", c, i + 1;
    }
    printf "]}\n";
  }' >"$points"
  curl -sS -X DELETE "$base/collections/docs" >/dev/null
  curl -sS -f -X PUT "$base/collections/docs" -H 'Content-Type: application/json' \
    -d '{"vectors":{"size":8,"distance":"Cosine"}}' >/dev/null
  curl -sS -f -X PUT "$base/collections/docs/points?wait=true" -H 'Content-Type: application/json' \
    --data-binary @"$points" >/dev/null
  kdb_log "qdrant: seeded collection docs (40 points, size 8, Cosine)"
}

seed_chroma() {
  local base="$KALEIDB_TEST_CHROMA" api coll cid resp notes
  kdb_have curl || { kdb_warn "chroma: curl not installed, skipping seed"; return 1; }
  if kdb_http_ok "$base/api/v2/heartbeat"; then
    api=v2
    coll="$base/api/v2/tenants/default_tenant/databases/default_database/collections"
  else
    api=v1
    coll="$base/api/v1/collections"
  fi
  notes="$SEED_DIR/chroma-notes.json"
  cat >"$notes" <<'JSON'
{
  "ids": ["note-1", "note-2", "note-3", "note-4", "note-5", "note-6"],
  "documents": [
    "Rust async runtimes and tokio tasks",
    "Postgres vacuum and autovacuum tuning",
    "Recipe for sourdough bread",
    "Qdrant HNSW index parameters",
    "Mongo aggregation pipeline stages",
    "Hiking trails in the alps"
  ],
  "embeddings": [
    [0.9, 0.1, 0.0, 0.0, 0.2, 0.0, 0.1, 0.0],
    [0.1, 0.9, 0.1, 0.0, 0.0, 0.2, 0.0, 0.1],
    [0.0, 0.1, 0.9, 0.2, 0.0, 0.1, 0.0, 0.0],
    [0.2, 0.0, 0.1, 0.9, 0.1, 0.0, 0.2, 0.0],
    [0.1, 0.8, 0.0, 0.1, 0.0, 0.3, 0.1, 0.0],
    [0.0, 0.0, 0.2, 0.1, 0.9, 0.1, 0.0, 0.3]
  ],
  "metadatas": [
    {"topic": "rust"}, {"topic": "db"}, {"topic": "food"},
    {"topic": "vector"}, {"topic": "db"}, {"topic": "travel"}
  ]
}
JSON
  curl -s -o /dev/null -X DELETE "$coll/notes" || true
  resp="$(curl -sS -f -X POST "$coll" -H 'Content-Type: application/json' -d '{"name":"notes"}')"
  cid="notes"
  if [ "$api" = v2 ]; then
    cid="$(printf '%s' "$resp" | sed -n 's/.*"id" *: *"\([^"]*\)".*/\1/p' | head -n1)"
    [ -n "$cid" ] || { kdb_warn "chroma: could not read collection id from: $resp"; return 1; }
  fi
  curl -sS -f -X POST "$coll/$cid/add" -H 'Content-Type: application/json' \
    --data-binary @"$notes" >/dev/null
  kdb_log "chroma: seeded collection notes (6 documents, 8-dim embeddings, REST $api)"
}

kdb_ensure_dirs
mkdir -p "$SEED_DIR"

if [ "$#" -eq 0 ]; then
  # shellcheck disable=SC2086
  set -- $KDB_ENGINES
fi

failed=0
for arg in "$@"; do
  eng="$(kdb_canonical "$arg")" || kdb_die "unknown engine: $arg (valid: $KDB_ENGINES)"
  port="$(kdb_port_of "$eng")"
  if ! kdb_port_open "$port"; then
    kdb_log "skipped: $eng not running on port $port (start it with up.sh)"
    continue
  fi
  if "seed_$eng"; then
    :
  else
    kdb_warn "$eng seed failed"
    failed=1
  fi
done

exit "$failed"
