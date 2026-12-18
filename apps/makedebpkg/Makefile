# SPDX-License-Identifier: GPL-3.0-or-later
CARGO ?= cargo
INSTALL ?= install
PREFIX ?= /usr
CARGO_TARGET_DIR ?= target
CARGO_FEATURES ?=
FEATURE_FLAGS = --no-default-features $(if $(strip $(CARGO_FEATURES)),--features "$(CARGO_FEATURES)")

.PHONY: all build check check-all install install-docs
all: build

build:
	$(CARGO) build --locked --release $(FEATURE_FLAGS) --target-dir "$(CARGO_TARGET_DIR)"

check:
	$(CARGO) fmt --all -- --check
	$(CARGO) check --locked --all-targets $(FEATURE_FLAGS) --target-dir "$(CARGO_TARGET_DIR)"
	$(CARGO) test --locked --all-targets $(FEATURE_FLAGS) --target-dir "$(CARGO_TARGET_DIR)"

check-all:
	$(MAKE) check CARGO_FEATURES=
	$(MAKE) check CARGO_FEATURES=pacstall

install: build
	$(INSTALL) -Dm755 "$(CARGO_TARGET_DIR)/release/makedebpkg" "$(DESTDIR)$(PREFIX)/bin/makedebpkg"
	$(MAKE) install-docs

install-docs:
	$(INSTALL) -d "$(DESTDIR)$(PREFIX)/share/makedebpkg/docs"
	@find docs -type f ! -name README.installed.md -exec sh -c 'set -e; dest=$$1; shift; for file do $(INSTALL) -Dm644 "$$file" "$$dest/$${file#docs/}"; done' sh "$(DESTDIR)$(PREFIX)/share/makedebpkg/docs" {} +
	$(INSTALL) -Dm644 docs/README.installed.md "$(DESTDIR)$(PREFIX)/share/doc/makedebpkg/README.md"
