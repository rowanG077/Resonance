# Steady Title

Copy this folder to `workshop/steady` beside the game. From the game
directory, run the following command.

```sh
./resonance --no-default-mods --mod workshop/steady --save-directory local/modding-player --skip-intro
```

Move between **New Game** and **Load** on the title screen. Once the menu
fades in, the selected command stays the same size and brightness.

The [paint script](scripts/menu/paint/title.sym) controls the glow. The
installed title controller still handles input and the opening fade.
