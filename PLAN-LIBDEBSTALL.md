# Séparer Debstall et libdebstall

Proposition d’architecture pour exposer le moteur de Debstall à plusieurs
interfaces. `debstall` désigne la commande utilisateur. `libdebstall` désigne
la bibliothèque qui lit l’état, prépare les opérations et les exécute.

## Analyse de l’existant

- [debstall](debstall) interprète les options, prépare les variables globales,
  gère le terminal, traduit les messages, élève les privilèges et charge
  les scripts qui exécutent l’opération. Le routage vers le build en chroot
  est déjà identifiable, mais les scripts dépendent du contexte de ce lanceur.
- [search.sh](misc/scripts/search.sh) et [srcinfo.sh](misc/scripts/srcinfo.sh)
  fournissent les briques du catalogue. [package-groups.sh](misc/scripts/package-groups.sh)
  rapproche les métadonnées de Debstall de l’état dpkg et mélange encore
  lecture, formatage et retrait. Par exemple, `-L` affiche des groupes dans
  un terminal et des identifiants en sortie redirigée. La bibliothèque doit
  fournir les données des deux vues.
- [upgrade.sh](misc/scripts/upgrade.sh) relance `debstall -L` pour obtenir
  l’inventaire et combine détection et exécution. Le parcours
  [repo-upgrade.sh](misc/scripts/repo-upgrade.sh) applique les mises à jour des
  recettes `-repo` avant de rafraîchir APT. Le parcours de mise à jour des
  recettes ordinaires écarte actuellement les groupes `.dsc`.
- [apt-repo.sh](misc/scripts/apt-repo.sh) regroupe déclaration de la source,
  choix interactif, vérification de l’origine APT et écriture du suivi.
  Extraire d’abord la liste des candidats, puis laisser l’interface transmettre
  les noms et versions choisis. Le moteur doit vérifier leur origine à
  l’exécution.
- [source-install.sh](misc/scripts/source-install.sh) et
  [clean-build.sh](misc/scripts/clean-build.sh) fournissent les parcours de
  construction à réutiliser avec le moteur Bash de pacscripts. L’installation
  et la restauration des paquets s’appuient déjà sur APT et dpkg.
- [install.sh](install.sh) installe déjà `python3-apt`. La restauration
  des versions Debian et la vérification des candidats de dépôt en utilisent
  des extraits Python. C’est une base pour sortir ces lectures des scripts
  sans réécrire la résolution des dépendances.

## Architecture proposée

Démarrer avec un module Python importable `libdebstall` dans le même dépôt
et la même livraison que la CLI. Python convient aux résultats structurés
et permet de réutiliser `python3-apt` pour les versions et origines APT.
Conserver le format Bash des pacscripts et appeler les exécutants existants
par des adaptateurs étroits. La CLI actuelle peut déléguer commande par
commande à un adaptateur local pendant la migration.

```mermaid
flowchart TD
    CLI["debstall · CLI"] --> LIB["libdebstall"]
    CLI --> APT["Transaction APT"]
    FRONT["Autre interface"] --> JSON["debstall-engine · protocole JSON"]
    JSON --> LIB
    LIB --> STATE["Catalogue et métadonnées Debstall"]
    LIB --> READ["Lecture APT et dpkg"]
    LIB --> BUILD["Construction Bash et chroot"]
    LIB --> APPLY["Exécution privilégiée"]
    APPLY --> APT
    APPLY --> STATE
```

| Composant | Responsabilité |
| --- | --- |
| CLI `debstall` | Interface commune pour APT et les recettes. |
| `libdebstall` | État, candidats, plans, validation et suivi des transactions. |
| Protocole JSON | Accès au moteur depuis un processus local. |
| Adaptateurs | Lectures APT/dpkg, catalogue et exécutants Bash existants. |
| Exécution privilégiée | Applique les mutations validées et vérifie leur résultat. |

Un frontal Python peut appeler directement `libdebstall`. Un frontal écrit
dans n’importe quel langage peut lancer `debstall-engine` et échanger des
messages JSON versionnés sur ses flux d’entrée et de sortie. Le moteur
possède son propre worker de recettes pour les builds en chroot.
Le self-update `-U` relève de la distribution du client. L’upgrade de
paquets `-Up` relève du moteur.

### État partagé avec APT

`debstall` donne accès aux paquets binaires APT et aux recettes depuis
la même commande. Pour une recette, `libdebstall` prépare et produit
les `.deb`, puis transmet leur installation à APT. Celui-ci résout les
dépendances et applique les transactions. Dpkg fournit l’état installé
consulté à chaque opération. Debstall conserve la provenance des paquets
qu’il suit, leur appartenance à une recette et les choix de l’utilisateur.

Les paquets installés via Debstall sont visibles dans APT. Les opérations
lancées directement avec APT mettent à jour l’état dpkg que Debstall lit.
Un paquet retiré avec `apt remove` disparaît donc de `debstall -L`.
Un paquet installé directement via APT peut satisfaire une dépendance
de recette. L’inventaire général des paquets et le suivi propre à
Debstall répondent à deux usages distincts.

Le dépôt local signé rend les versions compilées disponibles comme
candidats APT. Les versions qui demandent encore un build restent
visibles dans les plans de recettes du moteur.

## Contrat initial à valider

Les noms suivants définissent la séparation recherchée. Valider le contrat
avec un appel Python direct, le protocole JSON et le parcours équivalent
dans la CLI.

- **Lire** avec `search`, `list_installed`, `get_updates` et
  `list_repo_packages`. Fournir des enregistrements avec origine, suite,
  architecture, version et groupe de recette. Distinguer une liste vide,
  des données périmées, un catalogue inaccessible et une version incompatible.
  Prévoir un rafraîchissement explicite séparé de ces lectures.
- **Préparer** avec `plan_install`, `plan_remove` et `plan_upgrade`. Un
  plan contient les versions visées, les groupes concernés, les builds
  nécessaires et les changements proposés. Une sélection manquante produit
  une réponse structurée que l’appelant complète, par exemple pour choisir
  i386 ou sélectionner les paquets d’un dépôt. Le frontal affiche et recueille
  le consentement avant application.
- **Appliquer** avec `execute(plan, progress=…)`. Fournir des événements
  structurés pour la progression, les diagnostics et les changements d’état.
  Rendre les erreurs identifiables par code et données afin que l’interface
  puisse les traduire. Les logs des outils restent disponibles pour le diagnostic.
- **Vérifier** l’état du plan avant les mutations. Si la suite, les origines,
  les candidats ou l’état dpkg ont changé, rendre un plan actualisé à examiner.
  Quand les binaires nécessitent un build, la simulation APT finale intervient
  une fois les artefacts disponibles. Présenter de nouveau la transaction si
  elle diffère de celle approuvée.

La bibliothèque reçoit son contexte explicitement, par exemple les chemins
de configuration, la suite et l’architecture, et les adaptateurs de test.
Les lectures s’exécutent en utilisateur ordinaire. Le build conserve son
isolement en chroot. Aux points qui modifient APT ou les métadonnées système,
l’exécutant acquiert les privilèges nécessaires et contrôle à nouveau le plan.
APT reste chargé de résoudre et d’appliquer la transaction. Debstall vérifie
ensuite l’état dpkg avant d’enregistrer la provenance. Documenter les limites
d’annulation et les reprises après une transaction partiellement appliquée.

## Plan d’action

### 1. Fixer la frontière et les contrats existants

- [x] Capturer le contrat historique du listage plat et groupé, y compris
  les identifiants historiques, les paquets multiarch, le filtrage des
  sélections APT et les erreurs dpkg.
- [x] Capturer le contrat de `-S` sur des catalogues locaux, notamment
  les motifs, les alias, les masques, le tri et les sorties sans résultat.
- [x] Capturer dans les tests de préparation l’ordre de `-Up`, les
  données de `-Lu`, la simulation de `-R --dry-run`, les choix natifs de
  `-P` et la sélection explicite des paquets `-repo`.
- [ ] Valider les sorties de ces commandes dans une installation Debian 13,
  avec et sans terminal.
- [x] Définir les objets de lecture des installations et des groupes.
  Tester les métadonnées des recettes classiques, `.dsc`, scindées et `-repo`.
- [x] Définir le résultat de recherche par nom avec identifiant, catalogue
  et erreurs de lecture du catalogue.
- [x] Définir les candidats, les diagnostics et les phases du plan de
  mise à jour.
- [x] Placer le module dans `libdebstall/` et le livrer avec l’installateur
  actuel, sa mise à jour et l’environnement du chroot.
- [ ] Valider l’installation, la mise à jour locale et la désinstallation
  sur Debian 13 dans la CI.
- [x] Ajouter la compilation Python avec `compileall` aux vérifications CI
  et exécuter localement le test de parité entre l’API et le rendu CLI.
- [x] Ajouter la vérification des types publics avec `mypy` à la CI
  Debian 13.

**Validation.** Les tests de compatibilité décrivent la commande actuelle
et le premier module s’importe sans terminal, réseau ou élévation.

### 2. Extraire un premier parcours en lecture seule

- [x] Extraire la lecture du suivi Debstall et son rapprochement avec dpkg.
  Lire les métadonnées comme des données. Reprendre le découpage actuel des
  groupes, des noms binaires et des architectures.
- [x] Faire de `debstall -L` le premier consommateur. Conserver la liste
  plate utilisée dans les scripts et le rendu groupé du terminal.
- [x] Brancher `-S` sur la recherche Python par nom de recette, y compris
  la recherche limitée à un dépôt. Vérifier la parité CLI/API sur des
  catalogues locaux et distinguer un catalogue inaccessible d’un résultat vide.
- [x] Brancher `-Sd` et `-Si` sur la lecture de `srclist` dans
  `libdebstall`. Tester les descriptions, les champs répétés et le
  ciblage des enfants scindés sur des catalogues locaux.
- [x] Brancher `-Lu` sur la détection Python en lecture seule. Utiliser
  directement l’inventaire et signaler les catalogues indisponibles, les
  incompatibilités et les recettes `.dsc` dont la version reste inconnue.

**Validation.** Un petit programme Python appelle la bibliothèque pour
lister des paquets et obtient les mêmes groupes que la CLI. La détection
des mises à jour n’installe ni ne construit de paquet.

### 3. Séparer la préparation des décisions utilisateur

- [x] Extraire la sélection et la simulation du retrait et de la
  restauration. Valider `-R --dry-run` et le refus d’une suppression hors
  groupe sur une simulation APT.
- [x] Séparer les candidats de `--repo-packages` du menu. Inclure la
  version, l’origine et l’architecture dans les sélections, puis simuler
  avec APT avant l’installation.
- [x] Préparer `-I`, `-IB` et `-Up` dans le moteur, avec choix
  d’architecture, provenance, cohérence des groupes et revalidation.
  Appliquer les mises à niveau `-repo` avant de rafraîchir APT et de
  recalculer les mises à jour ordinaires.

**Validation.** Les tests locaux comparent les plans obtenus par la CLI et
l’API Python, refusent les suppressions imprévues et détectent un candidat
devenu obsolète. La validation des opérations réelles sous Debian 13 reste
dans les tests d’intégration de l’étape 4.

### 4. Brancher l’exécution et la compilation

- [x] Retirer `aptitude` des dépendances du client et du chroot.
  Utiliser `python3-apt` dans le moteur pour vérifier les dépendances
  de compilation, de test et d’exécution, sélectionner les alternatives
  et lire la taille installée. Les tests APT couvrent les `Provides`
  versionnés et les architectures multiples sur un état isolé.
- [x] Brancher le retrait, la restauration et les sélections `-repo`
  sur un exécutant APT partagé. Resimuler avant application, refuser une
  transaction modifiée et émettre les événements de validation et d’exécution.
- [x] Confirmer auprès de dpkg chaque version et architecture des
  sélections `-repo` et des paquets du chroot avant d’écrire le suivi.
- [x] Exécuter les builds propres avec `libdebstall.builds`. Le moteur
  lance le worker Bash sans repasser par la CLI et remonte les événements
  par architecture. Refuser les artefacts si la recette a changé.
- [x] Faire appliquer les artefacts du chroot par l’exécutant APT partagé.
  Vérifier les fichiers, simuler le plan et confirmer les versions auprès
  de dpkg avant d’écrire le suivi.
- [x] Alléger `debstall` en déplaçant les commandes migrées et le menu
  `-repo` dans `cli/`, et les fonctions historiques dans
  `misc/scripts/runtime.sh`. Lire les masques de paquets comme des données.
- [x] Retirer les purges implicites du parcours Bash en cas d’échec APT,
  d’interruption ou d’échec de retour au répertoire courant.
- [x] Encapsuler le build hôte et ses hooks dans un worker Bash.
  Définir les réponses et sélections dans son contrat d’appel.
  Afficher les menus de compilation dans la CLI.
- [x] Réserver l’élévation à APT et à l’écriture du suivi pour le retrait,
  la restauration, la sélection `-repo` et le marquage `-M`.
- [x] Fournir à `_apt` une copie lisible des artefacts du chroot sous
  contrôle de root. Conserver la protection APT contre les suppressions.
  Autoriser la migration d’un `-repo` de `-pacstall` vers `-debstall`
  à révision égale ou supérieure, y compris dans le build hôte.
- [x] Verrouiller le suivi, vérifier les versions et architectures dans
  dpkg et reprendre une écriture interrompue au prochain changement.
  Conserver le format des fichiers de suivi existants.
- [x] Appliquer l’écriture du suivi via la lib pour les installations,
  le retrait, la restauration, le marquage et le rattachement des
  sélections après remplacement de dépôt. Vérifier les échecs et
  annulations par les tests de régression.

**Validation.** L’installation et le retrait d’un paquet témoin par
l’exécutant partagé ont réussi avec APT réel dans une racine dpkg
temporaire sur Debian 13. La CLI y a listé le paquet et simulé son
retrait. Les tests de reprise couvrent l’interruption d’une écriture
et le cas où dpkg a changé avant la reprise. Les installations et
mises à niveau gardent leur point d’élévation historique pour lancer
le worker Bash et préparer son environnement.

- [x] Valider `zlib-probe` avec `clean_build=false` dans Docker Debian 13.
  Compiler, installer, lister le groupe, retirer le paquet et vérifier
  la suppression de son suivi.
- [x] Répéter ce parcours pour `zlib-probe` avec un chroot Debian 13
  créé par `mmdebstrap` dans le conteneur.
- [x] Valider `nvidia-repo` dans Docker Debian 13. Installer et suivre
  `cuda-toolkit-config-common` depuis NVIDIA, détecter puis appliquer
  la mise à niveau `1.1-debstall5` vers `1.1-debstall6` avec une
  révision de test, conserver le groupe et le retirer avec `-R`.
  Utiliser `-Ns` à l’intérieur du conteneur pour compiler la recette.
- [x] Compiler Mesa 26.3.1 dans un chroot Debian 13 amd64, contrôler
  les artefacts exportés et vérifier la résolution des dépendances
  d’exécution avec `trixie-backports`.
- [x] Répéter ce build et ces contrôles dans un chroot Debian 13 i386.
  Les deux architectures requièrent `trixie-backports` pour
  `libwayland-client0` à partir de la version 1.24.

### 5. Stabiliser l’API

- [x] Documenter les objets, événements, erreurs et règles de compatibilité
  de `libdebstall` dans le [guide des frontends](docs/frontend-api.md).
- [x] Exposer les opérations de lecture, de préparation et d’application APT
  par un adaptateur local appelable comme sous-processus. Définir un
  protocole versionné, avec un objet JSON par ligne, des réponses et
  événements structurés, et les diagnostics techniques sur stderr.
  Transmettre les choix et confirmations du frontend au moteur. Exposer
  aussi la préparation des recettes et le worker de build propre.
- [x] Distribuer le lanceur `debstall-engine` séparément de la commande
  terminal et fournir au chroot un worker du moteur.
- [x] Valider en CI les groupes, plans, erreurs et événements de progression
  via l’API Python et le protocole. Tester le protocole avec un client
  externe qui communique uniquement par les flux du processus. Vérifier
  les scénarios correspondants dans la CLI `debstall`.

**Validation.** Le client Perl de régression compare les groupes et plans
avec la CLI et contrôle le refus, la modification et l’application d’un
plan. Dans Docker Debian 13, le protocole installé a sélectionné un paquet
via APT, suivi son groupe et retiré ce groupe. Le client externe a aussi
compilé MangoHud 0.8.4 en chroot amd64 via `debstall-engine` et vérifié
le `.deb` exporté dans un conteneur sans le frontend terminal ni ses
adaptateurs d’interface.

- [x] Faire passer les installations, les mises à niveau, les retraits et
  les sélections `-repo` de la CLI par `debstall-engine`. Le moteur décide
  des fournisseurs, prépare les transactions et sérialise les parcours
  d’écriture du worker hôte. La CLI affiche les événements et transmet
  les réponses.
- [x] Confier au moteur la recherche, la consultation, le téléchargement,
  le marquage et la modification des catalogues. La QA utilise un catalogue
  temporaire et lance la recette depuis le moteur.
- [x] Garder le client terminal sous l’identité de l’utilisateur. Pour une
  opération privilégiée, `sudo` lance le moteur. `-U` reste le mécanisme
  d’amorçage de l’installation historique. Les paquets de distribution se
  mettent à niveau avec APT.

La CLI a installé, mis à niveau et retiré une recette de test dans Docker
Debian 13. Le même test a couvert les paquets natifs, le marquage, les
catalogues et le menu NVIDIA. Le test de QA vérifie que le catalogue
configuré reste intact.

### 6. Livrer le moteur et la CLI par recette Debstall

- [x] Porter les parcours terminaux de `-I` et de `-Up` dans les
  scripts du moteur. Le frontend transmet les choix et confirmations
  et affiche les résultats.
- [x] Utiliser `python3-apt` et `apt_pkg` pour la recherche, la résolution,
  les téléchargements, les transactions, le marquage automatique et
  les dépendances de build. L’installateur amorce `python3-apt` via
  `apt-get` si la bibliothèque est absente.
- [x] Exposer l’installation et la mise à niveau via `debstall-engine`.
  Les frontends reçoivent les choix et les aperçus APT, puis répondent
  dans la même session JSON.
- [x] Détecter les mises à niveau des groupes construits à partir d’un
  `.dsc` avec `debian_version` dans `.SRCINFO`. Comparer les binaires
  issus de la source déclarée. Vérifier la version dans le changelog
  après application des patchs.
- [x] Donner au wrapper un parcours pour les paquets APT et les recettes.
  Présenter la provenance et demander un choix lorsqu’un nom désigne
  plusieurs candidats. Pour `-Up`, traiter les recettes de dépôt et
  rafraîchir l’index avant de calculer les mises à niveau restantes.
  Valider l’installation et la mise à niveau APT dans Docker Debian 13.
- [x] Publier les binaires installés de recettes dans le dépôt APT local
  signé et valider le cycle `apt remove` puis `apt install` de
  `zlib-probe` avec le suivi Debstall.
- [x] Créer la recette Debstall de distribution. Elle produit
  `python3-debstall` pour le moteur et `debstall` pour la CLI, qui dépend
  de la version correspondante du moteur.
- [x] Construire la recette en chroot sur Debian 13. Installer ses binaires
  pour tester la commande, l’import `libdebstall` et l’accès au moteur
  via `debstall-engine`. Vérifier que le paquet moteur fonctionne seul.
  Vérifier la mise à niveau et le retrait dans un environnement de test.

**Validation du moteur.** Dans Docker Debian 13, un client JSON a refusé
puis installé `zlib-probe` et l’a mis à niveau de `1.0-pacstall1` à
`1.0-pacstall2` avec suivi du paquet. Le client a installé `nvidia-repo`,
reçu les choix de paquets APT et choisi de conserver le dépôt seul.
Il a ensuite appliqué la révision `1.1-debstall6` du dépôt avant les mises
à niveau natives. Ces parcours fonctionnent avec le lanceur terminal et
ses adaptateurs retirés.

Dans Docker Debian 13, les deux révisions de la recette de distribution
ont été construites dans des chroots. Le moteur `python3-debstall` a été
installé seul, puis avec la CLI. Le protocole a détecté et appliqué la
mise à niveau de `7.3.2+debstall1` à `7.3.2+debstall2` pour les deux
paquets. Les tests ont aussi vérifié l’import Python, la commande `-V`,
le retrait de la CLI et la purge du moteur en conservant les métadonnées
des recettes. [Recette de distribution](packaging/README.md)

La feuille de route backend continue de suivre les améliorations de
détection, les fournisseurs, la publication locale et les validations
fonctionnelles. [Plan du backend](PLAN-BACKEND.md)

## Chantier ultérieur

PackageKit fera l’objet d’un projet distinct, après la restructuration,
la stabilisation de l’API et la livraison par recette Debstall. Reprendre
alors les scénarios graphiques de la feuille de route backend.
