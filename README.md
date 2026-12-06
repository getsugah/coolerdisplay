# coolerdisplay

Pilote Linux de l'afficheur LED du ventirad **Thermalright Peerless Assassin 140 Digital**
(USB HID `0416:8001`, « Nuvoton HID Transfer », négociation PM `0x50` → disposition LF12 :
124 LED logiques, 141 sur le fil).

- `coolerdisplayd` : service. Il lit les capteurs (k10temp, RAPL, cpufreq, amdgpu), rafraîchit l'afficheur
  à environ 10 images/s et sert la GUI web et l'API sur `0.0.0.0:8740`.
- `cdctl` : CLI (`status`, `set clé=valeur`, plus des outils matériels : `probe`, `fill`, `walk`, `rgb`, `show`).

## Installation

```sh
cargo build --release
sudo packaging/install.sh
```

Le script crée l'utilisateur système `coolerdisplay` et installe les binaires dans `/usr/local/bin`,
la règle udev et le service `coolerdisplay.service`.

## API

- `GET /api/state` : mesures, état de l'afficheur, réglages et aperçu (124 couleurs logiques)
- `POST /api/config` : JSON partiel, par ex. `{"mode":"gpu","brightness":60}`

Modes : `alternate`, `cpu`, `gpu`, `clock`, `off`. Décoration : `rainbow`, `breathe`, `static`,
`temperature`, `off`. Chiffres : `static` ou `temperature` (dégradé `cold_color` → `hot_color`).

L'interface n'a pas d'authentification : à réserver au réseau local.

## Crédits

La table d'ordre des LED LF12 et l'encodage des segments viennent de
[thermalright-trcc-linux](https://github.com/Lexonight1/thermalright-trcc-linux) (GPL-3.0).
