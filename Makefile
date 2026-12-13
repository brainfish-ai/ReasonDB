CLIENT_DIR := apps/reasondb-client
WEBUI := reasondb-webui

.PHONY: docker-up docker-up-d docker-down docker-down-v docker-build docker-logs docker-ps docker-restart docker-watch \
        client-dev client-build client-app client-app-build client-install \
        seed-docs test-queries seed-and-test \
        setup-hooks lint fmt lint-api lint-docs \
        bench bench-http bench-all

docker-up:
	docker compose up --build

docker-up-d:
	docker compose up --build -d

docker-down:
	docker compose down

docker-down-v:
	docker compose down -v

docker-build:
	docker compose build --no-cache

docker-logs:
	docker compose logs -f

docker-ps:
	docker compose ps

docker-restart:
	docker compose down && docker compose up --build -d

docker-watch:
	docker compose up --build --watch

# ── ReasonDB Web UI (Rust) ───────────────────────────────

client-install:
	@echo "Rust web UI needs no JS install. Desktop Tauri client: cd $(CLIENT_DIR) && yarn install"

client-dev:
	RUSTC_WRAPPER="" cargo run -p $(WEBUI) -- --host 127.0.0.1 --port 5173

client-build:
	RUSTC_WRAPPER="" cargo build --release -p $(WEBUI)

# Desktop shell (TypeScript/Tauri) — optional; primary web UI is reasondb-webui
client-app:
	cd $(CLIENT_DIR) && yarn tauri dev

client-app-build:
	cd $(CLIENT_DIR) && yarn tauri build

# ── Dev Setup ────────────────────────────────────────────

setup-hooks:
	git config core.hooksPath .githooks
	@echo "✓ Git hooks installed (.githooks/pre-commit)"

lint:
	RUSTC_WRAPPER="" cargo clippy --workspace --all-targets -- -D warnings

fmt:
	RUSTC_WRAPPER="" cargo fmt --all

lint-api:
	cd docs && npm run lint:api

lint-docs:
	cd docs && npm run check && npm run lint:api

# ── Seed & Test ──────────────────────────────────────────

seed-docs:
	RUSTC_WRAPPER="" cargo run -p reasondb-bench --bin reasondb-seed-docs

test-queries:
	RUSTC_WRAPPER="" cargo run -p reasondb-bench --bin reasondb-test-queries

seed-and-test: seed-docs test-queries

# ── Benchmarks ───────────────────────────────────────────

bench:
	RUSTC_WRAPPER="" cargo bench -p reasondb-core --bench core_workloads
	RUSTC_WRAPPER="" cargo bench -p reasondb-ingest --bench ingest_workloads

bench-http:
	RUSTC_WRAPPER="" cargo run --release -p reasondb-bench --bin reasondb-bench-http -- --base-url http://127.0.0.1:4444 --iterations 40

bench-all:
	bash scripts/run_benchmarks.sh
