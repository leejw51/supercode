.PHONY: help format package test test-integration test-browser build web

help:
	@printf '%s\n' '  make format            Format Rust, web, Python and shell sources' '  make package           Build Supercode.app and DMG' '  make -C rust help      List build and test commands'

format package test test-integration test-browser build web:
	$(MAKE) -C rust $@
