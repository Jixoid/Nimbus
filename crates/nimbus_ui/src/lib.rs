// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


pub mod button;
pub mod card;
pub mod check;
pub mod chip;
pub mod choice;
pub mod collapsible;
pub mod combobox;
pub mod context_menu;
pub mod dialog;
pub mod divider;
pub mod dnd;
pub mod edit;
pub mod empty_state;
pub mod fab;
pub mod flex;
pub mod flow;
pub mod icon_button;
pub mod interval;
pub mod list_tile;
pub mod listview;
pub mod menubar;
pub mod multi_progress;
pub mod navigation_bar;
pub mod page_stack;
pub mod popup;
pub mod progress;
pub mod radio;
pub mod responsive;
pub mod safe_area;
pub mod scroll;
pub mod skeleton;
pub mod slider;
pub mod spacer;
pub mod spinbox;
pub mod spinner;
pub mod split_view;
mod stack;
pub mod switch;
pub mod tabs;
pub mod text;
pub mod text_area;
pub mod text_editor;
pub mod titlebar;
pub mod toast;
pub mod tooltip;
pub mod treeview;
pub mod viewport;

pub use button::{Button, ButtonBuilder, ButtonVariant};
pub use card::{Card, CardBuilder};
pub use check::{Check, CheckBuilder};
pub use chip::{Chip, ChipBuilder, ChipIconDrawer, ChipStyle};
pub use choice::{Choice, ChoiceBuilder};
pub use collapsible::{Collapsible, CollapsibleBuilder};
pub use combobox::{ComboBox, ComboBoxBuilder};
pub use context_menu::ContextMenu;
pub use dialog::{Dialog, DialogBuilder};
pub use divider::{Divider, DividerBuilder, DividerOrientation};
pub use dnd::{DragSource, DragSourceBuilder, DropZone, DropZoneBuilder};
pub use edit::{Edit, EditBuilder};
pub use empty_state::{EmptyState, EmptyStateBuilder};
pub use fab::{Fab, FabBuilder, FabVariant};
pub use flex::{HBox, HBoxBuilder, VBox, VBoxBuilder};
pub use flow::{Flow, FlowBuilder};
pub use icon_button::{Badge, IconButton, IconButtonBuilder, IconButtonStyle, IconDrawer};
pub use interval::{Interval, IntervalBuilder};
pub use list_tile::{ListTile, ListTileBuilder, TileSlotDrawer};
pub use listview::{ListItem, ListItemCtx, ListItemDrawer, ListView, ListViewBuilder};
pub use menubar::{MenuBar, MenuBarBuilder};
pub use multi_progress::{MultiProgressBar, MultiProgressBarBuilder, ProgressSegment};
pub use navigation_bar::{NavIconDrawer, NavItem, NavigationBar, NavigationBarBuilder};
pub use page_stack::{PageStack, PageStackBuilder};
pub use popup::{Popup, PopupBuilder, PopupItem, PopupItemBuilder};
pub use progress::{ProgressBar, ProgressBarBuilder};
pub use radio::{Radio, RadioBuilder};
pub use responsive::{MaxWidth, ResponsiveGrid, ResponsiveGridBuilder, SizeClass};
pub use safe_area::{SafeArea, SafeAreaBuilder};
pub use scroll::{ScrollState, ScrollView, ScrollViewBuilder};
pub use skeleton::{Skeleton, SkeletonBuilder, SkeletonShape};
pub use slider::{Slider, SliderBuilder};
pub use spacer::{Spacer, SpacerBuilder};
pub use spinbox::{FloatSpinBox, FloatSpinBoxBuilder, SpinBox, SpinBoxBuilder};
pub use spinner::{Spinner, SpinnerBuilder};
pub use split_view::SplitView;
pub use stack::{Stack, StackBuilder};
pub use text::{Text, TextBuilder};
pub use text_area::{TextArea, TextAreaBuilder};
pub use text_editor::{LineStyle, TextEdit, TextEditor, TextSplice};
pub use switch::{Switch, SwitchBuilder};
pub use tabs::{Tabs, TabsBuilder};
pub use titlebar::{TitleAlign, TitleBar, TitleBarBuilder};
pub use toast::{Toast, ToastBuilder, ToastHost, ToastKind, ToastPosition, ToastStyle};
pub use tooltip::{ToolTip, ToolTipBuilder, Tooltip, TooltipBuilder, TooltipPosition};
pub use treeview::{TreeItem, TreePath, TreeView, TreeViewBuilder};
pub use viewport::{Viewport, ViewportBuilder};

use nimbus_core::WidgetRegistry;


pub fn register_widgets(registry: &mut WidgetRegistry) {
	registry.register("qstd::button", || Box::new(Button::default()));
	registry.register("qstd::card", || Box::new(Card::default()));
	registry.register("qstd::edit", || Box::new(Edit::default()));
	registry.register("qstd::text_area", || Box::new(TextArea::default()));
	registry.register("qstd::text", || Box::new(Text::default()));
	registry.register("qstd::vbox", || Box::new(VBox::default()));
	registry.register("qstd::flow", || Box::new(Flow::default()));
	registry.register("qstd::hbox", || Box::new(HBox::default()));
	registry.register("qstd::progressbar", || Box::new(ProgressBar::default()));
	registry.register("qstd::check", || Box::new(Check::default()));
	registry.register("qstd::radio", || Box::new(Radio::default()));
	registry.register("qstd::switch", || Box::new(Switch::default()));
	registry.register("qstd::slider", || Box::new(Slider::default()));
	registry.register("qstd::interval", || Box::new(Interval::default()));
	registry.register("qstd::multiprogressbar", || Box::new(MultiProgressBar::default()));
	registry.register("qstd::tabs", || Box::new(Tabs::default()));
	registry.register("qstd::choice", || Box::new(Choice::default()));
	registry.register("qstd::scroll", || Box::new(ScrollView::default()));
	registry.register("qstd::safearea", || Box::new(SafeArea::default()));
	registry.register("qstd::spacer", || Box::new(Spacer::default()));
	registry.register("qstd::stack", || Box::new(Stack::default()));
	registry.register("qstd::collapsible", || Box::new(Collapsible::default()));
	registry.register("qstd::combobox", || Box::new(ComboBox::default()));
	registry.register("qstd::popup", || Box::new(Popup::default()));
	registry.register("qstd::page_stack", || Box::new(PageStack::default()));
	registry.register("qstd::menubar", || Box::new(MenuBar::default()));
	registry.register("qstd::navigation_bar", || Box::new(NavigationBar::default()));
	registry.register("qstd::titlebar", || Box::new(TitleBar::default()));
	registry.register("qstd::tooltip", || Box::new(Tooltip::default()));
	registry.register("qstd::treeview", || Box::new(TreeView::default()));
	registry.register("qstd::listview", || Box::new(ListView::default()));
	registry.register("qstd::viewport", || Box::new(Viewport::default()));
	registry.register("qstd::spinbox", || Box::new(SpinBox::default()));
	registry.register("qstd::floatspinbox", || Box::new(FloatSpinBox::default()));
	registry.register("qstd::spinner", || Box::new(Spinner::default()));
	registry.register("qstd::dialog", || Box::new(Dialog::default()));
	registry.register("qstd::drag_source", || Box::new(DragSource::default()));
	registry.register("qstd::drop_zone", || Box::new(DropZone::default()));
	registry.register("qstd::divider", || Box::new(Divider::default()));
	registry.register("qstd::max_width", || Box::new(MaxWidth::default()));
	registry.register("qstd::responsive_grid", || Box::new(ResponsiveGrid::default()));
	registry.register("qstd::chip", || Box::new(Chip::default()));
	registry.register("qstd::icon_button", || Box::new(IconButton::default()));
	registry.register("qstd::fab", || Box::new(Fab::default()));
	registry.register("qstd::skeleton", || Box::new(Skeleton::default()));
	registry.register("qstd::empty_state", || Box::new(EmptyState::default()));
	registry.register("qstd::list_tile", || Box::new(ListTile::default()));
}
