# SPDX-License-Identifier: GPL-3.0-or-later
CARGO ?= cargo
INSTALL ?= install
PREFIX ?= /usr
CARGO_TARGET_DIR ?= target

.PHONY: all build check install
all: build

build:
	$(CARGO) build --locked --release --target-dir "$(CARGO_TARGET_DIR)"

check:
	$(CARGO) fmt --all -- --check
	$(CARGO) check --locked --all-targets --target-dir "$(CARGO_TARGET_DIR)"
	$(CARGO) test --locked --all-targets --target-dir "$(CARGO_TARGET_DIR)"

install: build
	$(INSTALL) -Dm755 "$(CARGO_TARGET_DIR)/release/makedebpkg-rs" "$(DESTDIR)$(PREFIX)/bin/makedebpkg-rs"
