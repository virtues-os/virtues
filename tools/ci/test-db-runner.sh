#!/bin/sh
# cargo runs every test binary through this script in CI (the `rust` job sets
# CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER to it).
#
# The Postgres at DATABASE_URL has the server's migrations applied to
# template1, so each #[sqlx::test] database starts as a copy of the current
# schema. virtues-api and virtues-atlas have migrations of their own, and sqlx
# refuses a database whose migration table records versions it does not have.
# Their binaries get a second Postgres whose template1 is empty.
case "$(basename "$1")" in
    virtues_api-* | virtues_atlas-*)
        DATABASE_URL="$EMPTY_TEMPLATE_DATABASE_URL"
        export DATABASE_URL
        ;;
esac
exec "$@"
