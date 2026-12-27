# Plan de développement de makedebpkg

Moteur Rust autonome de construction de paquets Debian. Le travail se fait dans
`client/apps/makedebpkg/` et dans le dépôt de recettes. Le client Bash et le futur
wrapper Rust ont leur propre feuille de route.

| Dépôt | Branche de travail |
| --- | --- |
| `Xdavius/debstall` (localement `client/`) | `makedebpkg-rs` |
| `Xdavius/debstall-recipes` (localement `recipes/`) | `feat/makedebpkg-rework` |

Le [modèle de recette](../../../recipes/sample.debscript) donne les champs et
valeurs possibles. Le [guide Debscript](docs/DEBSCRIPT.md) décrit le contrat
actuel, le [guide du moteur](docs/ENGINE.md) son fonctionnement et
le [plan du client Rust](../debstall-rs/plan-lite.md) les travaux côté client.

## Priorité 1 — Champs de contrôle X-Debstall

- [ ] Auditer les champs `X-Debstall-*` avant de raccorder le client Rust.
  Déterminer le rôle et les consommateurs de chaque champ, choisir la
  nomenclature et décider des champs à conserver, migrer ou supprimer.
- Le moteur émet `X-Debstall-Kind: repository` et
  `X-Debstall-Engine: makedebpkg-rs` pour les paquets de configuration APT.
  `X-Debstall-Required-Repositories` indique les paquets de configuration
  nécessaires à la recette et à ses dépendances.
- Vérifier les lecteurs historiques du client Bash pour `X-Debstall-Kind`,
  `X-Debstall-Recipe`, `X-Debstall-Package`, `X-Debstall-Catalog`,
  `X-Debstall-Recipe-Depends`, `X-Debstall-Masks` et
  `X-Debstall-Selected-Packages`.
- Vérifier le passage des champs `XB-X-Debstall-*` du contrôle source aux
  paquets binaires, leur traitement lors du reconditionnement des `.deb`
  et la compatibilité avec les paquets déjà installés. Le moteur produit
  les champs et le client les lit pour ses transactions et son suivi.

## Principes

Garder le moteur autonome, avec Rust 2024 et les outils natifs de Debian.
Limiter les dépendances et conserver Rust 1.85 comme version minimale.
Maintenir le code et les commentaires en anglais et les diagnostics en anglais
et en français. Exécuter les phases des recettes dans le chroot et réutiliser
les acquisitions vérifiées selon leur TTL et la politique de rafraîchissement.
Respecter l’epoch Debian et les versions produites par le moteur, avec
`-makedebpkgREVISION` pour les paquets générés et `+makedebpkgREVISION` pour
les versions Debian reprises.

## État actuel

- **Sélection Git.** `git` suit le HEAD distant, `git:branch:<branche>` une
  branche, `git:release` la dernière release stable GitHub et `git:tag` le
  dernier tag versionné selon le tri Git, préversions incluses. Dans `from`,
  `git:tag:<tag>` sélectionne un nom exact et `git:commit:<id>` un commit
  complet. Une référence épinglée exige un `pkgver` fixe et le SHA-256 des
  sources. Les références mobiles acceptent `pkgver = "latest"`. Les anciens
  champs `branch`, `tag` et `release` restent lisibles. Les 13 recettes Git
  actives sont migrées. Heroic suit les releases stables et FreeTube les tags
  versionnés. Un artefact épinglé utilise son URL directe.
- **Artefacts et métadonnées.** Les types `binary`, `appimage` et `deb` acceptent
  des fichiers ou archives, des variantes par architecture et les artefacts
  de releases GitHub. Avec `type = "deb"`, `from = "apt"` suit les index HTTPS
  `Packages`, y compris les recettes regroupées comme Brave et son keyring.
  Les archives nommées, les variantes par sortie, les sommes distantes
  `remote:` et les dépendances sur les versions calculées sont utilisables.
  `rust-latest-bin` utilise Repology pour synchroniser ses six sorties.
- **URL HTTPS mobile.** `from = "url"` avec `pkgver = "latest"` suit une URL
  HTTPS unique sans variable de version ni requête Repology. La première
  acquisition repose sur HTTPS. Le moteur calcule le SHA-256 pour vérifier les
  réutilisations du cache. Discord lit la version du `.deb`. Pour une AppImage
  type 2, le moteur lit avec `unsquashfs` le champ `X-AppImage-Version` dans
  un fichier `.desktop` racine et échoue si ce champ manque.
- **Sources Debian.** `from` donne la suite source d’un paquet source nommé.
  Un `.dsc` local ou HTTPS est reconnu par son extension. Mesa prend ses sources
  dans sid et se construit pour Trixie avec Backports. Le moteur ordonne ses
  prérequis locaux libdrm, venus-protocol et wayland-protocols.
- **Construction et publication.** Le moteur utilise Rust et les outils natifs
  Debian, dont APT, dpkg, debhelper et mmdebstrap. Il crée un chroot par groupe
  compatible, construit sans privilèges et publie les résultats atomiquement.
  Makefile, CMake, Meson, Autoconf, Cargo, DKMS et l’installation directe de
  fichiers sont pris en charge. `pkgname`, `packages` et `package.optional`
  décrivent la recette et ses sorties. Les prérequis locaux peuvent sélectionner
  un binaire ou un groupe. Les règles de version Debian, l’epoch, les scripts de
  maintenance, le parallélisme et la coinstallabilité sont pris en charge.
- **Traducteur Pacscript.** Le plugin séparé `makedebpkg-pacscript` emploie le
  même moteur via un protocole JSON versionné. Il lit les métadonnées
  statiquement et exécute les phases dans le chroot Debian. Il couvre notamment
  les variantes Debian, les sources HTTPS ou locales, les sommes SHA-256 et
  SHA-512, les sous-modules et Git LFS. Le
  [guide du moteur et du plugin](README.md) détaille les limites du format.

## Validations

- Le 27 décembre 2026, `make check-all` exécuté hors ligne avec Rust 1.95
  et le plugin de test a donné 198 réussites et 30 tests ignorés sur le
  workspace. Les deux tests Python du dépôt de recettes passent.
- Les 28 recettes actives passent `--validate` et `--plan` pour Debian Trixie
  amd64. Les sélecteurs Git ont été vérifiés avec des dépôts locaux, dont un
  tag littéralement nommé `latest` et un commit épinglé.
- Les essais natifs antérieurs ont couvert de petits builds, les chroots partagés,
  les caches et interruptions, Lintian sur des paquets de dépôts, ainsi que
  libstrangle et MangoHud sur amd64 et i386. libstrangle a aussi été testé en
  coinstallation. Les six sorties Rust 1.100.1 ont été construites séparément
  sur amd64 et i386.
- [ ] Rejouer les builds en chroot sur un échantillon de recettes réelles après
  la migration Git. Vérifier les paquets du moteur et du plugin, les branches
  DKMS, FreeTube et Heroic. Rejouer la matrice sous Rust 1.85.1 et vérifier
  le moteur seul sans plugin.
- [ ] Valider la coinstallation et le rendu graphique de MangoHud. Revalider
  la publication multiarchitecture et l’installation des six paquets Rust
  après la correction des différences de documentation de `rust-src`.
- [ ] Auditer les licences et rechercher les dépendances de build masquées par
  les recettes précédentes dans un chroot partagé.

## Sources, suite cible et versions

1. **Suite source.** La syntaxe `source = "mesa"` et `from = "sid"` reste en place.
   Étudier `debian:sid` pour une source nommée, `local` pour les entrées locales
   et l’intérêt éventuel de `type = "dsc"`. Définir comment exprimer une version
   source Debian complète avec son epoch et sa révision. La note précédente
   proposait `source_version`. Comparer cette piste avec le rôle de `pkgver`.
   Chercher une version exacte dans les index `Sources` signés, puis dans Debian
   Snapshot si les miroirs l’ont retirée. Vérifier le `.dsc` et ses composants
   avant extraction. Snapshot permet de retrouver les fichiers et un index
   signé de la suite établit leur appartenance à cette suite.
2. **Suite cible.** Appliquer la priorité retenue `--suite` → `target` de la
   recette → configuration → suite de l’hôte. Aujourd’hui, un désaccord entre
   `--suite` et `target` produit une erreur. Retirer ce conflit et les `target`
   redondants. Conserver `arch` et `repository.targets`, avec vérification des
   variantes et des prérequis dans la cible résolue.
3. **Repology.** Étudier son déplacement vers la CI pour maintenir des versions
   fixes. Tester le manifeste officiel `channel-rust-stable.toml` pour résoudre
   ensemble les archives de `rust-latest-bin` et leurs empreintes.
4. **Résolution, acquisition et persistance.** Un `.debscript` local doit
   fonctionner seul. La résolution doit être utilisable sans écrire de
   lockfile, télécharger deux fois le même fichier ou recalculer une empreinte
   déjà vérifiée. Étudier `--resolve`, `--lock` et `--locked`. Le moteur lirait
   ou générerait un verrou à la demande. La CI pourrait maintenir les verrous
   et le catalogue, que le futur wrapper pourrait consulter.
5. **Retraits rapides.** Distinguer fraîcheur des métadonnées et présence des
   fichiers en cache. Prévoir une résolution dynamique à la demande si une URL
   versionnée disparaît entre deux passages de la CI. Une divergence avec une
   empreinte verrouillée doit être signalée. La syntaxe du mode dynamique,
   la portée du lockfile et la politique de repli restent à définir.

### Cas à conserver pour les essais

- **Discord** illustre un `.deb` à URL mobile sans empreinte publiée.
- **Epic Games Launcher Linux** fournit des `.deb` et des AppImages. Dans la
  preview AppImage examinée, `X-AppImage-Version` était absent. La version
  figurait dans la redirection et le manifeste CycloneDX. Chercher une règle
  générique avant de créer une recette.
- **Tachyfy** illustre les URL versionnées susceptibles de disparaître. Les
  [manifestes amd64](https://tachyfy.app/updates/latest-linux.yml) et
  [arm64](https://tachyfy.app/updates/latest-linux-arm64.yml) fournissent
  version, URL et SHA-512 pour DEB et AppImage. Le `.deb` amd64 et l’AppImage
  arm64 de la version 1.0.44 ont été vérifiés pendant la session précédente.
  Les recettes Epic et Tachyfy restent à écrire si ces cas sont retenus.

## Interface avec la CI et le client

- [ ] Fournir les métadonnées de recette et de résolution nécessaires à la CI
  du dépôt de recettes. Le schéma du catalogue et ses usages sont suivis dans
  le [plan du client](../debstall-rs/plan-lite.md#1-catalogue-et-sélection).

## Autres travaux du moteur

- [ ] Compiler depuis des archives sources et réutiliser un dossier `debian/`
  amont dans un dépôt Git. Préserver les règles et scripts Debian, puis appliquer
  les adaptations du moteur. Utiliser Lutris comme cas Meson et Python.
- [ ] Étendre Debhelper aux projets Python (`pybuild` et `dh_python3`), aux
  systèmes supplémentaires (qmake, Ant, Perl, Ninja) et, selon les besoins,
  à un parcours avec phases déclarées. Étudier `type = "auto"` pour DKMS et
  `buildsystem = "auto"` pour les archives. Traiter les détections ambiguës.
- [ ] Étendre la politique systemd aux sources Debian et aux unités utilisateur.
  Tester tmpfiles et sysusers. Définir les niveaux de compatibilité Debhelper
  au-delà de 13, les profils et les restrictions d’architecture.
- [ ] Étudier le renommage d’un `.deb` reconditionné, en couvrant l’identité du
  paquet, les relations, les scripts de maintenance et la migration APT.
- [ ] Préciser l’isolation hors réseau et l’éviction physique des caches.
  Évaluer SHA-512, sous-modules, LFS, caches Cargo, autres hébergeurs de releases,
  signatures de tags et options de nettoyage ou de désactivation des tests.
- [ ] Étudier `--analyse-source URL` pour générer un modèle éditable à partir
  d’une URL Git, d’une release ou d’un artefact. Préremplir les champs fiables et
  laisser les autres à compléter. Voir les [cas de référence](docs/SOURCE-ANALYSIS.md).

## Historique

Les journaux d’essais et les recherches détaillées sur Snapshot, NVIDIA et
VSCodium restent accessibles dans Git. Depuis le dépôt `client`, consulter
`git show 3465bb4:apps/makedebpkg/plan-backend.md` ou
`git show 3465bb4:apps/makedebpkg/plan-debian-source-versions.md`.
