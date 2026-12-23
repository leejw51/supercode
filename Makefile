.PHONY: help format

help:
	@printf '%s\n' '  make format            Format Rust, web, Python and shell sources' '  make -C rust help      List build and test commands'

format:
	$(MAKE) -C rust format
