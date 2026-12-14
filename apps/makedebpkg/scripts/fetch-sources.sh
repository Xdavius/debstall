#!/bin/bash

#  ____  _____ ____ ____ _____  _    _     _
# |  _ \| ____| __ ) ___|_   _|/ \  | |   | |
# | | | |  _| |  _ \___ \ | | / _ \ | |   | |
# | |_| | |___| |_) |__) || |/ ___ \| |___| |___
# |____/|_____|____/____/ |_/_/   \_\_____|_____|
#
# Copyright (C) 2020-present
#
# This file is part of Debstall, based on Pacstall.
#
# Debstall is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, version 3 of the License
#
# Debstall is distributed in the hope that it will be useful,
# but WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
# GNU General Public License for more details.
#
# You should have received a copy of the GNU General Public License
# along with Debstall. If not, see <https://www.gnu.org/licenses/>.

{ ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }

# shellcheck source=./apps/makedebpkg/scripts/build.sh
source "${SCRIPTDIR}/scripts/build.sh" || {
    fancy_message error $"Could not find build.sh"
    { ignore_stack=true; return 1; }
}

source "$SCRIPTDIR/scripts/source-entry.sh" || return 1

function genextr_declare() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    unset ext_method ext_deps ext_to_flag
    # shellcheck disable=SC2031,SC2034
    case "${1}" in
        *.zip)
            ext_method="unzip -qo"
            ext_deps=("unzip")
            ext_to_flag="-d"
            ;;
        *.tar.gz | *.tgz)
            ext_method="tar -xzf"
            ext_deps=("tar" "gzip")
            ext_to_flag="-C"
            ;;
        *.tar.bz2 | *.tbz2 | *.tar.bz | *.tbz)
            ext_method="tar -xjf"
            ext_deps=("tar" "bzip2")
            ext_to_flag="-C"
            ;;
        *.tar.xz | *.txz)
            ext_method="tar -xJf"
            ext_deps=("tar" "xz-utils")
            ext_to_flag="-C"
            ;;
        *.tar.zst | *.tzst)
            ext_method="tar -xf"
            ext_deps=("tar" "zstd")
            ext_to_flag="-C"
            ;;
        *.gz)
            ext_method="gunzip"
            ext_deps=("gzip")
            ext_to_flag=">"
            ;;
        *.bz2)
            ext_method="bunzip2"
            ext_deps=("bzip2")
            ext_to_flag=">"
            ;;
        *.xz)
            ext_method="unxz"
            ext_deps=("xz-utils")
            ext_to_flag=">"
            ;;
        *.lz)
            ext_method="lzip -d"
            ext_deps=("lzip")
            ext_to_flag=">"
            ;;
        *.lzma)
            ext_method="unlzma"
            ext_deps=("xz-utils")
            ext_to_flag=">"
            ;;
        *.zst)
            ext_method="unzstd -q"
            ext_deps=("zstd")
            ext_to_flag=">"
            ;;
        *.7z)
            ext_method="7za x"
            ext_deps=("p7zip-full")
            ext_to_flag="-o"
            ;;
        *.rar)
            ext_method="unrar x -inul"
            ext_deps=("unrar")
            ext_to_flag="none"
            ;;
        *.lz4)
            ext_method="lz4 -d"
            ext_deps=("liblz4-tool")
            ext_to_flag=">"
            ;;
        *.tar)
            ext_method="tar -xf"
            ext_deps=("tar")
            ext_to_flag="-C"
            ;;
    esac
}

function clean_fail_down() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    fancy_message info $"Cleaning up"
    cleanup
    exit 1
}

function hashcheck() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local inputFile="${1}" inputHash="${2}" hashMethod="${3}sum" fileHash
    # Get hash of file
    fileHash="$(${hashMethod} "${inputFile}")"
    fileHash="${fileHash%% *}"

    # Check if the input hash is the same as of the downloaded file.
    # Skip this test if the hash variable doesn't exist in the pacscript.
    if [[ -n ${inputHash} && ${inputHash} != "${fileHash}" ]]; then
        fancy_message error $"Hashes do not match (with method %s)" "${hashMethod}"
        fancy_message sub $"Got:      %b" "${BRed}${fileHash}${NC}"
        fancy_message sub $"Expected: %b" "${BGreen}${inputHash}${NC}"
        error_log 16 "install ${pacname}"
        clean_fail_down
    fi
}

function fail_down() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    error_log 1 "download ${pacname}"
    fancy_message error $"Failed to download package"
    clean_fail_down
}

function gather_down() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    export srcdir="${PACDIR}/${pkgbase:-${pacname}}~${pkgver}"
    mkdir -p "${srcdir}"
    cd "${srcdir}" || {
        error_log 1 "gather-main ${pacname}"
        fancy_message error $"Could not enter into the main directory %b" "${YELLOW}${srcdir}${NC}"
        clean_fail_down
    }
}

function git_down() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local revision gitopts submodules=true no_submodule silence quiet
    ${DEBSTALL_VERBOSE} || silence=("&>" "/dev/null") quiet="--quiet"
    dest="${dest%.git}"
    if [[ -n ${git_branch} || -n ${git_tag} ]]; then
        if [[ -n ${git_branch} ]]; then
            revision="${git_branch}"
            fancy_message info $"Cloning %b from branch %b" "${BPurple}${dest}${NC}" "${CYAN}${git_branch}${NC}"
        elif [[ -n ${git_tag} ]]; then
            revision="${git_tag}"
            fancy_message info $"Cloning %b from tag %b" "${BPurple}${dest}${NC}" "${CYAN}${git_tag}${NC}"
        fi
        gitopts="-b ${revision}"
    elif [[ -n ${git_commit} ]]; then
        gitopts=("--no-checkout" "--filter=blob:none")
        fancy_message info $"Cloning %b with no blobs" "${BPurple}${dest}${NC}"
    else
        unset gitopts
        fancy_message info $"Cloning %b from %b" "${BPurple}${dest}${NC}" "${CYAN}HEAD${NC}"
    fi
    # git clone quietly, with no history, and if submodules are there, download with 10 jobs
    # shellcheck disable=SC2086,SC2031
    eval "git clone --depth=1 --jobs=10 ${quiet} \"${source_url}\" \"${dest}\" ${gitopts[*]} ${silence[*]}" || fail_down
    # cd into the directory
    cd "./${dest}" 2> /dev/null || {
        error_log 1 "install ${pacname}"
        fancy_message error $"Could not enter into the cloned git repository"
        clean_fail_down
    }
    if [[ -n ${git_commit} ]]; then
        fancy_message sub $"Fetching commit %b" "${CYAN}${git_commit:0:8}${NC}"
        eval "git fetch ${quiet} origin \"${git_commit}\" ${silence[*]}" || fail_down
        eval "git checkout ${quiet} --force \"${git_commit}\" ${silence[*]}" || fail_down
    fi
    for no_submodule in "${nosubmodules[@]}"; do
        if [[ ${no_submodule} == "${dest}" ]]; then
            submodules=false
            break
        fi
    done
    if ${submodules}; then
        # don't send this one to /dev/null like the others
        git submodule update "${quiet[@]}" --init --recursive --depth=1 || fail_down
    else
        fancy_message sub $"Not cloning submodules for %b" "${PURPLE}${dest}${NC}"
    fi
    # Check the integrity
    calc_git_pkgver
    local cloned_git_hash
    cloned_git_hash="$(git rev-parse HEAD)"
    fancy_message sub $"Checking integrity of %b" "${YELLOW}${cloned_git_hash:0:8}${NC}"
    git fsck --full --no-progress --no-verbose || fancy_message warn $"Could not check integrity of cloned git repository"
    if [[ ${cloned_git_hash:0:8} != "${comp_git_pkgver}" ]]; then
        if [[ -n ${revision} ]]; then
            annotated_commit="$(git ls-remote "${source_url}" "${revision}^{}")"
            if [[ -z ${annotated_commit} ]] || [[ ${cloned_git_hash:0:8} != "${annotated_commit:0:8}" ]]; then
                fancy_message error $"Cloned git repository does not match upstream hash"
                clean_fail_down
            fi
        else
            fancy_message error $"Cloned git repository does not match upstream hash"
            clean_fail_down
        fi
    fi
    # cd back to srcdir
    gather_down
}

function net_down() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    fancy_message info $"Downloading %b" "${BPurple}${dest}${NC}"
    # shellcheck disable=SC2031
    download "$source_url" "$dest" || fail_down
}

function hashcheck_down() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    if [[ -n ${expectedHash} && ${expectedHash} != "SKIP" ]]; then
        fancy_message sub $"Checking hash %b[%b...%b]" "${YELLOW}${expectedHash:0:8}${NC}" "${YELLOW}" "${NC}"
        hashcheck "${dest}" "${expectedHash}" "${hashsum_method}" || { ignore_stack=true; return 1; }
    fi
}

function genextr_down() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    hashcheck_down
    local extract=true keep_archive
    for keep_archive in "${noextract[@]}"; do
        if [[ ${keep_archive} == "${dest}" ]]; then
            extract=false
            break
        fi
    done
    if ${extract}; then
        fancy_message sub $"Extracting %b" "${CYAN}${dest}${NC}"
        if [[ -n ${to_location} ]]; then
            mkdir -p "temp_ext"
            case "${ext_to_flag}" in
                ">")
                    rm -rf "temp_ext"
                    ${ext_method} -c "${dest}" > "${to_location}" 1>&1 2> /dev/null
                    ;;
                "-o")
                    ${ext_method} "${dest}" -o"temp_ext" 1>&1 2> /dev/null
                    ;;
                "none")
                    ${ext_method} "${dest}" "temp_ext" 1>&1 2> /dev/null
                    ;;
                *)
                    ${ext_method} "${dest}" "${ext_to_flag}" "temp_ext" 1>&1 2> /dev/null
                    ;;
            esac
            if [[ "${ext_to_flag}" != ">" ]]; then
                # if more than one file/dir at the head of the extraction
                # then create `to_location` as the head for the items
                # instead of turning the single head file/dir into `to_location`
                (($(find temp_ext/ -mindepth 1 -maxdepth 1 | wc -l)>1)) && mkdir -p "${to_location}"
                mv temp_ext/* "${to_location}"
                rm -rf "temp_ext"
            fi
        else
            ${ext_method} "${dest}" 1>&1 2> /dev/null
        fi
        if [[ -f ${dest} ]]; then
            rm -f "${dest:?}"
        fi
    fi
    # cd back to srcdir
    gather_down
}

function deb_down() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    hashcheck_down
    if ((DEBSTALL_INSTALL == 0)); then
        if [[ ${RECIPE_WORKER_MODE:-} == host && ( -n ${pacdeps[*]} || -n ${depends[*]} || -n ${makedepends[*]} || -n ${checkdepends[*]} ) ]]; then
            repack_deb "$dest" || return 1
        else
            install -m644 -- "$dest" "$PACDEB_DIR/${dest##*/}" || return 1
        fi
        return 0
    fi
    local upgrade=false
    if is_package_installed "${pacname}" && is_function pre_upgrade; then
        upgrade=true
        fancy_message sub $"Running %s hook" "pre_upgrade"
        if ! pre_upgrade; then
            error_log 5 "pre_upgrade hook"
            fancy_message error $"Could not run %s hook successfully" "preinst"
            exit 1
        fi
    elif is_function pre_install; then
        fancy_message sub $"Running %s hook" "pre_install"
        if ! pre_install; then
            error_log 5 "pre_install hook"
            fancy_message error $"Could not run %s hook successfully" "preinst"
            exit 1
        fi
    fi
    if [[ -n ${pacdeps[*]} || ${depends[*]} || ${makedepends[*]} || ${checkdepends[*]} ]]; then
        repack_deb "$dest" || return 1
    else
        sudo apt-get -y --allow-downgrades install "./$dest" || return 1
    fi
    {
        meta_log
        if [[ -f "${PACDIR}-pacdeps-$pacname" ]]; then
            sudo apt-mark auto "${gives:-$pacname}" 2> /dev/null
        fi
        fancy_message info $"Performing post install operations"
        if is_function post_upgrade && ${upgrade}; then
            fancy_message sub $"Running %s hook" "post_upgrade"
            if ! post_upgrade; then
                error_log 5 "post_upgrade hook"
                fancy_message error $"Could not run %s hook successfully" "postinst"
                exit 1
            fi
        elif is_function post_install; then
            fancy_message sub $"Running %s hook" "post_install"
            if ! post_install; then
                error_log 5 "post_install hook"
                fancy_message error $"Could not run %s hook successfully" "postinst"
                exit 1
            fi
        fi
        unset expectedHash dest source_url git_branch git_tag git_commit to_location ext_deps ext_method ext_to_flag hashsum_method payload_arr
        return 0
    }
}

function file_down() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    fancy_message info $"Copying local archive %b" "${BPurple}${dest}${NC}"
    # shellcheck disable=SC2031
    cp -r "${source_url}" "${dest}" || fail_down
    case "${source_url,,}" in
        *.deb)
            if deb_down; then
                exit 0
            else
                clean_fail_down
            fi
            ;;
        *.zip | *.tar.gz | *.tgz | *.tar.bz2 | *.tbz2 | *.tar.bz | *.tbz | *.tar.xz | *.txz | *.tar.zst | *.tzst | *.gz | *.bz2 | *.xz | *.lz | *.lzma | *.zst | *.7z | *.rar | *.lz4 | *.tar)
            genextr_declare "${source_url,,}"
            genextr_down
            ;;
        *)
            case "${dest,,}" in
                *.deb)
                    if deb_down; then
                        exit 0
                    else
                        clean_fail_down
                    fi
                    ;;
                *.zip | *.tar.gz | *.tgz | *.tar.bz2 | *.tbz2 | *.tar.bz | *.tbz | *.tar.xz | *.txz | *.tar.zst | *.tzst | *.gz | *.bz2 | *.xz | *.lz | *.lzma | *.zst | *.7z | *.rar | *.lz4 | *.tar)
                    genextr_declare "${dest,,}"
                    genextr_down
                    ;;
                *)
                    hashcheck_down
                    gather_down
                    ;;
            esac
            ;;
    esac
}

# currently expecting: 1=hash 2=DEBSTALL_KNOWN_SUMS 3=hashum_method 4=${CARCH}/${DISTRO} 5=${CARCH}
function append_hash_entry() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local -n append="${1}" sums="${2}" exp_method="${3}"
    local hash_arch hash_arr extend="${4}${5:+_$5}"
    for type in "${sums[@]}"; do
        local -n hash_arr="${type}sums"
        [[ ${extend} ]] && local -n hash_arch="${type}sums_${extend}"
        if [[ ${exp_method} == "${type}" || -z ${exp_method} ]]; then
            if [[ -n ${hash_arr[*]} && -z ${extend} ]]; then
                export exp_method="${type}"
                for a in "${hash_arr[@]}"; do
                    [[ ${pacname} == *"-deb" ]] && append=("${a}") || append+=("${a}")
                done
                break
            elif [[ -n ${hash_arch[*]} ]]; then
                [[ -z ${hash_arr[*]} && -z ${append[*]} ]] && export exp_method="${type}"
                for a in "${hash_arch[@]}"; do
                    [[ ${pacname} == *"-deb" ]] && append=("${a}") || append+=("${a}")
                done
                break
            fi
        fi
    done
}

function append_var_arch() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local inp inputvar="${1}"
    local -n ref_inputvar="${inputvar}" inputvar_arch="${inputvar}_${2}${3:+_$3}"
    if [[ -n ${inputvar_arch[*]} ]]; then
        for inp in "${inputvar_arch[@]}"; do
            if [[ ${pacname} == *"-deb" && ${inputvar} == "source" ]]; then
                ref_inputvar=("${inp}")
            elif ! array.contains ref_inputvar "${inp}" || [[ ${inputvar} == "source" ]]; then
                ref_inputvar+=("${inp}")
            fi
        done
    fi
}

function append_modifier_entries() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    unset hashsum_method
    # shellcheck disable=SC2034
    local APPARCH="${1}" APPDISTRO="${2}"
    # append arrays from least to most specific
    append_hash_entry hash DEBSTALL_KNOWN_SUMS hashsum_method
    append_hash_entry hash DEBSTALL_KNOWN_SUMS hashsum_method "${APPARCH}"
    # distro base
    append_hash_entry hash DEBSTALL_KNOWN_SUMS hashsum_method "${APPDISTRO%:*}"
    # distro version
    append_hash_entry hash DEBSTALL_KNOWN_SUMS hashsum_method "${APPDISTRO#*:}"
    append_hash_entry hash DEBSTALL_KNOWN_SUMS hashsum_method "${APPDISTRO%:*}" "${APPARCH}"
    append_hash_entry hash DEBSTALL_KNOWN_SUMS hashsum_method "${APPDISTRO#*:}" "${APPARCH}"
    for i in {source,depends,makedepends,optdepends,pacdeps,checkdepends,provides,conflicts,breaks,replaces,enhances,recommends,suggests,makeconflicts,checkconflicts}; do
        append_var_arch "${i}" "${APPARCH}"
        append_var_arch "${i}" "${APPDISTRO%:*}"
        append_var_arch "${i}" "${APPDISTRO#*:}"
        append_var_arch "${i}" "${APPDISTRO%:*}" "${APPARCH}"
        append_var_arch "${i}" "${APPDISTRO#*:}" "${APPARCH}"
    done
    # overwrite gives from least to most specific
    # gives_arch | gives_distrobase | gives_distrover | gives_distrobase_arch | gives_distrover_arch
    gives_array=("gives_${APPARCH}" "gives_${APPDISTRO%:*}" "gives_${APPDISTRO#*:}" "gives_${APPDISTRO%:*}_${APPARCH}" "gives_${APPDISTRO#*:}_${APPARCH}")
    for gives_choice in "${gives_array[@]}"; do
        if [[ -n ${!gives_choice} ]]; then
            gives="${!gives_choice}"
            break
        fi
    done
}

source "$SCRIPTDIR/scripts/target.sh" || return 1

function check_builddepends() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local build_dep="${1}" type="${2}" realbuild just_build just_arch
    realbuild="${build_dep}"
    if dep_const.is_pipe "${build_dep}"; then
         build_dep="$(dep_const.get_pipe "${build_dep}")"
    fi
    dep_const.split_name_and_version "${build_dep}" just_build
    just_arch="$(dep_const.get_arch "${just_build[0]}")"
    if ! check_gen_dep "${just_build[0]}" "${just_arch}" "${realbuild}" "${PACDIR}-missing-${type}-${pacname}"; then
        fancy_message sub $"%b [required]" "${CYAN}${realbuild}${NC} ${RED}✗${NC}"
        return 0
    fi
    if dep_const.apt_compare_to_constraints "${build_dep}"; then
        if ! is_apt_package_installed "${build_dep}"; then
            echo "${realbuild}" >> "${PACDIR}-needed-${type}-${pacname}"
            just_arch="$(dep_const.get_arch "${just_build[0]}")"
            fancy_message sub $"%b [remote]" "${CYAN}${just_build[0]}${NC} ${GREEN}↑${YELLOW}↓${NC}"
        else
            fancy_message sub $"%b [installed]" "${CYAN}${just_build[0]}${NC} ${GREEN}✓${NC}"
        fi
    else
        echo "${realbuild}" >> "${PACDIR}-unsatisfied-${type}-${pacname}"
        fancy_message sub $"%b [required]" "${CYAN}${realbuild}${NC} ${RED}✗${NC}"
    fi
}

function install_builddepends() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    # shellcheck disable=SC2034
    local c m needed_builddepends missing_builddepends unsatisfied_builddepends needed_checkdepends missing_checkdepends unsatisfied_checkdepends bdeps_array bdeps_str cdeps_array bcons_array bcons_str
    if [[ -n ${makedepends[*]} ]]; then
        fancy_message info $"Checking build dependencies"
        for i in "needed-builddepends" "missing-builddepends" "unsatisfied-builddepends"; do
            sudo rm -rf "${PACDIR}-${i}-${pacname}"
            touch "${PACDIR}-${i}-${pacname}"
        done
        for m in "${makedepends[@]}"; do
            check_builddepends "${m}" "builddepends" &
        done
        wait
        for i in "needed-builddepends" "missing-builddepends" "unsatisfied-builddepends"; do
            mapfile -t "${i//-/_}" <"${PACDIR}-${i}-${pacname}"
            sudo rm -rf "${PACDIR}-${i}-${pacname}"
        done
        if [[ -n ${missing_builddepends[*]} ]]; then
            echo -ne "\t"
            fancy_message error $"%b does not exist in apt repositories" "${CYAN}$(printf "${CYAN}%s${NC}, " "${missing_builddepends[@]}" | sed 's/, $/\n/')${NC}"
        fi
        if [[ -n ${unsatisfied_builddepends[*]} ]]; then
            echo -ne "\t"
            if ((${#unsatisfied_builddepends[@]} > 1)); then
                fancy_message error $"%b versions cannot be satisfied" "${CYAN}$(printf "${CYAN}%s${NC}, " "${unsatisfied_builddepends[@]}" | sed 's/, $/\n/')${NC}"
            else
                fancy_message error $"%b version cannot be satisfied" "${CYAN}$(printf "${CYAN}%s${NC}, " "${unsatisfied_builddepends[@]}" | sed 's/, $/\n/')${NC}"
            fi
        fi
        if [[ -n ${missing_builddepends[*]} || -n ${unsatisfied_builddepends[*]} ]]; then
            fancy_message info $"Cleaning up"
            cleanup
            exit 1
        fi
        # format for apt satisfy/deb control file
        dep_const.format_control needed_builddepends bdeps_array
    fi
    if [[ -n ${checkdepends[*]} ]]; then
        fancy_message info $"Checking check dependencies"
        for i in "needed-checkdepends" "missing-checkdepends" "unsatisfied-checkdepends"; do
            sudo rm -rf "${PACDIR}-${i}-${pacname}"
            touch "${PACDIR}-${i}-${pacname}"
        done
        for c in "${checkdepends[@]}"; do
            check_builddepends "${c}" "checkdepends" &
        done
        wait
        for i in "needed-checkdepends" "missing-checkdepends" "unsatisfied-checkdepends"; do
            mapfile -t "${i//-/_}" <"${PACDIR}-${i}-${pacname}"
            sudo rm -rf "${PACDIR}-${i}-${pacname}"
        done
        if [[ -n ${missing_checkdepends[*]} ]]; then
            echo -ne "\t"
            fancy_message error $"%b does not exist in apt repositories" "${CYAN}$(printf "${CYAN}%s${NC}, " "${missing_checkdepends[@]}" | sed 's/, $/\n/')${NC}"
        fi
        if [[ -n ${unsatisfied_checkdepends[*]} ]]; then
            echo -ne "\t"
            fancy_message error $"%b version(s) cannot be satisfied" "${CYAN}$(printf "${CYAN}%s${NC}, " "${unsatisfied_checkdepends[@]}" | sed 's/, $/\n/')${NC}"
        fi
        if [[ -n ${missing_checkdepends[*]} || -n ${unsatisfied_checkdepends[*]} ]]; then
            fancy_message info $"Cleaning up"
            cleanup
            exit 1
        fi
        # format for apt satisfy/deb control file
        dep_const.format_control needed_checkdepends cdeps_array
    fi
    if ((${#needed_builddepends[@]} != 0)) && ((${#needed_checkdepends[@]} == 0)); then
        # if any makedeps are not installed, and there are no checkdeps to install
        dep_const.comma_array bdeps_array bdeps_str
    elif ((${#needed_builddepends[@]} == 0)) && ((${#needed_checkdepends[@]} != 0)); then
        # if any checkdeps are not installed, and there are no makedeps to install
        dep_const.comma_array cdeps_array bdeps_str
    elif ((${#needed_builddepends[@]} != 0)) && ((${#needed_checkdepends[@]} != 0)); then
        # if both need installs, append needed checkdeps to makedeps
        bdeps_array+=("${cdeps_array[@]}")
        dep_const.comma_array bdeps_array bdeps_str
    fi
    if ((${#needed_builddepends[@]} != 0 || ${#needed_checkdepends[@]} != 0 || ${#makeconflicts[@]} != 0 || ${#checkconflicts[@]} != 0)); then
        fancy_message sub $"Creating build dependency/conflicts dummy package"
        (
            unset pre_{upgrade,install,remove} post_{upgrade,install,remove} priority provides conflicts replaces breaks gives enhances recommends suggests custom_fields
            # shellcheck disable=SC2030
            DEBSTALL_INSTALL=1
            # shellcheck disable=SC2030
            pacname="$BUILD_DEP_PACKAGE"
            sudo mkdir -p "${STAGEDIR}/${pacname}/DEBIAN"
            deblog "Depends" "${bdeps_str}"
            # shellcheck disable=SC2034
            bcons_array=("${makeconflicts[@]}" "${checkconflicts[@]}")
            dep_const.comma_array bcons_array bcons_str
            deblog "Conflicts" "${bcons_str}"
            makedeb
        ) || {
            fancy_message error $"Failed to install build or check dependencies"
            # shellcheck disable=SC2031
            error_log 8 "install ${pacname}"
            clean_fail_down
        }
    fi
}

function compare_remote_version() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local crv_input="${1}" remote_tmp remote_safe remoterepo remotever localver crv_pkgver crv_pkgrel crv_epoch crv_source remv crv_fetch crv_base
    unset _pkgbase
    # shellcheck source=/dev/null
    source "$METADIR/$crv_input" || { ignore_stack=true; return 1; }
    [[ ${_remoterepo} == "orphan" ]] && _remoterepo="${REPO}"
    if [[ -z ${_remoterepo} ]]; then
        return 0
    fi
    case "${_remoterepo}" in
        *"github.com"*)
            remoterepo="${_remoterepo/'github.com'/'raw.githubusercontent.com'}/${_remotebranch}" ;;
        *"gitlab.com"*)
            if [[ ${_remoterepo} != *"/-/raw/"* ]]; then
                remoterepo="${_remoterepo}/-/raw/${_remotebranch}"
            else
                remoterepo="${_remoterepo}"
            fi
        ;;
        *"git.sr.ht"*)
            if [[ ${_remoterepo} != *"/blob/"* ]]; then
                remoterepo="${_remoterepo}/blob/${_remotebranch}"
            else
                remoterepo="${_remoterepo}"
            fi
        ;;
        *"codeberg"*)
            if [[ ${_remoterepo} != *"/raw/branch/"* ]]; then
                remoterepo="${_remoterepo}/raw/branch/${_remotebranch}"
            else
                remoterepo="${_remoterepo}"
            fi
        ;;
        *)
            remoterepo="${_remoterepo}" ;;
    esac
    if [[ -n ${_pkgbase} ]]; then
        crv_fetch="${_pkgbase}"
    else
        crv_fetch="${crv_input}"
    fi
    remotever="$(
        unset pkgrel
        remote_tmp="$(sudo mktemp -p "${PACDIR}" "compare-repo-ver-$crv_input.XXXXXX")"
        remote_safe="${remote_tmp}"
        # shellcheck disable=SC2034
        curl -fsSL "$remoterepo/packages/$crv_fetch/.SRCINFO" | sudo tee "${remote_safe}" > /dev/null || { ignore_stack=true; return 1; }
        sudo chown "${DEBSTALL_USER}" "${remote_safe}"
        srcinfo.parse "${remote_safe}" "${crv_fetch}"
        srcinfo.match_pkg "crv_base" "${crv_fetch}" "pkgbase"
        for remv in "pkgver" "pkgrel" "epoch"; do
            srcinfo.match_pkg "crv_${remv}" "${crv_fetch}" "${remv}" "${crv_base}"
        done
        srcinfo.match_pkg "crv_source" "${crv_fetch}" "source" "${crv_base}"
        if [[ ${crv_input} == *-git ]]; then
            parse_source_entry "${crv_source[0]}"
            calc_git_pkgver
            recipe_debian_version "$crv_input" "$crv_pkgver" "$crv_pkgrel" "$crv_epoch" "$comp_git_pkgver"
        else
            recipe_debian_version "$crv_input" "$crv_pkgver" "$crv_pkgrel" "$crv_epoch"
        fi
        srcinfo.cleanup "${crv_fetch}"
        sudo rm -rf "${remote_safe:?}"
    )" > /dev/null
    localver=$(source "${METADIR}/${crv_input}" && echo "${_version}")
    if [[ $crv_input == *"-git" ]]; then
        if [[ ${localver} != "$remotever" ]]; then
            echo "update"
        else
            echo "no"
        fi
    elif dpkg --compare-versions "$localver" lt "$remotever" > /dev/null 2>&1; then
        echo "update"
    else
        echo "no"
    fi
}

function compare_kernel() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local compare_kver="${1}" ckver_split
    case "${compare_kver}" in
        "<="*) ckver_split=("le" "${compare_kver##*<=}") ;;
        ">="*) ckver_split=("ge" "${compare_kver##*>=}") ;;
        "="*) ckver_split=("eq" "${compare_kver##*=}") ;;
        "<"*) ckver_split=("lt" "${compare_kver##*<}") ;;
        ">"*) ckver_split=("gt" "${compare_kver##*>}") ;;
    esac
    if ! dpkg --compare-versions "${KVER}" "${ckver_split[0]}" "${ckver_split[1]}"; then
        fancy_message error $"Kernel version constraint for this Pacscript not satisfied: %b" "${BBlue}${compare_kver}${NC}"
        { ignore_stack=true; return 1; }
    fi
}

# vim:set ft=sh ts=4 sw=4 et:
