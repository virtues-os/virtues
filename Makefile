# Virtues — Mac dev quickstart + cloud-service deploys.
#
# Mac dev uses native brew Postgres (no Docker daemon).
# Linux home box is installed natively via tools/bootstrap.sh (no Docker).
# Cloud services (virtues-atlas / virtues-api) are built and deployed on the cloud server (make deploy-*).

.DEFAULT_GOAL := help
.PHONY: help init hooks commit migration dev dev-info dev-core dev-api _dev-api-run dev-web dev-embed _embed-ensure _embed-run \
        dev-link dev-reset dev-wipe-mac dev-clean dev-pull dev-real db db-stop deploy-atlas deploy-virtues-api deploy-rollback mac-app mac-dev web-test \
        iroh-ffi-mac ios-release release-staging


# Mac dev is FULLY LOCAL by default and never touches prod: `make dev` runs a
# local virtues-api (seeded wallet → AI works with no checkout) and points atlas
# at localhost (nothing there — so a stray "Connect" can't mint rows in prod).
#
# There is no staging stack. `STAGING=1` used to point these at
# {api,atlas}-staging.virtues.com, but no such host was ever deployed: both names
# resolved only by way of a `*.virtues.com` wildcard aimed at an Elastic IP
# attached to no instance, so the "real billing flow" was dialing a blackhole
# that swallowed connections instead of refusing them. A Stripe test-mode webhook
# pointed there for long enough to start mailing about failed deliveries.
# Wildcard and IP were both removed 2026-07-31. Override VIRTUES_API_URL /
# VIRTUES_ATLAS_URL individually for prod or a custom host.
VIRTUES_API_URL   ?= http://localhost:9002
VIRTUES_ATLAS_URL ?= http://localhost:9100
DEV_WEB_PORT ?= 5173

# Local virtues-api (`make dev-api`): its own logical db + a known dev api_key.
# The key is funded by the gated seed in virtues-api (ENVIRONMENT=dev), and
# virtues-core presents it via VIRTUES_API_KEY — but only when pointing at a
# LOCAL api. Against prod we must use the real vault key, so DEV_API_KEY
# stays empty there (the client override no-ops on an empty value).
VIRTUES_API_DATABASE_URL ?= postgres://virtues:virtues@localhost:5432/virtues_api
VIRTUES_API_KEY ?= dev-local-key
DEV_API_KEY := $(if $(filter http://localhost%,$(VIRTUES_API_URL)),$(VIRTUES_API_KEY),)

# Which Postgres `dev-core` reads. Defaults to the local seeded dev db; `dev-real`
# overrides it to a snapshot of your actual box (see `dev-pull` / `dev-real`).
DEV_DB_URL ?= postgres://virtues:virtues@localhost:5432/virtues
# Real-data dev: `dev-pull` snapshots the live box's Postgres into a THROWAWAY local
# db so you can browse your own life-log in the dev UI. Media (photos/audio/video)
# stays on the box — only the structured spine is copied. The box's encryption key
# is NEVER pulled: bulk life-data is plaintext, so browsing needs no secret (only
# credentialed actions, which you wouldn't run in a read-only browse, would want it).
DEV_BOX_SSH    ?= dragon
DEV_BOXCOPY_DB ?= virtues_boxcopy

# Quiet dev logs: warnings/errors only. Override for a noisy session, e.g.
#   make dev RUST_LOG=info        (or RUST_LOG=virtues=debug for targeted debug)
RUST_LOG ?= warn

# Auto-rebuild + restart virtues-core on .rs changes: `make dev WATCH=1` (or
# `make dev-core WATCH=1`). Needs cargo-watch (`cargo install cargo-watch`); if
# it's missing we print a hint and fall back to a plain one-shot run.
WATCH ?= 0
CARGO_WATCH := $(shell command -v cargo-watch 2>/dev/null)
# Core runs as the binary the one `cargo build -p virtues -p virtues-skills
# -p virtues-door` produced, not through `cargo run -p virtues`. virtues-skills
# depends on the virtues lib, so building them together unifies features across
# all three; `cargo run -p virtues` alone resolves a different set and compiled
# sqlx-macros, sqlx, pgvector, virtues-helpers and virtues a second time (~20s
# on every start, and on every WATCH restart). Deferred (`=`), so only the dev
# targets pay for the `cargo metadata` call.
DEV_CORE_BIN = $(shell cargo metadata --no-deps --format-version 1 | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')/debug/virtues
DEV_CORE_RUN = "$(DEV_CORE_BIN)"
ifeq ($(WATCH),1)
ifneq ($(CARGO_WATCH),)
# Rebuild the skill programs on every restart too, or an .rs edit under
# skills/ restarts core against stale (or missing) siblings.
DEV_CORE_RUN = cargo watch -x 'build -p virtues -p virtues-skills -p virtues-door' -s '"$(DEV_CORE_BIN)"'
endif
endif

# Build against the committed `.sqlx` query cache (like CI) instead of probing the
# live DB at compile time. This decouples the build from DB state — a fresh/empty
# `virtues` (e.g. right after `make db-reset`) still compiles, then migrations run
# at runtime. If you EDIT a sqlx query!, regenerate the cache with
#   cargo sqlx prepare --workspace
# (or build that one session with `make dev-core SQLX_OFFLINE=` against a migrated DB).
SQLX_OFFLINE ?= true

# Dev convenience: pre-satisfy the /setup wizard and every Setup step so
# `make dev` lands straight in the app shell with no Setup tile on the rail
# (the loopback-console auth already logs the dev browser in). Clear it to
# walk the real wizard: `make dev VIRTUES_DEV_SKIP_SETUP=`.
VIRTUES_DEV_SKIP_SETUP ?= 1

# Local inference sidecars (`make dev-embed`). Models cache once under .data/
# (gitignored) and are reused — same GGUFs + llama-server flags the appliance
# installer pins (see tools/virtues-installer/src/install.rs). `dev-core` points
# at this dir so `virtues doctor` reports them baked.
# `make dev` runs the embedding sidecar by default (~1 GB RAM, ~0% CPU idle).
# Skip it for a UI-only or low-RAM session: `make dev WITH_EMBED=0`.
WITH_EMBED ?= 1
VIRTUES_MODELS_DIR ?= $(CURDIR)/.data/models
# Must match the GGUF boxes run (virtues-core/src/inference_report.rs
# EMBED_GGUF): EmbeddingGemma 2, 768-dim, mean-pooled, task-prompted. Another
# model here builds the dev index in another geometry, which core then holds
# every later run to.
EMBED_GGUF  := embeddinggemma-2-Q8_0.gguf
EMBED_GGUF_URL  := https://huggingface.co/ggml-org/embeddinggemma-2-GGUF/resolve/bfcd298762cc34d0357ece5ebdd31791a3a374d8/$(EMBED_GGUF)

# Brew Postgres binaries (formula installs to opt/postgresql@$(PG_MAJOR)/bin).
# Postgres major version. PINNED, and pinned to match what the installer puts
# on a box (`install.rs`: postgresql-18 + postgresql-18-pgvector). Dev ran 17
# against a fleet on 18 for a while, which is invisible until it isn't:
# pg_dump/pg_restore refuse to read a newer server's output, so `virtues backup`
# taken on a box could not be restored on a laptop for diagnosis — exactly when
# you want it. Bump both together or neither.
PG_MAJOR ?= 18
PG_BIN ?= $(shell brew --prefix postgresql@$(PG_MAJOR) 2>/dev/null)/bin

help: ## Show this help
	@grep -hE '^[a-zA-Z_-]+:.*?## ' $(MAKEFILE_LIST) \
	  | awk 'BEGIN{FS=":.*?## "}{printf "  \033[36m%-14s\033[0m %s\n", $$1, $$2}'

# ── Git, for a shared checkout ───────────────────────────────────────────────
# Several agents work in this one tree at once, so the index is a shared mutable
# resource: two agents doing add→commit interleaved means whoever commits first
# takes both sets of changes. `git commit -- <paths>` sidesteps that entirely by
# ignoring the index and committing only the named paths. The flock serializes
# the add, so a concurrent `git add` can't land in between.
#
#   make commit MSG="fix(skills): the thing" FILES="a/one.rs b/two.rs"
#
# Only paths that still exist are staged: `git rm` clears a path from the index
# AND the worktree, so no pathspec can match it and `git add` would abort the
# whole command. `git commit -- <paths>` records those deletions by itself.
# `git add -A -- <paths>` is scoped BY the pathspec and stages only what is
# under those paths — not the same thing as a bare `git add -A`, which is what
# sweeps up other agents' work.
#
# See the Branching section of CLAUDE.md. Never bare `git add -A` in this repo.

# The pre-commit hook runs CI's ratchets against the tree being committed, so a
# +1 is refused here instead of failing on `wave`. See tools/githooks/pre-commit.
hooks: ## Install the repo's git hooks (pre-commit ratchets)
	@git config core.hooksPath tools/githooks && echo "hooks installed: core.hooksPath = tools/githooks"

commit: ## Safely commit only your files: MSG="..." FILES="path ..."
	@[ -n "$(MSG)" ]   || { echo "error: MSG is required  —  make commit MSG=\"fix(x): y\" FILES=\"a b\""; exit 1; }
	@[ -n "$(FILES)" ] || { echo "error: FILES is required (explicit paths only; never -A)"; exit 1; }
	@branch=$$(git rev-parse --abbrev-ref HEAD); \
	case "$$branch" in staging|main) \
	  echo "refusing to commit to $$branch — work on 'wave' (see CLAUDE.md)"; exit 1;; esac; \
	for f in $(FILES); do \
	  [ -e "$$f" ] && continue; \
	  git cat-file -e "HEAD:$$f" 2>/dev/null && continue; \
	  echo "error: no such path, and not tracked in HEAD: $$f"; exit 1; \
	done; \
	tools/with-lock.sh sh -c 'set -e; ex=""; \
	  for f in $(FILES); do if [ -e "$$f" ]; then ex="$$ex $$f"; fi; done; \
	  if [ -n "$$ex" ]; then git add -A -- $$ex; fi; \
	  git commit -m "$(MSG)" -- $(FILES)' \
	  || { echo "commit failed — nothing was committed"; exit 1; }; \
	echo "→ committed to $$branch:"; git show --stat --format='  %h %s' HEAD | head -20

# The claimed file is `.sql.pending`, NOT `.sql`, and that suffix is the whole
# point. `sqlx::migrate!` globs `*.sql`, so a bare placeholder is a VALID
# MIGRATION THAT DOES NOTHING — and any box that boots between claiming the
# number and writing the SQL records it as applied. The real SQL then never
# runs, and worse, its checksum no longer matches what the DB stored, so the
# next boot refuses to start. That happened on the dev box on 2026-08-04 and
# took the shared `make dev` with it.
#
# The number is still reserved the moment this commits (the counter below reads
# any filename starting with digits), but sqlx cannot see the file until you
# rename it, which is also the signal that the SQL is actually written.
migration: ## Claim the next migration number NOW, before writing SQL: NAME=add_foo
	@[ -n "$(NAME)" ] || { echo "error: NAME is required  —  make migration NAME=add_foo"; exit 1; }
	@tools/with-lock.sh sh -c '\
	  last=$$(ls virtues-core/migrations | sed -n "s/^\([0-9][0-9]*\).*/\1/p" | sort -n | tail -1); \
	  next=$$(printf "%04d" $$(expr $$(echo $$last | sed "s/^0*//") + 1)); \
	  f="virtues-core/migrations/$${next}_$(NAME).sql.pending"; \
	  if [ -e "$$f" ] || [ -e "virtues-core/migrations/$${next}_$(NAME).sql" ]; then echo "error: $${next}_$(NAME) exists"; exit 1; fi; \
	  printf -- "-- $${next}_$(NAME)\n-- Number claimed; SQL to follow.\n--\n-- Rename to .sql once written — sqlx ignores this file until you do,\n-- which is what stops a boot from applying it as an empty migration.\n" > "$$f"; \
	  git add -- "$$f" && \
	  git commit -q -m "chore(db): claim migration $${next} ($(NAME))" -- "$$f" && \
	  echo "→ claimed $$f"; \
	  echo "   1. write the SQL into that file"; \
	  echo "   2. mv $$f virtues-core/migrations/$${next}_$(NAME).sql"; \
	  echo "   3. make commit MSG=\"...\" FILES=virtues-core/migrations/$${next}_$(NAME).sql"'

# ── First-time setup ─────────────────────────────────────────────────────────

init: ## Create .env with a freshly-generated encryption key (idempotent)
	@command -v openssl >/dev/null || { echo "error: openssl not found"; exit 1; }
	@if [ -f .env ]; then \
	  echo ".env already exists — leaving it untouched."; \
	else \
	  cp .env.example .env; \
	  key=$$(openssl rand -base64 32); \
	  tmp=$$(mktemp); \
	  sed "s|^VIRTUES_ENCRYPTION_KEY=.*|VIRTUES_ENCRYPTION_KEY=$$key|" .env > $$tmp && mv $$tmp .env; \
	  echo "wrote .env with a fresh VIRTUES_ENCRYPTION_KEY"; \
	fi

# ── Mac dev loop ─────────────────────────────────────────────────────────────
# `make dev` starts brew Postgres and runs virtues-core + web together
# (Ctrl-C stops both). Use `make dev-info` if you'd rather run them in separate
# tabs for split logs. `make dev-link` prints a login URL when you need one.

# Whatever already answers on :5432 counts as running (Postgres.app, a manual
# pg_ctl). Asking `brew services` instead missed those, then started a brew
# server that died on the taken port, every run. The idempotent statements
# below raise NOTICEs ("already exists, skipping") on every run after the
# first; PGOPTIONS keeps psql to warnings and errors.
db: export PGOPTIONS := -c client_min_messages=warning
db: ## Ensure brew postgres@$(PG_MAJOR) is installed + running, db exists with pgvector
	@command -v brew >/dev/null || { echo "error: brew not installed — https://brew.sh"; exit 1; }
	@brew list postgresql@$(PG_MAJOR) >/dev/null 2>&1 || { echo "→ installing postgresql@$(PG_MAJOR)"; brew install postgresql@$(PG_MAJOR); }
	@brew list pgvector     >/dev/null 2>&1 || { echo "→ installing pgvector";     brew install pgvector;     }
	@$(PG_BIN)/pg_isready -q -h localhost -p 5432 || { echo "→ starting postgresql@$(PG_MAJOR)"; brew services start postgresql@$(PG_MAJOR) >/dev/null; sleep 2; }
	@$(PG_BIN)/psql -d postgres -tAc "SELECT 1 FROM pg_database WHERE datname='virtues'" | grep -q 1 || { echo "→ creating db 'virtues'"; $(PG_BIN)/createdb virtues; }
	@$(PG_BIN)/psql -d virtues -c "CREATE EXTENSION IF NOT EXISTS vector" >/dev/null
	@$(PG_BIN)/psql -d postgres -tAc "SELECT 1 FROM pg_database WHERE datname='virtues_api'" | grep -q 1 || { echo "→ creating db 'virtues_api' (local virtues-api entitlements)"; $(PG_BIN)/createdb virtues_api; }
# `createdb` makes the INVOKING user the owner, and since the 2026-08-18
# de-superuser the `virtues` role can no longer CREATE in a schema it does not
# own (PG15+ removed public's blanket CREATE) — virtues-api's migrations then
# die with "permission denied for schema public". Idempotent, like the role
# downgrade above.
	@$(PG_BIN)/psql -d postgres -c "ALTER DATABASE virtues_api OWNER TO virtues" >/dev/null
	@$(PG_BIN)/psql -d virtues_api -c "ALTER SCHEMA public OWNER TO virtues" >/dev/null
# `vector` into template1, so every database created afterwards inherits it.
# This is what lets the dev role be a NON-superuser: pgvector is not a trusted
# extension (`pg_available_extensions.trusted = f`), so `CREATE EXTENSION vector`
# needs superuser — and `#[sqlx::test]` provisions a scratch database per test
# that runs migration 0001, which creates it. Inheriting from template1 makes
# that statement a no-op instead, and the tests stop needing the privilege.
	@$(PG_BIN)/psql -d template1 -c "CREATE EXTENSION IF NOT EXISTS vector" >/dev/null
# NOT a superuser. It was `CREATE ROLE virtues WITH LOGIN SUPERUSER PASSWORD
# 'virtues'` — a superuser whose password is its own name, on a machine where
# CLAUDE.md also tells you to open pg_hba to TCP on loopback. Any local process
# that guessed once owned the cluster. CREATEDB is what the test harness
# actually needs; ownership of its own database covers the rest.
	@$(PG_BIN)/psql -d postgres -tAc "SELECT 1 FROM pg_roles WHERE rolname='virtues'" | grep -q 1 || { echo "→ creating role 'virtues' (password 'virtues' for .env compat)"; $(PG_BIN)/psql -d postgres -c "CREATE ROLE virtues WITH LOGIN CREATEDB CREATEROLE PASSWORD 'virtues'" >/dev/null; }
# Idempotent downgrade for machines whose role predates the line above.
	@$(PG_BIN)/psql -d postgres -tAc "SELECT rolsuper FROM pg_roles WHERE rolname='virtues'" | grep -q t && { echo "→ dropping SUPERUSER from role 'virtues'"; $(PG_BIN)/psql -d postgres -c "ALTER ROLE virtues NOSUPERUSER CREATEDB CREATEROLE" >/dev/null; } || true
	@$(PG_BIN)/psql -d virtues -c "ALTER DATABASE virtues OWNER TO virtues" >/dev/null 2>&1 || true
# The two least-privileged roles `server/skill_views.rs` drops to, plus ADMIN OPTION
# so the non-superuser `virtues` can grant them to itself at runtime — which is
# what skill_views.rs does on every boot. Superuser used to make that implicit; in
# PG16+ a CREATEROLE role may only grant membership in roles it has ADMIN on,
# and these are created by the cluster owner, so the option has to be handed
# over explicitly. Without it the grant fails, no skill table is readable, and
# the failure looks like a permissions bug in the skill rather than in setup.
	@$(PG_BIN)/psql -d postgres -tAc "SELECT 1 FROM pg_roles WHERE rolname='virtues_view_reader'" | grep -q 1 || $(PG_BIN)/psql -d postgres -c "CREATE ROLE virtues_view_reader NOLOGIN" >/dev/null
	@$(PG_BIN)/psql -d postgres -tAc "SELECT 1 FROM pg_roles WHERE rolname='virtues_skill_writer'" | grep -q 1 || $(PG_BIN)/psql -d postgres -c "CREATE ROLE virtues_skill_writer NOLOGIN" >/dev/null
	@$(PG_BIN)/psql -d postgres -c "GRANT virtues_view_reader, virtues_skill_writer TO virtues WITH ADMIN OPTION" >/dev/null
	@echo "✓ postgres ready on :5432, dbs 'virtues' (pgvector) + 'virtues_api', role 'virtues'"

db-stop: ## Stop the brew postgres service (preserves data)
	@brew services stop postgresql@$(PG_MAJOR)

# Run a local virtues-api as part of `make dev` whenever core points at a
# localhost api (the default). Empty when VIRTUES_API_URL is overridden to prod.
DEV_LOCAL_API := $(filter http://localhost%,$(VIRTUES_API_URL))

dev: db ## Run the full LOCAL dev stack: postgres + api (:9002) + core (:8000) + web + embed (Ctrl-C stops all)
	@if [ "$(WITH_EMBED)" = "1" ]; then $(MAKE) _embed-ensure; fi
	@echo "→ starting$(if $(DEV_LOCAL_API), virtues-api (:9002) +,) virtues-core (:8000) + web (:$(DEV_WEB_PORT))$(if $(filter 1,$(WITH_EMBED)), + embed :18181,). Ctrl-C stops all."
	@echo "  api: $(VIRTUES_API_URL)  atlas: $(VIRTUES_ATLAS_URL)$(if $(DEV_LOCAL_API),  (fully local — AI works, no checkout), (PROD — real billing, real rows))"
	@echo "  $(if $(VIRTUES_DEV_SKIP_SETUP),lands straight in the app (setup skipped).,walks the real Setup steps (VIRTUES_DEV_SKIP_SETUP is empty).)$(if $(filter 1,$(WITH_EMBED)),, search off — 'make dev WITH_EMBED=1' or 'make dev-embed' to enable.)"
	@trap 'kill 0' EXIT INT TERM; \
	$(if $(DEV_LOCAL_API),$(MAKE) _dev-api-run & ,) \
	$(MAKE) dev-core & \
	$(MAKE) dev-web & \
	if [ "$(WITH_EMBED)" = "1" ]; then $(MAKE) _embed-run & fi; \
	wait

dev-info: db ## Print the manual multi-tab dev instructions (when you want split logs)
	@echo ""
	@echo "Fully-local stack (the default — AI works, no checkout):"
	@echo "  tab 0:  make dev-api            # local virtues-api on :9002 (seeded wallet)"
	@echo "  tab 1:  make dev-core           # points at localhost api by default"
	@echo "  tab 2:  make dev-web"
	@echo ""
	@echo "Then 'make dev-link' to get a login URL."

dev-core: ## Run virtues-core on the host (HTTP :8000, auto-migrates + prod-seeds). WATCH=1 to auto-restart on .rs changes
	@if [ "$(WATCH)" = "1" ] && [ -z "$(CARGO_WATCH)" ]; then \
	  echo "→ WATCH=1 but cargo-watch not found — running once. Install: cargo install cargo-watch"; \
	fi
# Skill programs (package `virtues-skills`) are spawned as siblings of the
# running virtues binary in the shared target dir (resolve_program in
# virtues-core/src/skill_runner/mod.rs). Nothing else in the dev loop builds
# them, so on a fresh checkout every skill run fails instantly with "failed
# to spawn action command: No such file or directory". Building both packages
# in ONE cargo invocation shares the dependency graph, so this is one parallel
# build rather than two serial ones, and the `cargo run` below starts with
# nothing left to compile. Warm-tree cost: a freshness check, ~1s.
	SQLX_OFFLINE="$(SQLX_OFFLINE)" cargo build -p virtues -p virtues-skills -p virtues-door
# The dev server's page dials the box's sockets through its proxy, which
# passes the page's Origin as sent (apps/web/vite.config.ts). The box lists
# that origin for the page socket alone; its terminal refuses it.
# The two skill folders are named outright because on a Mac that also runs
# an installed server, core would otherwise find that server's folders
# (/usr/local/share/virtues/skills, /usr/local/var/virtues/skills): the dev
# server would load the last release's skills instead of this checkout's,
# and could not write per-box skill state at all. Skill programs inherit both
# (skill_runner's env allowlist).
	@RUST_LOG="$(RUST_LOG),noq_udp=error" \
	VIRTUES_SKILLS_DIR="$(CURDIR)/skills" \
	VIRTUES_SKILL_STATE_DIR="$(CURDIR)/data/skills" \
	SQLX_OFFLINE="$(SQLX_OFFLINE)" \
	VIRTUES_DEV_SKIP_SETUP="$(VIRTUES_DEV_SKIP_SETUP)" \
	VIRTUES_PUBLIC_ORIGINS="http://localhost:$(DEV_WEB_PORT),http://127.0.0.1:$(DEV_WEB_PORT)" \
	ENVIRONMENT=dev \
	DATABASE_URL=$(DEV_DB_URL) \
	VIRTUES_API_URL=$(VIRTUES_API_URL) \
	VIRTUES_API_KEY=$(DEV_API_KEY) \
	VIRTUES_ATLAS_URL=$(VIRTUES_ATLAS_URL) \
	VIRTUES_HTTPS_PORT=0 \
	VIRTUES_WEB_PORT=$(DEV_WEB_PORT) \
	VIRTUES_MODELS_DIR="$(VIRTUES_MODELS_DIR)" \
	STATIC_DIR="$(CURDIR)/apps/web/build" \
	$(DEV_CORE_RUN)

dev-api: db _dev-api-run ## Run virtues-api locally on :9002 (standalone, dev-seeded wallet)

# `make dev` has already run `db`; going through `dev-api` ran it a second
# time, concurrently with core's build.
_dev-api-run:
	@echo "→ local virtues-api on :9002. Real upstream spend applies (fake wallet, \$$20/day + \$$5/call caps)."
	@RUST_LOG="$(RUST_LOG)" \
	SQLX_OFFLINE="$(SQLX_OFFLINE)" \
	ENVIRONMENT=dev \
	VIRTUES_API_DATABASE_URL=$(VIRTUES_API_DATABASE_URL) \
	VIRTUES_API_KEY=$(VIRTUES_API_KEY) \
	cargo run -p virtues-api

dev-web: ## Run the SvelteKit dev server on :$(DEV_WEB_PORT)
	cd apps/web && pnpm dev --port $(DEV_WEB_PORT)

# Ensure the llama-server binary + both GGUFs are present (idempotent; the
# download runs once, then the `test -s` guards skip it). `make dev` calls this
# up front so the ~480 MB fetch happens before the concurrent stack starts,
# rather than racing the cargo/vite output.
#
# llama-server is llama.cpp's own release build at the SAME tag CI compiles for
# boxes (LLAMA_CPP_TAG in tools/build-release.sh, read from there so the two
# can't drift), unpacked under .data/. Homebrew's build trails it:
# EmbeddingGemma 2 needs b11507 or later.
LLAMA_CPP_TAG := $(shell sed -n 's/^LLAMA_CPP_TAG=//p' tools/build-release.sh)
LLAMA_DIR     := $(CURDIR)/.data/llama/llama-$(LLAMA_CPP_TAG)
LLAMA_SERVER  := $(LLAMA_DIR)/llama-server
_embed-ensure:
	@test -x "$(LLAMA_SERVER)" || { \
	  echo "→ downloading llama.cpp $(LLAMA_CPP_TAG) (macOS arm64, ~12 MB, one-time)…"; \
	  mkdir -p "$(CURDIR)/.data/llama" \
	    && curl -fL --progress-bar "https://github.com/ggml-org/llama.cpp/releases/download/$(LLAMA_CPP_TAG)/llama-$(LLAMA_CPP_TAG)-bin-macos-arm64.tar.gz" -o "$(CURDIR)/.data/llama/llama.tgz" \
	    && tar -xzf "$(CURDIR)/.data/llama/llama.tgz" -C "$(CURDIR)/.data/llama" \
	    && rm "$(CURDIR)/.data/llama/llama.tgz"; }
	@mkdir -p "$(VIRTUES_MODELS_DIR)"
	@test -s "$(VIRTUES_MODELS_DIR)/$(EMBED_GGUF)" || { \
	  echo "→ downloading $(EMBED_GGUF) (~320 MB, one-time)…"; \
	  curl -fL --progress-bar "$(EMBED_GGUF_URL)" -o "$(VIRTUES_MODELS_DIR)/$(EMBED_GGUF).part" \
	    && mv "$(VIRTUES_MODELS_DIR)/$(EMBED_GGUF).part" "$(VIRTUES_MODELS_DIR)/$(EMBED_GGUF)"; }
	@$(MAKE) --no-print-directory _pdfium-ensure

# libpdfium for document extraction (dev-only convenience: direct from
# pdfium-binaries; the box gets it SHA-verified from OUR models release via
# the installer). Version must track PDFIUM_VERSION in
# tools/virtues-installer/src/config.rs.
PDFIUM_VERSION := 7961
PDFIUM_DIR := $(VIRTUES_MODELS_DIR)/pdfium
_pdfium-ensure:
	@test -s "$(PDFIUM_DIR)/libpdfium.dylib" || { \
	  echo "→ downloading pdfium $(PDFIUM_VERSION) (mac-arm64, one-time)…"; \
	  mkdir -p "$(PDFIUM_DIR)"; \
	  curl -fL --progress-bar "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F$(PDFIUM_VERSION)/pdfium-mac-arm64.tgz" -o "$(PDFIUM_DIR)/pdfium.tgz" \
	    && tar -xzf "$(PDFIUM_DIR)/pdfium.tgz" -C "$(PDFIUM_DIR)" lib/libpdfium.dylib \
	    && mv "$(PDFIUM_DIR)/lib/libpdfium.dylib" "$(PDFIUM_DIR)/libpdfium.dylib" \
	    && rm -rf "$(PDFIUM_DIR)/pdfium.tgz" "$(PDFIUM_DIR)/lib"; }

# Run the embedding sidecar (assumes the model is present; ~1 GB resident, ~0%
# CPU idle). `-lv 1` quiets llama.cpp's startup spam (device-info/slot/warmup) while
# keeping the "model loaded / listening" line, warnings, and errors.
# `--pooling mean` matches EmbeddingGemma (and the installer's unit); cls pooling
# would emit the wrong sentence vector. `-ngl 0` keeps the embedder on CPU like
# the box: EmbeddingGemma's activations overflow fp16 GPU paths.
_embed-run:
	@trap 'kill 0' INT TERM; \
	  "$(LLAMA_SERVER)" -lv 1 --embedding --pooling mean -ngl 0 -m "$(VIRTUES_MODELS_DIR)/$(EMBED_GGUF)" --host 127.0.0.1 --port 18181 -c 2048 -b 2048 -ub 2048 & \
	  wait

dev-embed: _embed-ensure ## Run the local embedding llama-server sidecar on :18181 (model cached in .data/)
	@echo "→ embed :18181 (Ctrl-C stops it)."
	@$(MAKE) _embed-run

dev-link: ## Print a login URL for the local dev stack (no prompts, no .env writes)
	ENVIRONMENT=dev \
	DATABASE_URL=postgres://virtues:virtues@localhost:5432/virtues \
	VIRTUES_API_URL=$(VIRTUES_API_URL) \
	VIRTUES_ATLAS_URL=$(VIRTUES_ATLAS_URL) \
	VIRTUES_WEB_PORT=$(DEV_WEB_PORT) \
	cargo run -p virtues -- link

dev-reset: ## Drop + recreate the dev dbs (DESTRUCTIVE, dev only)
	@echo "→ dropping dbs 'virtues' + 'virtues_api' (DESTRUCTIVE)"
	@$(PG_BIN)/dropdb --if-exists virtues
	@$(PG_BIN)/dropdb --if-exists virtues_api
	@$(PG_BIN)/createdb virtues
	@$(PG_BIN)/createdb virtues_api
	@$(PG_BIN)/psql -d virtues -c "CREATE EXTENSION IF NOT EXISTS vector" >/dev/null
	@echo "✓ fresh dbs. Run 'make dev-core' (+ 'make dev-api') to migrate + seed."

# ── Real-data dev (browse your actual box locally) ───────────────────────────
# `dev-pull` snapshots the live box's Postgres into a THROWAWAY local db
# ($(DEV_BOXCOPY_DB)); `dev-real` then runs the stack against it. The snapshot is
# slow (network-bound), so pull occasionally and run `dev-real` freely between pulls.
#
# OSS-SAFETY: the raw dump lands OUTSIDE the repo (in $$TMPDIR) and is deleted the
# instant the restore finishes — including on Ctrl-C — so no real data can ever be
# staged into git. The restored db lives in Postgres's own data dir, not the repo.
# `*.dump`/`*.pgdump` are also git-ignored as belt-and-suspenders.
#
# TODO(scale): today the whole box fits in one dump. When it outgrows that, add a
# `SINCE=` window (e.g. last 90 days) — a per-table time filter with referential
# integrity, so the pull stays ~constant regardless of total history. Media never
# rides along (it's on-disk on the box); fetch it lazily over the box loopback.
#
# EVERY SKILL IS DISABLED IN THE COPY, as the last step of the restore. The
# scheduler has no off switch, so whatever the box had armed starts firing here
# every 15 minutes against data it cannot act on:
#
#   · credentialed syncs (gmail, calendar, plaid) decrypt their OAuth tokens
#     with the BOX's key, which never leaves the box — so they can't work on a
#     laptop, not now and not after any amount of fixing;
#   · the embedding/extraction skills want the llama sidecar on :18181,
#     which `dev-real` doesn't start;
#   · and the ones that DO run would write into a snapshot nobody keeps.
#
# The result was a wall of ERROR lines every quarter hour, which trains you to
# ignore the log — the expensive kind of noise. Re-enable individually in the
# copy if you're actually working on a skill; it's a throwaway, and the next
# pull disarms them again.
dev-pull: db ## Snapshot the live box's Postgres into a throwaway local db (~min, network-bound). Run occasionally.
	@dump="$${TMPDIR:-/tmp}/virtues-box.$$$$.dump"; \
	trap 'rm -f "$$dump"' EXIT INT TERM; \
	echo "→ dumping box '$(DEV_BOX_SSH)' Postgres (structured spine only — media stays on the box)…"; \
	ssh $(DEV_BOX_SSH) 'sudo -u postgres pg_dump -Fc virtues' > "$$dump" || { echo "✖ box dump failed (is 'ssh $(DEV_BOX_SSH)' reachable?)"; exit 1; }; \
	echo "→ rebuilding local '$(DEV_BOXCOPY_DB)' from the snapshot…"; \
	$(PG_BIN)/dropdb --if-exists $(DEV_BOXCOPY_DB); \
	$(PG_BIN)/createdb -O virtues $(DEV_BOXCOPY_DB); \
	$(PG_BIN)/psql -d $(DEV_BOXCOPY_DB) -c "CREATE EXTENSION IF NOT EXISTS vector" >/dev/null; \
	$(PG_BIN)/pg_restore --no-owner --role=virtues -d $(DEV_BOXCOPY_DB) "$$dump" || true; \
	echo "→ disarming skills in the copy…"; \
	$(PG_BIN)/psql -d $(DEV_BOXCOPY_DB) -tAc "UPDATE app_skills SET enabled = false WHERE enabled" >/dev/null 2>&1 || true; \
	echo "✓ '$(DEV_BOXCOPY_DB)' refreshed ($$($(PG_BIN)/psql -d $(DEV_BOXCOPY_DB) -tAc "SELECT pg_size_pretty(pg_database_size('$(DEV_BOXCOPY_DB)'))")), skills disabled. Raw dump deleted. Run 'make dev-real'."

dev-real: db ## Run dev-core + dev-web against your real-box snapshot (virtues_boxcopy). Auto-pulls on first use. Ctrl-C stops all.
	@$(PG_BIN)/psql -d postgres -tAc "SELECT 1 FROM pg_database WHERE datname='$(DEV_BOXCOPY_DB)'" | grep -q 1 || { \
	  echo "→ no '$(DEV_BOXCOPY_DB)' yet — pulling a fresh box snapshot first…"; $(MAKE) --no-print-directory dev-pull; }
	@echo "→ core + web against REAL data ('$(DEV_BOXCOPY_DB)'). Credentialed actions won't decrypt (box key stays on the box); data browsing works. Ctrl-C stops all."
	@trap 'kill 0' INT TERM; \
	  export VIRTUES_SKIP_MIGRATIONS=1; \
	  $(MAKE) --no-print-directory dev-core DEV_DB_URL="postgres://virtues:virtues@localhost:5432/$(DEV_BOXCOPY_DB)" & \
	  $(MAKE) --no-print-directory dev-web & \
	  wait

dev-wipe-mac: ## Unpair this Mac (clear keychain bundle + ~/.virtues/bundle.json + proxy LaunchAgent) to restart pairing
	@echo "→ unpairing this Mac from its box (keychain + bundle.json + LaunchAgent)"
	@launchctl bootout gui/$$(id -u)/com.virtues.client 2>/dev/null || true
	@rm -f $$HOME/Library/LaunchAgents/com.virtues.client.plist
	@pkill -f virtues-client 2>/dev/null || true
	@for a in default-box default-box-wg-private default-box-device-id default-box-credential-id default-box-server-pin; do \
		security delete-generic-password -s virtues-client -a "$$a" >/dev/null 2>&1 || true; \
	done
	@rm -f $$HOME/.virtues/bundle.json
	@echo "✓ Mac unpaired — reopen the app to get the code-entry screen"

dev-clean: dev-wipe-mac dev-reset ## Full local reset: unpair this Mac + drop/recreate dev dbs (fresh e2e from scratch)
	@echo "✓ clean slate — run 'make dev' to bring the local stack back up"

web-test: ## Run the frontend checks CI runs (airlock router tests + svelte-check)
	@node --test "apps/web/src-tauri/ui/*.test.mjs"
	@cd apps/web && pnpm check

# ── iroh client FFI (uniffi Rust→Swift; consumed by the Mac collector) ───────
# The collector reaches the box over iroh via a generated xcframework (gitignored —
# a build artifact). `make mac-app` regenerates it; this target does it alone.
# The iOS app needs none: its reach plugin links `virtues-iroh` as a Rust crate.
iroh-ffi-mac: ## Build VirtuesIrohMac.xcframework for the Mac collector
	crates/virtues-iroh-ffi/build-macos.sh

# ── Server prerelease ───────────────────────────────────────────────────────
# Tags origin/staging (never HEAD) as the next vX.Y.Z-staging.N and pushes the
# tag, which starts release-server.yml. tools/release-staging.sh holds the rules:
# the prefix is the NEXT stable, N counts up across prefixes, and ci.yml must
# have passed on the commit.
release-staging: ## Tag origin/staging as the next vX.Y.Z-staging.N and push it (DRY_RUN=1 to preview, NEXT=X.Y.Z for a new series)
	@DRY_RUN="$(DRY_RUN)" NEXT="$(NEXT)" FORCE="$(FORCE)" tools/release-staging.sh

# ── iOS release ─────────────────────────────────────────────────────────────
# The TestFlight path, which was tribal knowledge until 2026-08-05 and went two
# weeks stale unnoticed as a result. Encodes the two traps that each cost a
# build: the FFI framework must be rebuilt first, and the app icons must be
# flattened to RGB after any `tauri icon` run or App Store validation 409s on
# an alpha channel it rejects even when fully opaque.
#
# Upload stays manual — it publishes under your Apple ID.

ios-release: ## Build a signed iOS IPA for TestFlight (VERSION=1.2.6 to bump first)
	tools/ios-release.sh $(VERSION)

# ── icons ───────────────────────────────────────────────────────────────────
# Everything derives from apps/web/src-tauri/icons/AppIcon.icon. The outputs
# are committed because release CI runs `pnpm tauri build` directly and cannot
# compile them, and because handing tauri a `.icon` breaks the bundle step
# outright. Run this after any change to the mark, then commit what it wrote.

icons: ## Rebuild every icon artifact from AppIcon.icon (needs Xcode 26)
	tools/build-icons.sh

# ── macOS desktop app (one signed DMG: app + both helper sidecars) ───────────

# Auto-launch the freshly-built app after `make mac-app` (OPEN=0 to skip). We
# HARD-KILL any running instance first: the app hides-on-close (doesn't quit),
# and `open` on a live app just re-activates the OLD in-memory binary — so a
# polite `osascript quit` left you staring at stale code after every rebuild.
# pkill -9 guarantees the new binary actually loads.
#
# Ask cargo where the bundle is rather than globbing `src-tauri/target`: that
# path holds a pre-shared-target-dir build from July, so the find would have
# hit a months-old .app and cheerfully relaunched it as "freshly built". The
# bundle sits under the host triple because build-mac-app.sh always passes
# `--target` (why: apps/web/src-tauri/Cargo.toml, at `[[bin]]`).
# An ISOLATED second app identity beside the real one: its own store dir
# (`~/Library/Application Support/virtues-<name>/` — fresh key, fresh pairing,
# own outbox) and its own loopback port derived from the name (prod keeps
# :7117). Exists for UI/pairing work against a bench box while the machine's
# real pairing — and the collector shipping the real record home — stays
# untouched: a profiled instance refuses every collector mutation by
# construction. Reset a profile by deleting its dir. Combine with
# VIRTUES_FORCE_CONNECT=1 to pin the airlock open.
mac-dev: ## Run the desktop app under an isolated dev profile: PROFILE=work (own pairing + port; never touches the collector)
	@[ -n "$(PROFILE)" ] || { echo "error: PROFILE is required  —  make mac-dev PROFILE=work"; exit 1; }
	cd apps/web && VIRTUES_PROFILE=$(PROFILE) pnpm tauri dev

OPEN ?= 1
mac-app: ## Build the macOS app (Virtues.app + sidecars) and open it (OPEN=0 to skip)
	tools/build-mac-app.sh
	@if [ "$(OPEN)" = "1" ]; then \
	  triple=$$(rustc -vV | awk '/^host:/{print $$2}'); \
	  bundle=$$(cargo metadata --no-deps --format-version 1 --manifest-path apps/web/src-tauri/Cargo.toml | jq -r .target_directory)/$$triple/release/bundle/macos/Virtues.app; \
	  app=$$([ -d "$$bundle" ] && echo "$$bundle"); \
	  if [ -n "$$app" ]; then \
	    echo "→ relaunching $$app"; \
	    pkill -9 -f "Virtues.app" >/dev/null 2>&1 || true; \
	    sleep 1; \
	    open "$$app"; \
	  else \
	    echo "⚠ built .app not found to open (check the build output above)"; \
	  fi; \
	fi

# ── Cloud-service deploy (Virtues-operated; not part of self-host) ───────────
# atlas and virtues-api run as containers on one server (DEPLOY_HOST, an SSH
# alias; default virtues-cloud). A deploy builds the image ON the server from
# one pushed commit, so what runs is exactly that commit and nothing from a
# working tree; smoke-tests it on a spare port against the live config; then
# swaps it in (about a second of gap). The replaced image is kept as
# <service>:previous, and a container that does not come up healthy is rolled
# back automatically. See tools/deploy-service.sh.
#
#   make deploy-virtues-api REF=<sha|tag|branch>
#   make deploy-atlas REF=<sha|tag|branch>
#   make deploy-rollback SVC=virtues-api        # back to the image before the last deploy
#
# REF has no default on purpose: a deploy names what it ships.

deploy-atlas: ## Deploy services/virtues-atlas at REF to the cloud server
	@test -n "$(REF)" || { echo "error: name the commit: make deploy-atlas REF=<sha|tag|branch>"; exit 2; }
	@tools/deploy-service.sh virtues-atlas "$(REF)"

deploy-virtues-api: ## Deploy services/virtues-api at REF to the cloud server
	@test -n "$(REF)" || { echo "error: name the commit: make deploy-virtues-api REF=<sha|tag|branch>"; exit 2; }
	@tools/deploy-service.sh virtues-api "$(REF)"

deploy-rollback: ## Put SVC (virtues-api | virtues-atlas) back on the image before its last deploy
	@test -n "$(SVC)" || { echo "error: make deploy-rollback SVC=virtues-api|virtues-atlas"; exit 2; }
	@tools/deploy-service.sh "$(SVC)" --rollback

