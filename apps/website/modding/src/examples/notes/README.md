# Notes

Copy this folder to `workshop/notes` beside the game. From the game
directory, run the following command.

```sh
./resonance --no-default-mods --mod workshop/notes --save-directory local/modding-player
```

In the field, open the main menu and choose **Notes**. Press **Right** to
see the shop reminder and **Left** to return to the first page. **Confirm**
or **Cancel** closes the notes.

The [screen document](menus/guide/notes/screen.jsonc) registers the command
and selects the Apple Gel icon. The [controller](scripts/guide/notes.sym)
handles input and draws both pages. The [sample field task](scripts/guide/caller.sym)
shows how to open the same screen from an event. It receives the page number
on **Confirm** or zero on **Cancel**.
