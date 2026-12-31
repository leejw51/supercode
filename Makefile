ifneq ($(filter testai benchai compareai,$(MAKECMDGOALS)),)
ifneq ($(origin CI)$(origin GITHUB_ACTIONS),undefinedundefined)
$(error Live provider tests are disabled in CI)
endif
ifneq ($(shell uname -s),Darwin)
$(error testai requires a local Mac)
endif
endif

.PHONY: start stop help format install package test test-unit test-integration test-ci test-phonebook-live test-agent-live testai benchai compareai test-model-openai test-ollama test-ollama-phonebook test-browser test-vibe-ui build web

help:
	@printf '%s\n' '  make start             Build and serve the release binary in SUPERCODE_WORK from .env' '  make stop              Stop this checkout’s supervised server' '  make format            Format Rust, web, Python and shell sources' '  make test              Run unit and integration tests' '  make test-ci           Run offline CLI and CI safety checks' '  make compareai         Mac only: Glimmer, hybrid and OpenAI benchmark (billable)' '  make benchai           Mac only: Glimmer multi-file benchmark over Bash and SSH' '  make testai            Mac only: local Bash + SSH with Glimmer and OpenAI (billable)' '  make test-ollama       Local Glimmer edit and verification' '  make test-ollama-phonebook  Local Glimmer Rust acceptance test' '  make test-model-openai Run the billable arithmetic smoke test' '  make test-agent-live   Run billable OpenAI coding test' '  make test-phonebook-live  Build and test a Rust phonebook via OpenAI (billable)' '  make test-vibe-ui     Check Vibe Shell controls in Chrome and WebKit' '  make install           Install the release CLI to ~/bin/supercode' '  make package           Package Tauri desktop and supercode CLI for this host' '  make -C rust help      List build and test commands'

format install package test test-unit test-integration test-ci test-phonebook-live test-agent-live testai benchai compareai test-model-openai test-ollama test-ollama-phonebook test-browser test-vibe-ui build web:
	$(MAKE) -C rust $@

.PHONY: check-public
check-public:
	python3 rust/scripts/check-public.py

start:
	$(MAKE) -C rust release
	python3 rust/scripts/manage-server.py start

stop:
	python3 rust/scripts/manage-server.py stop
