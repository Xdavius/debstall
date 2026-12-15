# shellcheck shell=bash

pkgname="libdrm-backport"
repology=("project: libdrm")
pkgver="2.4.134"
pkgrel="3"
pkgdesc="libdrm backport for Mesa on Debian 13"
arch=("amd64" "i386")
compatible=("debian:trixie")

debian_source="libdrm_${pkgver}-${pkgrel}.dsc"
debian_source_patches=("trixie-version.patch")
debian_runtime=(
  "libdrm2" "libdrm-common" "libdrm-amdgpu1" "libdrm-freedreno1"
  "libdrm-intel1" "libdrm-nouveau2" "libdrm-radeon1"
)
