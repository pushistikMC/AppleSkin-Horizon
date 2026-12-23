# AppleSkin for Starling

A native Starling port of AppleSkin. It draws saturation markers and an exhaustion
indicator over the food HUD, previews food restoration for the held item, and supports
the original on/off and animation settings in **Options > Mods**.

The Starling API currently exposes client food and saturation but not exhaustion, so the
exhaustion indicator is drawn only when the client reports a nonzero value. Held-food
previews cover the vanilla foods known to this port.

## Build

The `.smod` is a deterministic source package; Starling compiles its Rust code against
the pinned Sunrise build when installed.

```sh
python3 -I /path/to/starling-devtools/Tools/pack_smod.py \
  starling starling/appleskin.smod
```

The mod is based on AppleSkin by squeek502 and is distributed under the MIT license.
