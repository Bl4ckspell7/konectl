# Icons

From [Fluent UI System Icons](https://github.com/microsoft/fluentui-system-icons) by
Microsoft, under the MIT license (`LICENSE` in this folder), at commit
`a3de63245b4fa49c30e20d9838593a105affe774`. All are the 20 px "regular" style; the GUI
tints them with the text colour (`ui/globals/icons.slint`).

| File                   | Original                                   | Used for              |
|------------------------|--------------------------------------------|-----------------------|
| `gauge.svg`            | `Gauge/ic_fluent_gauge_20_regular.svg`     | Performance page      |
| `lightbulb.svg`        | `Lightbulb/ic_fluent_lightbulb_20_regular.svg` | Lighting page     |
| `cursor-click.svg`     | `Cursor Click/ic_fluent_cursor_click_20_regular.svg` | Buttons page |
| `settings.svg`         | `Settings/ic_fluent_settings_20_regular.svg` | Device page         |
| `undo.svg`             | `Arrow Undo/ic_fluent_arrow_undo_20_regular.svg` | Undo            |
| `sync.svg`             | `Arrow Sync/ic_fluent_arrow_sync_20_regular.svg` | Reload          |
| `copy.svg`             | `Copy/ic_fluent_copy_20_regular.svg`       | Copy the command      |
| `chevron-down.svg`     | `Chevron Down/ic_fluent_chevron_down_20_regular.svg` | Profile menu |
| `checkmark-circle.svg` | `Checkmark Circle/ic_fluent_checkmark_circle_20_regular.svg` | Activate |
| `copy-add.svg`         | `Copy Add/ic_fluent_copy_add_20_regular.svg` | Add a copy          |
| `color.svg`            | `Color/ic_fluent_color_20_regular.svg`     | Profile colour        |
| `delete.svg`           | `Delete/ic_fluent_delete_20_regular.svg`   | Remove a profile      |

To add one: take the `_20_regular.svg` from `assets/<Name>/SVG/` at the same commit, add
it here and to the table, and give it a property in the `Icons` global.
