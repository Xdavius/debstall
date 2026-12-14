#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function decl_scriptvars() {
    local _distros _vars _archs _sums distros \
        vars="source depends makedepends optdepends pacdeps checkdepends provides conflicts breaks replaces enhances recommends suggests makeconflicts checkconflicts" \
        archs="amd64 x86_64 arm64 aarch64 armel arm armhf armv7h i386 i686 ppc64el riscv64 s390x" \
        sums="b2 sha512 sha384 sha256 sha224 sha1 md5"
    recipe_vars=(pkgbase pkgname multiarch autodepends coinstallable private_libdirs repology pkgver git_pkgver epoch source_url source depends makedepends checkdepends conflicts
        breaks replaces gives pkgdesc hash optdepends arch maintainer pacdeps NOBUILDDEP provides incompatible
        compatible srcdir url backup pkgrel mask pac_functions pac_func_arr repo priority noextract nosubmodules license
        bwrapenv safeenv external_connection enhances recommends suggests custom_fields makeconflicts checkconflicts bugs limit_kver
        apt_repo_url apt_repo_key apt_repo_suite apt_repo_components apt_repo_packages debian_version debian_source_package)
    mapfile -t distros < <(awk -F ',' -v current_date="$(date +'%Y-%m-%d')" '
      BEGIN {
        is_first = 1
      }
      $3 == "series" {
        if (is_first) {
          print "ubuntu"
          is_first = 0
        } else {
          print "devel\ndebian"
        }
        next
      }
      NR > 1 && (($6 > current_date) || ($7 > current_date) || ($6 == "")) &&
      ($4 <= current_date) && $3 != "experimental" && $3 != "rc-buggy" {
        print $3
      }' /usr/share/distro-info/{ubuntu,debian}.csv)
    export DEBSTALL_KNOWN_DISTROS=("${distros[@]}")
    eval "DEBSTALL_KNOWN_ARCH=(${archs}) DEBSTALL_KNOWN_SUMS=(${sums})"
    distros="${distros[*]}"
    _distros="{${distros// /,}}" _vars="{${vars// /,}}" _archs="{${archs// /,}}" _sums="{${sums// /,}}"
    eval "recipe_vars+=(${_vars}_${_distros} ${_vars}_${_archs} ${_vars}_${_distros}_${_archs} ${_sums}sums ${_sums}sums_${_distros} ${_sums}sums_${_archs} ${_sums}sums_${_distros}_${_archs} gives_${_distros} gives_${_archs} gives_${_distros}_${_archs})"
}

function cleanup() {
    if [[ -n ${PACDIR} ]]; then
        sudo rm -f "${PACDIR}-srcinfo-access-"*
        if [[ -n ${KEEP} && -n ${pacname} ]]; then
            sudo rm -rf "${PACDIR}-keep/${pacname}"
            mkdir -p "${PACDIR}-keep/${pacname}"
            #shellcheck disable=SC2153
            sudo mv "${PACDIR}/${PACKAGE}.pacscript" "${PACDIR}-keep/${pacname}"
            sudo mv "${PACDIR}/${PACKAGE}.SRCINFO" "${PACDIR}-keep/${pacname}/.SRCINFO"
            sudo mv "${PACDIR}/${pacname}~${pkgver}" "${PACDIR}-keep/${pacname}"
        fi
        if [[ -n ${pacname} ]]; then
            if [[ -f "${PACDIR}-pacdeps-${pacname}" ]]; then
                sudo rm -rf "${PACDIR}-pacdeps-${pacname}"
            else
                sudo rm -rf "${PACDIR}/"*
            fi
            sudo rm -rf "${STAGEDIR:?}/${pacname}"
            for i in "deps" "gives" "missing-deps" "not-satisfied-deps" "suggested-optdeps" "missing-optdeps" "not-satisfied-optdeps" "already-installed-optdeps" "selectopts-optdeps" "needed-builddepends" "missing-builddepends" "unsatisfied-builddepends" "needed-checkdepends" "missing-checkdepends" "unsatisfied-checkdepends"; do
                if [[ -f "${PACDIR}-${i}-${pacname}" ]]; then
                    sudo rm -rf "${PACDIR}-${i}-${pacname}"
                fi
            done
        fi
        [[ -n ${pkgbase} ]] && sudo rm -rf "${PACDIR}-selectopts-pkgbase-${pkgbase}" "${PACDIR}-no-download-${pkgbase}"
        # shellcheck disable=SC2153
        [[ -n ${STAGEDIR} && -n ${PACKAGE} ]] && sudo rm -rf "${STAGEDIR}/${pacname:-$PACKAGE}"*
        [[ -n ${pacfile} ]] && sudo rm -f "${pacfile}"
        [[ -n ${srcinfile} ]] && sudo rm -f "${srcinfile}"
        [[ -n ${bwrapenv} ]] && sudo rm -f "${bwrapenv}"
        [[ -n ${safeenv} ]] && sudo rm -f "${safeenv}"
    fi
    local compg
    mapfile -t compg < <(compgen -v "srcinfo_")
    unset "${recipe_vars[@]}" "${compg[@]}" srcinfo_access globase global 2> /dev/null
    unset -f pre_install pre_upgrade pre_remove post_install post_upgrade post_remove prepare build check package 2> /dev/null
}

function check_url() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    if [[ ${1} == "file://"* ]]; then
        if ! [[ -f ${1/"file://"/} ]]; then
            { ignore_stack=true; return 1; }
        fi
    else
        local http_code="$(curl --location -o /dev/null -s --head --write-out '%{http_code}\n' -- "${1}")"
        case "${http_code}" in
            000)
                if [[ ${1} == *"packagelist" ]]; then
                    fancy_message error $"Packagelist not found"
                    suggested_solution $"Confirm that '%b' exists" "${UGreen}$1${NC}"
                else
                    fancy_message error $"Failed to download file, check your connection"
                fi
                error_log 1 "get ${PACKAGE} pacscript"
                { ignore_stack=true; return 1; }
                ;;
            404)
                fancy_message error $"The URL cannot be found"
                suggested_solution $"Confirm that '%b' exists" "${UGreen}$1${NC}"
                { ignore_stack=true; return 1; }
                ;;
            200 | 301 | 302)
                return 0
                ;;
            *)
                fancy_message error $"Failed with http code %s" "${http_code}"
                suggested_solution $"Confirm that '%b' is accessible" "${UGreen}$1${NC}"
                { ignore_stack=true; return 1; }
                ;;
        esac
    fi
}

function has_command() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    if [[ -x $(command -v "$1" 2> /dev/null) ]]; then
        return 0
    else
        { ignore_stack=true; return 1; }
    fi
}

function download() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local src="$1" out="${2:-${src##*/}}"
    if [[ $DEBSTALL_DOWNLOADER != "payload" ]]; then
        sudo rm -f "${out:?}"
    fi
    if [[ -z $DEBSTALL_DOWNLOADER || -f "${PACDIR}-pacdeps-$PACKAGE" ]]; then
        if has_command axel; then
            DEBSTALL_DOWNLOADER=axel
        elif has_command wget; then
            DEBSTALL_DOWNLOADER=wget
        else
            DEBSTALL_DOWNLOADER=curl
        fi
    fi
    ${DEBSTALL_VERBOSE} && [[ ${DEBSTALL_DOWNLOADER} != "verbose-"* ]] && DEBSTALL_DOWNLOADER="verbose-${DEBSTALL_DOWNLOADER}"

    case "$DEBSTALL_DOWNLOADER" in
        verbose-axel)
            axel -ao "$out" "$src" || { ignore_stack=true; return 1; }
            ;;
        axel)
            axel -a -q -o "$out" "$src" || { ignore_stack=true; return 1; }
            ;;
        verbose-curl)
            curl -L -# -o "$out" "$src" || { ignore_stack=true; return 1; }
            ;;
        curl)
            curl -sSL -o "$out" "$src" || { ignore_stack=true; return 1; }
            ;;
        verbose-wget)
            wget -q --show-progress --progress=bar:force -O "$out" -- "$src" 2>&1 || { ignore_stack=true; return 1; }
            ;;
        payload) ;;
        wget | *)
            wget -q -O "$out" -- "$src" 2>&1 || { ignore_stack=true; return 1; }
            ;;
    esac
}

function recipe_dependency_url() {
    local request="$1" name catalog
    name="${request%%@*}"
    name="${name%%:*}"
    [[ $name =~ ^[a-z0-9][a-z0-9+.-]*$ ]] || return 1
    if [[ $request == *@* ]]; then
        catalog="${request#*@}"
    else
        catalog=https://raw.githubusercontent.com/pacstall/pacstall-programs/master
    fi
    [[ $catalog =~ ^https?://[[:alnum:].:-]+/[-a-zA-Z0-9._:/~+%]*$ ]] || return 1
    local url="${catalog%/}/packages/$name/$name.pacscript"
    curl -fsSLI -- "$url" >/dev/null || return 1
    printf '%s\n' "$url"
}

function recipe_dependency_exists() {
    recipe_dependency_url "$1" >/dev/null
}

function install_recipe_dependency() {
    local request="${*: -1}" name child_workspace
    name="${request%%@*}"
    name="${name%%:*}"
    [[ ${DEBSTALL_IN_CLEAN_BUILD:-} == 1 && $name =~ ^[a-z0-9][a-z0-9+.-]*$ ]] || return 1
    [[ ${BUILD_RECIPE_CHAIN:-:}$PACKAGE: != *:"$name":* ]] || {
        printf 'Circular build recipe dependency: %s\n' "$name" >&2
        return 1
    }
    child_workspace="$(mktemp -d "$BUILD_WORK/dependency.XXXXXXXX")" || return 1
    BUILD_DEPENDENCY_METADATA="$METADIR" BUILD_RECIPE_CHAIN="${BUILD_RECIPE_CHAIN:-:}$PACKAGE:" \
        bash "$SCRIPTDIR/recipe-worker.sh" "$SCRIPTDIR" "$child_workspace" dependency "$request"
}

function recipe_installed_version() {
    sed -nE 's/^_version="([^"]*)"$/\1/p' "$METADIR/$1"
}

function is_package_installed() {
    if [[ ${RECIPE_WORKER_MODE:-} == host ]]; then
        if is_apt_package_installed "${gives:-$1}"; then return 0; fi
    elif [[ -f $METADIR/$1 ]]; then
        return 0
    fi
    ignore_stack=true
    return 1
}

function is_apt_package_installed() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local precheck="${1}" status pkg_split
    # break out into ([0]=name [1]=compare [2]=version) if constraints present
    case "${precheck}" in
        *"<="*) pkg_split=("${precheck%%<=*}" "le" "${precheck##*<=}") ;;
        *">="*) pkg_split=("${precheck%%>=*}" "ge" "${precheck##*>=}") ;;
        *"="*) pkg_split=("${precheck%%=*}" "eq" "${precheck##*=}") ;;
        *"<"*) pkg_split=("${precheck%%<*}" "lt" "${precheck##*<}") ;;
        *">"*) pkg_split=("${precheck%%>*}" "gt" "${precheck##*>}") ;;
        *) pkg_split=("${precheck}") ;;
    esac
    # record ([0]=installed [1]=version) if present
    mapfile -t status < <(dpkg-query -W --showformat='${db:Status-Status}\n${Version}' "${pkg_split[0]}" 2> /dev/null)
    if [[ ${status[0]} == "installed" ]]; then
        if [[ -n "${pkg_split[1]}" ]]; then
            if ! dpkg --compare-versions "${status[1]}" "${pkg_split[1]}" "${pkg_split[2]}"; then
                { ignore_stack=true; return 1; }
            fi
        fi
        return 0
    else
        { ignore_stack=true; return 1; }
    fi
}

function is_array() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    if [[ ${!1@a} == *a* ]]; then
        return 0
    else
        { ignore_stack=true; return 1; }
    fi
}

function is_function() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    if declare -F "${1}" &> /dev/null; then
        return 0
    else
        { ignore_stack=true; return 1; }
    fi
}

function array.contains() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local check
    local -n arra="${1:?No array passed to array.contains}"
    local input="${2:?No input given to array.contains}"
    for check in "${arra[@]}"; do
        if [[ ${check} == "${input}" ]]; then
            return 0
        fi
    done
    { ignore_stack=true; return 1; }
}

function tracked_recipe_names() {
    local record
    for record in "$METADIR/"*; do
        [[ ! -f $record || -L $record ]] || printf '%s\n' "${record##*/}"
    done
}

function getMasks() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local pkgs pkg
    local -n masks="${1}"
    mapfile -t pkgs < <(tracked_recipe_names 2> /dev/null)
    if ((${#pkgs[@]} == 0)); then
        return 0
    fi
    for pkg in "${pkgs[@]}"; do
        source "${METADIR}/${pkg}"
        if [[ -n ${_mask[*]} ]]; then
            masks+=("${_mask[@]}")
        fi
        unset _pacstall_depends _pacdeps _name _version _install_date _date _homepage _gives _remoterepo _remotebranch _mask _upgrade 2> /dev/null
    done
}

function getMasks_offending_pkg() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local the_name="${1}" pkgs
    mapfile -t pkgs < <(tracked_recipe_names)
    if ((${#pkgs[@]} == 0)); then
        return 0
    fi
    for pkg in "${pkgs[@]}"; do
        source "${METADIR}/${pkg}"
        if [[ -n ${_mask[*]} ]]; then
            if array.contains _mask "${the_name}"; then
                echo "${pkg}"
                return 0
            fi
        fi
        unset _pacstall_depends _pacdeps _name _version _install_date _date _homepage _gives _remoterepo _remotebranch _mask _upgrade 2> /dev/null
    done
    { ignore_stack=true; return 1; }
}

function apt_update() {
    # run sudo apt update if it's been more than a week
    eval "$(apt-config shell State Dir::State)"
    eval "$(apt-config shell List Dir::State::Lists)"
    [[ -z "$(find -H "/${State}/${List}" -maxdepth 0 -mtime -7)" ]] && sudo apt-get update -qq --allow-releaseinfo-change
    unset State List
}
