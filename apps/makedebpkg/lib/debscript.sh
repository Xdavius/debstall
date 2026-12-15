#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

# The declarative grammar uses quoted strings, booleans and arrays of strings.
# Parse data directly into variables. Recipe contents are never sourced.
debscript_error() {
    printf 'makedebpkg: %s: %s\n' "$debscript_file" "$*" >&2
    return 1
}

debscript_space() {
    while :; do
        debscript_input="${debscript_input#"${debscript_input%%[!$' \t\r\n']*}"}"
        [[ $debscript_input == \#* ]] || break
        debscript_input="${debscript_input#*$'\n'}"
    done
}

debscript_string() {
    local quote="${debscript_input:0:1}" char escaped
    [[ $quote == '"' || $quote == "'" ]] || { debscript_error 'Expected a quoted string'; return 1; }
    debscript_input="${debscript_input:1}"
    debscript_value=''
    while [[ $debscript_input ]]; do
        char="${debscript_input:0:1}"
        debscript_input="${debscript_input:1}"
        if [[ $char == "$quote" ]]; then return 0; fi
        [[ $char != $'\n' && $char != $'\r' ]] || { debscript_error 'Multiline strings are unsupported'; return 1; }
        if [[ $quote == '"' && $char == \\ ]]; then
            escaped="${debscript_input:0:1}"
            debscript_input="${debscript_input:1}"
            case "$escaped" in
                '"'|\\) char="$escaped" ;;
                b) char=$'\b' ;;
                t) char=$'\t' ;;
                n) char=$'\n' ;;
                f) char=$'\f' ;;
                r) char=$'\r' ;;
                *) debscript_error "Unsupported string escape: \\$escaped"; return 1 ;;
            esac
        fi
        debscript_value+="$char"
    done
    debscript_error 'Unterminated string'
}

read_debscript() {
    local debscript_file="$1" debscript_input debscript_value key expected value name resolved
    local identifier='^([a-z_]+)[[:blank:]]*='
    local -A seen=()
    local -a values=()
    debscript_pkgbase='' debscript_pkgnames=()
    debscript_source='' debscript_from='' debscript_branch='' debscript_type=''
    debscript_tag='' debscript_buildsystem='' debscript_sourcedir='.'
    debscript_target=all debian_backports=false clean_build_on_disk=false
    debscript_arch=() debian_source_patches=() debian_runtime=() pacdeps=() pacbuilddeps=()
    makedepends=() depends=()
    pkgdesc='' url='' license=() maintainer=() repology=()
    provides=() conflicts=() breaks=() replaces=() recommends=() suggests=() enhances=()
    debscript_dkms_name='' debscript_dkms_config='' debscript_files=() debscript_local_files=()
    debscript_dkms_sources=()
    debscript_input="$(cat -- "$debscript_file")" || return 1
    debscript_input+=$'\n'
    while :; do
        debscript_space
        [[ $debscript_input ]] || break
        [[ $debscript_input =~ $identifier ]] || { debscript_error 'Expected field = value'; return 1; }
        key="${BASH_REMATCH[1]}"
        debscript_input="${debscript_input:${#BASH_REMATCH[0]}}"
        [[ ! ${seen[$key]:-} ]] || { debscript_error "Duplicate field: $key"; return 1; }
        seen[$key]=1
        case "$key" in
            pkgname) expected=names ;;
            pkgbase|pkgdesc|url|source|from|branch|tag|buildsystem|sourcedir|target|type|dkms_name|dkms_config) expected=string ;;
            debian_backports|clean_build_on_disk) expected=boolean ;;
            arch|patches|pacdeps|pacbuilddeps|makedepends|depends|files|local_files|dkms_sources|license|maintainer|repology|provides|conflicts|breaks|replaces|recommends|suggests|enhances) expected=array ;;
            *) debscript_error "Unknown field: $key"; return 1 ;;
        esac
        debscript_input="${debscript_input#"${debscript_input%%[!$' \t']*}"}"
        if [[ $expected == names ]]; then
            expected=string
            if [[ $debscript_input == \[* ]]; then expected=array; fi
        fi
        values=()
        case "$expected" in
            string)
                debscript_string || return 1
                [[ $debscript_value ]] || { debscript_error "$key must be nonempty"; return 1; }
                values=("$debscript_value")
                ;;
            boolean)
                case "$debscript_input" in
                    true*) values=(true); debscript_input="${debscript_input:4}" ;;
                    false*) values=(false); debscript_input="${debscript_input:5}" ;;
                    *) debscript_error "$key must be a boolean"; return 1 ;;
                esac
                ;;
            array)
                [[ $debscript_input == \[* ]] || { debscript_error "$key must be an array"; return 1; }
                debscript_input="${debscript_input:1}"
                debscript_space
                while [[ $debscript_input != \]* ]]; do
                    debscript_string || return 1
                    [[ $debscript_value ]] || { debscript_error "$key entries must be nonempty"; return 1; }
                    for value in "${values[@]}"; do
                        [[ $value != "$debscript_value" ]] || { debscript_error "Duplicate entry in $key"; return 1; }
                    done
                    values+=("$debscript_value")
                    debscript_space
                    [[ $debscript_input != \]* ]] || break
                    [[ $debscript_input == ,* ]] || { debscript_error "Expected comma in $key"; return 1; }
                    debscript_input="${debscript_input:1}"
                    debscript_space
                done
                debscript_input="${debscript_input:1}"
                ;;
        esac
        case "$key" in
            pkgname) debscript_pkgnames=("${values[@]}") ;;
            pkgbase) debscript_pkgbase="${values[0]}" ;;
            pkgdesc|url) printf -v "$key" '%s' "${values[0]}" ;;
            license|maintainer|repology|provides|conflicts|breaks|replaces|recommends|suggests|enhances)
                local -n entries="$key"
                entries=("${values[@]}")
                unset -n entries
                ;;
            source) debscript_source="${values[0]}" ;;
            from) debscript_from="${values[0]}" ;;
            branch) debscript_branch="${values[0]}" ;;
            tag) debscript_tag="${values[0]}" ;;
            buildsystem) debscript_buildsystem="${values[0]}" ;;
            sourcedir) debscript_sourcedir="${values[0]}" ;;
            target) debscript_target="${values[0]}" ;;
            type) debscript_type="${values[0]}" ;;
            arch) debscript_arch=("${values[@]}") ;;
            patches) debian_source_patches=("${values[@]}") ;;
            pacdeps) pacdeps=("${values[@]}") ;;
            pacbuilddeps) pacbuilddeps=("${values[@]}") ;;
            makedepends) makedepends=("${values[@]}") ;;
            depends) depends=("${values[@]}") ;;
            dkms_name) debscript_dkms_name="${values[0]}" ;;
            dkms_config) debscript_dkms_config="${values[0]}" ;;
            files) debscript_files=("${values[@]}") ;;
            local_files) debscript_local_files=("${values[@]}") ;;
            dkms_sources) debscript_dkms_sources=("${values[@]}") ;;
            debian_backports) debian_backports="${values[0]}" ;;
            clean_build_on_disk) clean_build_on_disk="${values[0]}" ;;
        esac
        debscript_input="${debscript_input#"${debscript_input%%[!$' \t\r']*}"}"
        [[ $debscript_input == $'\n'* || $debscript_input == \#* ]] || {
            debscript_error "Unexpected content after $key"; return 1
        }
    done
    [[ $debscript_source ]] || { debscript_error 'source is required'; return 1; }
    local suite='^[a-z][a-z0-9-]*$' package='^[a-z0-9][a-z0-9+.-]*$'
    [[ ! ${seen[pkgname]:-} || ${#debscript_pkgnames[@]} -gt 0 ]] || { debscript_error 'pkgname must be nonempty'; return 1; }
    for value in "${debscript_pkgnames[@]}"; do
        [[ $value =~ $package ]] || { debscript_error "Invalid pkgname: $value"; return 1; }
    done
    if [[ ! $debscript_pkgbase ]]; then
        ((${#debscript_pkgnames[@]} <= 1)) || { debscript_error 'Split recipes require pkgbase'; return 1; }
        debscript_pkgbase="${debscript_pkgnames[0]:-${debscript_file##*/}}"
        debscript_pkgbase="${debscript_pkgbase%.debscript}"
    fi
    [[ $debscript_pkgbase =~ $package ]] || { debscript_error 'Invalid pkgbase'; return 1; }
    debian_runtime=("${debscript_pkgnames[@]}")
    local homepage='^https?://[^[:space:]]+$'
    [[ $pkgdesc != $'\n'* && $pkgdesc != *$'\r'* ]] || { debscript_error 'pkgdesc must start with a short description'; return 1; }
    [[ ! $url || $url =~ $homepage ]] || { debscript_error 'url must be an HTTP(S) URL'; return 1; }
    for value in "$url" "${maintainer[@]}" "${license[@]}" "${repology[@]}"; do
        [[ $value != *[$'\r\n']* ]] || { debscript_error 'Metadata must contain one line per entry'; return 1; }
    done
    local address='^[^<>]+ <[^<>[:space:]]+@[^<>[:space:]]+>$'
    for value in "${maintainer[@]}"; do
        [[ $value =~ $address ]] || { debscript_error 'maintainer entries must use Name <email>'; return 1; }
    done
    local directory="${debscript_file%/*}"
    if [[ $debscript_from == git ]]; then
        [[ $debscript_source == https://?*/* ]] || { debscript_error 'Git source requires an HTTPS URL'; return 1; }
    elif [[ $debscript_source == *.dsc ]]; then
        [[ ! $debscript_from ]] || { debscript_error 'Omit from for an explicit .dsc'; return 1; }
        case "$debscript_source" in
            http://?*/*|https://?*/*) ;;
            *://*) debscript_error 'Remote .dsc requires an HTTP(S) URL'; return 1 ;;
            *)
                resolved="$(realpath -e -- "$directory/$debscript_source")" || return 1
                [[ $debscript_source != /* && $resolved == "$directory/"* && -f $resolved ]] || {
                    debscript_error 'Local .dsc must be a file inside the recipe directory'; return 1
                }
                ;;
        esac
    else
        [[ $debscript_source =~ $package && $debscript_from =~ $suite ]] || {
            debscript_error 'A Debian source name requires from = "<suite>"'; return 1
        }
    fi
    [[ ! $debscript_branch || $debscript_from == git ]] || { debscript_error 'branch requires from = "git"'; return 1; }
    [[ ! $debscript_type || ( $debscript_type == dkms && $debscript_from == git ) ]] || {
        debscript_error 'Only type = "dkms" with a Git source is supported'; return 1
    }
    [[ ! $debscript_tag || ( $debscript_from == git && ! $debscript_branch ) ]] || {
        debscript_error 'tag requires a Git source and excludes branch'; return 1
    }
    if [[ $debscript_tag ]]; then
        git check-ref-format "refs/tags/$debscript_tag" >/dev/null || { debscript_error 'Invalid Git tag'; return 1; }
    fi
    case "$debscript_buildsystem" in
        '') ;;
        cargo|auto) [[ $debscript_from == git && ! $debscript_type ]] || { debscript_error 'Cargo requires a Git source without type'; return 1; } ;;
        *) debscript_error 'Supported Git build systems are cargo and auto'; return 1 ;;
    esac
    if [[ $debscript_buildsystem ]]; then
        ((${#debscript_pkgnames[@]} <= 1)) || { debscript_error 'Cargo produces one binary package'; return 1; }
        for value in "${debscript_arch[@]}"; do
            [[ $value != all ]] || { debscript_error 'Cargo binaries require a native architecture'; return 1; }
        done
    fi
    [[ ! ${seen[sourcedir]:-} || ( $debscript_from == git && ! $debscript_type ) ]] || {
        debscript_error 'sourcedir requires an ordinary Git build'; return 1
    }
    [[ $debscript_sourcedir =~ ^[a-zA-Z0-9._+/-]+$ && $debscript_sourcedir != /* && /$debscript_sourcedir/ != */../* ]] || {
        debscript_error 'sourcedir must remain inside the Git tree'; return 1
    }
    if [[ $debscript_dkms_name || $debscript_dkms_config || ${seen[dkms_sources]:-} ]]; then
        [[ $debscript_type == dkms ]] || { debscript_error 'DKMS settings require type = "dkms"'; return 1; }
    fi
    if [[ ${seen[files]:-} || ${seen[local_files]:-} ]]; then
        [[ $debscript_from == git && ( $debscript_type == dkms || $debscript_buildsystem ) ]] || {
            debscript_error 'File mappings require a Git build'; return 1
        }
    fi
    local source_path='^[a-zA-Z0-9._+][a-zA-Z0-9._+/-]*$'
    for value in "${debscript_dkms_sources[@]}"; do
        [[ $value =~ $source_path && /$value/ != */../* ]] || {
            debscript_error "Invalid dkms_sources path: $value"; return 1
        }
    done
    [[ ! $debscript_dkms_name || $debscript_dkms_name =~ $package ]] || {
        debscript_error 'Invalid dkms_name'; return 1
    }
    if [[ $debscript_dkms_config ]]; then
        [[ $debscript_dkms_config != /* && /$debscript_dkms_config/ != */../* ]] || {
            debscript_error 'dkms_config must stay inside the Git sources'; return 1
        }
    fi
    local mapping origin destination file_pattern='^[a-zA-Z0-9._+][a-zA-Z0-9._+/-]*:/[a-zA-Z0-9._+/-]+$'
    for mapping in "${debscript_files[@]}" "${debscript_local_files[@]}"; do
        [[ $mapping =~ $file_pattern ]] || { debscript_error 'files requires source:/absolute/destination'; return 1; }
        origin="${mapping%%:*}"
        destination="${mapping#*:}"
        [[ /$origin/ != */../* && $destination/ != */../* && $destination != */ && $destination != /DEBIAN/* ]] || {
            debscript_error "Invalid file mapping: $mapping"; return 1
        }
    done
    for mapping in "${debscript_local_files[@]}"; do
        origin="${mapping%%:*}"
        resolved="$(realpath -e -- "$directory/$origin")" || return 1
        [[ $resolved == "$directory/"* && -f $resolved ]] || {
            debscript_error "local_files source must stay inside the recipe directory: $origin"; return 1
        }
    done
    if [[ $debscript_type == dkms && ${#debian_runtime[@]} -gt 1 ]]; then
        debscript_error 'A DKMS recipe produces one binary package'; return 1
    fi
    if [[ $debscript_branch ]]; then
        git check-ref-format --branch "$debscript_branch" >/dev/null 2>&1 || {
            debscript_error 'Invalid Git branch'; return 1
        }
    fi
    local dependency='[a-z0-9][a-z0-9+.-]*(:[a-z0-9][a-z0-9-]*)?([[:blank:]]+\((<<|<=|=|>=|>>)[[:blank:]]+[0-9A-Za-z.+:~_-]+\))?'
    local relationship
    local compact='[a-z0-9][a-z0-9+.-]*(:[a-z0-9][a-z0-9-]*)?((<=|>=|=|<|>)[0-9A-Za-z.+:~_-]+)?'
    relationship="^($dependency|$compact)([[:blank:]]*\|[[:blank:]]*($dependency|$compact))*$"
    for value in "${makedepends[@]}" "${depends[@]}" "${provides[@]}" "${conflicts[@]}" "${breaks[@]}" "${replaces[@]}" "${recommends[@]}" "${suggests[@]}" "${enhances[@]}"; do
        [[ $value =~ $relationship ]] || { debscript_error "Invalid dependency relation: $value"; return 1; }
    done
    [[ $debscript_target =~ $suite ]] || { debscript_error 'Invalid target suite'; return 1; }
    for value in "${debscript_arch[@]}"; do
        [[ $value == amd64 || $value == i386 || $value == all || $value == any ]] || { debscript_error "Unsupported architecture: $value"; return 1; }
    done
    [[ ! ${seen[arch]:-} || ${#debscript_arch[@]} -gt 0 ]] || { debscript_error 'arch must be nonempty'; return 1; }
    for value in "${debian_runtime[@]}"; do
        [[ $value =~ $package ]] || { debscript_error "Invalid binary package name: $value"; return 1; }
    done
    for key in debian_source_patches pacdeps pacbuilddeps; do
        local -n paths="$key"
        for name in "${paths[@]}"; do
            resolved="$(realpath -e -- "$directory/$name")" || return 1
            [[ $name != /* && $resolved == "$directory/"* && -f $resolved ]] || {
                debscript_error "Path must be a file inside the recipe directory: $name"; return 1
            }
            [[ $key == debian_source_patches || $name == *.pacscript ]] || {
                debscript_error 'Prerequisites currently require .pacscript files'; return 1
            }
        done
        unset -n paths
    done
}

write_debscript_recipe() {
    local name names_explicit=false
    printf 'pkgbase=%q\npkgname=(' "$debscript_pkgbase"
    if ((${#debscript_pkgnames[@]})); then
        names_explicit=true
        printf '%q ' "${debscript_pkgnames[@]}"
    else
        printf '%q' "$debscript_pkgbase"
    fi
    printf ')\ndebscript_names_explicit=%s\n' "$names_explicit"
    for name in pkgdesc url debscript_source debscript_from debscript_branch debscript_tag debscript_buildsystem debscript_sourcedir debscript_type debscript_dkms_name debscript_dkms_config debian_backports clean_build_on_disk; do
        printf '%s=%q\n' "$name" "${!name}"
    done
    for name in license maintainer repology provides conflicts breaks replaces recommends suggests enhances debian_source_patches debian_runtime pacdeps pacbuilddeps makedepends depends debscript_files debscript_local_files debscript_dkms_sources; do
        local -n entries="$name"
        printf '%s=(' "$name"
        if ((${#entries[@]})); then printf '%q ' "${entries[@]}"; fi
        printf ')\n'
        unset -n entries
    done
    printf 'arch=('
    if ((${#debscript_arch[@]})); then
        printf '%q ' "${debscript_arch[@]}"
    else
        printf '"$target_arch"'
    fi
    printf ')\n'
    printf 'compatible=('
    if [[ $debscript_target != all ]]; then printf '%q' "debian:$debscript_target"; fi
    printf ')\n'
}
