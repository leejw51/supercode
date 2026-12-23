export RUSTFLAGS := --cfg reqwest_unstable
.DEFAULT_GOAL := help
.PHONY: help cert build web format test test-unit test-integration test-remote test-shutdown test-browser install

help:
	@printf '%s\n' 'SUPERCODE' '  make cert              Configure private Tailscale HTTPS (port 443)' '  make build             Build the debug binary' '  make web               Bundle the web client (npm ci first)' '  make format            Format Rust, web, Python and shell sources' '  make test              Run unit and integration tests' '  make test-unit         Run Rust tests' '  make test-integration  Test HTTP/3, web, SQLite and shutdown' '  make test-browser      Run Playwright and local mock SSH (Chrome)' '  make install           Install release to ~/bin/supercode'

cert:
	python3 scripts/tailscale-cert.py

web:
	npm run build

format:
	cargo fmt --all
	npm run format
	ruff format --no-cache scripts

build:
	cargo build --locked
test: test-unit test-integration
test-unit:
	cargo test --locked
	python3 scripts/test-tailscale.py
test-integration: test-remote test-shutdown
test-remote: build
	bash scripts/test-remote.sh
test-browser: build
	node scripts/test-ime.mjs
	bash scripts/test-browser.sh
test-shutdown: build
	python3 scripts/test-shutdown.py
install:
	cargo build --release --locked
	mkdir -p "$(HOME)/bin"
	install -m 755 target/release/supercode "$(HOME)/bin/supercode"
