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
        apt_repo_url apt_repo_key apt_repo_suite apt_repo_components apt_repo_packages
        debian_version debian_source_package)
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
            sudo rm -rf "${STAGEDIR:-/usr/src/debstall}/${pacname}"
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

# Checks if a command is available.
# Plain "command -v" succeeds if the argument is in PATH, even if not executable.
function has_command() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    if [[ -x $(command -v "$1" 2> /dev/null) ]]; then
        return 0
    else
        { ignore_stack=true; return 1; }
    fi
}

# use axel if available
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

# Return 0 if exists, 1 if not
function is_package_installed() {
    python3 -IB "$SCRIPTDIR/libdebstall/inventory_adapter.py" has-name "$METADIR" "$1"
}

# Returns 0 if exists, 1 if not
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

function getMasks() {
    local -n masks="$1"
    local mask_output
    mask_output="$(python3 -IB "$SCRIPTDIR/libdebstall/inventory_adapter.py" masks "$METADIR")" || return 1
    if [[ -n $mask_output ]]; then
        local -a entries
        mapfile -t entries <<< "$mask_output"
        masks+=("${entries[@]}")
    fi
}

function getMasks_offending_pkg() {
    python3 -IB "$SCRIPTDIR/libdebstall/inventory_adapter.py" mask-owner "$METADIR" "$1"
}

function apt_update() {
    local lists
    lists="$(/usr/bin/python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" apt-lists-path)" || return 1
    if [[ -z $(find -H "$lists" -maxdepth 0 -mtime -7) ]]; then
        refresh_apt_indexes
    fi
}

function refresh_apt_indexes() {
    local -a privilege=()
    ((EUID == 0)) || privilege=(sudo)
    "${privilege[@]}" /usr/bin/python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" apt-update "$@"
}

function apt_package_transaction() {
    local intent="$1" interaction=interactive
    shift
    [[ ${DISABLE_PROMPTS:-no} != yes ]] || interaction=automatic
    /usr/bin/python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" apt-transaction \
        "$intent" "$interaction" "$METADIR" "$@"
}

function apt_maintenance_remove() {
    /usr/bin/python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" apt-maintenance-remove "$@"
}

function apt_host_artifact() {
    /usr/bin/python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" apt-host-artifact "$@"
}


function run_host_recipe() (
    # shellcheck source=./misc/scripts/package-base.sh
    source "$SCRIPTDIR/scripts/package-base.sh"
)

function recipe_dependency_exists() {
    if [[ ${DEBSTALL_IN_CLEAN_BUILD:-} == 1 ]]; then
        bash "$SCRIPTDIR/scripts/recipe-worker.sh" find "$1"
    else
        (unset UPGRADE; export SEARCH="$1"; source "$SCRIPTDIR/scripts/search.sh")
    fi
}

function install_recipe_dependency() {
    if [[ ${DEBSTALL_IN_CLEAN_BUILD:-} == 1 ]]; then
        bash "$SCRIPTDIR/scripts/recipe-worker.sh" dependency "${@: -1}"
    else
        (unset UPGRADE; install_recipe_request "${@: -1}")
    fi
}

function recipe_installed_version() {
    (
        PACKAGE="$1"
        QUERY=pacversion
        source "$SCRIPTDIR/scripts/query-info.sh"
    )
}
