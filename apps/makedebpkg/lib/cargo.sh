#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# shellcheck source=./apps/makedebpkg/lib/debhelper.sh
source "${BASH_SOURCE[0]%/*}/debhelper.sh"

# Recipe and Git state are supplied by build_debian_recipe.
# shellcheck disable=SC2154
generate_cargo_source() {
    local binary_name=${pkgname[0]} root manifest dependency name mapping origin destination resolved files_root mode
    local index=0
    root=$(realpath -e source)
    manifest=$(realpath -e -- "source/${debscript_sourcedir:-.}/Cargo.toml") || return 1
    [[ $manifest == "$root/"* && -f $manifest && ( -f ${manifest%/*}/Cargo.lock || -f $root/Cargo.lock ) ]] || {
        printf 'Cargo builds require Cargo.toml and Cargo.lock inside sourcedir.\n' >&2
        return 1
    }
    [[ ${#pkgname[@]} == 1 ]] || { printf 'Cargo builds currently produce one Debian package.\n' >&2; return 1; }
    # Normalized backend selection is consumed by the caller before fetching crates.
    # shellcheck disable=SC2034
    debscript_buildsystem=cargo
    debscript_sourcedir=${debscript_sourcedir:-.}
    resolve_debhelper_makedepends
    for name in cargo rustc pkgconf; do
        dependency=''
        for dependency in "${makedepends[@]}"; do
            [[ ${dependency%%[\<\>\= ]*} != "$name" ]] || break
        done
        if [[ ${dependency%%[\<\>\= ]*} != "$name" ]]; then makedepends+=("$name"); fi
    done
    mkdir -p source/debian/source
    printf '3.0 (native)\n' > source/debian/source/format
    cat > source/debian/control <<CONTROL
Source: ${pkgbase:-$binary_name}
Section: utils
Priority: optional
Maintainer: Debstall Builder <debstall@localhost>
Rules-Requires-Root: no

Package: $binary_name
Architecture: any
Depends: \${shlibs:Depends}, \${misc:Depends}
Description: Cargo binaries for $binary_name
 Built from $debscript_source at commit $git_commit.
CONTROL
    {
        printf '%s (%s) %s; urgency=medium\n\n' "${pkgbase:-$binary_name}" "$git_version" "$target_suite"
        printf '  * Package Git commit %s with Debstall.\n\n' "$git_commit"
        printf ' -- %s  %s\n' "${maintainer[0]:-Debstall Builder <debstall@localhost>}" "$(date -u -R -d "@$git_timestamp")"
    } > source/debian/changelog
    {
        cat <<'RULES'
#!/usr/bin/make -f

export CARGO_TARGET_DIR = $(CURDIR)/debian/cargo-target
ifneq ($(DEBSTALL_BUILD_CORES),)
export CARGO_BUILD_JOBS = $(DEBSTALL_BUILD_CORES)
endif

%:
	dh $@

override_dh_auto_configure:

override_dh_auto_clean:
	rm -rf debian/cargo-target
RULES
        if [[ ${debscript_tag:-} =~ ^v?([0-9][0-9A-Za-z.+~]*)$ ]]; then
            printf '\nexport CI_VERSION = %s\n' "${git_version%-debstall*}"
        fi
        printf '\noverride_dh_auto_build:\n\tcd %s && cargo build --release --frozen --bins\n' "$debscript_sourcedir"
        printf '\noverride_dh_auto_test:\n\tcd %s && cargo test --release --frozen\n' "$debscript_sourcedir"
        printf '\noverride_dh_auto_install:\n\tcd %s && cargo install --path . --root $(CURDIR)/debian/%s/usr --locked --offline --no-track --bins\n' "$debscript_sourcedir" "$binary_name"
        printf '\noverride_dh_install:\n\tdh_install\n'
        for name in debscript_files debscript_local_files; do
            local -n mappings="$name"
            files_root=$root
            [[ $name != debscript_local_files ]] || files_root=$(realpath -e "$recipe_dir")
            for mapping in "${mappings[@]}"; do
                origin=${mapping%%:*} destination=${mapping#*:}
                resolved=$(realpath -e -- "$files_root/$origin") || return 1
                [[ $resolved == "$files_root/"* && -f $resolved ]] || return 1
                mode=644
                [[ ! -x $resolved ]] || mode=755
                if [[ $name == debscript_local_files ]]; then
                    mkdir -p source/debian/local-files
                    origin=debian/local-files/$index
                    cp -- "$resolved" "source/$origin"
                    index=$((index+1))
                fi
                printf '\tinstall -Dm%s %s debian/%s%s\n' "$mode" "$origin" "$binary_name" "$destination"
            done
            unset -n mappings
        done
    } > source/debian/rules
    chmod 755 source/debian/rules
    for name in LICENSE LICENSE.txt COPYING; do
        [[ -f source/$name ]] || continue
        cp -- "source/$name" source/debian/copyright
        break
    done
    chown -R nobody source/debian
}
