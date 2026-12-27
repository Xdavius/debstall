# Plan de développement du client Rust de Debstall

Permettre de rechercher, installer et mettre à jour un logiciel sur Debian avec
le même parcours, qu’il soit fourni par un dépôt APT ou par une recette.
Le [nom de la commande](naming.md) reste à choisir.

## État actuel

- `debstall-sh` est le client existant. Il sert de référence pour la recherche
  par binaire, source ou recette, la sélection multiple, l’aperçu APT et le
  suivi dpkg. Son contrat de construction historique utilise `--batch`.
- `makedebpkg` est le moteur Rust autonome. Il accepte plusieurs recettes,
  groupe les builds compatibles et renvoie les chemins des binaires produits.
  Le [plan du moteur](../makedebpkg/plan-lite.md) suit ses validations, la
  sélection des sources et le futur verrouillage.
- Le client Rust est au stade du plan. Il prépare les choix, appelle le moteur
  pour les recettes et confie la résolution binaire et l’installation à APT
  et dpkg. L’administration par les outils Debian doit rester possible.

## 1. Catalogue et sélection

- [ ] Définir les données que le client attend du catalogue, puis remplacer
  `candidates.index` et les listes historiques. La CI du dépôt de recettes
  publiera le catalogue et ses fichiers associés. Elle pourra utiliser les
  métadonnées statiques produites par le moteur, y compris via le plugin pour
  les Pacscripts compatibles. Le client doit pouvoir chercher sans exécuter
  le contenu d’une recette.
- [ ] Retrouver un résultat par mot-clé, nom de recette, nom de source Debian
  ou nom de binaire. Regrouper les résultats par fournisseur et version source.
  Exposer les binaires produits, la suite cible, les architectures, la variante
  et la provenance. Préserver la distinction entre stable, bêta et nightly.
  Afficher la version installée, le candidat APT et les autres versions
  compatibles, même quand Backports n’a pas la priorité.
- [ ] Exploiter les index Debian `Sources` pour les versions par suite, Debian
  Snapshot pour les versions sources précises et les index `Packages` pour
  les versions binaires des dépôts tiers. Signaler les données périmées, les
  index indisponibles et les incompatibilités tout en affichant les résultats
  accessibles. Distinguer une version indexée de la version effectivement
  résolue pour une recette mobile. Pour NVIDIA, séparer la version du paquet de
  configuration du dépôt des versions des pilotes et de CUDA. Étudier une
  annexe par variante Debian et architecture si les index seuls ne décrivent
  pas les familles et branches. Pour VSCodium, les index suffisent aux
  versions courantes et les releases GitHub peuvent compléter l’historique.
  Les détails des contrôles du 19 décembre 2026 sont conservés dans
  l’[historique du plan moteur](../makedebpkg/plan-lite.md#historique).
- [ ] Partager le même modèle de résultats entre recherche, installation et
  automatisation. Retenir le candidat unique ou une préférence mémorisée.
  Demander un choix si plusieurs options conviennent. En mode non interactif,
  renvoyer une ambiguïté explicite et une sortie exploitable par un script.
  Préserver la provenance choisie jusqu’à l’acquisition, même quand deux
  dépôts publient exactement la même version.

## 2. Transactions et suivi

- [ ] Préparer un plan commun pour les paquets APT, les recettes locales ou de
  catalogue et les sorties scindées. Dédupliquer les constructions compatibles et
  transmettre à `makedebpkg` les recettes, la cible et les sorties retenues. Un
  choix de fournisseur et une autorisation de construire sont deux décisions.
- [ ] Annoncer les téléchargements, constructions, dépôts requis et changements
  de version ou de fournisseur. Vérifier les artefacts produits et simuler
  avec APT la transaction finale. Présenter suppressions, rétrogradations,
  dépendances supplémentaires et conflits avant confirmation. Vérifier
  l’état dpkg après application et définir la reprise après interruption.
- [ ] Mémoriser fournisseur, version ou branche et ensemble de binaires
  sélectionnés. Réutiliser ces choix pour les mises à jour, les retraits et
  le retour aux paquets Debian. Lire les champs de contrôle
  [`Makedebpkg-*`](https://github.com/Xdavius/makedebpkg/blob/develop/plan-lite.md#champs-de-contrôle-makedebpkg)
  pour retrouver la recette d’origine et les dépôts APT requis.
- [ ] Valider d’abord les erreurs, les annulations et les parcours interactifs
  ou automatisés avec de petites recettes. Pour Mesa, comparer fournisseurs
  APT et reconstruction de sid pour Trixie. Tester le retour à Debian en amd64
  seul puis avec i386. Vérifier les versions exactes des couples
  `Multi-Arch: same` et la conservation des bibliothèques nécessaires à Steam.

## 3. Dépôts, préférences et versions

- [ ] Étudier le suivi de la dernière version, d’une branche ou d’une version
  exacte. Comparer en chroot les préférences APT, les paquets `.deb` de pinning
  et `apt-mark hold`. Couvrir le déverrouillage, les choix déjà définis par
  l’administrateur et les mises à niveau conjointes de plusieurs paquets.
- [ ] Présenter les dépôts d’exécution nécessaires avant la transaction.
  Vérifier les candidats après activation, en tenant compte des conffiles
  conservés par dpkg. Laisser les dépôts nécessaires au seul build dans le
  chroot. Pour un changement de suite Debian, distinguer dépôt absent, vide
  ou en panne et conserver la préférence utilisateur en attente.
- [ ] Étudier les profils Backports et Fast Forward par composant, sans version
  figée dans les profils. Contrôler les préférences effectives avec APT,
  la disponibilité sur toutes les architectures concernées et la cohérence
  entre noyau, en-têtes et signature de démarrage quand Secure Boot l’exige.
- [ ] Étudier un dépôt APT local signé et lisible par `_apt` pour réutiliser les
  binaires vérifiés par recette, source, suite et architecture. Séparer
  construction et publication, tester la réinstallation et définir rétention,
  rotation des clés et reprise d’une publication interrompue. Le dépôt local
  reste une évolution du client. L’export des `.deb` existe côté moteur.

## 4. Interface et intégration graphique

- [ ] Proposer une commande courte et une interface de terminal qui expliquent
  provenance, versions, téléchargements, espace disque, progression et erreurs.
  Garder les choix, confirmations et résultats utilisables sans terminal.
- [ ] Une fois le modèle de recherche stabilisé, tester tôt en machine virtuelle
  si `RefreshCache` et `GetUpdates` permettent à Discover ou GNOME Software
  d’afficher une mise à jour disponible uniquement comme recette, avant toute
  compilation. PackageKit et AppStream restent des pistes à valider.
- [ ] Si le prototype aboutit, réutiliser le plan et les confirmations de la CLI,
  avec progression, refus, annulation et remontée des erreurs. Pour une
  installation hors ligne, résoudre et préparer tous les binaires avant le
  redémarrage, revalider la transaction et vérifier le retour au backend APT
  standard. La phase au redémarrage doit fonctionner sans réseau ni compilation.

## Historique

L’ancien plan backend décrivait le parcours Bash et son extraction en deux
commandes. Il reste consultable depuis ce dépôt avec
`git show 3465bb4:PLAN-BACKEND.md`. Le plan actuel reprend les objectifs de la
feuille de route du 12 décembre 2026 qui s’appliquent au futur client.
