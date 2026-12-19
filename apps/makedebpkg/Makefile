# SPDX-License-Identifier: GPL-3.0-or-later
CARGO ?= cargo
INSTALL ?= install
PREFIX ?= /usr
PLUGIN_DIR ?= $(PREFIX)/lib/makedebpkg/plugins
BUILD_ENV = MAKEDEBPKG_DEFAULT_PLUGIN_DIR="$(PLUGIN_DIR)"
CARGO_TARGET_DIR ?= target
COMPONENT ?= core

ifeq ($(COMPONENT),pacscript)
PACKAGE = makedebpkg-pacscript
EXECUTABLE = makedebpkg-translate-pacscript
INSTALL_PATH = $(PLUGIN_DIR)/pacscript
else ifeq ($(COMPONENT),core)
PACKAGE = makedebpkg
EXECUTABLE = makedebpkg
INSTALL_PATH = $(PREFIX)/bin/makedebpkg
else
$(error Unknown component $(COMPONENT))
endif

.PHONY: all build check check-all test-plugins install install-docs
all: build

build:
	$(BUILD_ENV) $(CARGO) build --locked --release -p $(PACKAGE) --target-dir "$(CARGO_TARGET_DIR)"

check:
	$(CARGO) fmt --all -- --check
ifeq ($(COMPONENT),pacscript)
	$(MAKE) test-plugins
	$(BUILD_ENV) MAKEDEBPKG_TRANSLATOR_DIR="$(abspath $(CARGO_TARGET_DIR))/debug/plugins" $(CARGO) test --locked -p $(PACKAGE) --all-targets --target-dir "$(CARGO_TARGET_DIR)"
else
	$(BUILD_ENV) $(CARGO) test --locked -p $(PACKAGE) --all-targets --target-dir "$(CARGO_TARGET_DIR)"
endif

check-all: check test-plugins
	$(BUILD_ENV) MAKEDEBPKG_TRANSLATOR_DIR="$(abspath $(CARGO_TARGET_DIR))/debug/plugins" $(CARGO) test --locked --workspace --all-targets --target-dir "$(CARGO_TARGET_DIR)"

test-plugins:
	$(BUILD_ENV) $(CARGO) build --locked --workspace --target-dir "$(CARGO_TARGET_DIR)"
	mkdir -p "$(CARGO_TARGET_DIR)/debug/plugins"
	ln -sfn ../makedebpkg-translate-pacscript "$(CARGO_TARGET_DIR)/debug/plugins/pacscript"

install: build
	$(INSTALL) -Dm755 "$(CARGO_TARGET_DIR)/release/$(EXECUTABLE)" "$(DESTDIR)$(INSTALL_PATH)"
ifeq ($(COMPONENT),core)
	$(MAKE) install-docs
endif

install-docs:
	$(INSTALL) -d "$(DESTDIR)$(PREFIX)/share/makedebpkg/docs"
	@find docs -type f ! -name README.installed.md -exec sh -c 'set -e; dest=$$1; shift; for file do $(INSTALL) -Dm644 "$$file" "$$dest/$${file#docs/}"; done' sh "$(DESTDIR)$(PREFIX)/share/makedebpkg/docs" {} +
	$(INSTALL) -Dm644 docs/README.installed.md "$(DESTDIR)$(PREFIX)/share/doc/makedebpkg/README.md"
