/*
	This file is part of QAOS

	This file is licensed under the GNU General Public License version 3 (GPL3).

	You should have received a copy of the GNU General Public License
	along with QAOS. If not, see <https://www.gnu.org/licenses/>.

	Copyright (c) 2025-2026 by Kadir Aydın.
*/


#[cfg(unix)]
use std::os::unix::io::RawFd;

use crate::{AsAny, CommandManager, Format, RhiResult};


#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ExternalMemoryHandle {
	#[cfg(unix)]
	OpaqueFd(RawFd),
	#[cfg(windows)]
	OpaqueWin32(isize),
}


pub trait ImportedTexture: AsAny + Send + Sync {
	fn texture_id(&self) -> u32;
	fn width(&self) -> u32;
	fn height(&self) -> u32;
	fn format(&self) -> Format;
	fn transition_to_shader_read(&self, cmd_manager: &dyn CommandManager) -> RhiResult<()>;
}
