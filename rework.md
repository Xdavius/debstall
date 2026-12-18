# Rework Debstall et makedebpkg

## Point de départ

- [x] Créer `feat/makedebpkg-rework` à partir de `main` dans le dépôt client.

`debstall` et `makedebpkg` sont deux commandes Bash. La branche
`feat/libdebstall-engine` sert de référence pour les comportements et les
tests déjà validés. Chaque case est cochée après vérification sur le parcours
correspondant.

## Organisation des dossiers

- `apps/debstall-sh/` contient la commande, ses scripts, les traductions,
  les complétions et les manuels.
- `apps/makedebpkg/` contient la commande, le lancement du chroot, le
  worker Bash et l’export des `.deb`.
- Les scripts d’administration restent dans `apps/debstall-sh/scripts/`.
  Le moteur possède ses scripts de construction dans `apps/makedebpkg/`.
  Debstall lui passe la recette et récupère les chemins des `.deb`.
- Les liens `./debstall-sh` et `./makedebpkg` permettent de lancer les commandes
  depuis la racine du dépôt.
- `apps/debstall-sh/scripts/update.sh` pilote les mises à jour de la CLI.
  Les anciennes branches distantes peuvent encore publier ce script sous
  l’ancien chemin `misc/scripts/update.sh`.

## Responsabilités

- `makedebpkg` prend un pacscript local et produit un ou plusieurs `.deb`.
  Il vérifie les sources, prépare le chroot, résout les dépendances de build
  dans ce chroot et exécute les fonctions du pacscript. Il indique quels
  fichiers ont été produits et rend un code de sortie fiable. Sur l’hôte,
  il écrit les artefacts et les journaux de build.
- `debstall` gère les catalogues, le choix entre APT et une recette,
  les confirmations, l’installation, la mise à niveau, le retrait et le
  suivi. Il appelle `makedebpkg` quand une recette doit être construite,
  présente la transaction et confie l’installation des `.deb` à APT.

## 1. Fixer le contrat du constructeur

- [x] Reprendre [le parcours de build propre](apps/makedebpkg/bin/makedebpkg)
  et fixer le contrat de `makedebpkg chemin/recette.pacscript`. Conserver
  `--suite`, `--arch`, `--output`, `--check` et `--with-debs` avec leurs
  usages actuels.
- [x] Renvoyer les chemins absolus des `.deb` produits avec `--print0`.
  Les chemins sont séparés par des octets NUL et les diagnostics vont sur
  stderr. Les tests couvrent les espaces, les paquets scindés, les collisions
  et le retrait des sorties partielles en cas d’échec.

## 2. Extraire `makedebpkg` en Bash

- [x] Déplacer le build depuis `--clean-build` vers
  `makedebpkg`. Lancer le constructeur avec la CLI Debstall absente.
  Garder `debstall --clean-build` comme appel de compatibilité.
- [x] Faire passer une recette classique, une recette `.dsc` légère et une
  recette scindée. Vérifier le contenu, le nom, la version et l’architecture
  des `.deb`, ainsi que l’état dpkg de l’hôte avant et après le build.

Dans Docker Debian 13, `makedebpkg` a construit `zlib-probe` en amd64,
une recette scindée produisant deux paquets `all` ainsi qu’une recette
source Debian native légère. Les contrôles ont vérifié leurs métadonnées
et le contenu des `.deb`. L’état dpkg de l’hôte de build est resté identique.
`--check` avec une dépendance fournie par `--with-debs` a résolu les
dépendances et renvoyé une liste d’artefacts vide. L’installation, la mise à
jour locale et la désinstallation des commandes ont aussi été vérifiées.

## 3. Raccorder les parcours Debstall

- [x] Raccorder `-B` puis `-I` au constructeur. Debstall résout la recette,
  récupère les artefacts annoncés et simule la transaction APT. Écrire le
  suivi seulement après vérification de l’installation dans dpkg.
- [x] Préserver les recettes avec `clean_build=false`. Vérifier le cas
  `nvidia-repo`, y compris l’application de la configuration pendant
  l’installation du `.deb`, le choix des paquets proposés et leur suivi.
- [x] Raccorder `-Up` au même parcours. Traiter les recettes de dépôt en
  premier, rafraîchir les index APT, puis mettre à niveau les autres recettes
  et enfin les paquets natifs. Vérifier les versions des groupes `.dsc`.
- [x] Vérifier les retraits de groupes, les simulations et la restauration
  des versions Debian.

Sur Debian 13, `-B` a exporté un `.deb` et `-I` a installé un paquet issu
d'une recette `.dsc`. `-Up` a mis à niveau `nvidia-repo`, rafraîchi les
index APT, mis à niveau la recette `.dsc`, puis traité les mises à niveau
natives. La simulation et le retrait du groupe NVIDIA ont inclus le paquet
choisi. Le retrait avec restauration a réinstallé la version Debian du
paquet de test.

Le suivi via dpkg et la refonte de `-L` sont détaillés dans la section
[Suivi des paquets dans dpkg](#suivi-des-paquets-dans-dpkg).

## 4. Finir la séparation et la valider sur Debian 13

- [x] Donner à `makedebpkg` la préparation des sources, l’exécution des
  fonctions des recettes et la création des `.deb`. Faire passer les recettes
  `clean_build=false` par le constructeur en conservant la construction sur
  la box. Debstall récupère les artefacts par la même interface dans les deux
  modes.
- [x] Garder dans Debstall la résolution des recettes de catalogue, la
  lecture de `.SRCINFO` pour les recherches et les mises à niveau, les
  transactions APT de la box et l’écriture du suivi. Pour une recette
  `-repo`, le moteur produit le `.deb` avec les fichiers du dépôt, puis
  Debstall installe le paquet et propose les paquets du dépôt.
- [x] Retirer `shared/scripts/` et installer les scripts sous
  l’application qui les utilise.
- [x] Vérifier que le moteur fonctionne seul et que la CLI l’appelle comme
  une commande, y compris pendant une mise à niveau et après une migration.

- [x] Construire MangoHud en chroot et tester l’installation, la mise à
  niveau et le retrait avec une petite recette de test. Utiliser une recette
  `.dsc` légère pour les régressions Debian et vérifier les métadonnées Mesa
  à partir de ses fichiers de recette et des résultats déjà disponibles.
- [x] Vérifier qu’un échec ou une annulation de build ne laisse ni paquet
  installé ni entrée de suivi, et que deux builds simultanés utilisent des
  espaces de travail distincts.
- [x] Documenter les deux commandes et l’interface entre elles.

Debstall reçoit la liste des artefacts par `makedebpkg --print0` dans les
deux modes. La mise à jour locale via `install.sh` a conservé le catalogue
existant en installant les deux commandes via leurs Makefiles. Deux builds
simultanés ont produit leurs paquets dans des espaces distincts. Un build
annulé et une recette en échec n’ont laissé ni installation ni suivi.
MangoHud 0.8.4 a été construit en chroot Debian 13 pour amd64, et une
petite recette `.dsc` a produit son `.deb`. La version de Mesa publiée
dans `.SRCINFO` correspond au changelog patché de la recette.

## 5. Distribuer les deux commandes

- [x] Ajouter un `Makefile` par application. Chaque `make install` prend
  en charge `DESTDIR`, et `install.sh` utilise ces deux points d’entrée.
- [x] Préparer la recette scindée `debstall` dans le dépôt `recipes`.
  Elle construit `makedebpkg` et `debstall`, la CLI dépendant du moteur.
- [x] Installer le constructeur seul sur Debian 13, puis ajouter la CLI.
  Vérifier la mise à niveau et le retrait des deux paquets.
- [x] Générer les index du catalogue sur la branche locale du dépôt `recipes`.
- [x] Publier le tag `v7.4.0` du client avant de publier la branche du
  catalogue. La recette utilise ce tag comme source.

Sur Debian 13, une archive locale du client a permis de construire les deux
paquets, d’installer le moteur seul, d’ajouter la CLI, de mettre les deux
paquets à niveau et de les retirer séparément. Le catalogue local a été
conservé pendant la mise à niveau.

PackageKit relève d’un chantier ultérieur, après le découpage, les tests et
la distribution des deux commandes.


## Suivi des paquets dans dpkg

- [x] Lire l’état des paquets installés et leurs champs Debstall dans dpkg.
  Utiliser les fiches historiques comme solution de repli pendant la migration.
- [x] Consulter les index signés d’une recette `-repo` dans un espace temporaire
  et présenter la sélection avant d’installer la source.
- [x] Installer le paquet du dépôt et les paquets choisis dans la même
  transaction APT. Conserver la sélection dans
  `X-Debstall-Selected-Packages` et la reporter lors des mises à niveau.
- [x] Synchroniser `-L` et `-L --groups` avec l’état réel dans dpkg.

Sur Debian 13, un dépôt local signé a permis de vérifier le menu avant
installation, la transaction unique, la lecture de la sélection dans dpkg,
sa conservation lors de `-Up` et la disparition d’un paquet de `-L`
après un retrait via APT. Une recette classique a aussi été exportée et
installée avec ses champs de suivi dans le `.deb`.
