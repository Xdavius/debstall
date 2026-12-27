# SPDX-License-Identifier: GPL-3.0-or-later
INSTALL ?= install
MSGFMT ?= msgfmt
INSTALL_CATALOG ?= yes

.PHONY: all check install
all: check

check:
	@set -e; for file in bin/debstall-sh scripts/*.sh; do bash -n "$$file"; done

install: check
	$(INSTALL) -Dm755 bin/debstall-sh "$(DESTDIR)/usr/bin/debstall-sh"
	$(INSTALL) -d "$(DESTDIR)/usr/share/debstall/scripts" "$(DESTDIR)/usr/share/debstall/po" \
		"$(DESTDIR)/usr/share/debstall/repo" "$(DESTDIR)/var/log/debstall/error_log"
	$(INSTALL) -m755 -t "$(DESTDIR)/usr/share/debstall/scripts" scripts/*.sh
	$(INSTALL) -Dm644 completion/bash "$(DESTDIR)/usr/share/bash-completion/completions/debstall-sh"
	$(INSTALL) -Dm644 completion/fish "$(DESTDIR)/usr/share/fish/vendor_completions.d/debstall-sh.fish"
	@set -e; umask 022; for section in 5 8; do \
		dir="$(DESTDIR)/usr/share/man/man$$section"; \
		$(INSTALL) -d "$$dir"; \
		gzip -9nc "man/debstall-sh.$$section" > "$$dir/debstall-sh.$$section.gz"; \
	done
	@set -e; umask 022; for lang in $$(cat po/LINGUAS); do \
		dir="$(DESTDIR)/usr/share/locale/$$lang/LC_MESSAGES"; \
		$(INSTALL) -d "$$dir"; \
		$(INSTALL) -m644 "po/$$lang.po" "$(DESTDIR)/usr/share/debstall/po/$$lang.po"; \
		$(MSGFMT) -o "$$dir/debstall-sh.mo" "po/$$lang.po"; \
	done
ifeq ($(INSTALL_CATALOG),yes)
	@test -e "$(DESTDIR)/usr/share/debstall/repo/debstallrepo" || \
		printf '%s\n' https://raw.githubusercontent.com/Xdavius/makedebpkg-recipes/main > "$(DESTDIR)/usr/share/debstall/repo/debstallrepo"
	@test -e "$(DESTDIR)/usr/share/debstall/repo/update" || \
		printf '%s\n' 'Xdavius/debstall main' > "$(DESTDIR)/usr/share/debstall/repo/update"
endif
