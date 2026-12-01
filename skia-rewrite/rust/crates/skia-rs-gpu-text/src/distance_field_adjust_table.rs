#![forbid(unsafe_code)]

//! Port of `src/text/gpu/DistanceFieldAdjustTable.cpp`.
//!
//! Computes gamma-corrected signed distance field (SDF) width adjustment LUTs
//! used by GPU distance-field text fragment shaders.

/// Shift applied to 8-bit luminance `[0, 255]` to index the 8-entry table.
pub const DISTANCE_ADJUST_LUM_SHIFT: u32 = 5;

/// Expected number of luminance rows in the gamma LUT (`256 >> 5 == 8`).
pub const EXPECTED_DISTANCE_ADJUST_TABLE_SIZE: usize = 8;

/// AA factor matching `SK_DistanceFieldAAFactor` (0.65).
pub const DISTANCE_FIELD_AA_FACTOR: f32 = 0.65;

/// Builds a distance adjustment table from a gamma LUT (`height` rows x `width` columns).
///
/// If `lut_data` is `None`, all rows default to `0.0` (no adjustment), matching
/// the fallback when `SkScalerContext::GetGammaLUTData` returns `false`.
pub fn build_distance_adjust_table_from_lut(
    lut_data: Option<&[u8]>,
    width: usize,
    height: usize,
) -> Vec<f32> {
    let mut table = vec![0.0_f32; height];
    let Some(data) = lut_data else {
        return table;
    };
    if width < 2 || data.len() < width.saturating_mul(height) {
        return table;
    }

    for (row, out) in table.iter_mut().enumerate().take(height) {
        let row_slice = &data[row * width..(row + 1) * width];
        for col in 0..(width - 1) {
            let cur = row_slice[col];
            let next = row_slice[col + 1];
            if cur <= 127 && next >= 128 {
                // Compute point where a mask value gives an adjusted result of 0.5.
                let interp = (127.5_f32 - cur as f32) / (next as f32 - cur as f32);
                let border_alpha = (col as f32 + interp) / 255.0_f32;

                // Approximate inverse of smoothstep().
                let t = border_alpha
                    * (border_alpha * (4.0_f32 * border_alpha - 6.0_f32) + 5.0_f32)
                    / 3.0_f32;

                // Compute distance that produces t.
                let d = 2.0_f32 * DISTANCE_FIELD_AA_FACTOR * t - DISTANCE_FIELD_AA_FACTOR;
                *out = d;
                break;
            }
        }
    }

    table
}

/// Fills an output slice with the distance adjustment table computed from a gamma LUT.
pub fn fill_distance_adjust_table(
    lut_data: Option<&[u8]>,
    width: usize,
    height: usize,
    out: &mut [f32],
) {
    let computed = build_distance_adjust_table_from_lut(lut_data, width, height);
    let copy_len = out.len().min(computed.len());
    out[..copy_len].copy_from_slice(&computed[..copy_len]);
}

/// Safe Rust representation of `sktext::gpu::DistanceFieldAdjustTable`.
#[derive(Clone, Debug, PartialEq)]
pub struct DistanceFieldAdjustTable {
    table: [f32; EXPECTED_DISTANCE_ADJUST_TABLE_SIZE],
    gamma_correct_table: [f32; EXPECTED_DISTANCE_ADJUST_TABLE_SIZE],
}

impl DistanceFieldAdjustTable {
    /// Constructs a table from the device-gamma LUT and gamma-1.0 LUT.
    pub fn from_luts(
        device_lut: Option<&[u8]>,
        device_width: usize,
        gamma_correct_lut: Option<&[u8]>,
        gamma_correct_width: usize,
    ) -> Self {
        let mut table = [0.0_f32; EXPECTED_DISTANCE_ADJUST_TABLE_SIZE];
        let mut gamma_correct_table = [0.0_f32; EXPECTED_DISTANCE_ADJUST_TABLE_SIZE];
        fill_distance_adjust_table(
            device_lut,
            device_width,
            EXPECTED_DISTANCE_ADJUST_TABLE_SIZE,
            &mut table,
        );
        fill_distance_adjust_table(
            gamma_correct_lut,
            gamma_correct_width,
            EXPECTED_DISTANCE_ADJUST_TABLE_SIZE,
            &mut gamma_correct_table,
        );
        Self {
            table,
            gamma_correct_table,
        }
    }

    /// Mirrors `DistanceFieldAdjustTable::getAdjustment(int lum, bool useGammaCorrectTable)`.
    #[inline]
    pub fn get_adjustment(&self, lum: i32, use_gamma_correct: bool) -> f32 {
        let idx = ((lum >> DISTANCE_ADJUST_LUM_SHIFT) as usize)
            .min(EXPECTED_DISTANCE_ADJUST_TABLE_SIZE - 1);
        if use_gamma_correct {
            self.gamma_correct_table[idx]
        } else {
            self.table[idx]
        }
    }

    #[inline]
    pub fn table(&self) -> &[f32; EXPECTED_DISTANCE_ADJUST_TABLE_SIZE] {
        &self.table
    }

    #[inline]
    pub fn gamma_correct_table(&self) -> &[f32; EXPECTED_DISTANCE_ADJUST_TABLE_SIZE] {
        &self.gamma_correct_table
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn none_lut_produces_zero_adjustments() {
        let tbl = build_distance_adjust_table_from_lut(None, 256, 8);
        assert_eq!(tbl, vec![0.0_f32; 8]);
    }

    #[test]
    fn identity_lut_produces_zero_adjustment() {
        // Row where lut[col] == col: crossing at 127->128 gives interp=0.5,
        // border_alpha = 127.5/255 = 0.5, t = 0.5*(0.5*(2-6)+5)/3 = 0.5*(3)/3 = 0.5,
        // d = 2*0.65*0.5 - 0.65 = 0.0.
        let mut lut = vec![0u8; 8 * 256];
        for row in 0..8 {
            for col in 0..256 {
                lut[row * 256 + col] = col as u8;
            }
        }
        let tbl = build_distance_adjust_table_from_lut(Some(&lut), 256, 8);
        for &v in &tbl {
            assert!(v.abs() < 1e-6, "expected ~0.0, got {v}");
        }
    }

    #[test]
    fn darkened_and_lightened_curves_have_opposite_signs() {
        let mut lut = vec![0u8; 8 * 256];
        // Row 0 (dark text): output values suppressed -> crosses 128 at higher input col -> positive d
        // Row 7 (white text): output values boosted -> crosses 128 at lower input col -> negative d
        for col in 0..256 {
            let x = col as f32 / 255.0;
            lut[0 * 256 + col] = (x.powf(1.8) * 255.0).round().clamp(0.0, 255.0) as u8;
            lut[7 * 256 + col] = (x.powf(0.55) * 255.0).round().clamp(0.0, 255.0) as u8;
            for row in 1..7 {
                lut[row * 256 + col] = col as u8;
            }
        }
        let table = DistanceFieldAdjustTable::from_luts(Some(&lut), 256, None, 256);
        assert!(table.get_adjustment(0, false) > 0.0);
        assert!(table.get_adjustment(255, false) < 0.0);
        assert_eq!(table.get_adjustment(0, true), 0.0);
    }
}
