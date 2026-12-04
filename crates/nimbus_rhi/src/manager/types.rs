// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın

use bitflags::bitflags;


bitflags! {
	#[derive(Copy, Clone, Debug, PartialEq, Eq)]
	pub struct AllocationCreate: u32 {
		const Dedicated           = 1 << 0;
		const Mapped              = 1 << 1;
		const HostSequentialWrite = 1 << 2;
		const HostRandomAccess    = 1 << 3;
		const HostTransfer        = 1 << 4;
	}
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AllocationLocation {
	Auto,
	PreferDevice,
	PreferHost,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TransferTime {
	Now,
	Lazy,
}
