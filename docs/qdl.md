# QDL

QDL describes a tree of widgets. An application loads it at run time, or puts it into the program with `include_str!`:

```rust
let mut methods = MethodTable::new();
methods.register("OnSave", |label: String| println!("{label}"));

let scene = nimbus::qdl::load_into_tree(include_str!("main.qdl"), window.tree_mut(), &theme, &methods)?;
let title = scene.find("title");
```

```qdl
styles {
  heading { font_size: 22 color: "monet(Primary)" }
}

root qstd::vbox {
  spacing: 8
  paddings: 12

  node qstd::text "title" {
    style: "heading"
    text: "Notes"
  }

  node qstd::button {
    text: "Save"
    on_click: "OnSave"
  }
}
```

If the source has an error, `load_into_tree` tells its line and column, and leaves the tree as it was. A property that a widget does not have, or a value that it does not take, is only logged.

## Structure

- `root KIND "name" { ... }` is the one widget that everything is in, and `node KIND "name" { ... }` is a widget in another. The name is optional; `QdlScene::find` gives the widget back by it.
- `styles { NAME { ... } }` holds properties that several widgets take with `style: "NAME"` or `styles: ["A", "B"]`. A later style wins over an earlier one, and the properties of the widget win over both.
- Properties are applied in the order of the source, and the last value counts. The order does not matter to widgets with limits: `value` may come before `min` and `max`.
- Commas between properties and between the items of a list are optional.
- Comments are `// to the end of the line` and `/* in between */`.

## Values

| Value | Written as |
| --- | --- |
| Text | `"text"`; `\"`, `\\`, `\n` and `\t` are special characters |
| Translated text | `tr("save")`, the text with this key in the language of the user, wherever a text can be: [i18n.md](i18n.md) |
| Number | `12`, `-0.5` |
| True or false | `true`, `false` |
| Color | `"#rrggbb"`, `"#rrggbbaa"`, `"rgb(r, g, b)"`, `"oklch(l, c, h)"`, a name such as `"transparent"`, or a role of the theme such as `"monet(Primary)"`, also with an opacity: `"monet(Primary, 0.5)"` |
| List | `[1, 2, 3]` |
| Object | `{ x: 1, y: 2 }`. For a property, `key { ... }` is the same as `key: { ... }` |
| Method | the name that it has in the `MethodTable`: `on_click: "OnSave"` |

The roles are those of `nimbus::theme::MonetRole`. They follow the theme when it changes.

## Properties of every widget

| Property | Value |
| --- | --- |
| `anchor` | where the widget is in its parent: `left-top`, `left-center`, `left-bottom`, `top-center`, `center`, `bottom-center`, `right-top`, `right-center`, `right-bottom`, or `fill`, `top-fill`, `bottom-fill`, `left-fill`, `right-fill` to take the room there |
| `visible` | true/false; a hidden widget takes no room |
| `enabled` | true/false |
| `accessible_name` | what a screen reader calls it, e.g. a button that only has an icon |
| `style`, `styles` | see [Structure](#structure) |

## Widgets of your own

```rust
registry.register("app::meter", || Box::new(Meter::default()));
```

`load_into_tree` knows those that `nimbus::core::register_global_widget` was told of, and `load_into_tree_with_registry` takes a registry. The widget gets its properties in `Widget::set_property`, and `Widget::finish_properties` after all of them.

## Items

### Menu items

A text, `"-"` for a line, or `{ text, action, shortcut, disabled, items }`. `items` makes a submenu.

### Tree items

A text, or `{ text, id, badge, color, expanded, items }`.

### List items

A text, or `{ title, id, subtitle, trailing, badge }`.

## Widgets

### `qstd::button`

| Property | Value |
| --- | --- |
| `text` | text |
| `variant` | `filled`, `tonal`, `elevated` or `outlined` |
| `font_size` | number |
| `paddings` | number or `{ x, y }` |

| Method | Called with |
| --- | --- |
| `on_click` | text |

### `qstd::card`

| Property | Value |
| --- | --- |
| `paddings` | number |
| `corner_radius` | number |
| `color` | color |
| `border_color` | color |
| `border_width` | number |
| `shadow_blur` | number |

| Method | Called with |
| --- | --- |
| `on_click` | nothing |
| `on_menu` | nothing |

### `qstd::edit`

| Property | Value |
| --- | --- |
| `text` | text |
| `title` | text |
| `placeholder` | text |
| `password` | true/false |
| `read_only` | true/false |
| `font_size` | number |
| `border_radius` | number |

| Method | Called with |
| --- | --- |
| `on_changed` | `text` |
| `on_submit` | `text` |
| `on_enter` | `text` |

### `qstd::text_area`

| Property | Value |
| --- | --- |
| `text` | text |
| `placeholder` | text |
| `read_only` | true/false |
| `font_size` | number |
| `border_radius` | number |

| Method | Called with |
| --- | --- |
| `on_changed` | `text` |

### `qstd::text`

| Property | Value |
| --- | --- |
| `text` | text |
| `font_size` | number |
| `wrap` | true/false |
| `max_lines` | number |
| `align` | `left`, `center` or `right` |
| `color` | color |

### `qstd::vbox`

| Property | Value |
| --- | --- |
| `width` | number |
| `height` | number |
| `scrollable` | true/false |
| `spacing` | number |
| `paddings` | number |
| `corner_radius` | number |
| `color` | color |
| `border_color` | color |
| `border_width` | number |
| `shadow_blur` | number |

### `qstd::flow`

| Property | Value |
| --- | --- |
| `spacing` | number |
| `horiz_spacing` | number |
| `vert_spacing` | number |
| `paddings` | number |

### `qstd::hbox`

| Property | Value |
| --- | --- |
| `width` | number |
| `height` | number |
| `scrollable` | true/false |
| `spacing` | number |
| `paddings` | number |
| `corner_radius` | number |
| `color` | color |
| `border_color` | color |
| `border_width` | number |
| `shadow_blur` | number |

### `qstd::progressbar`

| Property | Value |
| --- | --- |
| `value` | number |
| `progress` | number |
| `min` | number |
| `max` | number |
| `height` | number |
| `corner_radius` | number |
| `color` | color |
| `track_color` | color |
| `text` | text |
| `show_percentage` | true/false |
| `font_size` | number |

### `qstd::check`

| Property | Value |
| --- | --- |
| `checked` | true/false |
| `text` | text |
| `font_size` | number |
| `color` | color |

| Method | Called with |
| --- | --- |
| `on_changed` | `checked` |

### `qstd::radio`

| Property | Value |
| --- | --- |
| `checked` | true/false |
| `text` | text |
| `group` | text |
| `font_size` | number |
| `color` | color |

| Method | Called with |
| --- | --- |
| `on_changed` | `checked` |

### `qstd::switch`

| Property | Value |
| --- | --- |
| `checked` | true/false |
| `text` | text |
| `font_size` | number |
| `color` | color |

| Method | Called with |
| --- | --- |
| `on_changed` | `checked` |

### `qstd::slider`

| Property | Value |
| --- | --- |
| `value` | number |
| `min` | number |
| `max` | number |
| `step` | number |
| `label` | text above the track, at the left |
| `show_value` | true/false; above the track, at the right |
| `font_size` | number |

| Method | Called with |
| --- | --- |
| `on_changed` | `value` |

### `qstd::interval`

| Property | Value |
| --- | --- |
| `pos1` | number |
| `pos2` | number |
| `min` | number |
| `max` | number |
| `step` | number |

| Method | Called with |
| --- | --- |
| `on_changed` | `pos1`, `pos2` |

### `qstd::multiprogressbar`

| Property | Value |
| --- | --- |
| `values` | list of numbers, each with a color after it if wanted, or of `{ value, color }` |
| `max` | number |
| `height` | number |
| `corner_radius` | number |

### `qstd::tabs`

| Property | Value |
| --- | --- |
| `tab_id` | number |
| `tabs` | list of texts |
| `font_size` | number |

| Method | Called with |
| --- | --- |
| `on_changed` | index, text |
| `on_close` | index |

### `qstd::choice`

| Property | Value |
| --- | --- |
| `tabs` | list of texts; those that do not fit are shortened |
| `tab_id` | number |
| `font_size` | number |
| `height` | number |
| `expand` | true/false; takes all the width, with equal parts where the texts allow it |

| Method | Called with |
| --- | --- |
| `on_changed` | index, text |

### `qstd::scroll`

| Property | Value |
| --- | --- |
| `scrollable_x` | true/false |
| `scrollable_y` | true/false |
| `scrollbar` | true/false |

### `qstd::safearea`

| Property | Value |
| --- | --- |
| `left` | true/false |
| `top` | true/false |
| `right` | true/false |
| `bottom` | true/false |

### `qstd::spacer`

| Property | Value |
| --- | --- |
| `size` | number |
| `width` | number |
| `height` | number |

### `qstd::stack`

| Property | Value |
| --- | --- |
| `paddings` | number |
| `corner_radius` | number |
| `color` | color |
| `border_color` | color |
| `border_width` | number |
| `shadow_blur` | number |

### `qstd::collapsible`

| Property | Value |
| --- | --- |
| `title` | text |
| `expanded` | true/false |
| `spacing` | number |
| `paddings` | number |
| `header_height` | number |
| `corner_radius` | number |
| `color` | color |
| `header_color` | color |
| `text_color` | color |
| `border_color` | color |
| `border_width` | number |
| `font_size` | number |

| Method | Called with |
| --- | --- |
| `on_changed` | `expanded` |

### `qstd::combobox`

| Property | Value |
| --- | --- |
| `items` | list of texts |
| `selected` | number |
| `title` | text |
| `placeholder` | text |
| `font_size` | number |
| `corner_radius` | number |
| `max_dropdown_height` | number |

| Method | Called with |
| --- | --- |
| `on_changed` | index, text |
| `on_selected` | the same |

### `qstd::popup`

| Property | Value |
| --- | --- |
| `title` | text |
| `min_width` | number |
| `font_size` | number |
| `open` | true/false |
| `items` | [menu items](#menu-items) |

| Method | Called with |
| --- | --- |
| `on_selected` | index, text |

### `qstd::page_stack`

| Method | Called with |
| --- | --- |
| `on_pop` | |

### `qstd::menubar`

| Property | Value |
| --- | --- |
| `items` | [menu items](#menu-items), one for each menu |
| `color` | color |
| `corner_radius` | number |
| `font_size` | number |

| Method | Called with |
| --- | --- |
| `on_action` | action or text, menu |

### `qstd::navigation_bar`

| Property | Value |
| --- | --- |
| `selected` | number |
| `labels` | list of texts |
| `height` | number |
| `icon_size` | number |
| `font_size` | number |
| `corner_radius` | number |
| `show_top_divider` | true/false |

| Method | Called with |
| --- | --- |
| `on_changed` | index |
| `on_reselect` | index |

### `qstd::titlebar`

| Property | Value |
| --- | --- |
| `title` | text |
| `title_align` | `left` or `center` |
| `height` | number |
| `font_size` | number |
| `color`, `background` | color |
| `text_color` | color |
| `corner_radius` | number |
| `paddings`, `padding_x` | number |
| `spacing` | number |
| `show_divider` | true/false |
| `show_minimize` | true/false |
| `show_maximize` | true/false |
| `show_close` | true/false |

### `qstd::tooltip`

| Property | Value |
| --- | --- |
| `text` | text |
| `position` | `top`, `bottom`, `left` or `right` |
| `font_size` | number |
| `corner_radius` | number |
| `show_arrow` | true/false |
| `open` | true/false |
| `background` | color |
| `color` | color |

### `qstd::treeview`

| Property | Value |
| --- | --- |
| `items` | [tree items](#tree-items) |
| `row_height` | number |
| `indent` | number |
| `paddings` | number |
| `filter` | text |
| `draggable` | true/false |
| `drag_kind` | text |
| `multi_select` | true/false |
| `show_guides` | true/false |
| `background` | color |
| `corner_radius` | number |
| `border_width` | number |
| `border_color` | color |
| `font_size` | number |

| Method | Called with |
| --- | --- |
| `on_selected` | id, text |
| `on_reparented` | id, id of the target |
| `on_activated` | id, text |
| `on_context` | id, text, x, y |
| `on_selection_changed` | list of ids |

### `qstd::listview`

| Property | Value |
| --- | --- |
| `row_height` | number |
| `spacing` | number |
| `padding`, `paddings` | number |
| `color`, `background` | color |
| `items` | [list items](#list-items) |

| Method | Called with |
| --- | --- |
| `on_select` | index |
| `on_activate` | index |

### `qstd::viewport`

| Property | Value |
| --- | --- |
| `width` | number |
| `height` | number |
| `size` | `{ x, y }` |
| `texture_id` | number |
| `corner_radius` | number |
| `background` | color |
| `tint` | color |
| `border_color` | color |
| `border_width` | number |
| `shadow_blur` | number |
| `clip_children` | true/false |

| Method | Called with |
| --- | --- |
| `on_resize` | width, height |
| `on_click` | x, y |
| `on_mouse_move` | x, y |
| `on_mouse_down` | x, y, button |
| `on_mouse_up` | x, y, button |
| `on_scroll` | x, y |
| `on_pinch` | |
| `on_key` | key, whether it is pressed |
| `on_focus_lost` | |
| `on_drop` | list of ids, x, y |

### `qstd::spinbox`

| Property | Value |
| --- | --- |
| `value` | number |
| `min` | number |
| `max` | number |
| `step` | number |
| `title` | text |
| `prefix` | text |
| `suffix` | text |
| `font_size` | number |
| `corner_radius` | number |

| Method | Called with |
| --- | --- |
| `on_changed` | `value` |
| `on_submit` | `value` |

### `qstd::floatspinbox`

| Property | Value |
| --- | --- |
| `value` | number |
| `min` | number |
| `max` | number |
| `step` | number |
| `decimals` | number |
| `title` | text |
| `prefix` | text |
| `suffix` | text |
| `font_size` | number |
| `corner_radius` | number |

| Method | Called with |
| --- | --- |
| `on_changed` | `value` |
| `on_submit` | `value` |

### `qstd::spinner`

| Property | Value |
| --- | --- |
| `size` | number |
| `thickness` | number |
| `speed` | number |
| `color` | color |
| `track_color` | color |
| `active` | true/false |

### `qstd::dialog`

| Property | Value |
| --- | --- |
| `title` | text |
| `open` | true/false |
| `closable` | true/false |
| `close_on_backdrop` | true/false |
| `width` | number |
| `height` | number |
| `min_width` | number |
| `spacing` | number |
| `paddings` | number |
| `corner_radius` | number |
| `backdrop_radius` | number |
| `color` | color |
| `backdrop_color` | color |
| `title_color` | color |
| `border_color` | color |
| `border_width` | number |
| `shadow_blur` | number |
| `title_font_size` | number |

| Method | Called with |
| --- | --- |
| `on_close` | |
| `on_closed` | |

### `qstd::drag_source`

| Property | Value |
| --- | --- |
| `text` | text |
| `badge` | text |
| `kind` | text |
| `payload` | text |
| `color` | color |
| `corner_radius` | number |
| `font_size` | number |

| Method | Called with |
| --- | --- |
| `on_drag_ended` | whether it was taken |

### `qstd::drop_zone`

| Property | Value |
| --- | --- |
| `title` | text |
| `hint` | text |
| `accept` | kinds: a text with commas or a list |
| `effect` | `copy`, `move`, `link` or `none` |
| `max_items` | number |
| `auto_collect` | true/false |
| `color` | color |
| `corner_radius` | number |
| `font_size` | number |

| Method | Called with |
| --- | --- |
| `on_drop` | kind, text |

### `qstd::divider`

| Property | Value |
| --- | --- |
| `thickness` | number |
| `inset_start` | number |
| `inset_end` | number |
| `color` | color |
| `vertical` | true/false |

### `qstd::max_width`

| Property | Value |
| --- | --- |
| `max_width` | number |
| `horizontal_padding` | number |
| `center` | true/false |

### `qstd::responsive_grid`

| Property | Value |
| --- | --- |
| `min_item_width` | number |
| `gap` | number |
| `row_gap` | number |
| `padding` | number |
| `min_columns` | number |
| `max_columns` | number |

### `qstd::chip`

| Property | Value |
| --- | --- |
| `label`, `text` | text |
| `selected` | true/false |
| `enabled` | true/false |
| `height` | number |
| `font_size` | number |
| `radius` | number |
| `color` | color |
| `text_color` | color |

| Method | Called with |
| --- | --- |
| `on_click` | |

### `qstd::icon_button`

| Property | Value |
| --- | --- |
| `size` | number |
| `icon_size` | number |
| `selected` | true/false |
| `enabled` | true/false |
| `background` | color |
| `color` | color |

| Method | Called with |
| --- | --- |
| `on_click` | |

### `qstd::fab`

| Property | Value |
| --- | --- |
| `label`, `text` | text |
| `size` | number |
| `icon_size` | number |
| `font_size` | number |
| `radius` | number |
| `elevation` | number |
| `background` | color |
| `color` | color |

| Method | Called with |
| --- | --- |
| `on_click` | |

### `qstd::skeleton`

| Property | Value |
| --- | --- |
| `width` | number |
| `height` | number |
| `animated` | true/false |
| `radius` | number |
| `color` | color |

### `qstd::empty_state`

| Property | Value |
| --- | --- |
| `title` | text |
| `message` | text |
| `action_label` | text |
| `icon_size` | number |

| Method | Called with |
| --- | --- |
| `on_action` | |

### `qstd::list_tile`

| Property | Value |
| --- | --- |
| `title` | text |
| `subtitle` | text |
| `height` | number |
| `padding_x` | number |
| `radius` | number |
| `selected` | true/false |

| Method | Called with |
| --- | --- |
| `on_click` | |
| `on_menu` | |

### `qstd::navigation_rail`

| Property | Value |
| --- | --- |
| `selected` | number |
| `expanded` | true/false |
| `compact_width` | number |
| `expanded_width` | number |
| `show_end_divider` | true/false |

| Method | Called with |
| --- | --- |
| `on_changed` | index |
| `on_reselect` | index |
| `on_footer_click` | index |

### `qstd::bottom_sheet`

No properties of its own.

### `qstd::adaptive_scaffold`

No properties of its own.

### `qstd::padding`

| Property | Value |
| --- | --- |
| `left` | number |
| `top` | number |
| `right` | number |
| `bottom` | number |

### `qstd::wheel_picker`

| Property | Value |
| --- | --- |
| `items` | list of texts |
| `selected` | number, from 0 |
| `wraps` | true/false; whether the first item comes after the last |
| `unit` | text |
| `rows` | number of items that show |
| `font_size` | number |

| Method | Called with |
| --- | --- |
| `on_changed` | `index`, `item` |

### `qstd::time_picker`

| Property | Value |
| --- | --- |
| `hour` | number from 0 to 23 |
| `minute` | number |
| `use_24h` | true/false |
| `minute_step` | number |
| `rows` | number of rows that show |
| `font_size` | number |

| Method | Called with |
| --- | --- |
| `on_changed` | `hour`, `minute` |

### `qstd::duration_picker`

| Property | Value |
| --- | --- |
| `seconds` | number, all of it |
| `max_hours` | number; 0 leaves the hours out |
| `has_seconds` | true/false |
| `rows` | number of rows that show |
| `font_size` | number |

| Method | Called with |
| --- | --- |
| `on_changed` | `seconds` |

### `qstd::date_picker`

| Property | Value |
| --- | --- |
| `year` | number |
| `month` | number from 1 to 12 |
| `day` | number |
| `first_day` | number: 0 is Monday, 6 is Sunday |
| `font_size` | number |

| Method | Called with |
| --- | --- |
| `on_changed` | `year`, `month`, `day` |

### `qstd::day_picker`

| Property | Value |
| --- | --- |
| `days` | number, the sum of 1 for Monday, 2 for Tuesday, 4 and so on up to 64 for Sunday |
| `first_day` | number: 0 is Monday, 6 is Sunday |
| `labels` | list of 7 texts, from Monday on |
| `size` | number |
| `font_size` | number |

| Method | Called with |
| --- | --- |
| `on_changed` | `days` |

### `qstd::range_dial`

| Property | Value |
| --- | --- |
| `start` | number, in minutes since midnight |
| `end` | number, in minutes since midnight |
| `step` | number, in minutes |
| `diameter` | number |
| `thickness` | number |
| `color` | color |

| Method | Called with |
| --- | --- |
| `on_changed` | `start`, `end` |
| `on_finished` | `start`, `end` |

### `qstd::progress_ring`

| Property | Value |
| --- | --- |
| `value` | number from 0 to 1 |
| `marker` | number from 0 to 1 |
| `diameter` | number |
| `thickness` | number |
| `color` | color |
| `track_color` | color |

### `qstd::animated_number`

| Property | Value |
| --- | --- |
| `text` | text |
| `is_still` | true/false |
| `font_size` | number |
| `color` | color |

### `qstd::search_field`

| Property | Value |
| --- | --- |
| `text` | text |
| `placeholder` | text |
| `height` | number |
| `font_size` | number |

| Method | Called with |
| --- | --- |
| `on_changed` | `text` |
| `on_submit` | `text` |
| `on_enter` | `text` |

### `qstd::top_bar`

| Property | Value |
| --- | --- |
| `title` | text |
| `title_after` | number |
| `height` | number |
| `color` | color |
| `font_size` | number |

### `qstd::section_header`

| Property | Value |
| --- | --- |
| `title` | text |
| `action` | text |
| `font_size` | number |

| Method | Called with |
| --- | --- |
| `on_action` | nothing |

### `qstd::settings_group`

| Property | Value |
| --- | --- |
| `title` | text |
| `color` | color |
| `corner_radius` | number |
| `font_size` | number |

### `qstd::settings_row`

| Property | Value |
| --- | --- |
| `title` | text |
| `subtitle` | text |
| `value` | text |
| `chevron` | true/false |
| `checked` | true/false; gives it a switch |
| `font_size` | number |

| Method | Called with |
| --- | --- |
| `on_click` | nothing |
| `on_changed` | `checked` |

### `qstd::swipe_to_dismiss`

| Property | Value |
| --- | --- |
| `color` | color |
| `corner_radius` | number |

| Method | Called with |
| --- | --- |
| `on_dismissed` | nothing |

### `qstd::slide_to_act`

| Property | Value |
| --- | --- |
| `text` | text |
| `height` | number |
| `color` | color |
| `font_size` | number |

| Method | Called with |
| --- | --- |
| `on_act` | nothing |
