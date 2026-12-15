---
name: postgres-dev
description: Diagnose the local Postgres the Rust tests run against — a suite that fails a different random test every run, "rejected trust authentication" under #[sqlx::test] parallelism, the same tests failing with "must be owner of database _sqlx_test_…", CREATE EXTENSION vector needing superuser, or a CREATEROLE grant being refused. Use when the test suite is flaky rather than wrong, or when a Postgres permission error looks like an application bug.
---

# Diagnosing the dev Postgres

Three failures here look like bugs in your code but are caused by the local
Postgres setup. Each took real time to diagnose. The fixes below remove the
underlying *condition* instead of working around the symptom, so they are
written as step-by-step recipes.

The ordinary daily facts (where the target dir is, which commands to run) stay
in CLAUDE.md. This file covers what you need about twice a quarter, when
something behaves in a way that should be impossible.

## Random test failures under parallel `#[sqlx::test]`

**If the suite fails a different random test on every run, it is not your
change.** `#[sqlx::test]` provisions a scratch database per test, and under
parallelism Postgres.app's app-permission gate rejects passwordless (`trust`)
connections from processes it does not recognise — `rejected "trust"
authentication`. A failing suite then carries no signal, so a real regression can
slip through unnoticed.

This machine fixes it by requiring a password for the app role over TCP, which
removes the condition the gate checks for. In
`~/Library/Application Support/Postgres/var-18/pg_hba.conf`, *above* the
general `trust` lines (first match wins):

```
host    all   virtues   127.0.0.1/32   scram-sha-256
host    all   virtues   ::1/128        scram-sha-256
```

then `ALTER ROLE virtues WITH PASSWORD 'virtues';` to match `.env`, and
`SELECT pg_reload_conf();`. The rule is scoped to `virtues` because your macOS user and
`postgres` are login roles with no password, so a blanket rule locks them out
of TCP.

## The same tests failing with "must be owner of database _sqlx_test_…"

**If the same `#[sqlx::test]` tests fail in setup with this error on every
run, someone ran them as another Postgres role.** sqlx names a test's scratch
database after a hash of the test's path, so the name is the same on every
run. It drops that database before the test starts, drops it again when the
test passes, and leaves it when the test fails. A `DATABASE_URL` that names
no role, such as `postgres:///virtues?host=/tmp`, connects as your macOS
user, which is a superuser here. A test that fails in such a run leaves a
database that user owns. Every later run as `virtues` then fails at
`drop database if exists`, before any of the test's code runs, because
`virtues` does not own the database.

Run the tests with the role in the URL, as `.env` has it:
`postgres://virtues:virtues@localhost:5432/virtues`.

This lists the leftovers and reads nothing else:

```sql
SELECT d.datname, r.rolname
FROM pg_database d JOIN pg_roles r ON r.oid = d.datdba
WHERE d.datname LIKE '\_sqlx\_test\_%' AND r.rolname <> 'virtues';
```

The table `_sqlx_test.databases` in the `virtues` database says which test
made each one and when. Only the role that owns a leftover, or a superuser,
can drop it. Ask the human before dropping any database on this machine, and
drop only names that start with `_sqlx_test_`.

## Permission errors that are not application bugs

**The `virtues` role is NOT a superuser** (since 2026-08-18). It has exactly
`LOGIN CREATEDB CREATEROLE`: CREATEDB for `#[sqlx::test]`'s scratch databases,
CREATEROLE so `server/skill_views.rs` can provision `virtues_view_reader`. It was
`SUPERUSER` with the password `virtues`, which — with the pg_hba rule above
opening loopback TCP — let any local process that guessed the password once
take over the cluster. `make db` downgrades an existing role idempotently.

Two consequences worth knowing before you debug a permissions error:

- `pgvector` is not a trusted extension, so `CREATE EXTENSION vector` needs
  superuser. `make db` installs it into `template1` instead, and every database
  created afterwards inherits it — which is what makes migration 0001's
  `CREATE EXTENSION IF NOT EXISTS` a no-op rather than a failure.
- In PG16+ a CREATEROLE role may only grant membership in roles it has ADMIN
  on. `make db` grants `virtues_view_reader`/`virtues_skill_writer` to
  `virtues` WITH ADMIN OPTION for this reason. Without it, skill_views.rs cannot grant
  them to itself and the symptom looks like a skill permissions bug.
