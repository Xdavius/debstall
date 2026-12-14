# SPDX-License-Identifier: GPL-3.0-or-later
INSTALL ?= install

.PHONY: all check install
all: check

check:
	@set -e; for file in bin/makedebpkg lib/*.sh scripts/*.sh; do bash -n "$$file"; done

install: check
	$(INSTALL) -Dm755 bin/makedebpkg "$(DESTDIR)/usr/bin/makedebpkg"
	$(INSTALL) -d "$(DESTDIR)/usr/share/makedebpkg/lib" "$(DESTDIR)/usr/share/makedebpkg/scripts"
	$(INSTALL) -m755 -t "$(DESTDIR)/usr/share/makedebpkg/lib" lib/*.sh
	$(INSTALL) -m755 -t "$(DESTDIR)/usr/share/makedebpkg/scripts" scripts/*.sh
	@test -e "$(DESTDIR)/etc/makedebpkg.conf" || test -L "$(DESTDIR)/etc/makedebpkg.conf" || \
		$(INSTALL) -Dm644 etc/makedebpkg.conf "$(DESTDIR)/etc/makedebpkg.conf"
