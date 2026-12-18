-----BEGIN PGP SIGNED MESSAGE-----
Hash: SHA512

Format: 3.0 (quilt)
Source: libdrm
Binary: libdrm-dev, libdrm2, libdrm-common, libdrm-tests, libdrm2-udeb, libdrm-intel1, libdrm-nouveau2, libdrm-radeon1, libdrm-omap1, libdrm-freedreno1, libdrm-exynos1, libdrm-tegra0, libdrm-amdgpu1, libdrm-etnaviv1
Architecture: any all
Version: 2.4.134-3
Maintainer: Debian X Strike Force <debian-x@lists.debian.org>
Uploaders: Andreas Boll <aboll@debian.org>
Homepage: https://gitlab.freedesktop.org/mesa/libdrm/
Standards-Version: 4.6.2
Vcs-Browser: https://salsa.debian.org/xorg-team/lib/libdrm
Vcs-Git: https://salsa.debian.org/xorg-team/lib/libdrm
Build-Depends: debhelper-compat (= 13), meson, libpciaccess-dev, libudev-dev [linux-any], libx11-dev, pkgconf, python3-docutils, python3-setuptools
Package-List:
 libdrm-amdgpu1 deb libs optional arch=linux-any,hurd-any
 libdrm-common deb libs optional arch=all
 libdrm-dev deb libdevel optional arch=linux-any,hurd-any
 libdrm-etnaviv1 deb libs optional arch=armhf,arm64
 libdrm-exynos1 deb libs optional arch=any-arm
 libdrm-freedreno1 deb libs optional arch=amd64,any-arm,arm64,i386
 libdrm-intel1 deb libs optional arch=amd64,arm64,i386,hurd-i386,x32,riscv64,loong64
 libdrm-nouveau2 deb libs optional arch=linux-any
 libdrm-omap1 deb libs optional arch=any-arm
 libdrm-radeon1 deb libs optional arch=linux-any,hurd-any
 libdrm-tegra0 deb libs optional arch=any-arm,arm64
 libdrm-tests deb libs optional arch=any
 libdrm2 deb libs optional arch=linux-any,hurd-any
 libdrm2-udeb udeb debian-installer optional arch=linux-any,hurd-any
Checksums-Sha1:
 5c6452dfcceea5ed1073c2de4d826c4c5f59838d 437244 libdrm_2.4.134.orig.tar.xz
 60fa26a04b66313baadde8da5af7ac151c07edd9 833 libdrm_2.4.134.orig.tar.xz.asc
 4bb270a06e8758815ab7f7fa31438005600b775e 76180 libdrm_2.4.134-3.debian.tar.xz
Checksums-Sha256:
 ac5e74d157830eb8bee44c6a6bf3ad49774ef0dd2a72bdad74a8f20308b52a95 437244 libdrm_2.4.134.orig.tar.xz
 ed3686414da4a769bef91b4ab4b934ad83f1c0c4a217292257870f722a395fde 833 libdrm_2.4.134.orig.tar.xz.asc
 653e0ac8571c7861244bfd09abd7ad2c08aa09afb2d7c20d0465889eb909df9f 76180 libdrm_2.4.134-3.debian.tar.xz
Files:
 0e70607bb5c2f7ecbc411e6a2fab8b22 437244 libdrm_2.4.134.orig.tar.xz
 7579571669d66a85350f778191ee54be 833 libdrm_2.4.134.orig.tar.xz.asc
 cfc7bca024511d27518b2f7f23990492 76180 libdrm_2.4.134-3.debian.tar.xz

-----BEGIN PGP SIGNATURE-----

iQIzBAEBCgAdFiEEdS3ifE3rFwGbS2Yjy3AxZaiJhNwFAmpCOjQACgkQy3AxZaiJ
hNxPaw/8CWQl6j+NTrBHzGTlpZ3OKiornYxV5/93cxisFlpN+hXlvr2bBbyeBy9Q
gdmG9ZygIdvvGP+My45e5KjSyfo8zqMVCznIR9E37tAaMZRqfV2ywwN8dcCOnRix
e8Egve8T0zxLQ4Qr7q2cmk09ORHoi62gD5Drzz7bTP6BPI/zZLgeE63ghWG+XVRN
eg7AvtQQWW/VaD8y8nzMx4dbCWIqtbwJFgstzKHPfgSBG1aWuqWQxEulR0L/d5aV
dOIpFyYF+WYw9Beud5lVYwlJM4KHDtbe2DU3gyg/x2uQGAuRhlEUkn3Qq3owKwag
XczaShMRGUMWrUp+KyL1EVmh9VVDqnA17BNj4qOShtg9rGL2jetYY4xDovT05j2L
+kej57Zc4P4Nl8AxoyTBRNzC28LYAB7EFGi7qTwcpMZPzHZpJx3vvWfgr9naxzsR
xgwYpb+kxMTwhq074BTVC8DfVTXYcNJBfEPveMYZGdbW3zMAXtoXIfq2Fh+kElld
GH5Q6PBf9u3cRPCdB8L65kMKR1NKTkp9Dg7tAmc7ZbW+IfZ8UEkIqsQMqc1YpSba
7EMZDAg+cfYac3l742wwHEBy1/Z/bVyw8BuWXmgL24OB8HJeA8iZwrV2zV7F+pWQ
rtPSVTZ5nVawGK6rU0OvHnFiEHvEhRHqWtcO6gJmDe5jRC32kZk=
=LPtF
-----END PGP SIGNATURE-----
