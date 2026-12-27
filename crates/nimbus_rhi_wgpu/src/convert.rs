// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_rhi::{
	BufferUsage, CullMode, Format, ImageUsage, IndexType, PrimitiveTopology, RhiError, RhiResult, SamplerAddressMode, SamplerFilter,
};
use wgpu::{TextureFormat as T, VertexFormat as V};


pub fn texture_format(format: Format) -> RhiResult<T> {
	Ok(match format {
		Format::Int8U => T::R8Uint,
		Format::Int8S => T::R8Sint,
		Format::Norm8U => T::R8Unorm,
		Format::Norm8S => T::R8Snorm,
		Format::V2Int8U => T::Rg8Uint,
		Format::V2Int8S => T::Rg8Sint,
		Format::V2Norm8U => T::Rg8Unorm,
		Format::V2Norm8S => T::Rg8Snorm,
		Format::V4Int8U => T::Rgba8Uint,
		Format::V4Int8S => T::Rgba8Sint,
		Format::V4Norm8U => T::Rgba8Unorm,
		Format::V4Norm8S => T::Rgba8Snorm,
		Format::Int16U => T::R16Uint,
		Format::Int16S => T::R16Sint,
		Format::Float16 => T::R16Float,
		Format::V2Int16U => T::Rg16Uint,
		Format::V2Int16S => T::Rg16Sint,
		Format::V2Float16 => T::Rg16Float,
		Format::V4Int16U => T::Rgba16Uint,
		Format::V4Int16S => T::Rgba16Sint,
		Format::V4Float16 => T::Rgba16Float,
		Format::Int32U => T::R32Uint,
		Format::Int32S => T::R32Sint,
		Format::Float32 => T::R32Float,
		Format::V2Int32U => T::Rg32Uint,
		Format::V2Int32S => T::Rg32Sint,
		Format::V2Float32 => T::Rg32Float,
		Format::V4Int32U => T::Rgba32Uint,
		Format::V4Int32S => T::Rgba32Sint,
		Format::V4Float32 => T::Rgba32Float,
		Format::RGBA8Srgb => T::Rgba8UnormSrgb,
		Format::BGRA8Unorm => T::Bgra8Unorm,
		Format::BGRA8Srgb => T::Bgra8UnormSrgb,
		Format::Depth16 => T::Depth16Unorm,
		Format::Depth32f => T::Depth32Float,
		Format::Depth24Stencil8 => T::Depth24PlusStencil8,
		_ => return Err(RhiError::Unsupported(format!("WebGPU has no textures of the format {format:?}"))),
	})
}

/// The format of a surface.
pub fn from_texture_format(format: T) -> Option<Format> {
	Some(match format {
		T::Rgba8Unorm => Format::V4Norm8U,
		T::Rgba8UnormSrgb => Format::RGBA8Srgb,
		T::Bgra8Unorm => Format::BGRA8Unorm,
		T::Bgra8UnormSrgb => Format::BGRA8Srgb,
		_ => return None,
	})
}

pub fn vertex_format(format: Format) -> RhiResult<V> {
	Ok(match format {
		Format::Int8U => V::Uint8,
		Format::Int8S => V::Sint8,
		Format::Norm8U => V::Unorm8,
		Format::Norm8S => V::Snorm8,
		Format::V2Int8U => V::Uint8x2,
		Format::V2Int8S => V::Sint8x2,
		Format::V2Norm8U => V::Unorm8x2,
		Format::V2Norm8S => V::Snorm8x2,
		Format::V4Int8U => V::Uint8x4,
		Format::V4Int8S => V::Sint8x4,
		Format::V4Norm8U => V::Unorm8x4,
		Format::V4Norm8S => V::Snorm8x4,
		Format::Int16U => V::Uint16,
		Format::Int16S => V::Sint16,
		Format::Norm16U => V::Unorm16,
		Format::Norm16S => V::Snorm16,
		Format::Float16 => V::Float16,
		Format::V2Int16U => V::Uint16x2,
		Format::V2Int16S => V::Sint16x2,
		Format::V2Norm16U => V::Unorm16x2,
		Format::V2Norm16S => V::Snorm16x2,
		Format::V2Float16 => V::Float16x2,
		Format::V4Int16U => V::Uint16x4,
		Format::V4Int16S => V::Sint16x4,
		Format::V4Norm16U => V::Unorm16x4,
		Format::V4Norm16S => V::Snorm16x4,
		Format::V4Float16 => V::Float16x4,
		Format::Int32U => V::Uint32,
		Format::Int32S => V::Sint32,
		Format::Float32 => V::Float32,
		Format::V2Int32U => V::Uint32x2,
		Format::V2Int32S => V::Sint32x2,
		Format::V2Float32 => V::Float32x2,
		Format::V3Int32U => V::Uint32x3,
		Format::V3Int32S => V::Sint32x3,
		Format::V3Float32 => V::Float32x3,
		Format::V4Int32U => V::Uint32x4,
		Format::V4Int32S => V::Sint32x4,
		Format::V4Float32 => V::Float32x4,
		_ => {
			return Err(RhiError::Unsupported(format!(
				"WebGPU has no vertex attributes of the format {format:?}"
			)));
		}
	})
}

pub fn buffer_usages(usage: BufferUsage) -> wgpu::BufferUsages {
	let mut out = wgpu::BufferUsages::COPY_DST;
	for (from, to) in [
		(BufferUsage::TransferSrc, wgpu::BufferUsages::COPY_SRC),
		(BufferUsage::UniformBuffer, wgpu::BufferUsages::UNIFORM),
		(BufferUsage::StorageBuffer, wgpu::BufferUsages::STORAGE),
		(BufferUsage::IndexBuffer, wgpu::BufferUsages::INDEX),
		(BufferUsage::VertexBuffer, wgpu::BufferUsages::VERTEX),
		(BufferUsage::IndirectBuffer, wgpu::BufferUsages::INDIRECT),
	] {
		if usage.contains(from) {
			out |= to;
		}
	}
	out
}

pub fn texture_usages(usage: ImageUsage) -> wgpu::TextureUsages {
	let mut out = wgpu::TextureUsages::empty();
	for (from, to) in [
		(ImageUsage::TransferSrc, wgpu::TextureUsages::COPY_SRC),
		(ImageUsage::TransferDst, wgpu::TextureUsages::COPY_DST),
		(ImageUsage::Sampled, wgpu::TextureUsages::TEXTURE_BINDING),
		(ImageUsage::Storage, wgpu::TextureUsages::STORAGE_BINDING),
		(ImageUsage::ColorAttachment, wgpu::TextureUsages::RENDER_ATTACHMENT),
		(ImageUsage::DepthStencilAttachment, wgpu::TextureUsages::RENDER_ATTACHMENT),
	] {
		if usage.contains(from) {
			out |= to;
		}
	}
	out
}

pub fn address_mode(mode: SamplerAddressMode) -> wgpu::AddressMode {
	match mode {
		SamplerAddressMode::Repeat => wgpu::AddressMode::Repeat,
		SamplerAddressMode::MirroredRepeat => wgpu::AddressMode::MirrorRepeat,
		// WebGPU has no borders.
		SamplerAddressMode::ClampToEdge | SamplerAddressMode::ClampToBorder | SamplerAddressMode::MirrorClampToEdge => {
			wgpu::AddressMode::ClampToEdge
		}
	}
}

pub fn filter_mode(filter: SamplerFilter) -> wgpu::FilterMode {
	match filter {
		SamplerFilter::Nearest => wgpu::FilterMode::Nearest,
		SamplerFilter::Linear | SamplerFilter::Cubic => wgpu::FilterMode::Linear,
	}
}

pub fn index_format(index: IndexType) -> wgpu::IndexFormat {
	match index {
		IndexType::Uint16 => wgpu::IndexFormat::Uint16,
		IndexType::Uint32 => wgpu::IndexFormat::Uint32,
	}
}

pub fn topology(topology: PrimitiveTopology) -> RhiResult<wgpu::PrimitiveTopology> {
	Ok(match topology {
		PrimitiveTopology::PointList => wgpu::PrimitiveTopology::PointList,
		PrimitiveTopology::LineList => wgpu::PrimitiveTopology::LineList,
		PrimitiveTopology::LineStrip => wgpu::PrimitiveTopology::LineStrip,
		PrimitiveTopology::TriangleList => wgpu::PrimitiveTopology::TriangleList,
		PrimitiveTopology::TriangleStrip => wgpu::PrimitiveTopology::TriangleStrip,
		PrimitiveTopology::TriangleFan | PrimitiveTopology::PatchList => {
			return Err(RhiError::Unsupported(format!("WebGPU does not draw a {topology:?}")));
		}
	})
}

pub fn cull_mode(mode: CullMode) -> Option<wgpu::Face> {
	match mode {
		CullMode::None => None,
		CullMode::Front => Some(wgpu::Face::Front),
		CullMode::Back => Some(wgpu::Face::Back),
	}
}
