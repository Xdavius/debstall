# Piste d’évolution — versions des sources Debian et catalogue Rust

Note de conception à reprendre lors de l’évolution du catalogue des recettes,
de sa CI et de l’acquisition des sources Debian par makedebpkg.

## Métadonnées disponibles sans télécharger les sources

L’index `Sources` d’une suite Debian permet de connaître le nom et la version
du paquet source, ses sorties binaires, les fichiers de la source, leurs tailles
et leurs empreintes SHA256. APT vérifie l’index à partir des métadonnées signées
du dépôt. Une CI peut donc détecter la version actuellement disponible dans
chaque suite en lisant les index, sans récupérer les `.dsc` ou les archives
sources individuelles.
[Format du dépôt Debian](https://wiki.debian.org/DebianRepository/Format)

Debian Snapshot conserve également l’historique des versions retirées des
miroirs courants. Son API JSON expose les versions et les fichiers associés à
une version exacte.

```text
https://snapshot.debian.org/mr/package/mesa/
https://snapshot.debian.org/mr/package/mesa/26.2.8-2/srcfiles?fileinfo=1
```

Vérification réalisée le 19 décembre 2026, uniquement en interrogeant l’API.
Le résultat contenait 676 versions de Mesa et permettait de retrouver le
descripteur suivant.

| Métadonnée | Valeur |
| --- | --- |
| Version | `26.2.8-2` |
| Fichier | `mesa_26.2.8-2.dsc` |
| Taille | 5 975 octets |
| Identifiant Snapshot SHA1 | `ffc76721d617ccdccf1df4c3842d55a5262b8231` |
| Archive | `debian` |
| Première observation | `20261202T144645Z` |

L’identifiant permet de retrouver le fichier via
`https://snapshot.debian.org/file/<hash>`. L’historique Snapshot couvre plusieurs
suites. Pour attester qu’une version appartenait à une suite précise, consulter
l’index `Sources` signé de cette suite dans un instantané approprié.
[API Debian Snapshot](https://salsa.debian.org/snapshot-team/snapshot/blob/master/API),
[Debian Snapshot](https://snapshot.debian.org/)

## Sélection d’une version dans une recette

Proposition de champ pour désigner une version source Debian complète, avec
l’epoch éventuel et la révision Debian.

```toml
pkgname = "mesa"
source = "mesa"
from = "sid"
target = "trixie"
source_version = "26.2.8-2"
```

- En l’absence de `source_version`, suivre la version disponible dans `from`.
- Avec `source_version`, résoudre exactement cette version dans l’index courant,
  puis dans Debian Snapshot si nécessaire. APT sait récupérer une version source
  précise avec `apt-get source NOM=VERSION` lorsqu’elle figure dans ses index.
- Garder `target` indépendant de la sélection de la source. Une vieille source
  peut être reconstruite dans le chroot cible avec ses dépendances et ses patches.
- Vérifier l’identité du paquet source, sa version, le descripteur et les
  empreintes de ses composants avant extraction. Pour une version figée, obtenir
  le SHA256 du `.dsc` depuis un index signé ou calculer cette empreinte sur le
  descripteur lui-même. L’identifiant SHA1 de Snapshot sert à retrouver le fichier.
- Préserver les parcours existants avec un `.dsc` local ou une URL de `.dsc` et
  leurs vérifications d’intégrité.

[Manuel apt-get, commande source](https://manpages.debian.org/trixie/apt/apt-get.8.en.html)

## Catalogue et CI du futur client Rust

Envisager un catalogue TOML unique, lisible et généré par CI, en remplacement
des listes historiques. Pour les sources Debian, conserver séparément la version
courante dans la suite et la version source sélectionnée par la recette.

Exemple de métadonnées du futur catalogue, avec des valeurs illustratives.

```toml
[recipes.mesa]
source = "mesa"
from = "sid"
target = "trixie"
current_source_version = "26.3.2-2"
selected_source_version = "26.2.8-2"
```

- Générer le catalogue à chaque modification des recettes et actualiser les
  versions courantes périodiquement. Réutiliser les index APT par suite plutôt
  que récupérer les archives de chaque paquet.
- Signaler qu’une recette est figée et qu’une version plus récente est disponible,
  en suivant les règles de comparaison des versions Debian. Garder la version
  figée comme sélection de la recette jusqu’à sa mise à jour explicite.
- Permettre au futur client Rust de consulter l’historique Snapshot à la demande
  et de proposer une version source précise lors de la sélection d’une recette.
  Définir ultérieurement l’interface CLI de consultation et de sélection.
- Réutiliser le cache d’acquisition existant. Les recherches et la génération du
  catalogue manipulent les métadonnées, et la compilation récupère le `.dsc` et
  les composants de la source retenue.

## Dépôts APT tiers — cas NVIDIA

Le même catalogue pourrait exposer les versions des paquets binaires distribués
par les dépôts tiers. La recette `nvidia-repo` déclare un dépôt APT plat avec une
variante pour chaque cible Debian, une clé dont l’empreinte SHA256 est fixée et
une liste de suggestions de paquets. La version du paquet de configuration du
dépôt et les versions des pilotes ou de CUDA sont des métadonnées distinctes.

### Vérification des index du dépôt

Pour chaque variante et architecture, la CI peut récupérer `InRelease` et
l’index `Packages` compressé, vérifier la signature avec la clé déclarée dans la
recette puis l’empreinte SHA256 et la taille de l’index. Les enregistrements APT
donnent le nom, la version complète, l’architecture, la description et les
relations de dépendances de chaque paquet. Un dépôt plat place les index
directement sous son URL. [Format des dépôts APT](https://wiki.debian.org/DebianRepository/Format#Flat_Repository_Format)

Vérification réelle le 19 décembre 2026 des deux variantes NVIDIA déclarées
dans la recette. Les signatures `InRelease` et les empreintes des index
`Packages.gz` ont été validées avec les clés locales.

| Métadonnée | Debian 13 | Debian 12 |
| --- | --- | --- |
| Taille de `Packages.gz` | 797 Kio | 2 644 Kio |
| Versions de `nvidia-open` | 15 | 45 |
| Versions de `cuda-drivers` | 15 | 57 |
| Versions de `cuda-toolkit` | 13 | 34 |
| Branches avec paquet d’épinglage | 590, 595, 610, 615, 620 | 570, 575, 580, 590, 595, 610, 615, 620 |

Les paquets d’épinglage sont donc disponibles dans les deux dépôts NVIDIA.
Le [guide NVIDIA pour Debian](https://docs.nvidia.com/datacenter/tesla/driver-installation-guide/latest/debian.html)
documente aussi leur utilisation sur Debian 12 et Debian 13. La disponibilité
de chaque branche ou version précise doit être vérifiée pour la cible choisie.

Sur Debian 13, les familles CUDA installables indépendamment sont
`cuda-toolkit-13-1`, `cuda-toolkit-13-2`, `cuda-toolkit-13-3`,
`cuda-toolkit-13-4` et `cuda-toolkit-13-5`. La variante Debian 12 conserve
également des familles CUDA 12.x et 13.0. Ces données ont été obtenues en
lisant uniquement les index APT.
[Index NVIDIA Debian 13](https://developer.download.nvidia.com/compute/cuda/repos/debian13/x86_64/Packages.gz),
[index NVIDIA Debian 12](https://developer.download.nvidia.com/compute/cuda/repos/debian12/x86_64/Packages.gz)

### Choix à proposer dans le futur client

Conserver les versions complètes des paquets suggérés par la recette et
enrichir les suggestions avec les familles versionnées réellement disponibles.
Le catalogue peut rendre visibles les choix de branche et de version tout en
laissant APT résoudre les dépendances lors de la transaction.

- Pilote NVIDIA avec suivi de la dernière version, d’une branche ou d’une
  version précise, selon les paquets disponibles. NVIDIA fournit des paquets
  `nvidia-driver-pinning-<branche>` ou `nvidia-driver-pinning-<version>` pour
  maintenir la cohérence des composants du pilote. Le paquet d’épinglage est
  prévu avant l’installation du pilote choisi.
  [Guide NVIDIA sur l’épinglage](https://docs.nvidia.com/datacenter/tesla/driver-installation-guide/latest/version-locking.html)
- CUDA Toolkit avec suivi du métapaquet `cuda-toolkit` ou sélection d’une
  famille `cuda-toolkit-X-Y`, par exemple `cuda-toolkit-13-5`.
  [Guide d’installation CUDA](https://docs.nvidia.com/cuda/cuda-installation-guide-linux/)
- Version exacte d’un paquet APT via `paquet=version`, avec simulation de la
  transaction et prise en compte des dépendances de cette version. Éviter de
  déduire une branche cohérente du pilote à partir de la seule version du
  métapaquet. [Manuel apt-get](https://manpages.debian.org/trixie/apt/apt-get.8.en.html)

### Fichier annexe à la recette

La CI pourrait publier les versions découvertes dans un fichier TOML annexe
pour les recettes de dépôt qui ont besoin d'un catalogue détaillé, par exemple
`packages/nvidia-repo/versions.toml`. Le catalogue principal référencerait
ce fichier, que le client Rust pourrait consulter en ouvrant la recette.
Les variantes Debian et les architectures y auraient leurs propres entrées.
Les règles de découverte des familles de paquets pourraient également être
déclarées par le mainteneur dans un fichier dédié si nécessaire.

Exemple de contenu généré, limité à quelques choix de la variante Trixie
pour AMD64. Le nom du fichier et le schéma restent à définir.

```toml
[targets.trixie.amd64]
driver_pinning = [
    "nvidia-driver-pinning-595",
    "nvidia-driver-pinning-615",
    "nvidia-driver-pinning-620",
]
cuda_toolkits = ["cuda-toolkit-13-4", "cuda-toolkit-13-5"]

[targets.trixie.amd64.packages.nvidia-open]
versions = ["595.112.13-1", "620.70.10-1"]
```

Les options du catalogue devraient conserver les descriptions et relations de
la version concernée. L’index consulté montre par exemple que `cuda-drivers`
en version `620.70.10-1` dépend de `nvidia-open (>= 620.70.10)`. NVIDIA a annoncé
la transition vers les modules noyau ouverts à partir de la branche 615.
La description du choix doit donc correspondre à la version et à la branche
réellement sélectionnées. [Notes de version NVIDIA 615](https://docs.nvidia.com/datacenter/tesla/tesla-release-notes-615-71-09/index.html)

### Comparaison avec VSCodium

L’ancienne recette `vscodium-repo` déclarait les paquets `codium` et `codium-insiders`,
désormais suivis par `vscodium-latest-deb`.
Le dépôt utilise la même suite `vscodium` pour Debian 12 et Debian 13.
Vérification des index APT signés le 19 décembre 2026 avec la clé de la recette
et les empreintes des index `Packages.gz`.

| Architecture | `codium` | `codium-insiders` |
| --- | --- | --- |
| `amd64` | 1.143.17232 | 1.143.17220 |
| `arm64` | 1.143.17232 | 1.143.17220 |
| `armhf` | 1.121.03429 | — |

Chaque paquet présent ne possède qu'une seule version dans son index actuel.
La découverte générique des noms, versions et architectures à partir de la
recette et des index APT suffit donc pour le catalogue courant de VSCodium.
Les associations entre branches de pilotes et paquets d'épinglage sont propres
au modèle de distribution NVIDIA et pourraient être décrites dans son annexe.
[Dépôt officiel VSCodium](https://repo.vscodium.dev/)

Les releases GitHub officielles offrent aussi des `.deb` historiques.
L'API `https://api.github.com/repos/VSCodium/vscodium/releases` expose leurs
métadonnées, y compris les URL des fichiers et leurs empreintes SHA256.
La vérification a retrouvé notamment `codium_1.143.17183_amd64.deb` et
`codium_1.140.06880_amd64.deb`, absents de l'index APT actuel. On pourrait
prévoir une source d'historique additionnelle déclarée par la recette pour les
dépôts qui disposent d'archives distinctes. Les versions issues des releases
doivent conserver leur provenance et leurs informations d'intégrité. Leur
installation suivrait le parcours d'un `.deb` provenant d'une release, avec
résolution des dépendances et sélection explicite de la version.
[Releases stables](https://github.com/VSCodium/vscodium/releases),
[releases Insiders](https://github.com/VSCodium/vscodium-insiders/releases)

### Gestion commune des versions par Debstall

Le futur client Rust pourrait offrir une interface de sélection et de suivi
commune aux dépôts tiers et aux recettes. Prévoir trois modes de suivi.

- Dernière version disponible, avec les mises à jour habituelles.
- Branche de versions, si la convention de version et le périmètre des paquets
  de la branche sont connus.
- Version exacte, avec possibilité de la verrouiller ou de changer de version
  explicitement.

Pour les dépôts APT, utiliser les versions découvertes dans les index signés
et les outils natifs d'APT. Une installation ponctuelle peut demander
`apt-get install paquet=version`. Un verrouillage exact peut utiliser
`apt-mark hold` après installation. Un suivi de branche peut être mis en œuvre
avec des préférences APT dans un fichier `.pref` géré par Debstall, en contrôlant
aussi les candidats hors branche et en simulant les transactions. Le client
conserverait la sélection de l'utilisateur et pourrait la modifier ou la retirer.
Préserver les éventuels verrouillages et préférences créés indépendamment de
Debstall. Les règles propres aux logiciels ayant plusieurs composants à maintenir
ensemble restent déclaratives, par exemple via les paquets d'épinglage NVIDIA
ou une description de la famille à traiter dans l'annexe de la recette.
[Préférences APT](https://manpages.debian.org/trixie/apt/apt_preferences.5.en.html),
[apt-mark](https://manpages.debian.org/trixie/apt/apt-mark.8.en.html)

#### Paquets de pinning générés ou `apt-mark hold`

Étudier la génération par Debstall de petits paquets `.deb` dédiés
au pinning, à l'image de ceux de NVIDIA. Un paquet tel que `debstall-pin-codium`
contiendrait les préférences APT de la version ou de la branche choisie dans
`/etc/apt/preferences.d/debstall-pin-codium.pref`. L'état du pinning serait
visible dans la base dpkg et le changement de sélection pourrait passer par
l'installation d'une nouvelle version du paquet de pinning.

Il faut étudier le remplacement des règles lors d'un changement de branche,
leur suppression effective lors du déverrouillage (les conffiles peuvent rester
après `apt remove`, contrairement à `apt purge`), les éventuels conflits avec
les règles existantes et la simulation APT avant et après leur installation.
Le retrait du pinning doit laisser le logiciel installé et rétablir son suivi
habituel. [Manuel dpkg](https://manpages.debian.org/trixie/dpkg/dpkg.1.en.html)

Pour un verrouillage exact d'un paquet déjà installé, comparer cette approche
avec `apt-mark hold` et `apt-mark unhold`. Le hold bloque également les mises
à jour au sein d'une branche et la suppression automatique du paquet. Le suivi
de branche nécessite donc des préférences APT. Pour les ensembles de paquets
étroitement liés, étudier le périmètre du verrouillage et les changements de
version coordonnés. Conserver les holds préexistants de l'administrateur.

Les mécanismes restent à départager. Comparer également la gestion directe de
fichiers de préférences APT par Debstall, sans paquet supplémentaire. Tester les
trois approches dans un chroot pour les installations initiales, les mises à
jour APT ordinaires, le suivi d'une branche, le changement de version, le retour
au suivi normal et le retrait du paquet cible. Évaluer la persistance du choix,
la cohérence des dépendances, les interactions avec les préférences et holds
existants, ainsi que la simplicité de maintenance. Privilégier un mécanisme
commun lorsque les essais le permettent. Le choix doit privilégier les
mécanismes natifs de Debian (APT et dpkg), la simplicité de leur utilisation
et le minimum de code et d'état spécifique à Debstall. Vérifier que les
opérations APT ordinaires respectent les choix effectués avec Debstall.
Reporter le choix au futur chantier.

La CI peut garder un historique des versions observées avec leurs URL,
architectures, empreintes et provenance, en actualisant leur disponibilité.
Lorsque l'éditeur retire un fichier, l'index historique seul ne permet plus
de le récupérer. Les archives officielles (Debian Snapshot, releases GitHub)
peuvent compléter cet historique selon les recettes. Un cache local facultatif
des paquets effectivement installés permettrait aussi de les réinstaller.
Une éventuelle archive binaire partagée nécessiterait de définir le stockage,
la rétention et les conditions de redistribution propres aux paquets.

### CI et résolution à l’installation

- Générer les entrées par variante Debian et architecture dans le futur
  catalogue Rust. Conserver les suggestions explicites du mainteneur et prévoir
  une manière déclarative de découvrir les familles versionnées propres au dépôt.
- Actualiser régulièrement les métadonnées des dépôts configurés, en utilisant
  le TTL et la politique de cache du moteur lorsque possible.
- Laisser au client Rust la prévisualisation et la sélection de la branche, du
  paquet ou de la version exacte, puis vérifier sa disponibilité dans l’index
  APT au moment de la transaction. Présenter les étapes de configuration du
  dépôt et d’installation du paquet d’épinglage avant le pilote. Recalculer
  les candidats et simuler l’installation du pilote une fois les préférences
  APT installées.
- Les versions restent récupérables tant que le fournisseur ou une archive
  accessible conserve les fichiers correspondants. Signaler les versions
  retirées des index et prévoir une archive adaptée si une conservation à long
  terme devient nécessaire.
