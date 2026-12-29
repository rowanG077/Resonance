# Battle Menu

Copy this folder to `workshop/commands` beside the game. From the game
directory, run the following command.

```sh
./resonance --no-default-mods --mod workshop/commands --save-directory local/modding-player
```

Open the menu during battle. Press **Left** or **Right** to cycle through
commands. The window shows **Unavailable** when you cannot use a command.
Choose **Strategy** or **Items** to see the usual submenu.

The [battle controller](scripts/menu/battle.sym) draws the command window
and calls `page::paint()` for the other pages.
