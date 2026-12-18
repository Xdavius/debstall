# Plan du backend Debstall

<!--
Consigne de mise en forme des tableaux, à appliquer à chaque modification.
Aligner les colonnes avec des espaces et vérifier leur alignement avant de terminer.
La largeur maximale d’un tableau est de 134 caractères par ligne, espaces compris,
soit la largeur de la ligne suivante avec un espace après le dernier séparateur.
| ----------------------- | ------------------------------------------------------------------------------------------------------- |
Raccourcir les cellules ou répartir le contenu en plusieurs tableaux ou paragraphes
pour respecter cette limite.
-->

Audit du code local effectué le 15 décembre 2026 dans les dépôts `client`
et `recipes`. Les cases cochées décrivent les mécanismes présents dans le
code. Les résultats d’essais antérieurs sont conservés comme historique
et les validations de la prochaine fonctionnalité restent à effectuer.

Debstall s’organise autour de deux commandes. `debstall` gère les catalogues,
la recherche, les choix utilisateur et les transactions de la machine.
`makedebpkg` prépare les sources et produit les `.deb`. APT résout les
transactions et dpkg fournit l’état installé. Le backend utilise Bash, AWK
et les outils Debian. Les usages historiques de Python pour APT font partie
du travail de migration.

La fonctionnalité en cours est le parcours interactif commun
`debstall <terme>` et `debstall -I <paquet-ou-source>`, avec fournisseurs APT, recettes,
sélection multiple de binaires et session de construction partagée.
Les sections 2 à 5 définissent son périmètre et son ordre de réalisation.
Le [plan du rework](rework.md) conserve l’historique de l’extraction du moteur.

## Règles du backend

- Le backend doit être écrit en Bash, avec AWK et les outils Debian lorsque
  nécessaire. Aucun code Python ni dépendance Python ne doit être ajouté.
- La recherche, les index, la sélection et les transactions de la nouvelle
  fonctionnalité doivent respecter cette règle.
- Les appels Python déjà présents dans les parcours APT doivent être
  recensés et migrés vers les outils Debian dans le travail restant.

## 1. État audité des composants

| Composant               | En place                                                                                                |
| ----------------------- | ------------------------------------------------------------------------------------------------------- |
| CLI et constructeur     | Commandes séparées et sessions multi-recettes avec `makedebpkg --batch`.                                |
| Recherche des recettes  | Recherche générique, sources et binaires, menu avec sélection multiple.                                 |
| Recherche des candidats | Versions APT par dépôt, Backports, priorités et sortie TSV.                                             |
| Installation            | Archives vérifiées, sélection de sorties et index temporaire pour la transaction APT.                   |
| Sources Debian          | Debscripts acquis depuis le catalogue et sources construites avec leurs patches.                        |
| Dépendances locales     | Dépendances imbriquées et cache des artefacts communs pendant une session.                              |
| Multiarch               | Sessions par architecture, choix i386 explicite et contrôles des artefacts.                             |
| Recettes de dépôt       | Parcours existant de configuration, sélection et suivi des paquets du dépôt.                            |
| Backports               | Versions affichées si indexées, activation déclarée par la recette et consentement hôte.                |
| Suivi                   | Champs dpkg annotés sur les artefacts et vérification de l’installation finale.                         |

| Composant               | Travail restant pour le parcours commun                                                                 |
| ----------------------- | ------------------------------------------------------------------------------------------------------- |
| CLI et constructeur     | Valider les petits builds réels et compléter les contrôles de reprise.                                  |
| Recherche des recettes  | Compléter les filtres de compatibilité des catalogues historiques.                                      |
| Recherche des candidats | Améliorer le diagnostic des index indisponibles et la couverture des métadonnées.                       |
| Installation            | Intégrer davantage les recettes de dépôt au plan commun.                                                |
| Sources Debian          | Fixer la version des sources mobiles avant construction.                                                |
| Dépendances locales     | Anticiper les conflits entre recettes et conserver les caches entre sessions.                           |
| Multiarch               | Élargir les validations de coinstallation et de changement de fournisseur.                              |
| Recettes de dépôt       | Migrer les fonctions Python historiques et unifier davantage la préparation.                            |
| Backports               | Préférences persistantes par composant.                                                                 |
| Suivi                   | Adapter `-Lu` et `-Up` aux debscripts et aux sous-ensembles de sorties choisis.                         |

### Acquis à réutiliser

- [x] Séparer `debstall` et `makedebpkg`, installer les deux via leurs
  Makefiles et conserver `debstall --clean-build` comme entrée de compatibilité.
- [x] Fournir les chemins absolus des artefacts par `--print0`, avec les
  diagnostics sur stderr. Le moteur gère aussi `--with-debs`, `--check`,
  `--srcinfo`, `--validate` et le mode `--host` selon le type de recette.
- [x] Lire et valider les debscripts dans le constructeur. Prendre en charge
  les sources Debian et les sources Git DKMS. [Lecture des debscripts](apps/makedebpkg/lib/debscript.sh)
- [x] Produire les métadonnées natives à partir du changelog Debian patché.
  [Sources Debian](apps/makedebpkg/lib/debian-source.sh)
- [x] Préparer les artefacts accessibles à `_apt`, simuler leur installation,
  installer via APT et vérifier l’état dans dpkg. `-IB` permet leur export.
  [Installation](apps/debstall-sh/scripts/source-install.sh)
- [x] Lire les champs de suivi dans dpkg, lister les groupes et simuler
  leur retrait ou leur restauration. Les fiches historiques servent à la
  migration. [Suivi](apps/debstall-sh/scripts/package-groups.sh)
- [x] Lire les index d’une recette de dépôt dans une configuration APT
  temporaire, proposer les paquets et enregistrer la sélection dans
  `X-Debstall-Selected-Packages`. [Dépôts](apps/debstall-sh/scripts/apt-repo.sh)
- [x] Détecter les mises à niveau sans compiler et traiter les recettes
  de dépôt avant les autres recettes, puis les paquets natifs lors de `-Up`.
  [Mises à niveau](apps/debstall-sh/scripts/upgrade.sh)

Les essais consignés dans le rework couvrent le moteur seul, les recettes
classiques, scindées et `.dsc`, l’installation et la migration des deux
commandes, l’accès de `_apt`, les annulations et les builds concurrents.
Des tests ciblés existent également pour les debscripts, DKMS, Backports,
les dépendances et la recherche locale des candidats dans `tests/`.
La suite des tests Bash client a été réexécutée dans Debian 13 pendant
l’implémentation. Les validations des nouveaux parcours sont détaillées ci-dessous.

### État de la nouvelle implémentation

- [x] Raccorder `debstall <terme>`, `-I` et `-S` au même modèle de résultats
  en Bash et AWK, avec sélection de numéros et de plages.
- [x] Lire les versions et origines dans les index APT via `indextargets`,
  `apt-helper` et `apt-cache policy`. Inclure les versions Backports disponibles.
- [x] Publier les recettes et leurs fichiers dans `candidates.index` et
  `recipe-files.index`, avec lecture déclarative des debscripts.
- [x] Acquérir les archives APT sélectionnées et vérifier leur identité et SHA256.
- [x] Ajouter `makedebpkg --batch` pour plusieurs recettes dans un chroot
  commun par suite et architecture, avec sorties distinctes par recette.
- [x] Réutiliser les dépendances locales communes construites pendant la session.
- [x] Exposer les artefacts à APT dans un index temporaire et demander
  explicitement les sorties sélectionnées. APT résout les dépendances locales.
- [x] Vérifier les conflits de sélection et les versions `Multi-Arch: same`.
- [x] Valider une transaction APT réelle avec deux recettes simulées, une
  dépendance locale requise et une sortie non sélectionnée. Les tests Bash
  de préparation vérifient un bootstrap pour deux recettes.
- [x] Valider deux petits builds réels dans un seul chroot, puis le parcours
  CLI complet avec sélection, construction, installation APT et suivi dpkg.
  Les recettes de test produisent chacune un fichier texte.

### Limites et suites identifiées

- Les versions des sources mobiles des debscripts sont résolues pendant la
  préparation des sources dans le chroot. Leur gel avant construction reste à faire.
- Les mises à niveau historiques restent fondées sur `.SRCINFO` et les
  pacscripts. Il faut étendre `-Lu` et `-Up` aux debscripts du nouvel index
  et conserver les sous-ensembles de binaires sélectionnés.
- Les recettes de dépôt utilisent leur parcours d’activation et de sélection
  existant, avant la transaction commune des autres choix.
- Les caches du chroot et des dépendances sont réutilisés pendant une session.
  La conservation des caches de téléchargement entre sessions reste à faire.
- Les conflits de dépendances entre recettes d’une session sont actuellement
  détectés par APT pendant le build. Leur anticipation dans un graphe commun
  reste à compléter.
- Le constructeur prend en charge les sources Git DKMS et Cargo. Le prototype
  debscript Debstall Git/Makefile reste à raccorder. Le catalogue publie sa recette
  pacscript existante lorsque le prototype ne peut pas être validé.
- Les anciennes fonctions APT de sélection des recettes de dépôt et de
  restauration Debian utilisent encore Python et doivent être migrées.

## 2. Recherche et sélection communes

### Entrées de la CLI

L’entrée générique est `debstall <terme>`, où le terme désigne le paquet
à rechercher. La saisie peut être un nom de binaire, de source, de recette
ou une expression de recherche, par exemple `debstall "terme à rechercher"`.
Mesa sert de cas de référence pour valider la relation entre source et
binaires. Le parcours commun s’applique à tous les termes recherchés.

| Commande cible                    | Parcours attendu                                                                               |
| --------------------------------- | ---------------------------------------------------------------------------------------------- |
| `debstall <terme>`                | Rechercher le terme, présenter les fournisseurs et les binaires associés, sélectionner puis    |
|                                   | préparer l’installation.                                                                       |
| `debstall -I <paquet-ou-source>`  | Ouvrir le même parcours de choix à partir du nom de paquet, de source ou de recette.           |
| `debstall -I <binaire>`           | Présenter les fournisseurs et architectures de ce binaire.                                     |
| `debstall -I nom1 nom2`           | Rassembler les demandes dans une sélection et un plan communs.                                 |
| `debstall -S terme`               | Rechercher dans les sources de candidats communes et afficher les résultats.                   |
| `debstall -IB recette`            | Réutiliser la préparation des recettes et exporter les binaires choisis.                       |

- [ ] Réutiliser un même modèle de résultats pour la recherche et
  l’installation. Préserver les parcours existants des fichiers locaux,
  des recettes scindées et des sélections explicites de catalogue.
- [ ] Rechercher par nom de recette, nom de source Debian et nom de binaire.
  Proposer aussi une recherche textuelle pour le parcours interactif.
- [ ] Afficher des groupes par fournisseur et version de source, contenant
  leurs binaires et architectures. Un groupe source sert à naviguer vers
  les paquets installables.
- [x] Numéroter les choix et permettre plusieurs sélections, avec saisie
  de numéros et de plages. Afficher la sélection avant confirmation.
- [x] Pour un binaire précis, présenter directement ses fournisseurs.
  Pour une source comme Mesa, permettre de choisir les binaires du groupe.
- [x] Identifier les choix contradictoires pour un même paquet et une même
  architecture, puis demander leur résolution avant la construction.
- [ ] Définir les règles de sélection explicite sans terminal. Une ambiguïté
  doit produire un diagnostic exploitable. Conserver une sortie structurée
  commune au menu et aux usages automatisés.

### Candidats APT par dépôt

- [x] Lire les versions disponibles depuis les index APT locaux et leurs
  origines. Utiliser `apt-get indextargets`, `apt-helper`, `apt-cache policy`
  et les règles de version Debian, conformément à la règle sans Python.
- [x] Relier les binaires à leur source pour chaque version examinée.
  Afficher le nom, la version binaire, la source et sa version, l’architecture,
  le dépôt, la suite et le composant. Signaler l’état installé, le candidat
  APT par défaut et la priorité APT.
- [x] Afficher Trixie, Trixie Updates, Security, Backports et les dépôts
  tiers selon leur configuration et leurs index disponibles. Les versions
  de Backports doivent apparaître même si leur priorité laisse une autre
  version comme candidat par défaut.
- [x] Conserver l’identité du dépôt et de la suite sélectionnés jusqu’à
  l’acquisition, la simulation et l’installation. Traiter les versions
  identiques publiées par plusieurs dépôts et vérifier leur provenance.
- [ ] Exposer les restrictions APT et la compatibilité des architectures
  avant de rendre un choix applicable.
- [ ] Distinguer une source absente, des index manquants ou indisponibles,
  une métadonnée absente et un résultat incompatible. Une recherche peut
  exploiter les index locaux disponibles et signaler ses résultats partiels.

### Recettes et métadonnées du catalogue

- [ ] Indexer les pacscripts et les debscripts, leurs binaires déclarés,
  les substitutions `gives`, les dépendances locales, la provenance des
  sources, la suite cible et les architectures.
- [ ] Générer les métadonnées lors de la préparation du catalogue et les
  lire pendant la recherche. Réutiliser le lecteur déclaratif des debscripts
  et la génération native du moteur pour les informations nécessaires.
- [x] Adapter l’acquisition des recettes et de leurs fichiers associés,
  dont les patches et les sous-recettes locales, au format publié.
- [ ] Pour une source mobile comme Sid, distinguer la version indexée et
  la version effectivement résolue. Fixer la révision ou la version des
  sources utilisées dans le plan et revalider si elle a changé.
- [ ] Mesurer la couverture des métadonnées des catalogues utilisés,
  y compris Pacstall pour les recettes réutilisées.

## 3. Cas de référence Mesa

La recette actuelle se trouve dans le dépôt voisin,
[mesa.debscript](../recipes/packages/mesa/mesa.debscript). Elle déclare
`source = "mesa"`, `from = "sid"`, `target = "trixie"`,
`debian_backports = true`, `clean_build_on_disk = true` et les architectures
amd64/i386. Elle applique `trixie-toolchain.patch`.

Ses `pacbuilddeps` sont Venus Protocol et Wayland Protocols. Sa dépendance
runtime locale `pacdeps` est libdrm. Ces déclarations pilotent déjà le
backend Debian et doivent être reprises dans le plan de construction.

Les sorties déclarées comprennent `libegl-mesa0`, `libgbm1`,
`libgl1-mesa-dri`, `libglx-mesa0`, `mesa-libgallium`, `mesa-opencl-icd`,
`mesa-va-drivers`, `mesa-vdpau-drivers` et `mesa-vulkan-drivers`.

- [ ] Avec `debstall mesa` et `debstall -I mesa`, proposer les binaires APT
  issus de la source Mesa, regroupés par version et fournisseur disponible.
  Inclure Backports quand il est configuré et indexé.
- [x] Présenter la recette comme une construction des sources de Sid pour
  Trixie, avec ses sorties déclarées, ses architectures et ses dépendances.
- [x] Permettre de sélectionner plusieurs sorties d’une même construction.
  Le constructeur peut produire d’autres binaires pendant le build. Le plan
  d’installation contient les choix et les dépendances résolues par APT.
- [x] Construire chaque source une fois par version, cible et architecture,
  puis réutiliser ses artefacts pour tous les binaires sélectionnés.
- [x] Préserver le rôle distinct des `pacbuilddeps` et des `pacdeps`, avec
  publication des dépendances runtime nécessaires à la transaction.
- [ ] Reprendre la proposition d’activation de Backports sur l’hôte quand
  la recette le demande. Montrer cette modification dans la préparation du
  plan et recalculer les candidats après activation et actualisation des index.
- [ ] Vérifier la cohérence des paquets Mesa/libdrm et des variantes i386
  déjà installées lors du choix d’un fournisseur.

## 4. Sessions de construction partagées

- [x] Étendre le contrat de `makedebpkg` pour traiter une liste de recettes
  dans une session, en conservant l’appel actuel à recette unique.
- [ ] Regrouper les constructions compatibles dans un même chroot de session,
  selon la suite cible, l’architecture et la configuration APT nécessaire.
  Prévoir des sessions distinctes pour amd64 et i386.
- [x] Conserver le chroot entre les constructions de cette session pour
  réutiliser les outils et dépendances installés, ainsi que les index APT.
  Détecter les contraintes de dépendances incompatibles et adapter les
  regroupements avant de lancer les builds concernés.
- [ ] Planifier les dépendances avant leurs consommateurs. Détecter les cycles
  et réutiliser les artefacts des dépendances communes déjà construites.
- [ ] Prévoir des caches réutilisables pour les téléchargements APT et les
  sources, avec vérification d’intégrité et accès concurrents cohérents.
  Le partage du chroot couvre une session. La réutilisation des caches doit
  aussi éviter les téléchargements identiques entre sessions compatibles.
- [x] Isoler les répertoires de travail et les sorties de chaque recette,
  en conservant l’attribution des artefacts à la bonne recette et version.
- [x] Maintenir la validation runtime à partir de l’état cible approprié.
  Les dépendances ajoutées pour un build précédent ne doivent pas masquer
  une dépendance runtime absente sur la machine cible.
- [x] Préserver le choix de construction sur disque de Mesa, l’exécution
  sans privilèges du build et le mode hôte des recettes qui le déclarent.
- [ ] Définir le nettoyage après succès, échec et annulation, la conservation
  des caches valides et le comportement de reprise. Vérifier deux sessions
  simultanées et l’attribution des sorties partielles.

## 5. Plan commun et installation

- [ ] Rassembler tous les choix avant de construire ou d’installer.
  Dédupliquer les demandes et les constructions, vérifier les architectures
  et identifier les dépendances, conflits et changements de fournisseur.
- [ ] Présenter les téléchargements APT, les constructions, les sources
  nécessaires, les changements de dépôts et les versions attendues.
- [ ] Réutiliser les contrôles de suivi et de masquage des recettes existants.
- [ ] Après acquisition et construction, vérifier les noms, versions,
  architectures et origines des artefacts. Simuler la transaction APT commune
  avec les binaires sélectionnés et leurs dépendances runtime.
- [ ] Montrer les suppressions, rétrogradations, remplacements et dépendances
  supplémentaires calculés par APT. Vérifier les versions des paquets
  coinstallés `Multi-Arch: same` avant application.
- [ ] Appliquer les choix validés dans une transaction APT commune, puis
  vérifier l’état dpkg. Prévoir le diagnostic et la reprise si APT ou dpkg
  s’interrompt après une modification partielle de l’hôte.
- [ ] Étendre le suivi aux binaires sélectionnés et aux fournisseurs retenus,
  en réutilisant les champs `X-Debstall-*` et la lecture de dpkg.
  Reporter cette sélection dans `-L`, `-Lu`, `-Up` et le retrait/restauration.

### Ordre de réalisation et validation de la fonctionnalité

1. Compléter l’index des recettes et l’acquisition des debscripts.
2. Énumérer les versions APT par dépôt et définir les résultats communs.
3. Raccorder `debstall terme` et `-I` au menu avec sélection multiple.
4. Préparer le plan commun et les sessions du constructeur.
5. Regrouper la simulation, l’installation et le suivi des choix.
6. Valider les parcours interactifs et automatisés, puis mettre à jour
   l’aide, les complétions et la documentation utilisateur.

- [x] Une recherche Mesa retrouve la source, ses binaires et son debscript.
- [ ] Une fixture APT présente Trixie et Backports avec des versions
  différentes. Backports apparaît même quand il n’est pas candidat par défaut.
- [x] Les choix multiples de deux sorties d’une recette entraînent une
  construction par architecture et installent la sélection résolue.
- [ ] Deux recettes compatibles partagent effectivement leur chroot et
  réutilisent leurs dépendances et téléchargements communs.
- [ ] Les cas multiarch, variantes `all`, conflits de fournisseur, index
  indisponibles, annulation et échec intermédiaire donnent un état cohérent.
- [ ] Les entrées historiques de `-I`, les recettes scindées, les fichiers
  locaux et les recettes de dépôt conservent leurs parcours pris en charge.
- [ ] Utiliser de petites recettes pour les builds de régression et les
  métadonnées Mesa pour la recherche. Le build complet Mesa reste une
  validation d’intégration dédiée.

## 6. Réutilisation des binaires et dépôt local

- [x] Exporter les `.deb` produits et les transmettre à APT.
- [ ] Retrouver un binaire déjà construit par recette, version, sources,
  suite, architecture et configuration de construction pertinentes.
- [ ] Publier les binaires réutilisables dans un dépôt APT local signé,
  accessible à `_apt`, avec séparation construction/publication.
- [ ] Définir rétention, nettoyage, rotation des clés et reprise d’une
  publication interrompue. Vérifier une réinstallation depuis le dépôt.

## 7. Fournisseurs persistants, profils et maintenance du moteur

- [x] Ajouter le backend Cargo des debscripts Git et la recette `xboxctl`,
  avec tag fixe, dépendances verrouillées, compilation et tests hors ligne,
  installation des binaires et fichiers annexes, et dépendances runtime Debian.
- [x] Construire `xboxctl` 0.9.2 pour amd64 en chroot Trixie avec Rust de
  Backports. Les 86 tests exécutés passent, avec un test amont ignoré qui
  nécessite un firmware officiel. La recette corrige la réponse du simulateur
  Nano utilisée par les tests. Le binaire et la règle udev sont présents.
- [x] Ajouter `debian-fastforward-repo` pour les quatre suites Trixie,
  avec clé officielle vérifiée et préférence `100` par suite. Le paquet
  installe son fichier `.pref` et l’aperçu APT applique cette politique.
- [ ] Migrer les fonctions historiques `apt_repo_candidates` et
  `package_group_distro_versions` vers Bash et les outils APT pour achever
  l’application de la règle sans Python.

- [x] Activer Backports dans le chroot Debian lorsque la recette le déclare,
  et proposer la recette `debian-backports-repo` sur l’hôte avant installation.
  [Parcours Backports](apps/debstall-sh/scripts/source-install.sh)
- [ ] Définir les préférences persistantes par composant pour Backports et
  Fast Forward et les faire respecter pendant les mises à niveau.
- [ ] Vérifier les transitions de suite et les fournisseurs absents, vides
  ou temporairement indisponibles.
- [ ] Valider le retour aux paquets Debian pour Mesa/libdrm, en amd64 puis
  avec i386, en réutilisant les artefacts disponibles.
- [ ] Vérifier l’origine des en-têtes et les signatures requises pour les
  profils noyau. Réutiliser les mécanismes DKMS déjà présents.
- [ ] Examiner les appels restants à `aptitude` dans les contraintes et la
  sélection des fournisseurs, vérifier les équivalences APT, puis réduire
  les dépendances du moteur. [Contraintes](apps/makedebpkg/scripts/version-constraints.sh)

## 8. PackageKit et mises à jour hors ligne

- [ ] Après validation des parcours CLI, raccorder `RefreshCache` et
  `GetUpdates` à la détection. Vérifier l’affichage d’une mise à jour de
  recette avant la production des binaires dans une VM.
- [ ] Réutiliser les plans et transactions de la CLI dans Discover et
  GNOME Software, avec progression, refus et annulation.
- [ ] Préparer tous les binaires et dépendances avant une mise à niveau
  hors ligne, vérifier son application sans réseau et le retour au backend
  APT standard.
