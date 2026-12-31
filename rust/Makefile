ifneq ($(filter testai benchai compareai,$(MAKECMDGOALS)),)
ifneq ($(origin CI)$(origin GITHUB_ACTIONS),undefinedundefined)
$(error Live provider tests are disabled in CI)
endif
ifneq ($(shell uname -s),Darwin)
$(error testai requires a local Mac)
endif
endif

ifneq ($(strip $(CI)$(GITHUB_ACTIONS)),)
unexport OPENAI_API_KEY OPENAI_API_CODE ANTHROPIC_API_KEY GEMINI_API_KEY XAI_API_KEY
export SUPERCODE_ADVISOR := off
ifneq ($(filter test-agent-live test-phonebook-live test-model-openai,$(MAKECMDGOALS)),)
$(error Live provider tests are disabled in CI)
endif
endif
export RUSTFLAGS := --cfg reqwest_unstable
.DEFAULT_GOAL := help
.PHONY: help cert build release web format test test-unit test-integration test-ci test-phonebook-live test-agent-live test-remote test-shutdown test-browser install wasm package package-build package-bundle test-desktop

help:
	@printf '%s\n' 'SUPERCODE' '  make cert              Configure private Tailscale HTTPS (port 9443)' '  make build             Build the debug binary' '  make release           Build the optimized release binary' '  make package           Package Tauri desktop and supercode CLI for this host' '  make web               Bundle the web client (npm ci first)' '  make format            Format Rust, web, Python and shell sources' '  make test              Run unit and integration tests' '  make test-ci           Run offline CLI and CI safety checks' '  make compareai         Mac only: Glimmer, hybrid and OpenAI benchmark (billable)' '  make benchai           Mac only: Glimmer multi-file benchmark over Bash and SSH' '  make testai            Mac only: local Bash + SSH with Glimmer and OpenAI (billable)' '  make test-ollama       Local Glimmer edit and verification' '  make test-ollama-phonebook  Local Glimmer Rust acceptance test' '  make test-model-openai Run the billable arithmetic smoke test' '  make test-agent-live   Run billable OpenAI coding test' '  make test-phonebook-live  Build and test a Rust phonebook via OpenAI (billable)' '  make test-unit         Run Rust tests' '  make test-integration  Test HTTP/3, web, SQLite and shutdown' '  make test-browser      Run Playwright and local mock SSH (Chrome)' '  make install           Install release to ~/bin/supercode'

cert:
	python3 scripts/tailscale-cert.py

wasm:
	cd frontend && NO_COLOR=true RUSTFLAGS='$(WEB_FLAGS)' trunk build --release --locked --filehash=false

web: wasm
	npm run build

format:
	cargo fmt --all
	cargo fmt --manifest-path frontend/Cargo.toml
	cargo fmt --manifest-path desktop/Cargo.toml
	npm run format
	ruff format --no-cache scripts

build: wasm
	cargo build --locked
test: test-unit test-integration
test-phonebook-live: wasm
	cargo test --locked live_rust_phonebook -- --ignored --nocapture
test-agent-live: build
	python3 scripts/test-agent-live.py
test-unit: wasm
	cargo test --locked
	python3 scripts/test-tailscale.py
test-integration: test-remote test-shutdown
test-ci: build
	python3 scripts/test-ci.py
test-remote: build
	bash scripts/test-remote.sh
.PHONY: test-vibe-ui
test-vibe-ui:
	node scripts/test-vibe-ui.cjs
test-browser: build
	node scripts/test-ime.mjs
	bash scripts/test-browser.sh
test-shutdown: build
	python3 scripts/test-shutdown.py
release: wasm
	cargo build --release --locked

install: release
	mkdir -p "$(HOME)/bin"
	install -m 755 target/release/supercode "$(HOME)/bin/supercode"

test-desktop: build
	node scripts/test-desktop.cjs

TRIPLE = $(shell rustc -vV | sed -n 's/^host: //p')
BUNDLE = desktop/target/release/bundle
APP = $(BUNDLE)/macos/Supercode.app
ARCH = $(subst aarch64,arm64,$(firstword $(subst -, ,$(TRIPLE))))
APP_ARCHIVE = Supercode-macos-$(if $(filter arm64,$(ARCH)),apple-silicon-)$(ARCH).app.zip
CLI_ARCHIVE = supercode-cli-macos-$(ARCH).tar.gz

ifeq ($(findstring apple-darwin,$(TRIPLE)),apple-darwin)
package: package-build
	$(MAKE) package-bundle

# Avoid embedding the builder's home directory in Rust panic locations.
package-build: export RUSTFLAGS += --remap-path-prefix=$(HOME)=/builder
package-build: WEB_FLAGS := --remap-path-prefix=$(HOME)=/builder
package-build: web
	cargo build --release --locked
	mkdir -p desktop/binaries
	cp target/release/supercode desktop/binaries/supercode-$(TRIPLE)
	cd desktop && CI=true cargo tauri build --no-bundle -- --locked

package-bundle:
	cd desktop && CI=true cargo tauri bundle --bundles app,dmg
	test -x "$(APP)/Contents/MacOS/supercode"
	codesign --verify --deep --strict "$(APP)"
	mkdir -p dist
	ditto -c -k --norsrc --keepParent "$(APP)" dist/$(APP_ARCHIVE)
	cp $(BUNDLE)/dmg/Supercode_*.dmg dist/Supercode.dmg
	COPYFILE_DISABLE=1 tar -czf "$(CURDIR)/dist/$(CLI_ARCHIVE)" -C "$(APP)/Contents/MacOS" supercode -C "$(CURDIR)" LICENSE README.md -C "$(CURDIR)/web" AGENT-LICENSE.txt
	cd dist && shasum -a 256 $(APP_ARCHIVE) Supercode.dmg $(CLI_ARCHIVE) > SHA256SUMS
else
package: export RUSTFLAGS += --remap-path-prefix=$(HOME)=/builder
package: WEB_FLAGS := --remap-path-prefix=$(HOME)=/builder
package: web
	python3 scripts/package.py
endif

.PHONY: test-ollama
test-ollama: build
	python3 scripts/test-ollama.py

.PHONY: test-ollama-phonebook
test-ollama-phonebook: wasm
	SUPERCODE_AGENT_NETWORK=deny SUPERCODE_MAX_REQUESTS=32 cargo test --locked tests::ollama_rust_phonebook -- --ignored --exact --nocapture

.PHONY: test-ssh-transport
test-ssh-transport: wasm
	cargo test --locked -- --ignored --exact vibe::tests::isolated_ssh_transport >target/ssh-transport.log || { cat target/ssh-transport.log; exit 1; }
	cat target/ssh-transport.log
	grep -Fq 'test result: ok. 1 passed;' target/ssh-transport.log

.PHONY: test-model-openai
test-model-openai: build
	python3 scripts/test-ollama.py --openai

.PHONY: testai benchai compareai
benchai:
	python3 scripts/testai.py --benchmark

testai:
	python3 scripts/testai.py

compareai: build
	python3 scripts/testai.py --compare
