# coolerdisplay

Pilote Linux des afficheurs LED à segments des ventirads Thermalright « Digital »
(USB HID `0416:8001`, « Nuvoton HID Transfer »).

| Modèle | Négociation (PM) | LED | Affichage | État |
|---|---|---|---|---|
| Peerless Assassin 140 Digital (LF12) | `0x50` | 124 (141 sur le fil) | CPU ou GPU : °C, W, MHz, %, bande décorative | **testé** |
| Peerless Assassin 120 Digital, RK120 Digital (PA120) | 16–31 | 84 | CPU et GPU ensemble : °C et % | non testé |
| LF8 / LF10 (LF8) | 48, 49 | 93 | CPU ou GPU : °C, W, MHz, % | non testé |

Le modèle est détecté par la négociation USB (réponse mise en cache) ; il peut aussi être forcé
dans les réglages (`model`).

- `coolerdisplayd` : service. Il lit les capteurs (k10temp, RAPL, cpufreq, amdgpu), rafraîchit l'afficheur
  à environ 10 images/s et sert la GUI web et l'API sur `0.0.0.0:8740`.
- `cdctl` : CLI (`status`, `set clé=valeur`, plus des outils matériels : `probe`, `demo`, `fill`, `walk`, `rgb`).

## Installation

Paquets (Debian/Ubuntu, Fedora/openSUSE) :

```sh
sudo apt install ./coolerdisplay_*.deb          # le service démarre tout seul
sudo dnf install ./coolerdisplay-*.rpm          # puis : sudo systemctl enable --now coolerdisplay
```

Depuis les sources :

```sh
cargo build --release
sudo packaging/install.sh
```

Construire les paquets : `cargo deb` et `cargo build --release && cargo generate-rpm`
(outils `cargo-deb` et `cargo-generate-rpm`).

Pour utiliser les outils matériels de `cdctl` sans root, ajouter son utilisateur au groupe
`coolerdisplay`.

## Valider un modèle non testé

```sh
sudo systemctl stop coolerdisplay
cdctl probe            # identifie le modèle
cdctl demo cpu         # affiche des valeurs d'exemple et décrit le résultat attendu
cdctl demo gpu
sudo systemctl start coolerdisplay
```

Si l'affichage ne correspond pas, `cdctl walk` allume les LED une par une pour corriger la table.

## API

- `GET /api/state` : mesures, modèle, état de l'afficheur, réglages et aperçu (couleurs logiques)
- `POST /api/config` : JSON partiel, par ex. `{"mode":"gpu","brightness":60}`

Modes : `alternate`, `cpu`, `gpu`, `clock`, `off`. Décoration (LF12) : `rainbow`, `breathe`, `static`,
`temperature`, `off`. Chiffres : `static` ou `temperature` (dégradé `cold_color` → `hot_color`).

L'interface n'a pas d'authentification : à réserver au réseau local.

## Licence et crédits

GPL-3.0-or-later. Les tables d'ordre des LED et l'encodage des segments viennent de
[thermalright-trcc-linux](https://github.com/Lexonight1/thermalright-trcc-linux) (GPL-3.0-or-later).
