#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

scripts="$1/scripts"
action="$2"
shift 2
ignore_stack=false
stacktrace() { :; }
fancy_message() { :; }

case "$action" in
    --catalog-version)
        (($# == 5)) || exit 2
        source "$scripts/version-constraints.sh" || exit 1
        if [[ $1 == *-git ]]; then
            source "$scripts/source-entry.sh" || exit 1
            parse_source_entry "$5"
            calc_git_pkgver || exit 1
            [[ ${comp_git_pkgver:-} =~ ^[0-9a-f]{8}$ ]] || exit 1
        fi
        recipe_debian_version "$1" "$2" "$3" "$4" "${comp_git_pkgver:-}"
        ;;
    --target-matches)
        (($# >= 2)) || exit 2
        source "$scripts/runtime.sh" || exit 1
        source "$scripts/target.sh" || exit 1
        kind="$1"
        shift
        case "$kind" in
            arch)
                CARCH="$(dpkg --print-architecture)" || exit 1
                case "$CARCH" in
                    i386) AARCH=i686 ;;
                    armhf) AARCH=armv7h ;;
                    *) AARCH="$HOSTTYPE" ;;
                esac
                mapfile -t FARCH < <(dpkg --print-foreign-architectures)
                is_compatible_arch "$@"
                ;;
            compatible) get_compatible_releases "$@" ;;
            incompatible) get_incompatible_releases "$@" ;;
            *) exit 2 ;;
        esac
        ;;
esac
