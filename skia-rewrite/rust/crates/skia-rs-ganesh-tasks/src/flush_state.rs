//! Safe Rust port of `GrOpFlushState.cpp`, `GrOnFlushResourceProvider.cpp`,
//! and `GrMeshDrawTarget.cpp`.

/// Decision for `GrOpFlushState::doUpload` write-pixels callback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeferredUploadWritePlan {
    pub can_write: bool,
    pub needs_conversion_buffer: bool,
    pub tight_row_bytes: usize,
    pub temp_buffer_bytes: usize,
}

/// Plans pixel row-bytes validation and temporary conversion buffer sizing for
/// `GrOpFlushState::doUpload`.
pub fn plan_deferred_upload_write(
    has_dst_proxy: bool,
    has_dst_surface: bool,
    surface_supports_write_pixels: bool,
    src_color_type: i32,
    supported_write_color_type: i32,
    supported_write_bpp: usize,
    rect_width: i32,
    rect_height: i32,
    src_row_bytes: usize,
    write_pixels_row_bytes_support: bool,
) -> DeferredUploadWritePlan {
    if !has_dst_proxy || !has_dst_surface || !surface_supports_write_pixels {
        return DeferredUploadWritePlan {
            can_write: false,
            needs_conversion_buffer: false,
            tight_row_bytes: 0,
            temp_buffer_bytes: 0,
        };
    }

    let w = rect_width.max(0) as usize;
    let h = rect_height.max(0) as usize;
    let tight_row_bytes = w.saturating_mul(supported_write_bpp);
    let needs_conversion_buffer = (supported_write_color_type != src_color_type)
        || (!write_pixels_row_bytes_support && src_row_bytes != tight_row_bytes);
    let temp_buffer_bytes = if needs_conversion_buffer {
        h.saturating_mul(tight_row_bytes)
    } else {
        0
    };

    DeferredUploadWritePlan {
        can_write: true,
        needs_conversion_buffer,
        tight_row_bytes,
        temp_buffer_bytes,
    }
}

/// Dispatch choice for `GrOpFlushState::drawMesh()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum MeshDrawKind {
    NonIndexed = 0,
    Indexed = 1,
    IndexPattern = 2,
}

/// Selects the draw path for `GrOpFlushState::drawMesh()`.
pub const fn classify_mesh_draw(has_index_buffer: bool, pattern_repeat_count: i32) -> MeshDrawKind {
    if !has_index_buffer {
        MeshDrawKind::NonIndexed
    } else if pattern_repeat_count == 0 {
        MeshDrawKind::Indexed
    } else {
        MeshDrawKind::IndexPattern
    }
}

/// Computes whether a draw in `executeDrawsAndUploadsForMeshDrawOp` should be skipped
/// due to an inline or ASAP deferred upload failure.
pub const fn should_skip_draw_after_uploads(
    draw_upload_failure: bool,
    deferred_upload_failed: bool,
) -> bool {
    draw_upload_failure || deferred_upload_failed
}

/// Computes byte count for `GrOpFlushState::putBackIndices`.
pub const fn put_back_indices_bytes(index_count: i32) -> usize {
    (index_count as usize) * core::mem::size_of::<u16>()
}

/// Computes byte count for `GrOpFlushState::putBackVertices`.
pub const fn put_back_vertices_bytes(vertices: i32, vertex_stride: usize) -> usize {
    (vertices as usize) * vertex_stride
}

/// Computes byte length for `GrMeshDrawTarget`'s `make_writer`.
pub const fn vertex_writer_byte_size(count: i32, element_size: usize) -> usize {
    (count as usize) * element_size
}

/// Action for `GrOnFlushResourceProvider::instantiateProxy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum InstantiateProxyAction {
    /// No `GrDirectContext` available (returns `false`).
    FailNoDirectContext = 0,
    /// Proxy is lazy -> call `proxy->priv().doLazyInstantiation(resourceProvider)`.
    DoLazyInstantiation = 1,
    /// Regular proxy -> call `proxy->instantiate(resourceProvider)`.
    Instantiate = 2,
}

/// Plans `GrOnFlushResourceProvider::instantiateProxy()`.
pub const fn plan_instantiate_proxy(
    has_direct_context: bool,
    is_lazy: bool,
) -> InstantiateProxyAction {
    if !has_direct_context {
        InstantiateProxyAction::FailNoDirectContext
    } else if is_lazy {
        InstantiateProxyAction::DoLazyInstantiation
    } else {
        InstantiateProxyAction::Instantiate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deferred_upload_plan_tight_vs_convert() {
        let no_surf = plan_deferred_upload_write(true, false, true, 1, 1, 4, 8, 8, 32, true);
        assert!(!no_surf.can_write);

        // Same color type, rowBytes supported -> direct write, no temp buffer
        let direct = plan_deferred_upload_write(true, true, true, 6, 6, 4, 8, 4, 64, true);
        assert!(direct.can_write);
        assert!(!direct.needs_conversion_buffer);
        assert_eq!(direct.tight_row_bytes, 32);
        assert_eq!(direct.temp_buffer_bytes, 0);

        // RowBytes not supported and padded -> needs temp conversion buffer
        let repacked = plan_deferred_upload_write(true, true, true, 6, 6, 4, 8, 4, 64, false);
        assert!(repacked.can_write);
        assert!(repacked.needs_conversion_buffer);
        assert_eq!(repacked.tight_row_bytes, 32);
        assert_eq!(repacked.temp_buffer_bytes, 128);

        // Color type mismatch -> needs temp conversion buffer
        let converted = plan_deferred_upload_write(true, true, true, 6, 9, 2, 8, 4, 16, true);
        assert!(converted.can_write);
        assert!(converted.needs_conversion_buffer);
        assert_eq!(converted.tight_row_bytes, 16);
        assert_eq!(converted.temp_buffer_bytes, 64);
    }

    #[test]
    fn mesh_draw_classification_and_byte_helpers() {
        assert_eq!(classify_mesh_draw(false, 0), MeshDrawKind::NonIndexed);
        assert_eq!(classify_mesh_draw(true, 0), MeshDrawKind::Indexed);
        assert_eq!(classify_mesh_draw(true, 5), MeshDrawKind::IndexPattern);

        assert_eq!(put_back_indices_bytes(12), 24);
        assert_eq!(put_back_vertices_bytes(4, 24), 96);
        assert_eq!(vertex_writer_byte_size(6, 16), 96);
    }

    #[test]
    fn on_flush_instantiate_proxy_plan() {
        assert_eq!(
            plan_instantiate_proxy(false, true),
            InstantiateProxyAction::FailNoDirectContext
        );
        assert_eq!(
            plan_instantiate_proxy(true, true),
            InstantiateProxyAction::DoLazyInstantiation
        );
        assert_eq!(
            plan_instantiate_proxy(true, false),
            InstantiateProxyAction::Instantiate
        );
    }
}
