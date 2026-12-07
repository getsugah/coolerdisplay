# coolerdisplay

**L'afficheur LED des ventirads Thermalright « Digital », enfin vivant sous Linux.**

<img src="docs/interface.png" alt="Interface web de coolerdisplay : mesures CPU et GPU, aperçu de l'afficheur en direct et réglages" width="900">

Les ventirads Thermalright de la série *Digital* (Peerless Assassin 140 Digital,
Peerless Assassin 120 Digital…) intègrent un petit afficheur à segments prévu pour
montrer la température et la charge du processeur. Sous Windows, il est piloté par
le logiciel du fabricant ; sous Linux, **il reste noir**.

coolerdisplay est un service léger écrit en Rust qui lit les capteurs du système et
fait vivre cet afficheur, avec une interface web pour le régler depuis n'importe quel
appareil du réseau local et une commande `cdctl` pour le terminal.

Version actuelle : **0.1.0**, première version publique.

## Fonctionnalités

- **Mesures en direct** : température, utilisation, fréquence et puissance du CPU et
  du GPU, rafraîchies environ 10 fois par seconde sur l'afficheur.
- **Modes d'affichage** : alternance CPU/GPU, CPU seul, GPU seul, horloge, ou afficheur éteint.
- **Couleurs** : chiffres d'une couleur fixe ou en dégradé selon la température
  (de froid à chaud), luminosité réglable.
- **Bande décorative** (PA140) : arc-en-ciel, respiration, couleur fixe, couleur selon
  la température, ou éteinte.
- **Interface web** sur le port 8740 : mesures CPU et GPU, aperçu fidèle de l'afficheur LED
  par LED, réglages appliqués immédiatement. Pratique sur une machine sans écran.
- **`cdctl`** : état et réglages depuis le terminal, et outils de diagnostic du matériel.
- **Détection automatique du modèle** par la négociation USB de l'afficheur.
- **Service système sobre** : utilisateur dédié sans privilèges, accès limité à
  l'afficheur et au seul compteur de puissance du processeur.

Aucun compte, aucun envoi de données : tout reste sur la machine.

## Modèles pris en charge

Tous ces ventirads utilisent le même contrôleur USB (`0416:8001`, « Nuvoton HID Transfer ») ;
c'est la réponse de l'afficheur à la négociation (octet *PM*) qui indique sa disposition.

| Ventirad | PM | Affichage | État |
|---|---|---|---|
| **Peerless Assassin 140 Digital** | `0x50` | CPU ou GPU : °C, W, MHz, % + bande décorative | ✅ testé |
| Peerless Assassin 120 Digital, RK120 Digital | 16–31 | CPU et GPU ensemble : °C et % | 🧪 à tester |
| Thermalright LF8 / LF10 | 48, 49 | CPU ou GPU : °C, W, MHz, % | 🧪 à tester |

Vous avez un modèle marqué « à tester », ou un autre ventirad *Digital* ? Voir
[Aider à valider un modèle](#aider-à-valider-un-modèle).

### Capteurs

| Mesure | Source |
|---|---|
| Température CPU | `k10temp` (AMD Ryzen) |
| Fréquence / utilisation CPU | `cpufreq`, `/proc/stat` |
| Puissance CPU | RAPL (`powercap`) |
| GPU | `amdgpu` (température, fréquence, puissance, utilisation) |

Les processeurs Intel et les cartes NVIDIA ne sont pas encore pris en charge pour les
mesures. Un capteur absent s'affiche sous forme de tirets.

## Installation

Télécharger le `.deb` ou le `.rpm` et `SHA256SUMS` depuis la
[release 0.1.0](https://github.com/getsugah/coolerdisplay/releases/tag/v0.1.0).
Ils demandent glibc 2.38 ou plus récent (Debian 13, Ubuntu 24.04, Fedora 39, openSUSE Tumbleweed…).

**Debian / Ubuntu** : le service démarre tout seul.

```sh
sudo apt install ./coolerdisplay_0.1.0-1_amd64.deb
```

**Fedora / openSUSE** :

```sh
sudo dnf install ./coolerdisplay-0.1.0-1.x86_64.rpm
sudo systemctl enable --now coolerdisplay
```

Ouvrir ensuite `http://<adresse-de-la-machine>:8740/` dans un navigateur.
Sous Fedora, autoriser le port si firewalld est actif :
`sudo firewall-cmd --permanent --add-port=8740/tcp && sudo firewall-cmd --reload`.

**Depuis les sources** (toolchain Rust stable récente, développé avec Rust 1.100) :

```sh
git clone https://github.com/getsugah/coolerdisplay.git
cd coolerdisplay
cargo build --release
sudo packaging/install.sh
```

Pour construire les paquets : `cargo deb` et `cargo generate-rpm`
(outils [`cargo-deb`](https://crates.io/crates/cargo-deb) et
[`cargo-generate-rpm`](https://crates.io/crates/cargo-generate-rpm)).

## Utilisation

### Interface web

Le service écoute sur `0.0.0.0:8740`. Tous les réglages sont enregistrés dans
`/var/lib/coolerdisplay/config.json` et survivent aux redémarrages.

> ⚠️ L'interface n'a pas d'authentification : n'importe quel appareil du réseau local
> peut changer les réglages de l'afficheur. Ne pas l'exposer sur Internet.

### Ligne de commande

```sh
cdctl status                                     # mesures, modèle, réglages
cdctl set mode=gpu brightness=60                 # changer des réglages
cdctl set digit_color_mode=temperature temp_max=80
cdctl set decoration=rainbow effect_speed=1.5
```

| Réglage | Valeurs |
|---|---|
| `mode` | `alternate`, `cpu`, `gpu`, `clock`, `off` |
| `alternate_secs` | durée d'alternance CPU/GPU en secondes |
| `brightness` | 0 à 100 |
| `temp_unit` | `c`, `f` |
| `gpu_temp_sensor` | `edge` (puce), `junction` (point chaud) |
| `digit_color_mode` | `static`, `temperature` |
| `digit_color`, `cold_color`, `hot_color` | couleur `#rrggbb` |
| `temp_min`, `temp_max` | bornes du dégradé de température (°C) |
| `decoration` | `rainbow`, `breathe`, `static`, `temperature`, `off` |
| `decoration_color`, `effect_speed` | couleur et vitesse des effets |
| `model` | `auto`, `lf12`, `pa120`, `lf8` |

### Service

```sh
systemctl status coolerdisplay
journalctl -u coolerdisplay
sudo systemctl restart coolerdisplay
```

### API

- `GET /api/state` : mesures, modèle détecté, état de l'afficheur, réglages et aperçu
- `POST /api/config` : réglages partiels en JSON, par exemple `{"mode":"gpu","brightness":60}`

## Aider à valider un modèle

Les dispositions PA120 et LF8 ont été portées depuis le travail de rétro-ingénierie de
[thermalright-trcc-linux](https://github.com/Lexonight1/thermalright-trcc-linux), mais
n'ont pas encore été vérifiées avec coolerdisplay. Si vous avez l'un de ces ventirads :

```sh
sudo systemctl stop coolerdisplay
sudo cdctl probe          # identifie l'afficheur
sudo cdctl demo cpu       # affiche des valeurs d'exemple et décrit ce qu'on doit voir
sudo cdctl demo gpu
sudo systemctl start coolerdisplay
```

Ouvrez ensuite une [issue](https://github.com/getsugah/coolerdisplay/issues) avec la sortie
de `cdctl probe` et ce que vous voyez (une photo aide beaucoup). Si l'affichage est mélangé,
`sudo cdctl walk` allume les LED une par une pour reconstituer la disposition.

Pour utiliser `cdctl` sans `sudo`, ajouter son utilisateur au groupe `coolerdisplay`.

## Fonctionnement

L'afficheur est un périphérique HID USB à rapports de 64 octets, sans numéro de rapport.
Une trame de négociation (`DA DB DC DD … 01`) renvoie l'octet *PM* qui identifie le modèle.
Chaque image est un en-tête de 20 octets (`DA DB DC DD`, commande `02`, longueur) suivi d'une
couleur RGB par LED, dans l'ordre physique du câblage, découpée en rapports de 64 octets.
Le service convertit l'ordre logique (chiffres à 7 segments, icônes, unités) en ordre physique
grâce à une table propre à chaque modèle.

Le code est organisé ainsi :

| Fichier | Rôle |
|---|---|
| `src/lib.rs` | accès `hidraw`, négociation, envoi des trames |
| `src/model.rs` | modèles, dispositions logiques, tables d'ordre physique |
| `src/seg.rs` | encodage des chiffres à 7 segments |
| `src/render.rs` | réglages + mesures → couleurs de chaque LED |
| `src/sensors.rs` | lecture des capteurs |
| `src/bin/coolerdisplayd.rs` | service, serveur web, API |
| `src/bin/cdctl.rs` | ligne de commande |
| `web/index.html` | interface web (intégrée au binaire) |
| `packaging/` | unité systemd, règle udev, sysusers, scripts des paquets |

## Sources et licence

coolerdisplay est distribué sous licence **GPL-3.0-or-later** (voir [`LICENSE`](LICENSE)).

Les tables de disposition des LED et l'encodage des segments viennent de
[thermalright-trcc-linux](https://github.com/Lexonight1/thermalright-trcc-linux)
(GPL-3.0-or-later), qui a documenté le protocole de ces afficheurs. Merci à ses auteurs
et testeurs.

Thermalright, Peerless Assassin et les noms de modèles sont des marques de leurs
propriétaires respectifs. coolerdisplay est un projet indépendant, sans lien avec Thermalright.
