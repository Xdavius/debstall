#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function apt_repo_valid_uri() {
    local uri_pattern='^(https?://[[:alnum:].:-]+|file:)/[[:alnum:]_./%+~@-]*$'
    [[ $1 =~ $uri_pattern ]]
}

function apt_repo_check_plan() {
    local plan="$1" previous action removed rest
    local -A allowed=()
    shift
    for previous in "$@"; do
        if [[ $previous =~ ^[a-z0-9][a-z0-9+.-]*-repo$ ]]; then
            allowed[$previous]=1
        fi
    done
    while read -r action removed rest; do
        [[ $action == Remv || $action == Purg ]] || continue
        removed="${removed%%:*}"
        if [[ ! $removed || ! ${allowed[$removed]+yes} ]]; then
            printf 'Refusing to replace the repository: APT would remove %s.\n' "$removed" >&2
            return 1
        fi
    done <<< "$plan"
}

# Read older selections before replacing their repository package.
function apt_repo_recorded_selection() {
    local recipe="$1" fields kind selected base id name version arch status
    fields="$(dpkg-query -W -f='${db:Status-Status}|${X-Debstall-Kind}|${X-Debstall-Selected-Packages}' -- "$recipe" 2>/dev/null)" || return 0
    IFS='|' read -r status kind selected <<< "$fields"
    [[ $status == installed ]] || return 0
    if [[ $kind == repository ]]; then
        printf '%s\n' "$selected"
        return
    fi
    while IFS=$'\t' read -r base id name version arch; do
        [[ $base == "$recipe" && $arch ]] || continue
        if [[ $arch == all ]]; then printf '%s\n' "$name"; else printf '%s:%s\n' "$name" "$arch"; fi
    done < <(package_group_metadata)
}

function apt_repo_workspace() {
    local recipe="$1" archive="$2" work="$3" signed_by key line
    mkdir -p -- "$work/indexes/partial" "$work/sources" "$work/downloads" || return 1
    dpkg-deb -x "$archive" "$work/tree" || return 1
    repo_manifest="$work/tree/usr/share/debstall/apt-repositories/$recipe.list"
    if [[ ! -e $repo_manifest && ! -L $repo_manifest ]]; then return 3; fi
    [[ -f $repo_manifest && ! -L $repo_manifest ]] || return 1
    local source="$work/tree/etc/apt/sources.list.d/$recipe.sources" uri
    read -r uri < "$repo_manifest" || return 1
    apt_repo_valid_uri "$uri" || return 1
    [[ -f $source && ! -L $source ]] || return 1
    signed_by="$(sed -n 's/^Signed-By: //p' "$source")"
    [[ $signed_by =~ ^/usr/share/keyrings/[a-zA-Z0-9._+-]+\.(gpg|asc)$ ]] || return 1
    key="$work/tree$signed_by"
    [[ -f $key && ! -L $key ]] || return 1
    while IFS= read -r line; do
        case "$line" in
            'Signed-By: '*) printf 'Signed-By: %s\n' "$key" ;;
            'URIs: '*) [[ $line == "URIs: $uri" ]] || return 1; printf '%s\n' "$line" ;;
            'Types: deb'|'Suites: '*|'Components: '*|'Architectures: '*) printf '%s\n' "$line" ;;
            ''|'#'*) ;;
            *) return 1 ;;
        esac
    done < "$source" > "$work/sources/$recipe.sources"
    # Apply the packaged repository policy while previewing its candidates.
    mkdir -p -- "$work/preferences" || return 1
    local preference packaged_preference="$work/tree/etc/apt/preferences.d/$recipe.pref"
    for preference in /etc/apt/preferences.d/*; do
        [[ -f $preference ]] || continue
        if [[ ${preference##*/} == "$recipe.pref" && -e $packaged_preference ]]; then continue; fi
        ln -s -- "$preference" "$work/preferences/${preference##*/}" || return 1
    done
    preference="$packaged_preference"
    if [[ -e $preference || -L $preference ]]; then
        [[ -f $preference && ! -L $preference ]] || return 1
        cp -- "$preference" "$work/preferences/$recipe.pref" || return 1
    fi
    repo_apt_config="$work/apt.conf"
    cat > "$repo_apt_config" <<APT
Dir::Etc::sourcelist "/dev/null";
Dir::Etc::sourceparts "$work/sources";
Dir::Etc::preferencesparts "$work/preferences";
Dir::State::lists "$work/indexes";
Dir::Cache::pkgcache "";
Dir::Cache::srcpkgcache "";
APT::Update::Error-Mode "any";
#clear APT::Update::Pre-Invoke;
#clear APT::Update::Post-Invoke;
#clear APT::Update::Post-Invoke-Success;
APT
}

function apt_repo_add_system_sources() {
    local recipe="$1" work="$2" source previous
    shift 2
    for source in /etc/apt/sources.list.d/*; do
        [[ -f $source ]] || continue
        case "$source" in *.sources|*.list) ;; *) continue ;; esac
        for previous in "$recipe" "$@"; do
            if [[ ${source##*/} == "$previous".sources || ${source##*/} == "$previous".list ]]; then
                continue 2
            fi
        done
        ln -s -- "$source" "$work/sources/${source##*/}" || return 1
    done
    if [[ -r /etc/apt/sources.list ]]; then
        printf 'Dir::Etc::sourcelist "/etc/apt/sources.list";\n' >> "$repo_apt_config" || return 1
    fi
    apt-get -c "$repo_apt_config" update >&2
}

function apt_repo_candidates() {
    /usr/bin/python3 - "${repo_apt_config:-}" "${repo_download_dir:-}" "$@" <<'PY'
import hashlib
import os
import pwd
import shutil
import sys
from pathlib import Path
from posixpath import normpath
from urllib.parse import unquote, urlsplit

import apt
import apt.progress.base
import apt_pkg

config, download, uri, *names = sys.argv[1:]
if config:
    apt_pkg.read_config_file(apt_pkg.config, config)
source = urlsplit(uri)
prefix = normpath(unquote(source.path or "/")).rstrip("/") + "/"

def from_source(uri):
    candidate = urlsplit(uri)
    return (candidate.scheme == source.scheme and candidate.netloc == source.netloc
            and normpath(unquote(candidate.path)).startswith(prefix))

cache = apt.Cache()
native_arch = apt_pkg.config.find("APT::Architecture")
for name in names:
    if name not in cache:
        continue
    package = cache[name]
    candidates = []
    for version in package.versions:
        if version.policy_priority <= 0 or version.architecture not in (native_arch, "all"):
            continue
        if package.installed and apt_pkg.version_compare(version.version, package.installed.version) < 0:
            continue
        uris = version.uris
        if (uris and all(from_source(uri) for uri in uris)
                and any(origin.trusted and origin.site == (source.hostname or "")
                        for origin in version.origins)):
            candidates.append(version)
    if candidates:
        version = max(candidates, key=lambda version: version.policy_priority)
        if download:
            directory = Path(download) / name
            directory.mkdir()
            sandbox_user = apt_pkg.config.find("APT::Sandbox::User")
            if os.geteuid() == 0 and sandbox_user:
                account = pwd.getpwnam(sandbox_user)
                os.chown(directory, account.pw_uid, account.pw_gid)
            path = version.fetch_binary(str(directory), progress=apt.progress.base.AcquireProgress())
            archive = Path(download) / (name + ".deb")
            shutil.copyfile(path, archive)
            with archive.open("rb") as stream:
                digest = hashlib.file_digest(stream, "sha256").hexdigest()
            if digest != version.record["SHA256"]:
                sys.exit(f"SHA256 verification failed for {name}.")
            print(name, version.version, version.architecture, archive, sep="\t")
        else:
            print(name, version.version, version.architecture, sep="\t")
PY
}

# Append explicit selections to the ones already recorded on the repo package.
# The menu reads from stdin and writes to the terminal, while result arrays
# are populated in the caller's shell for the later APT transaction.
function apt_repo_plan_selection() {
    local recipe="$1" work="$2" mode="$3" uri name label row version arch spec selection previous archive pending
    shift 3
    local -a available=() selected=() requested=("$@")
    local -A offered=() versions=() architectures=() seen=()
    local package_pattern='^[a-z0-9][a-z0-9+.-]+$' version_pattern='^[0-9][a-zA-Z0-9:.+~_-]*$'
    local spec_pattern='^[a-z0-9][a-z0-9+.-]+(:[a-z0-9][a-z0-9-]*)?$'
    for previous in "$recipe" "${replacements[@]}"; do
        if ! pending="$(apt_repo_recorded_selection "$previous")"; then return 1; fi
        local -a recorded=()
        mapfile -t recorded < <(printf '%s\n' "$pending" | tr ' ' '\n')
        for spec in "${recorded[@]}"; do
            [[ $spec ]] || continue
            [[ $spec =~ $spec_pattern ]] || return 1
            [[ ! ${seen[$spec]:-} ]] || continue
            seen["$spec"]=1
            repo_selection+=("$spec")
        done
    done
    if [[ $mode == preserve ]]; then return 0; fi

    {
        read -r uri || return 1
        apt_repo_valid_uri "$uri" || return 1
        while IFS=$'\t' read -r name label || [[ $name ]]; do
            [[ $name && $name != \#* ]] || continue
            if [[ ! $name =~ $package_pattern || $name == "$recipe" || ${offered[$name]+yes} ]]; then
                printf $"Invalid or duplicate package in %s: %s"$'\n' "$repo_manifest" "$name" >&2
                return 1
            fi
            offered[$name]="$label"
            available+=("$name")
        done
    } < "$repo_manifest"
    if (("${#requested[@]}")); then
        available=("${requested[@]}")
        for name in "${available[@]}"; do
            [[ $name =~ $package_pattern && $name != "$recipe" ]] || return 1
        done
    elif [[ ${DISABLE_PROMPTS:-no} == yes || ! -t 0 ]]; then
        printf $"Select packages later with debstall-sh --repo-packages %s [package ...]."$'\n' "$recipe"
        if (("${#available[@]}")); then
            printf $"Packages offered by the recipe: %s"$'\n' "${available[*]}"
        fi
        return 0
    fi
    (("${#available[@]}")) || return 0
    apt-get -c "$repo_apt_config" update >&2 || return 1
    row="$(apt_repo_candidates "$uri" "${available[@]}")" || return 1
    available=()
    while IFS=$'\t' read -r name version arch; do
        [[ $name ]] || continue
        [[ $name =~ $package_pattern && $version =~ $version_pattern && $arch =~ ^[a-z0-9][a-z0-9-]*$ ]] || return 1
        available+=("$name")
        versions["$name"]="$version"
        architectures["$name"]="$arch"
    done <<< "$row"
    if (("${#requested[@]}" == 0)); then
        if (("${#available[@]}" == 0)); then
            printf $"No compatible packages available from %s."$'\n' "$recipe"
            return 0
        fi
        local menu_bold='' menu_choice='' menu_default='' menu_reset=''
        if [[ -t 1 && -z ${NO_COLOR:-} && ${TERM:-} != dumb ]]; then
            menu_bold="${BOLD:-}" menu_choice="${BICyan:-}"
            menu_default="${BIRed:-}" menu_reset="${NC:-}"
        fi
        printf -v label '%b%s%b' "$menu_bold" "$recipe" "$menu_reset"
        printf $"Packages from %s"$'\n' "$label"
        printf '  %b0%b  %s\n' "$menu_default" "$menu_reset" $"Keep only the APT repository"
        for selection in "${!available[@]}"; do
            name="${available[selection]}"
            label="${offered[$name]}"
            [[ ! $label ]] || label="$(gettext -- "$label")"
            printf '  %b%d%b  %b%s%b (%s)%s\n' \
                "$menu_choice" "$((selection + 1))" "$menu_reset" \
                "$menu_bold" "$name" "$menu_reset" "${versions[$name]}" "${label:+ — $label}"
        done
        printf '%b%s%b' "$menu_bold" $"Choose package numbers separated by spaces [0]: " "$menu_reset"
        read -ra selected || return 130
        [[ ${selected[*]} && ${selected[*]} != 0 ]] || return 0
        for selection in "${selected[@]}"; do
            if [[ ! $selection =~ ^[1-9][0-9]{0,5}$ ]] || ((selection > ${#available[@]})); then
                printf $"Invalid package selection: %s"$'\n' "$selection" >&2
                return 1
            fi
            requested+=("${available[selection - 1]}")
        done
    fi
    local other_base other_id other_spec ignored current_members
    current_members="$(package_group_members)" || return 1
    local -A requested_once=() ownership=() permitted_owners=(["$recipe"]=1)
    for previous in "${replacements[@]}"; do permitted_owners["$previous"]=1; done
    while IFS=$'\t' read -r other_base other_id other_spec ignored; do
        [[ ! $other_id ]] || ownership["$other_spec"]="$other_base"
    done <<< "$current_members"
    available=()
    for name in "${requested[@]}"; do
        if [[ ! ${versions[$name]+yes} ]]; then
            printf $"%s is unavailable from the trusted APT repository for %s."$'\n' "$name" "$recipe" >&2
            return 1
        fi
        spec="$name"
        [[ ${architectures[$name]} == all ]] || spec+=":${architectures[$name]}"
        local owner="${ownership[$spec]:-$recipe}"
        if [[ ! ${permitted_owners[$owner]:-} ]]; then
            printf $"%s is already tracked by another Debstall recipe."$'\n' "$name" >&2
            return 1
        fi
        [[ ! ${requested_once[$name]+yes} ]] || continue
        requested_once["$name"]=1
        available+=("$name")
    done
    local repo_download_dir="$work/downloads"
    row="$(apt_repo_candidates "$uri" "${available[@]}")" || return 1
    for name in "${available[@]}"; do
        archive=''
        while IFS=$'\t' read -r pending version arch previous; do
            [[ $pending == "$name" && $version == "${versions[$name]}" && $arch == "${architectures[$name]}" ]] || continue
            archive="$previous"
            break
        done <<< "$row"
        [[ $archive == "$repo_download_dir/"*.deb && -f $archive && ! -L $archive ]] || return 1
        [[ $(dpkg-deb -f "$archive" Package) == "$name" &&
            $(dpkg-deb -f "$archive" Version) == "${versions[$name]}" &&
            $(dpkg-deb -f "$archive" Architecture) == "${architectures[$name]}" ]] || return 1
        spec="$name"
        [[ ${architectures[$name]} == all ]] || spec+=":${architectures[$name]}"
        if [[ ! ${seen[$spec]:-} ]]; then
            repo_selection+=("$spec")
            seen["$spec"]=1
        fi
        repo_archives+=("$archive")
        targets["$spec"]="${versions[$name]}"
    done
}

function apt_repo_apply() {
    local recipe="$1" work="$2" archive="$3" catalog="$4" mode="$5"
    shift 5
    local repo_manifest repo_apt_config plan version actual spec
    local -a repo_selection=() repo_archives=() options=() confirmation=() replacements=()
    local -A targets=()
    version="$(dpkg-deb -f "$archive" Version)" || return 1
    mapfile -t replacements < <(dpkg-deb -f "$archive" Replaces |
        tr ',' '\n' | awk '$1 ~ /^[a-z0-9][a-z0-9+.-]*-repo$/ { print $1 }')
    local workspace_status=0
    apt_repo_workspace "$recipe" "$archive" "$work" || workspace_status=$?
    case "$workspace_status" in
        0) apt_repo_plan_selection "$recipe" "$work" "$mode" "$@" || return $? ;;
        3)
            if [[ $mode == reselect ]]; then
                printf $"No package list from an installed repository recipe named %s."$'\n' "$recipe" >&2
                return 1
            fi
            local recorded previous
            declare -A seen_selection=()
            for previous in "$recipe" "${replacements[@]}"; do
                recorded="$(apt_repo_recorded_selection "$previous")" || return 1
                while read -r spec; do
                    [[ $spec && ! ${seen_selection[$spec]:-} ]] || continue
                    seen_selection["$spec"]=1
                    repo_selection+=("$spec")
                done < <(printf '%s\n' "$recorded" | tr ' ' '\n')
            done
            ;;
        *) return "$workspace_status" ;;
    esac
    if [[ $mode == reselect && ${#repo_archives[@]} == 0 ]]; then return 0; fi
    local selected
    selected="$(IFS=' '; printf '%s' "${repo_selection[*]}")"
    makedebpkg --annotate "$archive" "$recipe" "$recipe" "$catalog" repository "$selected" || return 1
    if (("${#repo_archives[@]}")); then
        apt_repo_add_system_sources "$recipe" "$work" "${replacements[@]}" || return 1
        options=(-c "$repo_apt_config")
    fi
    if (("${#replacements[@]}" == 0)); then options+=(--no-remove); fi
    [[ ${DISABLE_PROMPTS:-no} != yes ]] || confirmation=(-y)
    local installed_version
    installed_version="$(dpkg-query -W -f='${Version}' -- "$recipe" 2>/dev/null)" || installed_version=''
    if [[ $installed_version ]] && repo_version_migration "$installed_version" "$version"; then
        options+=(--allow-downgrades)
    fi
    if ! plan="$(LC_ALL=C apt-get "${options[@]}" -s --reinstall install "$archive" "${repo_archives[@]}")"; then
        printf '%s\n' "$plan" >&2
        return 1
    fi
    apt_repo_check_plan "$plan" "${replacements[@]}" || return 1
    apt-get "${options[@]}" "${confirmation[@]}" --reinstall install "$archive" "${repo_archives[@]}" || return 1

    targets["$recipe"]="$version"
    for spec in "${!targets[@]}"; do
        actual="$(dpkg-query -W -f='${db:Status-Status}\t${Version}' -- "$spec")" || return 1
        if [[ $actual != installed$'\t'"${targets[$spec]}" ]]; then
            printf $"Could not confirm installation of %s=%s."$'\n' "$spec" "${targets[$spec]}" >&2
            return 1
        fi
    done
    actual="$(dpkg-query -W -f='${X-Debstall-Selected-Packages}' -- "$recipe")" || return 1
    [[ $actual == "$selected" ]] || return 1

    # Cache only the .deb itself so selection can be changed without rebuilding
    # a local recipe. dpkg remains the authority for the active selection.
    install -Dm644 -- "$archive" "/var/cache/debstall/$recipe/$version/$recipe.deb" || return 1
    if grep -Eqs '^_upgrade=(false|"false")$' "$METADIR/$recipe"; then
        apt-mark hold "$recipe" || return 1
    fi
    local base id binary recorded_version arch previous
    local -A replaced=(["$recipe"]=1)
    for previous in "${replacements[@]}"; do
        if ! dpkg-query -W -f='${db:Status-Status}' -- "$previous" 2>/dev/null | grep -Fxq installed; then
            replaced["$previous"]=1
        fi
    done
    while IFS=$'\t' read -r base id binary recorded_version arch; do
        [[ ${replaced[$base]:-} ]] || continue
        rm -f -- "$METADIR/$id" || return 1
    done < <(package_group_metadata)
}

function apt_repo_select_packages() (
    local recipe="$1" version catalog work cached archive
    shift
    [[ $recipe =~ ^[a-z0-9][a-z0-9+.-]*-repo$ ]] || return 1
    version="$(dpkg-query -W -f='${db:Status-Status}|${Version}' -- "$recipe" 2>/dev/null)" || version=''
    if [[ $version != installed\|* ]]; then
        printf $"No package list from an installed repository recipe named %s."$'\n' "$recipe" >&2
        return 1
    fi
    version="${version#*|}"
    [[ $version =~ ^[0-9][a-zA-Z0-9:.+~_-]*$ ]] || return 1
    catalog="$(dpkg-query -W -f='${X-Debstall-Catalog}' -- "$recipe")" || return 1
    cached="/var/cache/debstall/$recipe/$version/$recipe.deb"
    if [[ ! -f $cached || -L $cached ]]; then
        printf 'The .deb for %s is missing from the Debstall cache. Reinstall its recipe before changing the selection.\n' "$recipe" >&2
        return 1
    fi
    work="$(mktemp -d /tmp/debstall-repo.XXXXXXXX)" || return 1
    trap 'rm -rf -- "$work"' EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
    chmod 755 "$work" || return 1
    archive="$work/$recipe.deb"
    install -m644 -- "$cached" "$archive" || return 1
    apt_repo_apply "$recipe" "$work/apt" "$archive" "$catalog" reselect "$@"
)
