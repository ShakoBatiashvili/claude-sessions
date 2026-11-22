PREFIX ?= $(HOME)/.local
BIN := $(PREFIX)/bin

.PHONY: build test install uninstall clean

build:
	cargo build --release

test:
	cargo test

install: build
	install -d $(BIN)
	install -m 755 target/release/cs $(BIN)/cs
	@case ":$$PATH:" in *":$(BIN):"*) echo "installed $(BIN)/cs";; \
	  *) echo "installed $(BIN)/cs, but $(BIN) is not on your PATH."; \
	     echo "add this to ~/.zshrc:  export PATH=\"$(BIN):\$$PATH\"";; esac

uninstall:
	rm -f $(BIN)/cs

clean:
	cargo clean
