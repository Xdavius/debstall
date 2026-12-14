#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

resolve_dkms_makedepends() {
    local index metadata level dependency compat=false sequence=false
    for dependency in "${makedepends[@]}"; do
        case "${dependency%%[<>= ]*}" in
            debhelper-compat) compat=true ;;
            dh-sequence-dkms) sequence=true ;;
        esac
    done
    if ! $compat; then makedepends=(debhelper-compat "${makedepends[@]}"); fi
    if ! $sequence; then makedepends+=(dh-sequence-dkms); fi
    for index in "${!makedepends[@]}"; do
        [[ ${makedepends[$index]} == debhelper-compat ]] || continue
        metadata="$(apt-cache "${apt_options[@]}" show --no-all-versions debhelper)" || return 1
        level="$(printf '%s\n' "$metadata" |
            awk '/^Provides:/ { provides=1; print; next } /^[ \t]/ { if (provides) print; next } { provides=0 }' |
            grep -oE 'debhelper-compat \(= [0-9]+\)' |
            sed -E 's/.*= ([0-9]+)\)/\1/' | sort -n | tail -n 1)" || level=''
        [[ $level =~ ^[1-9][0-9]*$ ]] || {
            printf '%s\n' 'Cannot determine a stable debhelper compatibility level from the target APT candidate.' >&2
            return 1
        }
        makedepends[$index]="debhelper-compat (= $level)"
    done
}

# Generate Debian packaging exclusively from the declarative recipe.
generate_dkms_source() {
    local binary_name="${pkgname[0]}" module_name config source_root mapping origin destination mode kind files_root
    local file_index=0
    local -a module_sources=(.)
    resolve_dkms_makedepends
    if ((${#debscript_dkms_sources[@]})); then module_sources=("${debscript_dkms_sources[@]}" VERSION); fi
    if ((${#debian_runtime[@]} == 1)); then binary_name="${debian_runtime[0]}"; fi
    module_name="${debscript_dkms_name:-${binary_name%-dkms}}"
    source_root="$(realpath -e source)"
    config="$(realpath -e -- "source/${debscript_dkms_config:-dkms.conf}")"
    [[ $config == "$source_root/"* && -f $config ]] || {
        printf '%s\n' 'dkms_config must be a file inside the Git source tree.' >&2
        return 1
    }
    mkdir -p source/debian/source
    printf '3.0 (native)\n' > source/debian/source/format
    cat > source/debian/control <<CONTROL
Source: ${pkgbase:-${pkgname[0]}}
Section: kernel
Priority: optional
Maintainer: Debstall Builder <debstall@localhost>
Rules-Requires-Root: no

Package: $binary_name
Architecture: all
Depends: \${misc:Depends}
Description: DKMS sources for $module_name
 Built from $debscript_source at commit $git_commit.
CONTROL
    {
        printf '%s (%s) %s; urgency=medium\n\n' "${pkgbase:-${pkgname[0]}}" "$git_version" "$target_suite"
        printf '  * Package Git commit %s with Debstall.\n\n' "$git_commit"
        printf ' -- %s  %s\n' "${maintainer[0]:-Debstall Builder <debstall@localhost>}" "$(date -u -R -d "@$git_timestamp")"
    } > source/debian/changelog
    # dh_dkms substitutes #MODULE_VERSION# and generates the lifecycle scripts.
    sed -E "/^[[:blank:]]*PACKAGE_NAME[[:blank:]]*=/d; /^[[:blank:]]*PACKAGE_VERSION[[:blank:]]*=/d" \
        "$config" > source/debian/dkms.body
    {
        printf 'PACKAGE_NAME="%s"\nPACKAGE_VERSION="#MODULE_VERSION#"\n' "$module_name"
        cat source/debian/dkms.body
    } > "source/debian/$binary_name.dkms"
    rm source/debian/dkms.body
    rm -f source/VERSION
    printf '%s\n' "$git_version" > source/VERSION
    {
        printf '#!/usr/bin/make -f\n\n%%:\n\tdh $@\n\n'
        printf 'override_dh_auto_configure:\noverride_dh_auto_build:\noverride_dh_auto_test:\noverride_dh_auto_install:\noverride_dh_auto_clean:\n\n'
        printf 'override_dh_install:\n'
        printf '\tinstall -d debian/%s/usr/src/%s-%s\n' "$binary_name" "$module_name" "$git_version"
        printf '\ttar --exclude=./debian --exclude=./.git -cf - --'
        for origin in "${module_sources[@]}"; do
            config="$(realpath -e -- "source/$origin")"
            [[ ( $config == "$source_root" || $config == "$source_root/"* ) &&
               $config != "$source_root/debian" && $config != "$source_root/debian/"* ]] || {
                printf 'dkms_sources must stay inside the source tree and exclude Debian packaging: %s\n' "$origin" >&2
                return 1
            }
            printf ' %s' "$origin"
        done
        printf ' | tar -xf - -C debian/%s/usr/src/%s-%s\n' "$binary_name" "$module_name" "$git_version"
        for kind in debscript_files debscript_local_files; do
          local -n mappings="$kind"
          files_root="$source_root"
          if [[ $kind == debscript_local_files ]]; then files_root="$(realpath -e -- "$recipe_dir")"; fi
          for mapping in "${mappings[@]}"; do
            origin="${mapping%%:*}"
            destination="${mapping#*:}"
            config="$(realpath -e -- "$files_root/$origin")"
            [[ $config == "$files_root/"* && -f $config ]] || {
                printf 'File source must stay inside its declared tree: %s\n' "$origin" >&2
                return 1
            }
            mode=644
            if [[ -x $config ]]; then mode=755; fi
            if [[ $kind == debscript_local_files ]]; then
                mkdir -p source/debian/local-files
                origin="debian/local-files/$file_index"
                cp -- "$config" "source/$origin"
                file_index=$((file_index + 1))
            fi
            printf '\tinstall -Dm%s %s debian/%s%s\n' "$mode" "$origin" "$binary_name" "$destination"
          done
          unset -n mappings
        done
        printf '\noverride_dh_dkms:\n\tdh_dkms -V %s\n' "$git_version"
    } > source/debian/rules
    chmod 755 source/debian/rules
    for origin in COPYING LICENSE LICENSE.txt; do
        if [[ -f source/$origin ]]; then
            cp -- "source/$origin" source/debian/copyright
            break
        fi
    done
    chown -R nobody source/debian source/VERSION
}
