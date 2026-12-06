// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::ObjectID;

use crate::tree::{DockNode, DockSplitAxis};


#[derive(Clone, Debug, Default, PartialEq)]
pub enum DockLayoutNode {
	#[default]
	Empty,
	Tabs {
		panes: Vec<String>,
		active: usize,
	},
	Split {
		axis: DockSplitAxis,
		ratio: f32,
		first: Box<DockLayoutNode>,
		second: Box<DockLayoutNode>,
	},
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DockLayout {
	pub root: DockLayoutNode,
	pub closed_panes: Vec<String>,
}

impl DockLayout {
	pub fn from_dock_node(
		root: &DockNode,
		closed: &[ObjectID],
		mut name_for: impl FnMut(ObjectID) -> Option<String>,
	) -> Self {
		let root_layout = Self::capture_node(root, &mut name_for);
		let closed_panes = closed.iter().filter_map(|&id| name_for(id)).collect();
		Self {
			root: root_layout,
			closed_panes,
		}
	}

	fn capture_node(node: &DockNode, name_for: &mut impl FnMut(ObjectID) -> Option<String>) -> DockLayoutNode {
		match node {
			DockNode::Empty => DockLayoutNode::Empty,
			DockNode::Tabs { panes, active } => {
				let names: Vec<String> = panes.iter().filter_map(|&id| name_for(id)).collect();
				if names.is_empty() {
					DockLayoutNode::Empty
				} else {
					DockLayoutNode::Tabs {
						active: (*active).min(names.len().saturating_sub(1)),
						panes: names,
					}
				}
			}
			DockNode::Split {
				axis,
				ratio,
				first,
				second,
			} => DockLayoutNode::Split {
				axis: *axis,
				ratio: *ratio,
				first: Box::new(Self::capture_node(first, name_for)),
				second: Box::new(Self::capture_node(second, name_for)),
			},
		}
	}

	pub fn to_dock_node(&self, mut id_for: impl FnMut(&str) -> Option<ObjectID>) -> (DockNode, Vec<ObjectID>) {
		let mut root = Self::restore_node(&self.root, &mut id_for);
		root.simplify();
		let closed = self.closed_panes.iter().filter_map(|name| id_for(name)).collect();
		(root, closed)
	}

	fn restore_node(node: &DockLayoutNode, id_for: &mut impl FnMut(&str) -> Option<ObjectID>) -> DockNode {
		match node {
			DockLayoutNode::Empty => DockNode::Empty,
			DockLayoutNode::Tabs { panes, active } => {
				let ids: Vec<ObjectID> = panes.iter().filter_map(|name| id_for(name)).collect();
				if ids.is_empty() {
					DockNode::Empty
				} else {
					DockNode::Tabs {
						active: (*active).min(ids.len().saturating_sub(1)),
						panes: ids,
					}
				}
			}
			DockLayoutNode::Split {
				axis,
				ratio,
				first,
				second,
			} => DockNode::Split {
				axis: *axis,
				ratio: ratio.clamp(0.05, 0.95),
				first: Box::new(Self::restore_node(first, id_for)),
				second: Box::new(Self::restore_node(second, id_for)),
			},
		}
	}

	pub fn serialize(&self) -> String {
		let mut out = String::new();
		Self::write_node(&self.root, &mut out);
		if !self.closed_panes.is_empty() {
			out.push_str("\nCLOSED:");
			out.push_str(&self.closed_panes.join(","));
		}
		out
	}

	fn write_node(node: &DockLayoutNode, out: &mut String) {
		match node {
			DockLayoutNode::Empty => out.push_str("E"),
			DockLayoutNode::Tabs { panes, active } => {
				out.push_str(&format!("T({active}:"));
				for (i, p) in panes.iter().enumerate() {
					if i > 0 {
						out.push(',');
					}
					out.push_str(&p.replace(['(', ')', ',', ':', ';', '\n'], "_"));
				}
				out.push(')');
			}
			DockLayoutNode::Split {
				axis,
				ratio,
				first,
				second,
			} => {
				let ax = match axis {
					DockSplitAxis::Horizontal => 'H',
					DockSplitAxis::Vertical => 'V',
				};
				out.push_str(&format!("S({ax}:{ratio:.4};"));
				Self::write_node(first, out);
				out.push(';');
				Self::write_node(second, out);
				out.push(')');
			}
		}
	}

	pub fn deserialize(input: &str) -> Option<Self> {
		let mut lines = input.lines();
		let tree_line = lines.next()?.trim();
		let mut rest = tree_line;
		let root = Self::parse_node(&mut rest)?;
		let mut closed_panes = Vec::new();
		for line in lines {
			if let Some(c) = line.trim().strip_prefix("CLOSED:") {
				closed_panes = c
					.split(',')
					.map(str::trim)
					.filter(|s| !s.is_empty())
					.map(String::from)
					.collect();
			}
		}
		Some(Self { root, closed_panes })
	}

	fn parse_node(s: &mut &str) -> Option<DockLayoutNode> {
		if let Some(rest) = s.strip_prefix('E') {
			*s = rest;
			return Some(DockLayoutNode::Empty);
		}
		if let Some(rest) = s.strip_prefix("T(") {
			let end = rest.find(')')?;
			let inner = &rest[..end];
			*s = &rest[end + 1..];
			let (act_str, panes_str) = inner.split_once(':')?;
			let active = act_str.parse::<usize>().ok()?;
			let panes: Vec<String> = panes_str
				.split(',')
				.map(str::trim)
				.filter(|p| !p.is_empty())
				.map(String::from)
				.collect();
			return Some(DockLayoutNode::Tabs { panes, active });
		}
		if let Some(mut rest) = s.strip_prefix("S(") {
			let ax_ch = rest.chars().next()?;
			let axis = match ax_ch {
				'H' => DockSplitAxis::Horizontal,
				'V' => DockSplitAxis::Vertical,
				_ => return None,
			};
			rest = rest[1..].strip_prefix(':')?;
			let semi = rest.find(';')?;
			let ratio = rest[..semi].parse::<f32>().ok()?;
			rest = &rest[semi + 1..];
			let first = Self::parse_node(&mut rest)?;
			rest = rest.strip_prefix(';')?;
			let second = Self::parse_node(&mut rest)?;
			rest = rest.strip_prefix(')')?;
			*s = rest;
			return Some(DockLayoutNode::Split {
				axis,
				ratio,
				first: Box::new(first),
				second: Box::new(second),
			});
		}
		None
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn dock_layout_serializes_and_deserializes_roundtrip() {
		let layout = DockLayout {
			root: DockLayoutNode::Split {
				axis: DockSplitAxis::Horizontal,
				ratio: 0.25,
				first: Box::new(DockLayoutNode::Split {
					axis: DockSplitAxis::Vertical,
					ratio: 0.55,
					first: Box::new(DockLayoutNode::Tabs {
						panes: vec!["hierarchy_pane".into()],
						active: 0,
					}),
					second: Box::new(DockLayoutNode::Tabs {
						panes: vec!["vfs_pane".into()],
						active: 0,
					}),
				}),
				second: Box::new(DockLayoutNode::Tabs {
					panes: vec!["viewport_1".into(), "viewport_2".into()],
					active: 1,
				}),
			},
			closed_panes: vec!["profiler_pane".into()],
		};

		let txt = layout.serialize();
		let parsed = DockLayout::deserialize(&txt).expect("valid layout");
		assert_eq!(parsed, layout);
	}
}
