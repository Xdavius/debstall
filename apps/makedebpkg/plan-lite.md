# Plan de développement de makedebpkg

Ce plan concerne le moteur de construction Rust autonome. Le client Bash se nomme
`debstall-sh` et une future CLI Rust servant de wrapper sera développée séparément.

Voir le [plan détaillé](plan-backend.md), le [format Debscript](docs/DEBSCRIPT.md) et le
[modèle de recette](../../../recipes/sample.debscript).

## Principes fondamentaux

- **Rust et Debian natif.** Rust 2024, compatible 1.85 au minimum. Réutiliser APT,
  dpkg, debhelper, mmdebstrap et les outils natifs. Limiter les dépendances du
  moteur et des paquets. Les traitements internes sont en Rust, y compris
  les artefacts et le filtre multiarchitecture. Les scripts de recette restent
  exécutés dans leur environnement isolé.
- **Debscript en priorité.** Garder un modèle déclaratif commun. Le traducteur
  Pacscript cible Debian via le plugin externe `makedebpkg-pacscript`. Le moteur découvre les traducteurs par extension dans
  `/usr/lib/makedebpkg/plugins/` et utilise un protocole JSON versionné.
  Lire les métadonnées statiquement, exécuter les phases uniquement dans le chroot.
- **Versions cohérentes.** Produire `VERSION-makedebpkgREVISION` ou
  `VERSION_DEBIAN+makedebpkgREVISION` pour une source Debian reconstruite.
  Respecter l’epoch et générer automatiquement la version des sources Git mobiles
  sans `pkgver`. Garder les architectures et la coinstallabilité explicites.
- **Sources vérifiées.** En Debscript, épingler les tags et releases fixes par
  SHA256. Autoriser les branches mobiles, HEAD et `latest` sans empreinte imposée.
  Le traducteur PAC accepte SHA256, SHA512 et `SKIP`. Vérifier toute empreinte
  déclarée et enregistrer le commit et les empreintes réelles.
- **Construction native et isolée.** Un chroot neuf par groupe compatible (suite,
  architecture, Backports et dépôts requis), partagé entre ses recettes ordonnées.
  APT résout les dépendances dans la cible. Chaque build est sans privilèges.
  Internet reste accessible pendant les acquisitions et les phases de build.
- **Sorties fiables.** Contrôler les `.deb`, publier l’appel entier atomiquement,
  conserver les résultats précédents en cas d’échec et libérer les ressources.
  Stdout contient les chemins absolus des paquets sélectionnés (`--print0` en NUL),
  stderr les diagnostics. La sélection conserve les dépendances construites.
- **Caches et maintenance.** Réutiliser les objets vérifiés, respecter le TTL des
  métadonnées et `--refresh`. Code et commentaires en anglais, messages traduits
  en anglais et français. Maintenir le sample, les tests et le plan à chaque évolution.

## Travaux restants

### Priorité 1 — Stabilisation

- [ ] Revoir rapidement les champs de contrôle personnalisés `X-Debstall-*`
  écrits dans les paquets Debian. Choisir la nomenclature et les données
  réellement nécessaires au moteur autonome makedebpkg et au futur client Rust,
  puis définir la migration ou la suppression des champs existants.
  - Champs émis actuellement par makedebpkg :
    - `X-Debstall-Kind: repository` — identifie un paquet de configuration APT.
    - `X-Debstall-Engine: makedebpkg-rs` — identifie le moteur sur ces paquets
      de configuration APT.
    - `X-Debstall-Required-Repositories` — liste les paquets de configuration
      APT requis par une recette et ses dépendances.
  - Champs historiques encore lus par le client Bash :
    `X-Debstall-Recipe`, `X-Debstall-Package`, `X-Debstall-Catalog`,
    `X-Debstall-Recipe-Depends`, `X-Debstall-Masks` et
    `X-Debstall-Selected-Packages` (ainsi que `X-Debstall-Kind`).
  - Vérifier la propagation `XB-X-Debstall-*` dans le control source,
    le reconditionnement des `.deb`, les consommateurs de métadonnées et
    la compatibilité avec les paquets déjà installés.

- [x] Distribuer la traduction Pacscript dans un plugin séparé, installé dans
  `/usr/lib/makedebpkg/plugins/`, avec découverte par extension et protocole
  JSON versionné ouvert aux traducteurs externes.
- [x] Remplacer les traitements internes Bash/Perl des artefacts par Rust.
  Les commandes Debian restent natives, les lanceurs AppImage et le filtre
  multiarchitecture sont compilés en Rust dans la cible.

- [x] Simplifier les sorties Debscript : `pkgname` identifie la recette,
  `packages` sélectionne les binaires principaux et `package.optional` les
  binaires facultatifs. Sans `packages`, utiliser `pkgname` pour les recettes
  générées et toutes les sorties natives pour les sources Debian (`.dsc` ou APT).
  Conserver les dépendances nécessaires, la sélection `--package`, les
  surcharges par paquet et la traduction Pacscript. Migrer les recettes,
  les exemples, les index de découverte et la documentation. Garder la lecture
  des anciennes déclarations pendant la migration des catalogues.
- [x] Ajouter les groupes facultatifs personnalisés `package.optional.GROUPE`,
  sélectionnables via `--optional RECETTE:GROUPE` et les références locales
  `chemin.debscript:GROUPE` dans `extramakedepends` et `extradepends`.
  Installer les sorties principales et les groupes demandés dans le chroot,
  conserver les dépendances nécessaires, et distinguer les groupes de build
  des groupes publiés. Utiliser Mesa et libdrm comme cas de référence.
- [x] Permettre aussi la sélection d’un seul binaire dans une référence locale,
  `chemin.debscript:BINAIRE` ou `chemin.debscript:package=BINAIRE`, avec ses
  dépendances d’exécution construites.
- [x] Inclure automatiquement les binaires disponibles du groupe `dev` dans
  une référence `extramakedepends` sans suffixe. Les sélecteurs explicites
  gardent leur sélection exacte et les références `extradepends` sélectionnent
  les sorties principales par défaut.
- [ ] Rejouer les tests sans le plugin Pacscript installé. La compilation du
  workspace et ses 185 tests avec le plugin sont validés sous Debian 13 / Rust
  1.85.1 ainsi que sous Rust 1.95.
- [ ] Construire les paquets Debian de makedebpkg et du plugin Pacscript depuis
  leur branche Git publiée. Les installations locales via le Makefile et la
  découverte des plugins dans un préfixe temporaire sont validées.
- [ ] Rejouer les petits builds natifs sur Debian 13 après les changements de
  versions, de normalisation des architectures et d’empreintes PAC. Contrôler les
  archives, la coinstallation, les dépendances, les échecs et les interruptions.
- [x] Construire libstrangle 0.1.1 en chroots Debian 13 amd64 et i386, exécuter
  ses tests dlsym et vérifier sa coinstallation APT et son lanceur amd64 dans
  un second conteneur Debian 13 propre.
- [x] Construire MangoHud 0.8.4 en chroots Debian 13 amd64 et i386. Le patch
  Python a été adapté au format Git ; Meson ne déclare aucun test.
- [ ] Valider la coinstallation de MangoHud et son fonctionnement graphique.
- [ ] Auditer les métadonnées de licence des autres familles de paquets.
- [ ] Détecter les dépendances de build masquées par le chroot partagé, en
  conservant le partage de la session.

### Priorité 2 — Étendre les sources et les types de paquets

Les types existants sont `dkms`, `repository`, `binary`, `appimage`, `deb` et
`meta`. Une recette sans `type` utilise le parcours standard.

- [x] Accepter les archives binaires HTTPS (TAR, ZIP, etc.) et les fichiers
  locaux, avec acquisition et extraction vérifiées. Prévoir les URL et
  empreintes adaptées à chaque architecture (`source.ARCH`, `sha256.ARCH`, `sourcedir.ARCH`).
- [x] Déclarer `arch = ["all"]` dans `[package.NOM]` pour les sorties
  indépendantes de l’architecture d’une recette Git générée ou binaire.
- [x] Prendre en charge plusieurs archives binaires vérifiées dans une même
  recette, via `[sources.NOM]` et les champs `source.ARCH`, `sha256.ARCH`
  et `sourcedir.ARCH`. Les correspondances de fichiers utilisent le nom de
  l’archive comme préfixe.
- [x] Déclarer les répertoires de bibliothèques privées par `dh_libdir`,
  transmis en arguments `-l` à `dpkg-shlibdeps` via `dh_shlibdeps`.
- [x] Déclarer les sources binaires et leurs variantes dans `[package.NOM]` et
  gérer l’héritage des checksums distants `sha256 = "remote:<URL>"`.
- [x] Résoudre `pkgver = "latest"` via Repology pour les artefacts directs,
  avec un cache de métadonnées, `${pkgver}` et `${version}`.
- [x] Migrer `rust-bin` en `rust-latest-bin`, en conservant ses six paquets,
  leurs dépendances exactes, la libstd native coinstallable, `rust-src` en
  architecture `all` et les licences. Les archives actuelles et leur préparation
  sont vérifiées sur amd64 et i386.
- [x] Construire les six paquets Rust 1.100.1 séparément en chroots Debian 13
  amd64 et i386 avec vérification des empreintes amont.
- [ ] Revalider la publication Rust multiarchitecture et l’installation des
  six paquets. La première publication conjointe a détecté deux `rust-src`
  différents uniquement dans les documents générés. Le changelog commun et
  les fichiers copyright par paquet ont été corrigés ; le test ciblé des
  archives nommées passe.
- [ ] Étendre l'acquisition des archives aux sources à compiler.
- [ ] Permettre de compiler une archive source avec les systèmes de construction
  existants (Makefile, CMake, Meson, Autoconf, Cargo).
- [ ] Réutiliser un dossier `debian/` fourni par un dépôt Git, sans nécessiter
  de `.dsc`. Après sélection du tag ou du commit, appliquer les adaptations
  communes aux sources Debian (version, dépendances, sorties et correctifs)
  en conservant les règles et scripts amont. Utiliser Lutris, qui combine
  Meson, Python et un empaquetage Debian existant, comme cas de référence.
- [ ] Étudier `buildsystem = "pybuild"` pour les projets Python classiques
  utilisant `pyproject.toml` ou `setup.py`, en s'appuyant sur le paquet Debian
  `dh-python` et les dépendances de construction appropriées.
- [ ] Étendre les systèmes de construction pris en charge via debhelper,
  notamment `qmake`, `qmake6`, `ant`, `perl_makemaker`, `perl_build` et
  `ninja`. Prévoir un parcours générique pour les systèmes supplémentaires
  fournis par des paquets Debian déclarés dans `makedepends`. Vérifier leur
  disponibilité dans la cible après installation des dépendances de build,
  en utilisant la même séquence de phases Debian.
- [ ] Étudier `buildsystem = "custom"` pour les projets dont les systèmes de
  construction ne sont pas pris en charge par debhelper. Prévoir des
  commandes explicites pour les phases de configuration, compilation,
  test et installation, avec un dossier de préparation du paquet défini.
  Définir leur syntaxe et leur articulation avec les arguments `[overrides]`.
- [x] Étendre `type` aux modes d’empaquetage suivants.
  - `binary` — distribuer un binaire ou une archive précompilée, comme Ventoy.
    `sourcedir = "auto"` sélectionne l'unique dossier englobant avant
    d'appliquer `files` et `folders`.
  - `appimage` — extraire une AppImage et installer l’application, son lanceur,
    ses icônes et ses fichiers desktop/AppStream.
  - `deb` — reconditionner un `.deb` amont en conservant les métadonnées et
    scripts de maintenance nécessaires, avec version et architecture vérifiées
    ([Heroic](../../../recipes/packages/heroic-games-launcher-latest-deb/heroic-games-launcher-latest-deb.debscript), en amd64 et
    arm64, comme cas de référence). Suivre les releases GitHub `latest` avec
    sélection par architecture, empreinte SHA256 publiée et version lue du `.deb`.
  - `meta` — empaqueter un ensemble de dépendances, selon les besoins réels.
- [x] Partager `from = "git"` et `release = "latest"` entre les sources Git
  et les types `binary`, `deb`, `appimage`. Sélectionner les artefacts de
  release GitHub par type et architecture, avec motif `filename` facultatif.
- [x] Accepter `tag = "latest"` pour suivre les tags versionnés Git et les
  artefacts de la release GitHub associée (pré-releases incluses), avec
  vérification SHA256 et cache distinct du sélecteur de releases stables.
  FreeTube 0.26.1-beta est résolu sur amd64 et arm64 ; les deux `.deb` officiels
  sont vérifiés et reconditionnés en `0.26.1+makedebpkg1` avec dpkg-deb/fakeroot.
- [x] Accepter `type = "deb"`, `from = "apt"` et une URL HTTPS d’index `Packages`
  pour suivre directement la dernière version binaire par architecture. Comparer
  les versions Debian avec dpkg, extraire `Filename` et `SHA256`, puis réutiliser
  le backend de reconditionnement. Accepter aussi les index `Packages` comme
  liste de checksums `remote:`. Steam, Signal, Element et Brave servent de cas
  de référence.
- [x] Regrouper plusieurs paquets provenant d’index `Packages` dans une recette,
  avec source et version indépendantes par paquet et prise en charge d’une
  dépendance `Architecture: all` (Brave et son keyring).
- [x] Autoriser `sha256 = "skip"` explicitement pour les artefacts HTTPS directs
  `deb`, `binary` et `appimage`. Calculer et enregistrer le SHA256, appliquer
  le TTL et `--refresh`, et vérifier les octets du cache. Pour un `.deb` mobile
  (`pkgver = "latest"`), lire la version réelle du paquet sans Repology.
  Discord sert de cas de référence.
- [x] En l’absence de `buildsystem` sur une recette Git, installer directement
  les fichiers déclarés (scripts, polices, thèmes, firmwares). Utiliser `files`,
  `folders` et `local_files`. Conserver `auto` comme choix explicite.

### Priorité 3 — Détection automatique

- [ ] Ajouter `type = "auto"` et définir les règles de détection des modes
  particuliers, notamment DKMS via `dkms.conf`. Un type explicite est prioritaire.
  Préciser le comportement si la détection est ambiguë et si `type` est absent.
- [ ] Étendre la détection explicite `buildsystem = "auto"` aux archives sources
  extraites, avec un choix explicite en cas d’ambiguïté.

### Priorité 4 — Systemd et Debhelper

- [ ] Prendre en charge l'intégration de `dh_python3` avec les systèmes de
  construction existants. Lorsqu'une recette déclare `dh-sequence-python3`
  dans `makedepends`, étudier l'ajout automatique de `${python3:Depends}`
  au champ Depends généré. Valider la gestion du bytecode et des scripts
  de maintenance avec une application Python construite via Meson.
- [ ] Étendre `[systemd]` aux sources Debian reconstruites. Appliquer les options
  `enable` et `start` de `dh_installsystemd` en préservant les règles et scripts
  de maintenance amont. Définir la conduite à tenir en cas d’override existant.
- [ ] Ajouter la politique d’activation des unités utilisateur avec
  `dh_installsystemduser` et `[systemd.user] enable`. Vérifier les options prises
  en charge par le debhelper de la cible.
- [ ] Définir la gestion des unités systemd présentes dans les sources mais
  absentes du dossier d’installation. Réutiliser les champs `files` et
  `local_files` et la détection des unités installées par `dh_installsystemd`.
- [ ] Valider `dh_installtmpfiles` et `dh_installsysusers` avec de petits paquets.
  Réutiliser les séquences natives de Debhelper pour les fichiers correctement
  installés et leurs fragments de scripts de maintenance.
- [ ] Définir les niveaux de compatibilité debhelper supplémentaires (13 est
  actuellement utilisé), les restrictions d’architecture et les profils de build
  des relations ajoutées. Valider les extensions `dh-sequence-*` utiles aux
  nouveaux backends via les dépendances de construction.

### Priorité 5 — Isolation et caches

- [ ] Définir l’isolation supplémentaire hors réseau et l’éviction physique
  des caches.

### Évolutions selon les besoins

- [ ] Étudier le renommage des paquets amont reconditionnés avec `type = "deb"`
  selon `packages`, par exemple `heroic` vers `heroic-games-launcher`. Conserver
  la vérification de l’identité de l’artefact et définir les adaptations du champ
  `Package`, des relations Debian et des scripts de maintenance nécessaires à
  une installation et une migration correctes avec APT.
- [ ] Étudier la résolution implicite de `pkgver = "latest"` via Repology pour
  les artefacts directs lorsque `pkgver` est absent et `repology` est renseigné.
  Vérifier la déduction de la version des paquets et des URL, la gestion des
  checksums distants et la priorité des versions explicites, notamment pour
  `rust-latest-bin`.
- [ ] Résoudre les versions exactes des sources Debian via les index `Sources` et
  Debian Snapshot, puis exploiter ces métadonnées dans la CI et le futur catalogue
  Rust. Voir la [note de conception](plan-debian-source-versions.md).
- [ ] Enrichir les entrées des dépôts APT tiers dans le futur catalogue avec les
  versions et familles de paquets disponibles par variante et architecture,
  éventuellement via un fichier annexe TOML généré par CI dans chaque dossier
  de recette. Voir le [cas NVIDIA](plan-debian-source-versions.md#dépôts-apt-tiers--cas-nvidia).
- [ ] Étudier le suivi de branche et le verrouillage de version par Debstall,
  puis choisir un mécanisme après comparaison des paquets `.deb` de pinning,
  des préférences APT gérées directement et d'`apt-mark hold`, en privilégiant
  l'intégration native à Debian et la simplicité.
  Voir la [gestion commune des versions](plan-debian-source-versions.md#gestion-commune-des-versions-par-debstall).
- [ ] Ajouter `--analyse-source URL` pour générer un modèle de Debscript depuis
  une URL Git, une release (`…/releases/latest`, par exemple), une archive ou
  un fichier `.deb`, `.AppImage` ou `.dsc`. Déduire les champs fiables et laisser
  les autres à compléter. Définir l’enrichissement éventuel via les métadonnées
  des hébergeurs. Voir les [exemples de référence](docs/SOURCE-ANALYSIS.md) et le
  [plan détaillé](plan-backend.md#génération-assistée-de-recettes--évolution-future).
- [ ] Évaluer la prise en charge de SHA512 en Debscript. Le traducteur PAC
  accepte déjà cet algorithme.
- [ ] Arguments de nettoyage et option de désactivation des tests.
- [ ] Cache Cargo des index et dépendances Git.
- [ ] Acquisition des sous-modules et objets LFS pour les Debscripts.
- [ ] Releases sur d’autres hébergeurs et vérification des signatures de tags.
