.PHONY: help format install package test test-unit test-integration test-browser build web

help:
	@printf '%s\n' '  make format            Format Rust, web, Python and shell sources' '  make test              Run unit and integration tests' '  make install           Install the release CLI to ~/bin/supercode' '  make package           Package Tauri desktop and supercode CLI for this host' '  make -C rust help      List build and test commands'

format install package test test-unit test-integration test-browser build web:
	$(MAKE) -C rust $@
