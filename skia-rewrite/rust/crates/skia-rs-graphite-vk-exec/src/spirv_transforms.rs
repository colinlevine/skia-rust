//! Pure safe Rust port of `src/gpu/graphite/vk/VulkanSpirvTransforms.cpp`.
//!
//! Single-pass SPIR-V word-stream parser & rewriter supporting multisample input
//! attachment loads (`subpassLoad(input)` -> `subpassLoad(inputMS, gl_SampleID)`).

// ============================================================================
// SPIR-V binary format constants (matching `src/sksl/spirv.h`)
// ============================================================================

pub const SPV_OP_CODE_MASK: u32 = 0xFFFF;
pub const SPV_WORD_COUNT_SHIFT: u32 = 16;

pub const SPV_OP_ENTRY_POINT: u32 = 15;
pub const SPV_OP_CAPABILITY: u32 = 17;
pub const SPV_OP_TYPE_IMAGE: u32 = 25;
pub const SPV_OP_TYPE_POINTER: u32 = 32;
pub const SPV_OP_FUNCTION: u32 = 54;
pub const SPV_OP_VARIABLE: u32 = 59;
pub const SPV_OP_LOAD: u32 = 61;
pub const SPV_OP_DECORATE: u32 = 71;
pub const SPV_OP_IMAGE_READ: u32 = 98;

pub const SPV_CAPABILITY_SAMPLE_RATE_SHADING: u32 = 35;
pub const SPV_CAPABILITY_INPUT_ATTACHMENT: u32 = 40;

pub const SPV_DECORATION_RELAXED_PRECISION: u32 = 0;
pub const SPV_DECORATION_BUILT_IN: u32 = 11;
pub const SPV_DECORATION_FLAT: u32 = 14;

pub const SPV_BUILT_IN_SAMPLE_ID: u32 = 18;

pub const SPV_STORAGE_CLASS_INPUT: u32 = 1;
pub const SPV_DIM_SUBPASS_DATA: u32 = 6;
pub const SPV_IMAGE_FORMAT_UNKNOWN: u32 = 0;
pub const SPV_IMAGE_OPERANDS_SAMPLE_MASK: u32 = 0x0000_0040;

// ============================================================================
// SkSL reserved SPIR-V IDs (matching `src/sksl/codegen/SkSLCodeGenTypes.h`)
// ============================================================================

pub const SKSL_ID_INVALID: u32 = 0;
pub const SKSL_ID_TYPE_INT: u32 = 1;
pub const SKSL_ID_TYPE_POINTER_INPUT_INT: u32 = 2;
pub const SKSL_ID_TYPE_IMAGE_SUBPASS_DATA: u32 = 3;
pub const SKSL_ID_VARIABLE_IMAGE_SUBPASS_DATA: u32 = 4;
pub const SKSL_ID_FIRST_UNRESERVED: u32 = 5;

// ============================================================================
// SPIR-V header indices & instruction word helpers
// ============================================================================

pub const ID_BOUND_INDEX: usize = 3;
pub const INSTRUCTIONS_START_INDEX: usize = 5;

#[inline]
pub const fn get_instruction_op(header_word: u32) -> u32 {
    header_word & SPV_OP_CODE_MASK
}

#[inline]
pub const fn get_instruction_word_count(header_word: u32) -> u32 {
    header_word >> SPV_WORD_COUNT_SHIFT
}

#[inline]
pub const fn make_instruction_op(op_code: u32, word_count: u32) -> u32 {
    op_code | (word_count << SPV_WORD_COUNT_SHIFT)
}

#[inline]
fn get_new_id(spirv_out: &mut [u32]) -> u32 {
    let id = spirv_out[ID_BOUND_INDEX];
    spirv_out[ID_BOUND_INDEX] = id.wrapping_add(1);
    id
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SpirvTransformOptions {
    /// Adjust the SPIR-V to support loading from input attachments when multisampled.
    pub multisample_input_load: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum TransformationState {
    Transformed,
    Unchanged,
}

/// Transforms `subpassLoad(input)` into `subpassLoad(inputMS, sample)` by:
/// 1. Adding `OpCapability SampleRateShading` when `OpCapability InputAttachment` is seen.
/// 2. Allocating a new `%SampleIdVar` ID and appending it to `OpEntryPoint`.
/// 3. Adding `RelaxedPrecision`, `Flat`, and `BuiltIn SampleId` decorations on first `OpDecorate`.
/// 4. Declaring `%SampleIdVar = OpVariable %kIdTypePointerInputInt Input` after `OpTypePointer` for
///    `kIdTypePointerInputInt`.
/// 5. Changing `%kIdTypeImageSubpassData = OpTypeImage ... 0 0 0 2 Unknown` to `ms = 1`.
/// 6. Tracking `OpLoad` results loaded from `kIdVariableImageSubpassData`.
/// 7. Rewriting `OpImageRead` on tracked subpass images to load `%SampleIdVar` and pass `Sample`.
struct SpirvMultisampleTransformer {
    is_input_attachment_image: Vec<bool>,
    has_added_decorations: bool,
    sample_id_var_id: u32,
}

impl SpirvMultisampleTransformer {
    fn new(max_id: u32) -> Self {
        let len = (max_id as usize).saturating_add(1);
        Self {
            is_input_attachment_image: vec![false; len],
            has_added_decorations: false,
            sample_id_var_id: 0,
        }
    }

    fn transform_op_capability(&mut self, capability: u32, spirv_out: &mut Vec<u32>) {
        if capability == SPV_CAPABILITY_INPUT_ATTACHMENT {
            // Generate:
            //     OpCapability SampleRateShading
            spirv_out.push(make_instruction_op(SPV_OP_CAPABILITY, 2));
            spirv_out.push(SPV_CAPABILITY_SAMPLE_RATE_SHADING);
        }
    }

    fn transform_op_entry_point(
        &mut self,
        instruction: &[u32],
        spirv_out: &mut Vec<u32>,
    ) -> TransformationState {
        // Keep the entry point instruction as is, just append the SampleId variable to it.
        self.sample_id_var_id = get_new_id(spirv_out);

        let original_word_count = get_instruction_word_count(instruction[0]);

        // The length of the instruction is increased by one
        spirv_out.push(make_instruction_op(SPV_OP_ENTRY_POINT, original_word_count + 1));
        // The rest of the instruction is copied verbatim
        spirv_out.extend_from_slice(&instruction[1..original_word_count as usize]);
        // The last word is the new variable
        spirv_out.push(self.sample_id_var_id);

        TransformationState::Transformed
    }

    fn transform_op_decorate(&mut self, spirv_out: &mut Vec<u32>) {
        if self.has_added_decorations {
            return;
        }

        // Generate:
        //     OpDecorate %SampleIdVar RelaxedPrecision
        //     OpDecorate %SampleIdVar Flat
        //     OpDecorate %SampleIdVar BuiltIn SampleId
        spirv_out.push(make_instruction_op(SPV_OP_DECORATE, 3));
        spirv_out.push(self.sample_id_var_id);
        spirv_out.push(SPV_DECORATION_RELAXED_PRECISION);

        spirv_out.push(make_instruction_op(SPV_OP_DECORATE, 3));
        spirv_out.push(self.sample_id_var_id);
        spirv_out.push(SPV_DECORATION_FLAT);

        spirv_out.push(make_instruction_op(SPV_OP_DECORATE, 4));
        spirv_out.push(self.sample_id_var_id);
        spirv_out.push(SPV_DECORATION_BUILT_IN);
        spirv_out.push(SPV_BUILT_IN_SAMPLE_ID);

        self.has_added_decorations = true;
    }

    fn transform_op_type_pointer(
        &mut self,
        instruction: &[u32],
        spirv_out: &mut Vec<u32>,
    ) -> TransformationState {
        let result_id = instruction[1];
        if result_id != SKSL_ID_TYPE_POINTER_INPUT_INT {
            return TransformationState::Unchanged;
        }

        // Keep the int pointer declaration.
        spirv_out.extend_from_slice(instruction);
        // Generate:
        //     %SampleIdVar = OpVariable %kIdTypePointerInputInt Input
        spirv_out.push(make_instruction_op(SPV_OP_VARIABLE, 4));
        spirv_out.push(SKSL_ID_TYPE_POINTER_INPUT_INT);
        spirv_out.push(self.sample_id_var_id);
        spirv_out.push(SPV_STORAGE_CLASS_INPUT);

        TransformationState::Transformed
    }

    fn transform_op_type_image(
        &mut self,
        result_id: u32,
        sampled_type_id: u32,
        spirv_out: &mut Vec<u32>,
    ) -> TransformationState {
        if result_id != SKSL_ID_TYPE_IMAGE_SUBPASS_DATA {
            return TransformationState::Unchanged;
        }

        // Transform:
        //     %resultId = OpTypeImage %sampledTypeId SubpassData 0 0 0 2 Unknown
        // Into:
        //     %resultId = OpTypeImage %sampledTypeId SubpassData 0 0 1 2 Unknown
        spirv_out.push(make_instruction_op(SPV_OP_TYPE_IMAGE, 9));
        spirv_out.push(result_id);
        spirv_out.push(sampled_type_id);
        spirv_out.push(SPV_DIM_SUBPASS_DATA);
        spirv_out.push(0);
        spirv_out.push(0);
        spirv_out.push(1);
        spirv_out.push(2);
        spirv_out.push(SPV_IMAGE_FORMAT_UNKNOWN);

        TransformationState::Transformed
    }

    fn transform_op_load(&mut self, _result_type_id: u32, result_id: u32, pointer_id: u32) {
        if pointer_id == SKSL_ID_VARIABLE_IMAGE_SUBPASS_DATA {
            let idx = result_id as usize;
            if idx < self.is_input_attachment_image.len() {
                self.is_input_attachment_image[idx] = true;
            }
        }
    }

    fn transform_op_image_read(
        &mut self,
        result_type_id: u32,
        result_id: u32,
        image_id: u32,
        coordinate_id: u32,
        spirv_out: &mut Vec<u32>,
    ) -> TransformationState {
        let idx = image_id as usize;
        if idx >= self.is_input_attachment_image.len() || !self.is_input_attachment_image[idx] {
            return TransformationState::Unchanged;
        }

        // Transform:
        //     %resultId = OpImageRead %resultTypeId %imageId %coordinateId
        // Into:
        //     %sample = OpLoad %kIdTypeInt %SampleIdVar
        //     %resultId = OpImageRead %resultTypeId %imageId %coordinateId Sample %sample
        let sample = get_new_id(spirv_out);

        spirv_out.push(make_instruction_op(SPV_OP_LOAD, 4));
        spirv_out.push(SKSL_ID_TYPE_INT);
        spirv_out.push(sample);
        spirv_out.push(self.sample_id_var_id);

        spirv_out.push(make_instruction_op(SPV_OP_IMAGE_READ, 7));
        spirv_out.push(result_type_id);
        spirv_out.push(result_id);
        spirv_out.push(image_id);
        spirv_out.push(coordinate_id);
        spirv_out.push(SPV_IMAGE_OPERANDS_SAMPLE_MASK);
        spirv_out.push(sample);

        TransformationState::Transformed
    }
}

/// Exact safe Rust port of `skgpu::graphite::TransformSPIRV`.
pub fn transform_spirv(spirv_in: &[u32], options: SpirvTransformOptions) -> Vec<u32> {
    if spirv_in.len() < INSTRUCTIONS_START_INDEX {
        return spirv_in.to_vec();
    }

    let mut spirv_out = Vec::with_capacity(spirv_in.len() + 64);
    // Copy the 5-word SPIR-V header right away so get_new_id() can update the ID bound in place.
    spirv_out.extend_from_slice(&spirv_in[..INSTRUCTIONS_START_INDEX]);

    let mut multisample = if options.multisample_input_load {
        Some(SpirvMultisampleTransformer::new(spirv_in[ID_BOUND_INDEX]))
    } else {
        None
    };

    let mut current_word = INSTRUCTIONS_START_INDEX;
    let mut is_in_function_section = false;

    while current_word < spirv_in.len() {
        let header = spirv_in[current_word];
        let op_code = get_instruction_op(header);
        let word_count = get_instruction_word_count(header) as usize;

        if word_count == 0 || current_word + word_count > spirv_in.len() {
            // Malformed input guard: copy remaining words verbatim and stop.
            spirv_out.extend_from_slice(&spirv_in[current_word..]);
            break;
        }

        let instruction = &spirv_in[current_word..current_word + word_count];

        if op_code == SPV_OP_FUNCTION {
            is_in_function_section = true;
        }

        let state = if let Some(ref mut ms) = multisample {
            if is_in_function_section {
                match op_code {
                    SPV_OP_LOAD if word_count >= 4 => {
                        ms.transform_op_load(instruction[1], instruction[2], instruction[3]);
                        TransformationState::Unchanged
                    }
                    SPV_OP_IMAGE_READ if word_count >= 5 => ms.transform_op_image_read(
                        instruction[1],
                        instruction[2],
                        instruction[3],
                        instruction[4],
                        &mut spirv_out,
                    ),
                    _ => TransformationState::Unchanged,
                }
            } else {
                match op_code {
                    SPV_OP_CAPABILITY if word_count >= 2 => {
                        ms.transform_op_capability(instruction[1], &mut spirv_out);
                        TransformationState::Unchanged
                    }
                    SPV_OP_ENTRY_POINT => ms.transform_op_entry_point(instruction, &mut spirv_out),
                    SPV_OP_DECORATE => {
                        ms.transform_op_decorate(&mut spirv_out);
                        TransformationState::Unchanged
                    }
                    SPV_OP_TYPE_POINTER if word_count >= 2 => {
                        ms.transform_op_type_pointer(instruction, &mut spirv_out)
                    }
                    SPV_OP_TYPE_IMAGE if word_count >= 3 => {
                        ms.transform_op_type_image(instruction[1], instruction[2], &mut spirv_out)
                    }
                    _ => TransformationState::Unchanged,
                }
            }
        } else {
            TransformationState::Unchanged
        };

        if state == TransformationState::Unchanged {
            spirv_out.extend_from_slice(instruction);
        }

        current_word += word_count;
    }

    spirv_out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_sample_subpass_spirv() -> Vec<u32> {
        let mut w = Vec::new();
        // Header: Magic, Version 1.3, Generator, ID bound = 20, Reserved = 0
        w.extend_from_slice(&[0x0723_0203, 0x0001_0300, 0x0008_0000, 20, 0]);
        // OpCapability Shader (1)
        w.extend_from_slice(&[make_instruction_op(SPV_OP_CAPABILITY, 2), 1]);
        // OpCapability InputAttachment (40)
        w.extend_from_slice(&[
            make_instruction_op(SPV_OP_CAPABILITY, 2),
            SPV_CAPABILITY_INPUT_ATTACHMENT,
        ]);
        // OpEntryPoint Fragment(4) %10 "main"(0x6e69616d, 0) %11
        w.extend_from_slice(&[
            make_instruction_op(SPV_OP_ENTRY_POINT, 6),
            4,
            10,
            0x6e69_616d,
            0,
            11,
        ]);
        // OpDecorate %11 Location 0
        w.extend_from_slice(&[make_instruction_op(SPV_OP_DECORATE, 4), 11, 30, 0]);
        // OpDecorate %4 DescriptorSet 0 (second decorate should NOT duplicate SampleId decorations)
        w.extend_from_slice(&[make_instruction_op(SPV_OP_DECORATE, 4), 4, 34, 0]);
        // OpTypePointer %kIdTypePointerInputInt(2) Input(1) %kIdTypeInt(1)
        w.extend_from_slice(&[
            make_instruction_op(SPV_OP_TYPE_POINTER, 4),
            SKSL_ID_TYPE_POINTER_INPUT_INT,
            SPV_STORAGE_CLASS_INPUT,
            SKSL_ID_TYPE_INT,
        ]);
        // Another OpTypePointer %12 (should remain unchanged)
        w.extend_from_slice(&[
            make_instruction_op(SPV_OP_TYPE_POINTER, 4),
            12,
            0,
            SKSL_ID_TYPE_IMAGE_SUBPASS_DATA,
        ]);
        // OpTypeImage %kIdTypeImageSubpassData(3) %6 SubpassData(6) 0 0 0 2 Unknown(0)
        w.extend_from_slice(&[
            make_instruction_op(SPV_OP_TYPE_IMAGE, 9),
            SKSL_ID_TYPE_IMAGE_SUBPASS_DATA,
            6,
            SPV_DIM_SUBPASS_DATA,
            0,
            0,
            0,
            2,
            SPV_IMAGE_FORMAT_UNKNOWN,
        ]);
        // OpFunction %7 %10 0 %8
        w.extend_from_slice(&[make_instruction_op(SPV_OP_FUNCTION, 5), 7, 10, 0, 8]);
        // OpLoad %3 %13 %4 (loads subpass image variable)
        w.extend_from_slice(&[
            make_instruction_op(SPV_OP_LOAD, 4),
            SKSL_ID_TYPE_IMAGE_SUBPASS_DATA,
            13,
            SKSL_ID_VARIABLE_IMAGE_SUBPASS_DATA,
        ]);
        // OpLoad %3 %14 %9 (unrelated load)
        w.extend_from_slice(&[
            make_instruction_op(SPV_OP_LOAD, 4),
            SKSL_ID_TYPE_IMAGE_SUBPASS_DATA,
            14,
            9,
        ]);
        // OpImageRead %15 %16 %13 %17 (from input attachment -> should be transformed)
        w.extend_from_slice(&[make_instruction_op(SPV_OP_IMAGE_READ, 5), 15, 16, 13, 17]);
        // OpImageRead %15 %18 %14 %17 (unrelated image -> unchanged)
        w.extend_from_slice(&[make_instruction_op(SPV_OP_IMAGE_READ, 5), 15, 18, 14, 17]);
        w
    }

    #[test]
    fn test_noop_transform_preserves_words_exactly() {
        let input = build_sample_subpass_spirv();
        let out = transform_spirv(
            &input,
            SpirvTransformOptions {
                multisample_input_load: false,
            },
        );
        assert_eq!(out, input);
    }

    #[test]
    fn test_multisample_input_load_transform() {
        let input = build_sample_subpass_spirv();
        let out = transform_spirv(
            &input,
            SpirvTransformOptions {
                multisample_input_load: true,
            },
        );

        // Two new IDs allocated: %20 (SampleIdVar) and %21 (loaded sample)
        assert_eq!(out[ID_BOUND_INDEX], 22);

        // Parse output instructions and verify every transformation
        let mut idx = INSTRUCTIONS_START_INDEX;
        let mut found_sample_rate_shading = false;
        let mut entry_point_has_sample_var = false;
        let mut decorate_sample_var_count = 0;
        let mut found_sample_id_var_decl = false;
        let mut found_ms_subpass_type = false;
        let mut found_sample_load = false;
        let mut found_ms_image_read = false;
        let mut found_unchanged_image_read = false;

        while idx < out.len() {
            let op = get_instruction_op(out[idx]);
            let wc = get_instruction_word_count(out[idx]) as usize;
            let inst = &out[idx..idx + wc];
            match op {
                SPV_OP_CAPABILITY if inst[1] == SPV_CAPABILITY_SAMPLE_RATE_SHADING => {
                    found_sample_rate_shading = true;
                }
                SPV_OP_ENTRY_POINT => {
                    assert_eq!(wc, 7);
                    assert_eq!(inst[6], 20);
                    entry_point_has_sample_var = true;
                }
                SPV_OP_DECORATE if inst[1] == 20 => {
                    decorate_sample_var_count += 1;
                }
                SPV_OP_VARIABLE
                    if inst[1] == SKSL_ID_TYPE_POINTER_INPUT_INT
                        && inst[2] == 20
                        && inst[3] == SPV_STORAGE_CLASS_INPUT =>
                {
                    found_sample_id_var_decl = true;
                }
                SPV_OP_TYPE_IMAGE if inst[1] == SKSL_ID_TYPE_IMAGE_SUBPASS_DATA => {
                    assert_eq!(inst[6], 1); // MS = 1
                    assert_eq!(inst[3], SPV_DIM_SUBPASS_DATA);
                    found_ms_subpass_type = true;
                }
                SPV_OP_LOAD if inst[1] == SKSL_ID_TYPE_INT && inst[2] == 21 && inst[3] == 20 => {
                    found_sample_load = true;
                }
                SPV_OP_IMAGE_READ if inst[2] == 16 => {
                    assert_eq!(wc, 7);
                    assert_eq!(inst[3], 13);
                    assert_eq!(inst[4], 17);
                    assert_eq!(inst[5], SPV_IMAGE_OPERANDS_SAMPLE_MASK);
                    assert_eq!(inst[6], 21);
                    found_ms_image_read = true;
                }
                SPV_OP_IMAGE_READ if inst[2] == 18 => {
                    assert_eq!(wc, 5);
                    found_unchanged_image_read = true;
                }
                _ => {}
            }
            idx += wc;
        }

        assert!(found_sample_rate_shading);
        assert!(entry_point_has_sample_var);
        assert_eq!(decorate_sample_var_count, 3);
        assert!(found_sample_id_var_decl);
        assert!(found_ms_subpass_type);
        assert!(found_sample_load);
        assert!(found_ms_image_read);
        assert!(found_unchanged_image_read);
    }
}
