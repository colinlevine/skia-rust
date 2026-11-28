//! Core types, enums, bit-packing helpers, and Skia-compatible hash set for SkSL Raster Pipeline.
//!
//! All enum discriminants and `#[repr(C)]` struct layouts are verified at compile time
//! via `static_assert` in `SkSLRasterPipelineBuilder_rust.cpp` and
//! `SkSLRasterPipelineCodeGenerator_rust.cpp`.

#![allow(non_camel_case_types)]

/// Sentinel slot value matching `SkSL::RP::NA`.
pub const NA: i32 = -1;

/// Builtin ID matching `SkSL::SK_FRAGCOORD_BUILTIN`.
pub const SK_FRAGCOORD_BUILTIN: i32 = 15;

/// Number of native `SkRasterPipelineOp` highp ops (`kNumRasterPipelineHighpOps`).
pub const NUM_RASTER_PIPELINE_HIGHP_OPS: i32 = 528;

/// Number of `ProgramOp` ops (native + extended).
pub const NUM_PROGRAM_OPS: i32 = 534;

/// Number of `BuilderOp` ops.
pub const NUM_BUILDER_OPS: i32 = 569;

pub type Slot = i32;
pub type SkRPOffset = u32;

/// Mirrors `SkSL::RP::SlotRange`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlotRange {
    pub index: Slot,
    pub count: i32,
}

impl SlotRange {
    #[inline]
    pub const fn new(index: Slot, count: i32) -> Self {
        Self { index, count }
    }
}

/// Mirrors `SkSL::RP::Instruction` (32 bytes, 8 x `i32`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Instruction {
    pub op: BuilderOp,
    pub slot_a: Slot,
    pub slot_b: Slot,
    pub imm_a: i32,
    pub imm_b: i32,
    pub imm_c: i32,
    pub imm_d: i32,
    pub stack_id: i32,
}

impl Instruction {
    #[inline]
    pub const fn new(
        op: BuilderOp,
        slot_a: Slot,
        slot_b: Slot,
        imm_a: i32,
        imm_b: i32,
        imm_c: i32,
        imm_d: i32,
        stack_id: i32,
    ) -> Self {
        Self {
            op,
            slot_a,
            slot_b,
            imm_a,
            imm_b,
            imm_c,
            imm_d,
            stack_id,
        }
    }
}

/// Exact mirror of `SkSL::RP::BuilderOp` (superset of `ProgramOp` and `SkRasterPipelineOp`).
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BuilderOp {
    move_src_dst = 0,
    move_dst_src = 1,
    swap_src_dst = 2,
    clamp_01 = 3,
    clamp_a_01 = 4,
    clamp_gamut = 5,
    premul = 6,
    premul_dst = 7,
    force_opaque = 8,
    force_opaque_dst = 9,
    set_rgb = 10,
    swap_rb = 11,
    swap_rb_dst = 12,
    black_color = 13,
    white_color = 14,
    uniform_color = 15,
    uniform_color_dst = 16,
    seed_shader = 17,
    load_a8 = 18,
    load_a8_dst = 19,
    store_a8 = 20,
    gather_a8 = 21,
    load_565 = 22,
    load_565_dst = 23,
    store_565 = 24,
    gather_565 = 25,
    load_4444 = 26,
    load_4444_dst = 27,
    store_4444 = 28,
    gather_4444 = 29,
    load_8888 = 30,
    load_8888_dst = 31,
    store_8888 = 32,
    gather_8888 = 33,
    load_rg88 = 34,
    load_rg88_dst = 35,
    store_rg88 = 36,
    gather_rg88 = 37,
    store_r8 = 38,
    alpha_to_gray = 39,
    alpha_to_gray_dst = 40,
    alpha_to_red = 41,
    alpha_to_red_dst = 42,
    bt709_luminance_or_luma_to_alpha = 43,
    bt709_luminance_or_luma_to_rgb = 44,
    bilerp_clamp_8888 = 45,
    bilerp_clamp_8888_uniform_y = 46,
    load_src = 47,
    store_src = 48,
    store_src_a = 49,
    load_dst = 50,
    store_dst = 51,
    scale_u8 = 52,
    scale_565 = 53,
    scale_1_float = 54,
    scale_native = 55,
    lerp_u8 = 56,
    lerp_565 = 57,
    lerp_1_float = 58,
    lerp_native = 59,
    dstatop = 60,
    dstin = 61,
    dstout = 62,
    dstover = 63,
    srcatop = 64,
    srcin = 65,
    srcout = 66,
    srcover = 67,
    clear = 68,
    modulate = 69,
    multiply = 70,
    plus_ = 71,
    screen = 72,
    xor_ = 73,
    darken = 74,
    difference = 75,
    exclusion = 76,
    hardlight = 77,
    lighten = 78,
    overlay = 79,
    srcover_rgba_8888 = 80,
    matrix_translate = 81,
    matrix_scale_translate = 82,
    matrix_2x3 = 83,
    matrix_perspective = 84,
    decal_x = 85,
    decal_y = 86,
    decal_x_and_y = 87,
    check_decal_mask = 88,
    clamp_x_1 = 89,
    mirror_x_1 = 90,
    repeat_x_1 = 91,
    clamp_x_and_y = 92,
    evenly_spaced_gradient = 93,
    gradient = 94,
    evenly_spaced_2_stop_gradient = 95,
    xy_to_unit_angle = 96,
    xy_to_radius = 97,
    emboss = 98,
    swizzle = 99,
    debug_x = 100,
    debug_y = 101,
    debug_r = 102,
    debug_g = 103,
    debug_b = 104,
    debug_a = 105,
    debug_r_255 = 106,
    debug_g_255 = 107,
    debug_b_255 = 108,
    debug_a_255 = 109,
    callback = 110,
    stack_checkpoint = 111,
    stack_rewind = 112,
    unbounded_set_rgb = 113,
    unbounded_uniform_color = 114,
    unpremul = 115,
    unpremul_polar = 116,
    dither = 117,
    load_16161616 = 118,
    load_16161616_dst = 119,
    store_16161616 = 120,
    gather_16161616 = 121,
    load_a16 = 122,
    load_a16_dst = 123,
    store_a16 = 124,
    gather_a16 = 125,
    load_r16 = 126,
    load_r16_dst = 127,
    store_r16 = 128,
    gather_r16 = 129,
    load_rg1616 = 130,
    load_rg1616_dst = 131,
    store_rg1616 = 132,
    gather_rg1616 = 133,
    load_f16 = 134,
    load_f16_dst = 135,
    store_f16 = 136,
    gather_f16 = 137,
    load_af16 = 138,
    load_af16_dst = 139,
    store_af16 = 140,
    gather_af16 = 141,
    load_rf16 = 142,
    load_rf16_dst = 143,
    store_rf16 = 144,
    gather_rf16 = 145,
    load_rgf16 = 146,
    load_rgf16_dst = 147,
    store_rgf16 = 148,
    gather_rgf16 = 149,
    load_f32 = 150,
    load_f32_dst = 151,
    store_f32 = 152,
    gather_f32 = 153,
    load_1010102 = 154,
    load_1010102_dst = 155,
    store_1010102 = 156,
    gather_1010102 = 157,
    load_1010102_xr = 158,
    load_1010102_xr_dst = 159,
    store_1010102_xr = 160,
    gather_1010102_xr = 161,
    load_10x6 = 162,
    load_10x6_dst = 163,
    store_10x6 = 164,
    gather_10x6 = 165,
    gather_10101010_xr = 166,
    load_10101010_xr = 167,
    load_10101010_xr_dst = 168,
    store_10101010_xr = 169,
    store_src_rg = 170,
    load_src_rg = 171,
    byte_tables = 172,
    colorburn = 173,
    colordodge = 174,
    softlight = 175,
    hue = 176,
    saturation = 177,
    color = 178,
    luminosity = 179,
    matrix_3x3 = 180,
    matrix_3x4 = 181,
    matrix_4x5 = 182,
    matrix_4x3 = 183,
    parametric = 184,
    gamma_ = 185,
    PQish = 186,
    HLGish = 187,
    HLGinvish = 188,
    ootf = 189,
    rgb_to_hsl = 190,
    hsl_to_rgb = 191,
    css_lab_to_xyz = 192,
    css_oklab_to_linear_srgb = 193,
    css_oklab_gamut_map_to_linear_srgb = 194,
    css_hcl_to_lab = 195,
    css_hsl_to_srgb = 196,
    css_hwb_to_srgb = 197,
    gauss_a_to_rgba = 198,
    mirror_x = 199,
    repeat_x = 200,
    mirror_y = 201,
    repeat_y = 202,
    negate_x = 203,
    bilerp_clamp_8888_force_highp = 204,
    bicubic_clamp_8888 = 205,
    bilinear_setup = 206,
    bilinear_nx = 207,
    bilinear_px = 208,
    bilinear_ny = 209,
    bilinear_py = 210,
    bicubic_setup = 211,
    bicubic_n3x = 212,
    bicubic_n1x = 213,
    bicubic_p1x = 214,
    bicubic_p3x = 215,
    bicubic_n3y = 216,
    bicubic_n1y = 217,
    bicubic_p1y = 218,
    bicubic_p3y = 219,
    accumulate = 220,
    perlin_noise = 221,
    mipmap_linear_init = 222,
    mipmap_linear_update = 223,
    mipmap_linear_finish = 224,
    xy_to_2pt_conical_strip = 225,
    xy_to_2pt_conical_focal_on_circle = 226,
    xy_to_2pt_conical_well_behaved = 227,
    xy_to_2pt_conical_smaller = 228,
    xy_to_2pt_conical_greater = 229,
    alter_2pt_conical_compensate_focal = 230,
    alter_2pt_conical_unswap = 231,
    mask_2pt_conical_nan = 232,
    mask_2pt_conical_degenerates = 233,
    apply_vector_mask = 234,
    set_base_pointer = 235,
    init_lane_masks = 236,
    store_device_xy01 = 237,
    exchange_src = 238,
    load_condition_mask = 239,
    store_condition_mask = 240,
    merge_condition_mask = 241,
    merge_inv_condition_mask = 242,
    load_loop_mask = 243,
    store_loop_mask = 244,
    mask_off_loop_mask = 245,
    reenable_loop_mask = 246,
    merge_loop_mask = 247,
    case_op = 248,
    continue_op = 249,
    load_return_mask = 250,
    store_return_mask = 251,
    mask_off_return_mask = 252,
    branch_if_all_lanes_active = 253,
    branch_if_any_lanes_active = 254,
    branch_if_no_lanes_active = 255,
    branch_if_no_active_lanes_eq = 256,
    jump = 257,
    bitwise_and_imm_4_ints = 258,
    bitwise_and_imm_3_ints = 259,
    bitwise_and_imm_2_ints = 260,
    bitwise_and_imm_int = 261,
    bitwise_and_n_ints = 262,
    bitwise_and_int = 263,
    bitwise_and_2_ints = 264,
    bitwise_and_3_ints = 265,
    bitwise_and_4_ints = 266,
    bitwise_or_n_ints = 267,
    bitwise_or_int = 268,
    bitwise_or_2_ints = 269,
    bitwise_or_3_ints = 270,
    bitwise_or_4_ints = 271,
    bitwise_xor_imm_int = 272,
    bitwise_xor_n_ints = 273,
    bitwise_xor_int = 274,
    bitwise_xor_2_ints = 275,
    bitwise_xor_3_ints = 276,
    bitwise_xor_4_ints = 277,
    cast_to_float_from_int = 278,
    cast_to_float_from_2_ints = 279,
    cast_to_float_from_3_ints = 280,
    cast_to_float_from_4_ints = 281,
    cast_to_float_from_uint = 282,
    cast_to_float_from_2_uints = 283,
    cast_to_float_from_3_uints = 284,
    cast_to_float_from_4_uints = 285,
    cast_to_int_from_float = 286,
    cast_to_int_from_2_floats = 287,
    cast_to_int_from_3_floats = 288,
    cast_to_int_from_4_floats = 289,
    cast_to_uint_from_float = 290,
    cast_to_uint_from_2_floats = 291,
    cast_to_uint_from_3_floats = 292,
    cast_to_uint_from_4_floats = 293,
    abs_int = 294,
    abs_2_ints = 295,
    abs_3_ints = 296,
    abs_4_ints = 297,
    floor_float = 298,
    floor_2_floats = 299,
    floor_3_floats = 300,
    floor_4_floats = 301,
    ceil_float = 302,
    ceil_2_floats = 303,
    ceil_3_floats = 304,
    ceil_4_floats = 305,
    invsqrt_float = 306,
    invsqrt_2_floats = 307,
    invsqrt_3_floats = 308,
    invsqrt_4_floats = 309,
    inverse_mat2 = 310,
    inverse_mat3 = 311,
    inverse_mat4 = 312,
    sin_float = 313,
    cos_float = 314,
    tan_float = 315,
    asin_float = 316,
    acos_float = 317,
    atan_float = 318,
    atan2_n_floats = 319,
    sqrt_float = 320,
    pow_n_floats = 321,
    exp_float = 322,
    exp2_float = 323,
    log_float = 324,
    log2_float = 325,
    refract_4_floats = 326,
    copy_uniform = 327,
    copy_2_uniforms = 328,
    copy_3_uniforms = 329,
    copy_4_uniforms = 330,
    copy_constant = 331,
    splat_2_constants = 332,
    splat_3_constants = 333,
    splat_4_constants = 334,
    copy_slot_masked = 335,
    copy_2_slots_masked = 336,
    copy_3_slots_masked = 337,
    copy_4_slots_masked = 338,
    copy_from_indirect_unmasked = 339,
    copy_from_indirect_uniform_unmasked = 340,
    copy_to_indirect_masked = 341,
    swizzle_copy_to_indirect_masked = 342,
    copy_slot_unmasked = 343,
    copy_2_slots_unmasked = 344,
    copy_3_slots_unmasked = 345,
    copy_4_slots_unmasked = 346,
    copy_immutable_unmasked = 347,
    copy_2_immutables_unmasked = 348,
    copy_3_immutables_unmasked = 349,
    copy_4_immutables_unmasked = 350,
    swizzle_copy_slot_masked = 351,
    swizzle_copy_2_slots_masked = 352,
    swizzle_copy_3_slots_masked = 353,
    swizzle_copy_4_slots_masked = 354,
    swizzle_1 = 355,
    swizzle_2 = 356,
    swizzle_3 = 357,
    swizzle_4 = 358,
    shuffle = 359,
    matrix_multiply_2 = 360,
    matrix_multiply_3 = 361,
    matrix_multiply_4 = 362,
    smoothstep_n_floats = 363,
    dot_2_floats = 364,
    dot_3_floats = 365,
    dot_4_floats = 366,
    add_imm_float = 367,
    add_n_floats = 368,
    add_float = 369,
    add_2_floats = 370,
    add_3_floats = 371,
    add_4_floats = 372,
    add_imm_int = 373,
    add_n_ints = 374,
    add_int = 375,
    add_2_ints = 376,
    add_3_ints = 377,
    add_4_ints = 378,
    sub_n_floats = 379,
    sub_float = 380,
    sub_2_floats = 381,
    sub_3_floats = 382,
    sub_4_floats = 383,
    sub_n_ints = 384,
    sub_int = 385,
    sub_2_ints = 386,
    sub_3_ints = 387,
    sub_4_ints = 388,
    mul_imm_float = 389,
    mul_n_floats = 390,
    mul_float = 391,
    mul_2_floats = 392,
    mul_3_floats = 393,
    mul_4_floats = 394,
    mul_imm_int = 395,
    mul_n_ints = 396,
    mul_int = 397,
    mul_2_ints = 398,
    mul_3_ints = 399,
    mul_4_ints = 400,
    div_n_floats = 401,
    div_float = 402,
    div_2_floats = 403,
    div_3_floats = 404,
    div_4_floats = 405,
    div_n_ints = 406,
    div_int = 407,
    div_2_ints = 408,
    div_3_ints = 409,
    div_4_ints = 410,
    div_n_uints = 411,
    div_uint = 412,
    div_2_uints = 413,
    div_3_uints = 414,
    div_4_uints = 415,
    max_imm_float = 416,
    max_n_floats = 417,
    max_float = 418,
    max_2_floats = 419,
    max_3_floats = 420,
    max_4_floats = 421,
    max_n_ints = 422,
    max_int = 423,
    max_2_ints = 424,
    max_3_ints = 425,
    max_4_ints = 426,
    max_n_uints = 427,
    max_uint = 428,
    max_2_uints = 429,
    max_3_uints = 430,
    max_4_uints = 431,
    min_imm_float = 432,
    min_n_floats = 433,
    min_float = 434,
    min_2_floats = 435,
    min_3_floats = 436,
    min_4_floats = 437,
    min_n_ints = 438,
    min_int = 439,
    min_2_ints = 440,
    min_3_ints = 441,
    min_4_ints = 442,
    min_n_uints = 443,
    min_uint = 444,
    min_2_uints = 445,
    min_3_uints = 446,
    min_4_uints = 447,
    mod_n_floats = 448,
    mod_float = 449,
    mod_2_floats = 450,
    mod_3_floats = 451,
    mod_4_floats = 452,
    mix_n_floats = 453,
    mix_float = 454,
    mix_2_floats = 455,
    mix_3_floats = 456,
    mix_4_floats = 457,
    mix_n_ints = 458,
    mix_int = 459,
    mix_2_ints = 460,
    mix_3_ints = 461,
    mix_4_ints = 462,
    cmplt_imm_float = 463,
    cmplt_n_floats = 464,
    cmplt_float = 465,
    cmplt_2_floats = 466,
    cmplt_3_floats = 467,
    cmplt_4_floats = 468,
    cmplt_imm_int = 469,
    cmplt_n_ints = 470,
    cmplt_int = 471,
    cmplt_2_ints = 472,
    cmplt_3_ints = 473,
    cmplt_4_ints = 474,
    cmplt_imm_uint = 475,
    cmplt_n_uints = 476,
    cmplt_uint = 477,
    cmplt_2_uints = 478,
    cmplt_3_uints = 479,
    cmplt_4_uints = 480,
    cmple_imm_float = 481,
    cmple_n_floats = 482,
    cmple_float = 483,
    cmple_2_floats = 484,
    cmple_3_floats = 485,
    cmple_4_floats = 486,
    cmple_imm_int = 487,
    cmple_n_ints = 488,
    cmple_int = 489,
    cmple_2_ints = 490,
    cmple_3_ints = 491,
    cmple_4_ints = 492,
    cmple_imm_uint = 493,
    cmple_n_uints = 494,
    cmple_uint = 495,
    cmple_2_uints = 496,
    cmple_3_uints = 497,
    cmple_4_uints = 498,
    cmpeq_imm_float = 499,
    cmpeq_n_floats = 500,
    cmpeq_float = 501,
    cmpeq_2_floats = 502,
    cmpeq_3_floats = 503,
    cmpeq_4_floats = 504,
    cmpeq_imm_int = 505,
    cmpeq_n_ints = 506,
    cmpeq_int = 507,
    cmpeq_2_ints = 508,
    cmpeq_3_ints = 509,
    cmpeq_4_ints = 510,
    cmpne_imm_float = 511,
    cmpne_n_floats = 512,
    cmpne_float = 513,
    cmpne_2_floats = 514,
    cmpne_3_floats = 515,
    cmpne_4_floats = 516,
    cmpne_imm_int = 517,
    cmpne_n_ints = 518,
    cmpne_int = 519,
    cmpne_2_ints = 520,
    cmpne_3_ints = 521,
    cmpne_4_ints = 522,
    trace_line = 523,
    trace_var = 524,
    trace_enter = 525,
    trace_exit = 526,
    trace_scope = 527,
    label = 528,
    invoke_shader = 529,
    invoke_color_filter = 530,
    invoke_blender = 531,
    invoke_to_linear_srgb = 532,
    invoke_from_linear_srgb = 533,
    push_clone = 534,
    push_clone_from_stack = 535,
    push_clone_indirect_from_stack = 536,
    push_constant = 537,
    push_immutable = 538,
    push_immutable_indirect = 539,
    push_slots = 540,
    push_slots_indirect = 541,
    push_uniform = 542,
    push_uniform_indirect = 543,
    copy_stack_to_slots = 544,
    copy_stack_to_slots_unmasked = 545,
    copy_stack_to_slots_indirect = 546,
    copy_uniform_to_slots_unmasked = 547,
    store_immutable_value = 548,
    swizzle_copy_stack_to_slots = 549,
    swizzle_copy_stack_to_slots_indirect = 550,
    discard_stack = 551,
    pad_stack = 552,
    select = 553,
    push_condition_mask = 554,
    pop_condition_mask = 555,
    push_loop_mask = 556,
    pop_loop_mask = 557,
    pop_and_reenable_loop_mask = 558,
    push_return_mask = 559,
    pop_return_mask = 560,
    push_src_rgba = 561,
    push_dst_rgba = 562,
    push_device_xy01 = 563,
    pop_src_rgba = 564,
    pop_dst_rgba = 565,
    trace_var_indirect = 566,
    branch_if_no_active_lanes_on_stack_top_equal = 567,
    unsupported = 568,
}

/// Alias for `SkSL::RP::ProgramOp` (discriminants 0..NUM_PROGRAM_OPS match `BuilderOp`).
pub type ProgramOp = BuilderOp;

impl BuilderOp {
    #[inline]
    pub const fn as_i32(self) -> i32 {
        self as i32
    }

    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::move_src_dst),
            1 => Some(Self::move_dst_src),
            2 => Some(Self::swap_src_dst),
            3 => Some(Self::clamp_01),
            4 => Some(Self::clamp_a_01),
            5 => Some(Self::clamp_gamut),
            6 => Some(Self::premul),
            7 => Some(Self::premul_dst),
            8 => Some(Self::force_opaque),
            9 => Some(Self::force_opaque_dst),
            10 => Some(Self::set_rgb),
            11 => Some(Self::swap_rb),
            12 => Some(Self::swap_rb_dst),
            13 => Some(Self::black_color),
            14 => Some(Self::white_color),
            15 => Some(Self::uniform_color),
            16 => Some(Self::uniform_color_dst),
            17 => Some(Self::seed_shader),
            18 => Some(Self::load_a8),
            19 => Some(Self::load_a8_dst),
            20 => Some(Self::store_a8),
            21 => Some(Self::gather_a8),
            22 => Some(Self::load_565),
            23 => Some(Self::load_565_dst),
            24 => Some(Self::store_565),
            25 => Some(Self::gather_565),
            26 => Some(Self::load_4444),
            27 => Some(Self::load_4444_dst),
            28 => Some(Self::store_4444),
            29 => Some(Self::gather_4444),
            30 => Some(Self::load_8888),
            31 => Some(Self::load_8888_dst),
            32 => Some(Self::store_8888),
            33 => Some(Self::gather_8888),
            34 => Some(Self::load_rg88),
            35 => Some(Self::load_rg88_dst),
            36 => Some(Self::store_rg88),
            37 => Some(Self::gather_rg88),
            38 => Some(Self::store_r8),
            39 => Some(Self::alpha_to_gray),
            40 => Some(Self::alpha_to_gray_dst),
            41 => Some(Self::alpha_to_red),
            42 => Some(Self::alpha_to_red_dst),
            43 => Some(Self::bt709_luminance_or_luma_to_alpha),
            44 => Some(Self::bt709_luminance_or_luma_to_rgb),
            45 => Some(Self::bilerp_clamp_8888),
            46 => Some(Self::bilerp_clamp_8888_uniform_y),
            47 => Some(Self::load_src),
            48 => Some(Self::store_src),
            49 => Some(Self::store_src_a),
            50 => Some(Self::load_dst),
            51 => Some(Self::store_dst),
            52 => Some(Self::scale_u8),
            53 => Some(Self::scale_565),
            54 => Some(Self::scale_1_float),
            55 => Some(Self::scale_native),
            56 => Some(Self::lerp_u8),
            57 => Some(Self::lerp_565),
            58 => Some(Self::lerp_1_float),
            59 => Some(Self::lerp_native),
            60 => Some(Self::dstatop),
            61 => Some(Self::dstin),
            62 => Some(Self::dstout),
            63 => Some(Self::dstover),
            64 => Some(Self::srcatop),
            65 => Some(Self::srcin),
            66 => Some(Self::srcout),
            67 => Some(Self::srcover),
            68 => Some(Self::clear),
            69 => Some(Self::modulate),
            70 => Some(Self::multiply),
            71 => Some(Self::plus_),
            72 => Some(Self::screen),
            73 => Some(Self::xor_),
            74 => Some(Self::darken),
            75 => Some(Self::difference),
            76 => Some(Self::exclusion),
            77 => Some(Self::hardlight),
            78 => Some(Self::lighten),
            79 => Some(Self::overlay),
            80 => Some(Self::srcover_rgba_8888),
            81 => Some(Self::matrix_translate),
            82 => Some(Self::matrix_scale_translate),
            83 => Some(Self::matrix_2x3),
            84 => Some(Self::matrix_perspective),
            85 => Some(Self::decal_x),
            86 => Some(Self::decal_y),
            87 => Some(Self::decal_x_and_y),
            88 => Some(Self::check_decal_mask),
            89 => Some(Self::clamp_x_1),
            90 => Some(Self::mirror_x_1),
            91 => Some(Self::repeat_x_1),
            92 => Some(Self::clamp_x_and_y),
            93 => Some(Self::evenly_spaced_gradient),
            94 => Some(Self::gradient),
            95 => Some(Self::evenly_spaced_2_stop_gradient),
            96 => Some(Self::xy_to_unit_angle),
            97 => Some(Self::xy_to_radius),
            98 => Some(Self::emboss),
            99 => Some(Self::swizzle),
            100 => Some(Self::debug_x),
            101 => Some(Self::debug_y),
            102 => Some(Self::debug_r),
            103 => Some(Self::debug_g),
            104 => Some(Self::debug_b),
            105 => Some(Self::debug_a),
            106 => Some(Self::debug_r_255),
            107 => Some(Self::debug_g_255),
            108 => Some(Self::debug_b_255),
            109 => Some(Self::debug_a_255),
            110 => Some(Self::callback),
            111 => Some(Self::stack_checkpoint),
            112 => Some(Self::stack_rewind),
            113 => Some(Self::unbounded_set_rgb),
            114 => Some(Self::unbounded_uniform_color),
            115 => Some(Self::unpremul),
            116 => Some(Self::unpremul_polar),
            117 => Some(Self::dither),
            118 => Some(Self::load_16161616),
            119 => Some(Self::load_16161616_dst),
            120 => Some(Self::store_16161616),
            121 => Some(Self::gather_16161616),
            122 => Some(Self::load_a16),
            123 => Some(Self::load_a16_dst),
            124 => Some(Self::store_a16),
            125 => Some(Self::gather_a16),
            126 => Some(Self::load_r16),
            127 => Some(Self::load_r16_dst),
            128 => Some(Self::store_r16),
            129 => Some(Self::gather_r16),
            130 => Some(Self::load_rg1616),
            131 => Some(Self::load_rg1616_dst),
            132 => Some(Self::store_rg1616),
            133 => Some(Self::gather_rg1616),
            134 => Some(Self::load_f16),
            135 => Some(Self::load_f16_dst),
            136 => Some(Self::store_f16),
            137 => Some(Self::gather_f16),
            138 => Some(Self::load_af16),
            139 => Some(Self::load_af16_dst),
            140 => Some(Self::store_af16),
            141 => Some(Self::gather_af16),
            142 => Some(Self::load_rf16),
            143 => Some(Self::load_rf16_dst),
            144 => Some(Self::store_rf16),
            145 => Some(Self::gather_rf16),
            146 => Some(Self::load_rgf16),
            147 => Some(Self::load_rgf16_dst),
            148 => Some(Self::store_rgf16),
            149 => Some(Self::gather_rgf16),
            150 => Some(Self::load_f32),
            151 => Some(Self::load_f32_dst),
            152 => Some(Self::store_f32),
            153 => Some(Self::gather_f32),
            154 => Some(Self::load_1010102),
            155 => Some(Self::load_1010102_dst),
            156 => Some(Self::store_1010102),
            157 => Some(Self::gather_1010102),
            158 => Some(Self::load_1010102_xr),
            159 => Some(Self::load_1010102_xr_dst),
            160 => Some(Self::store_1010102_xr),
            161 => Some(Self::gather_1010102_xr),
            162 => Some(Self::load_10x6),
            163 => Some(Self::load_10x6_dst),
            164 => Some(Self::store_10x6),
            165 => Some(Self::gather_10x6),
            166 => Some(Self::gather_10101010_xr),
            167 => Some(Self::load_10101010_xr),
            168 => Some(Self::load_10101010_xr_dst),
            169 => Some(Self::store_10101010_xr),
            170 => Some(Self::store_src_rg),
            171 => Some(Self::load_src_rg),
            172 => Some(Self::byte_tables),
            173 => Some(Self::colorburn),
            174 => Some(Self::colordodge),
            175 => Some(Self::softlight),
            176 => Some(Self::hue),
            177 => Some(Self::saturation),
            178 => Some(Self::color),
            179 => Some(Self::luminosity),
            180 => Some(Self::matrix_3x3),
            181 => Some(Self::matrix_3x4),
            182 => Some(Self::matrix_4x5),
            183 => Some(Self::matrix_4x3),
            184 => Some(Self::parametric),
            185 => Some(Self::gamma_),
            186 => Some(Self::PQish),
            187 => Some(Self::HLGish),
            188 => Some(Self::HLGinvish),
            189 => Some(Self::ootf),
            190 => Some(Self::rgb_to_hsl),
            191 => Some(Self::hsl_to_rgb),
            192 => Some(Self::css_lab_to_xyz),
            193 => Some(Self::css_oklab_to_linear_srgb),
            194 => Some(Self::css_oklab_gamut_map_to_linear_srgb),
            195 => Some(Self::css_hcl_to_lab),
            196 => Some(Self::css_hsl_to_srgb),
            197 => Some(Self::css_hwb_to_srgb),
            198 => Some(Self::gauss_a_to_rgba),
            199 => Some(Self::mirror_x),
            200 => Some(Self::repeat_x),
            201 => Some(Self::mirror_y),
            202 => Some(Self::repeat_y),
            203 => Some(Self::negate_x),
            204 => Some(Self::bilerp_clamp_8888_force_highp),
            205 => Some(Self::bicubic_clamp_8888),
            206 => Some(Self::bilinear_setup),
            207 => Some(Self::bilinear_nx),
            208 => Some(Self::bilinear_px),
            209 => Some(Self::bilinear_ny),
            210 => Some(Self::bilinear_py),
            211 => Some(Self::bicubic_setup),
            212 => Some(Self::bicubic_n3x),
            213 => Some(Self::bicubic_n1x),
            214 => Some(Self::bicubic_p1x),
            215 => Some(Self::bicubic_p3x),
            216 => Some(Self::bicubic_n3y),
            217 => Some(Self::bicubic_n1y),
            218 => Some(Self::bicubic_p1y),
            219 => Some(Self::bicubic_p3y),
            220 => Some(Self::accumulate),
            221 => Some(Self::perlin_noise),
            222 => Some(Self::mipmap_linear_init),
            223 => Some(Self::mipmap_linear_update),
            224 => Some(Self::mipmap_linear_finish),
            225 => Some(Self::xy_to_2pt_conical_strip),
            226 => Some(Self::xy_to_2pt_conical_focal_on_circle),
            227 => Some(Self::xy_to_2pt_conical_well_behaved),
            228 => Some(Self::xy_to_2pt_conical_smaller),
            229 => Some(Self::xy_to_2pt_conical_greater),
            230 => Some(Self::alter_2pt_conical_compensate_focal),
            231 => Some(Self::alter_2pt_conical_unswap),
            232 => Some(Self::mask_2pt_conical_nan),
            233 => Some(Self::mask_2pt_conical_degenerates),
            234 => Some(Self::apply_vector_mask),
            235 => Some(Self::set_base_pointer),
            236 => Some(Self::init_lane_masks),
            237 => Some(Self::store_device_xy01),
            238 => Some(Self::exchange_src),
            239 => Some(Self::load_condition_mask),
            240 => Some(Self::store_condition_mask),
            241 => Some(Self::merge_condition_mask),
            242 => Some(Self::merge_inv_condition_mask),
            243 => Some(Self::load_loop_mask),
            244 => Some(Self::store_loop_mask),
            245 => Some(Self::mask_off_loop_mask),
            246 => Some(Self::reenable_loop_mask),
            247 => Some(Self::merge_loop_mask),
            248 => Some(Self::case_op),
            249 => Some(Self::continue_op),
            250 => Some(Self::load_return_mask),
            251 => Some(Self::store_return_mask),
            252 => Some(Self::mask_off_return_mask),
            253 => Some(Self::branch_if_all_lanes_active),
            254 => Some(Self::branch_if_any_lanes_active),
            255 => Some(Self::branch_if_no_lanes_active),
            256 => Some(Self::branch_if_no_active_lanes_eq),
            257 => Some(Self::jump),
            258 => Some(Self::bitwise_and_imm_4_ints),
            259 => Some(Self::bitwise_and_imm_3_ints),
            260 => Some(Self::bitwise_and_imm_2_ints),
            261 => Some(Self::bitwise_and_imm_int),
            262 => Some(Self::bitwise_and_n_ints),
            263 => Some(Self::bitwise_and_int),
            264 => Some(Self::bitwise_and_2_ints),
            265 => Some(Self::bitwise_and_3_ints),
            266 => Some(Self::bitwise_and_4_ints),
            267 => Some(Self::bitwise_or_n_ints),
            268 => Some(Self::bitwise_or_int),
            269 => Some(Self::bitwise_or_2_ints),
            270 => Some(Self::bitwise_or_3_ints),
            271 => Some(Self::bitwise_or_4_ints),
            272 => Some(Self::bitwise_xor_imm_int),
            273 => Some(Self::bitwise_xor_n_ints),
            274 => Some(Self::bitwise_xor_int),
            275 => Some(Self::bitwise_xor_2_ints),
            276 => Some(Self::bitwise_xor_3_ints),
            277 => Some(Self::bitwise_xor_4_ints),
            278 => Some(Self::cast_to_float_from_int),
            279 => Some(Self::cast_to_float_from_2_ints),
            280 => Some(Self::cast_to_float_from_3_ints),
            281 => Some(Self::cast_to_float_from_4_ints),
            282 => Some(Self::cast_to_float_from_uint),
            283 => Some(Self::cast_to_float_from_2_uints),
            284 => Some(Self::cast_to_float_from_3_uints),
            285 => Some(Self::cast_to_float_from_4_uints),
            286 => Some(Self::cast_to_int_from_float),
            287 => Some(Self::cast_to_int_from_2_floats),
            288 => Some(Self::cast_to_int_from_3_floats),
            289 => Some(Self::cast_to_int_from_4_floats),
            290 => Some(Self::cast_to_uint_from_float),
            291 => Some(Self::cast_to_uint_from_2_floats),
            292 => Some(Self::cast_to_uint_from_3_floats),
            293 => Some(Self::cast_to_uint_from_4_floats),
            294 => Some(Self::abs_int),
            295 => Some(Self::abs_2_ints),
            296 => Some(Self::abs_3_ints),
            297 => Some(Self::abs_4_ints),
            298 => Some(Self::floor_float),
            299 => Some(Self::floor_2_floats),
            300 => Some(Self::floor_3_floats),
            301 => Some(Self::floor_4_floats),
            302 => Some(Self::ceil_float),
            303 => Some(Self::ceil_2_floats),
            304 => Some(Self::ceil_3_floats),
            305 => Some(Self::ceil_4_floats),
            306 => Some(Self::invsqrt_float),
            307 => Some(Self::invsqrt_2_floats),
            308 => Some(Self::invsqrt_3_floats),
            309 => Some(Self::invsqrt_4_floats),
            310 => Some(Self::inverse_mat2),
            311 => Some(Self::inverse_mat3),
            312 => Some(Self::inverse_mat4),
            313 => Some(Self::sin_float),
            314 => Some(Self::cos_float),
            315 => Some(Self::tan_float),
            316 => Some(Self::asin_float),
            317 => Some(Self::acos_float),
            318 => Some(Self::atan_float),
            319 => Some(Self::atan2_n_floats),
            320 => Some(Self::sqrt_float),
            321 => Some(Self::pow_n_floats),
            322 => Some(Self::exp_float),
            323 => Some(Self::exp2_float),
            324 => Some(Self::log_float),
            325 => Some(Self::log2_float),
            326 => Some(Self::refract_4_floats),
            327 => Some(Self::copy_uniform),
            328 => Some(Self::copy_2_uniforms),
            329 => Some(Self::copy_3_uniforms),
            330 => Some(Self::copy_4_uniforms),
            331 => Some(Self::copy_constant),
            332 => Some(Self::splat_2_constants),
            333 => Some(Self::splat_3_constants),
            334 => Some(Self::splat_4_constants),
            335 => Some(Self::copy_slot_masked),
            336 => Some(Self::copy_2_slots_masked),
            337 => Some(Self::copy_3_slots_masked),
            338 => Some(Self::copy_4_slots_masked),
            339 => Some(Self::copy_from_indirect_unmasked),
            340 => Some(Self::copy_from_indirect_uniform_unmasked),
            341 => Some(Self::copy_to_indirect_masked),
            342 => Some(Self::swizzle_copy_to_indirect_masked),
            343 => Some(Self::copy_slot_unmasked),
            344 => Some(Self::copy_2_slots_unmasked),
            345 => Some(Self::copy_3_slots_unmasked),
            346 => Some(Self::copy_4_slots_unmasked),
            347 => Some(Self::copy_immutable_unmasked),
            348 => Some(Self::copy_2_immutables_unmasked),
            349 => Some(Self::copy_3_immutables_unmasked),
            350 => Some(Self::copy_4_immutables_unmasked),
            351 => Some(Self::swizzle_copy_slot_masked),
            352 => Some(Self::swizzle_copy_2_slots_masked),
            353 => Some(Self::swizzle_copy_3_slots_masked),
            354 => Some(Self::swizzle_copy_4_slots_masked),
            355 => Some(Self::swizzle_1),
            356 => Some(Self::swizzle_2),
            357 => Some(Self::swizzle_3),
            358 => Some(Self::swizzle_4),
            359 => Some(Self::shuffle),
            360 => Some(Self::matrix_multiply_2),
            361 => Some(Self::matrix_multiply_3),
            362 => Some(Self::matrix_multiply_4),
            363 => Some(Self::smoothstep_n_floats),
            364 => Some(Self::dot_2_floats),
            365 => Some(Self::dot_3_floats),
            366 => Some(Self::dot_4_floats),
            367 => Some(Self::add_imm_float),
            368 => Some(Self::add_n_floats),
            369 => Some(Self::add_float),
            370 => Some(Self::add_2_floats),
            371 => Some(Self::add_3_floats),
            372 => Some(Self::add_4_floats),
            373 => Some(Self::add_imm_int),
            374 => Some(Self::add_n_ints),
            375 => Some(Self::add_int),
            376 => Some(Self::add_2_ints),
            377 => Some(Self::add_3_ints),
            378 => Some(Self::add_4_ints),
            379 => Some(Self::sub_n_floats),
            380 => Some(Self::sub_float),
            381 => Some(Self::sub_2_floats),
            382 => Some(Self::sub_3_floats),
            383 => Some(Self::sub_4_floats),
            384 => Some(Self::sub_n_ints),
            385 => Some(Self::sub_int),
            386 => Some(Self::sub_2_ints),
            387 => Some(Self::sub_3_ints),
            388 => Some(Self::sub_4_ints),
            389 => Some(Self::mul_imm_float),
            390 => Some(Self::mul_n_floats),
            391 => Some(Self::mul_float),
            392 => Some(Self::mul_2_floats),
            393 => Some(Self::mul_3_floats),
            394 => Some(Self::mul_4_floats),
            395 => Some(Self::mul_imm_int),
            396 => Some(Self::mul_n_ints),
            397 => Some(Self::mul_int),
            398 => Some(Self::mul_2_ints),
            399 => Some(Self::mul_3_ints),
            400 => Some(Self::mul_4_ints),
            401 => Some(Self::div_n_floats),
            402 => Some(Self::div_float),
            403 => Some(Self::div_2_floats),
            404 => Some(Self::div_3_floats),
            405 => Some(Self::div_4_floats),
            406 => Some(Self::div_n_ints),
            407 => Some(Self::div_int),
            408 => Some(Self::div_2_ints),
            409 => Some(Self::div_3_ints),
            410 => Some(Self::div_4_ints),
            411 => Some(Self::div_n_uints),
            412 => Some(Self::div_uint),
            413 => Some(Self::div_2_uints),
            414 => Some(Self::div_3_uints),
            415 => Some(Self::div_4_uints),
            416 => Some(Self::max_imm_float),
            417 => Some(Self::max_n_floats),
            418 => Some(Self::max_float),
            419 => Some(Self::max_2_floats),
            420 => Some(Self::max_3_floats),
            421 => Some(Self::max_4_floats),
            422 => Some(Self::max_n_ints),
            423 => Some(Self::max_int),
            424 => Some(Self::max_2_ints),
            425 => Some(Self::max_3_ints),
            426 => Some(Self::max_4_ints),
            427 => Some(Self::max_n_uints),
            428 => Some(Self::max_uint),
            429 => Some(Self::max_2_uints),
            430 => Some(Self::max_3_uints),
            431 => Some(Self::max_4_uints),
            432 => Some(Self::min_imm_float),
            433 => Some(Self::min_n_floats),
            434 => Some(Self::min_float),
            435 => Some(Self::min_2_floats),
            436 => Some(Self::min_3_floats),
            437 => Some(Self::min_4_floats),
            438 => Some(Self::min_n_ints),
            439 => Some(Self::min_int),
            440 => Some(Self::min_2_ints),
            441 => Some(Self::min_3_ints),
            442 => Some(Self::min_4_ints),
            443 => Some(Self::min_n_uints),
            444 => Some(Self::min_uint),
            445 => Some(Self::min_2_uints),
            446 => Some(Self::min_3_uints),
            447 => Some(Self::min_4_uints),
            448 => Some(Self::mod_n_floats),
            449 => Some(Self::mod_float),
            450 => Some(Self::mod_2_floats),
            451 => Some(Self::mod_3_floats),
            452 => Some(Self::mod_4_floats),
            453 => Some(Self::mix_n_floats),
            454 => Some(Self::mix_float),
            455 => Some(Self::mix_2_floats),
            456 => Some(Self::mix_3_floats),
            457 => Some(Self::mix_4_floats),
            458 => Some(Self::mix_n_ints),
            459 => Some(Self::mix_int),
            460 => Some(Self::mix_2_ints),
            461 => Some(Self::mix_3_ints),
            462 => Some(Self::mix_4_ints),
            463 => Some(Self::cmplt_imm_float),
            464 => Some(Self::cmplt_n_floats),
            465 => Some(Self::cmplt_float),
            466 => Some(Self::cmplt_2_floats),
            467 => Some(Self::cmplt_3_floats),
            468 => Some(Self::cmplt_4_floats),
            469 => Some(Self::cmplt_imm_int),
            470 => Some(Self::cmplt_n_ints),
            471 => Some(Self::cmplt_int),
            472 => Some(Self::cmplt_2_ints),
            473 => Some(Self::cmplt_3_ints),
            474 => Some(Self::cmplt_4_ints),
            475 => Some(Self::cmplt_imm_uint),
            476 => Some(Self::cmplt_n_uints),
            477 => Some(Self::cmplt_uint),
            478 => Some(Self::cmplt_2_uints),
            479 => Some(Self::cmplt_3_uints),
            480 => Some(Self::cmplt_4_uints),
            481 => Some(Self::cmple_imm_float),
            482 => Some(Self::cmple_n_floats),
            483 => Some(Self::cmple_float),
            484 => Some(Self::cmple_2_floats),
            485 => Some(Self::cmple_3_floats),
            486 => Some(Self::cmple_4_floats),
            487 => Some(Self::cmple_imm_int),
            488 => Some(Self::cmple_n_ints),
            489 => Some(Self::cmple_int),
            490 => Some(Self::cmple_2_ints),
            491 => Some(Self::cmple_3_ints),
            492 => Some(Self::cmple_4_ints),
            493 => Some(Self::cmple_imm_uint),
            494 => Some(Self::cmple_n_uints),
            495 => Some(Self::cmple_uint),
            496 => Some(Self::cmple_2_uints),
            497 => Some(Self::cmple_3_uints),
            498 => Some(Self::cmple_4_uints),
            499 => Some(Self::cmpeq_imm_float),
            500 => Some(Self::cmpeq_n_floats),
            501 => Some(Self::cmpeq_float),
            502 => Some(Self::cmpeq_2_floats),
            503 => Some(Self::cmpeq_3_floats),
            504 => Some(Self::cmpeq_4_floats),
            505 => Some(Self::cmpeq_imm_int),
            506 => Some(Self::cmpeq_n_ints),
            507 => Some(Self::cmpeq_int),
            508 => Some(Self::cmpeq_2_ints),
            509 => Some(Self::cmpeq_3_ints),
            510 => Some(Self::cmpeq_4_ints),
            511 => Some(Self::cmpne_imm_float),
            512 => Some(Self::cmpne_n_floats),
            513 => Some(Self::cmpne_float),
            514 => Some(Self::cmpne_2_floats),
            515 => Some(Self::cmpne_3_floats),
            516 => Some(Self::cmpne_4_floats),
            517 => Some(Self::cmpne_imm_int),
            518 => Some(Self::cmpne_n_ints),
            519 => Some(Self::cmpne_int),
            520 => Some(Self::cmpne_2_ints),
            521 => Some(Self::cmpne_3_ints),
            522 => Some(Self::cmpne_4_ints),
            523 => Some(Self::trace_line),
            524 => Some(Self::trace_var),
            525 => Some(Self::trace_enter),
            526 => Some(Self::trace_exit),
            527 => Some(Self::trace_scope),
            528 => Some(Self::label),
            529 => Some(Self::invoke_shader),
            530 => Some(Self::invoke_color_filter),
            531 => Some(Self::invoke_blender),
            532 => Some(Self::invoke_to_linear_srgb),
            533 => Some(Self::invoke_from_linear_srgb),
            534 => Some(Self::push_clone),
            535 => Some(Self::push_clone_from_stack),
            536 => Some(Self::push_clone_indirect_from_stack),
            537 => Some(Self::push_constant),
            538 => Some(Self::push_immutable),
            539 => Some(Self::push_immutable_indirect),
            540 => Some(Self::push_slots),
            541 => Some(Self::push_slots_indirect),
            542 => Some(Self::push_uniform),
            543 => Some(Self::push_uniform_indirect),
            544 => Some(Self::copy_stack_to_slots),
            545 => Some(Self::copy_stack_to_slots_unmasked),
            546 => Some(Self::copy_stack_to_slots_indirect),
            547 => Some(Self::copy_uniform_to_slots_unmasked),
            548 => Some(Self::store_immutable_value),
            549 => Some(Self::swizzle_copy_stack_to_slots),
            550 => Some(Self::swizzle_copy_stack_to_slots_indirect),
            551 => Some(Self::discard_stack),
            552 => Some(Self::pad_stack),
            553 => Some(Self::select),
            554 => Some(Self::push_condition_mask),
            555 => Some(Self::pop_condition_mask),
            556 => Some(Self::push_loop_mask),
            557 => Some(Self::pop_loop_mask),
            558 => Some(Self::pop_and_reenable_loop_mask),
            559 => Some(Self::push_return_mask),
            560 => Some(Self::pop_return_mask),
            561 => Some(Self::push_src_rgba),
            562 => Some(Self::push_dst_rgba),
            563 => Some(Self::push_device_xy01),
            564 => Some(Self::pop_src_rgba),
            565 => Some(Self::pop_dst_rgba),
            566 => Some(Self::trace_var_indirect),
            567 => Some(Self::branch_if_no_active_lanes_on_stack_top_equal),
            568 => Some(Self::unsupported),
            _ => None,
        }
    }

    #[inline]
    pub const fn offset(self, delta: i32) -> Self {
        match Self::from_i32(self.as_i32() + delta) {
            Some(op) => op,
            None => Self::unsupported,
        }
    }

    /// Returns the exact C++ macro op name for `ProgramOp`s (used by `Program::dump`).
    pub const fn program_op_name(self) -> &'static str {
        match self {
            Self::move_src_dst => "move_src_dst",
            Self::move_dst_src => "move_dst_src",
            Self::swap_src_dst => "swap_src_dst",
            Self::clamp_01 => "clamp_01",
            Self::clamp_a_01 => "clamp_a_01",
            Self::clamp_gamut => "clamp_gamut",
            Self::premul => "premul",
            Self::premul_dst => "premul_dst",
            Self::force_opaque => "force_opaque",
            Self::force_opaque_dst => "force_opaque_dst",
            Self::set_rgb => "set_rgb",
            Self::swap_rb => "swap_rb",
            Self::swap_rb_dst => "swap_rb_dst",
            Self::black_color => "black_color",
            Self::white_color => "white_color",
            Self::uniform_color => "uniform_color",
            Self::uniform_color_dst => "uniform_color_dst",
            Self::seed_shader => "seed_shader",
            Self::load_a8 => "load_a8",
            Self::load_a8_dst => "load_a8_dst",
            Self::store_a8 => "store_a8",
            Self::gather_a8 => "gather_a8",
            Self::load_565 => "load_565",
            Self::load_565_dst => "load_565_dst",
            Self::store_565 => "store_565",
            Self::gather_565 => "gather_565",
            Self::load_4444 => "load_4444",
            Self::load_4444_dst => "load_4444_dst",
            Self::store_4444 => "store_4444",
            Self::gather_4444 => "gather_4444",
            Self::load_8888 => "load_8888",
            Self::load_8888_dst => "load_8888_dst",
            Self::store_8888 => "store_8888",
            Self::gather_8888 => "gather_8888",
            Self::load_rg88 => "load_rg88",
            Self::load_rg88_dst => "load_rg88_dst",
            Self::store_rg88 => "store_rg88",
            Self::gather_rg88 => "gather_rg88",
            Self::store_r8 => "store_r8",
            Self::alpha_to_gray => "alpha_to_gray",
            Self::alpha_to_gray_dst => "alpha_to_gray_dst",
            Self::alpha_to_red => "alpha_to_red",
            Self::alpha_to_red_dst => "alpha_to_red_dst",
            Self::bt709_luminance_or_luma_to_alpha => "bt709_luminance_or_luma_to_alpha",
            Self::bt709_luminance_or_luma_to_rgb => "bt709_luminance_or_luma_to_rgb",
            Self::bilerp_clamp_8888 => "bilerp_clamp_8888",
            Self::bilerp_clamp_8888_uniform_y => "bilerp_clamp_8888_uniform_y",
            Self::load_src => "load_src",
            Self::store_src => "store_src",
            Self::store_src_a => "store_src_a",
            Self::load_dst => "load_dst",
            Self::store_dst => "store_dst",
            Self::scale_u8 => "scale_u8",
            Self::scale_565 => "scale_565",
            Self::scale_1_float => "scale_1_float",
            Self::scale_native => "scale_native",
            Self::lerp_u8 => "lerp_u8",
            Self::lerp_565 => "lerp_565",
            Self::lerp_1_float => "lerp_1_float",
            Self::lerp_native => "lerp_native",
            Self::dstatop => "dstatop",
            Self::dstin => "dstin",
            Self::dstout => "dstout",
            Self::dstover => "dstover",
            Self::srcatop => "srcatop",
            Self::srcin => "srcin",
            Self::srcout => "srcout",
            Self::srcover => "srcover",
            Self::clear => "clear",
            Self::modulate => "modulate",
            Self::multiply => "multiply",
            Self::plus_ => "plus_",
            Self::screen => "screen",
            Self::xor_ => "xor_",
            Self::darken => "darken",
            Self::difference => "difference",
            Self::exclusion => "exclusion",
            Self::hardlight => "hardlight",
            Self::lighten => "lighten",
            Self::overlay => "overlay",
            Self::srcover_rgba_8888 => "srcover_rgba_8888",
            Self::matrix_translate => "matrix_translate",
            Self::matrix_scale_translate => "matrix_scale_translate",
            Self::matrix_2x3 => "matrix_2x3",
            Self::matrix_perspective => "matrix_perspective",
            Self::decal_x => "decal_x",
            Self::decal_y => "decal_y",
            Self::decal_x_and_y => "decal_x_and_y",
            Self::check_decal_mask => "check_decal_mask",
            Self::clamp_x_1 => "clamp_x_1",
            Self::mirror_x_1 => "mirror_x_1",
            Self::repeat_x_1 => "repeat_x_1",
            Self::clamp_x_and_y => "clamp_x_and_y",
            Self::evenly_spaced_gradient => "evenly_spaced_gradient",
            Self::gradient => "gradient",
            Self::evenly_spaced_2_stop_gradient => "evenly_spaced_2_stop_gradient",
            Self::xy_to_unit_angle => "xy_to_unit_angle",
            Self::xy_to_radius => "xy_to_radius",
            Self::emboss => "emboss",
            Self::swizzle => "swizzle",
            Self::debug_x => "debug_x",
            Self::debug_y => "debug_y",
            Self::debug_r => "debug_r",
            Self::debug_g => "debug_g",
            Self::debug_b => "debug_b",
            Self::debug_a => "debug_a",
            Self::debug_r_255 => "debug_r_255",
            Self::debug_g_255 => "debug_g_255",
            Self::debug_b_255 => "debug_b_255",
            Self::debug_a_255 => "debug_a_255",
            Self::callback => "callback",
            Self::stack_checkpoint => "stack_checkpoint",
            Self::stack_rewind => "stack_rewind",
            Self::unbounded_set_rgb => "unbounded_set_rgb",
            Self::unbounded_uniform_color => "unbounded_uniform_color",
            Self::unpremul => "unpremul",
            Self::unpremul_polar => "unpremul_polar",
            Self::dither => "dither",
            Self::load_16161616 => "load_16161616",
            Self::load_16161616_dst => "load_16161616_dst",
            Self::store_16161616 => "store_16161616",
            Self::gather_16161616 => "gather_16161616",
            Self::load_a16 => "load_a16",
            Self::load_a16_dst => "load_a16_dst",
            Self::store_a16 => "store_a16",
            Self::gather_a16 => "gather_a16",
            Self::load_r16 => "load_r16",
            Self::load_r16_dst => "load_r16_dst",
            Self::store_r16 => "store_r16",
            Self::gather_r16 => "gather_r16",
            Self::load_rg1616 => "load_rg1616",
            Self::load_rg1616_dst => "load_rg1616_dst",
            Self::store_rg1616 => "store_rg1616",
            Self::gather_rg1616 => "gather_rg1616",
            Self::load_f16 => "load_f16",
            Self::load_f16_dst => "load_f16_dst",
            Self::store_f16 => "store_f16",
            Self::gather_f16 => "gather_f16",
            Self::load_af16 => "load_af16",
            Self::load_af16_dst => "load_af16_dst",
            Self::store_af16 => "store_af16",
            Self::gather_af16 => "gather_af16",
            Self::load_rf16 => "load_rf16",
            Self::load_rf16_dst => "load_rf16_dst",
            Self::store_rf16 => "store_rf16",
            Self::gather_rf16 => "gather_rf16",
            Self::load_rgf16 => "load_rgf16",
            Self::load_rgf16_dst => "load_rgf16_dst",
            Self::store_rgf16 => "store_rgf16",
            Self::gather_rgf16 => "gather_rgf16",
            Self::load_f32 => "load_f32",
            Self::load_f32_dst => "load_f32_dst",
            Self::store_f32 => "store_f32",
            Self::gather_f32 => "gather_f32",
            Self::load_1010102 => "load_1010102",
            Self::load_1010102_dst => "load_1010102_dst",
            Self::store_1010102 => "store_1010102",
            Self::gather_1010102 => "gather_1010102",
            Self::load_1010102_xr => "load_1010102_xr",
            Self::load_1010102_xr_dst => "load_1010102_xr_dst",
            Self::store_1010102_xr => "store_1010102_xr",
            Self::gather_1010102_xr => "gather_1010102_xr",
            Self::load_10x6 => "load_10x6",
            Self::load_10x6_dst => "load_10x6_dst",
            Self::store_10x6 => "store_10x6",
            Self::gather_10x6 => "gather_10x6",
            Self::gather_10101010_xr => "gather_10101010_xr",
            Self::load_10101010_xr => "load_10101010_xr",
            Self::load_10101010_xr_dst => "load_10101010_xr_dst",
            Self::store_10101010_xr => "store_10101010_xr",
            Self::store_src_rg => "store_src_rg",
            Self::load_src_rg => "load_src_rg",
            Self::byte_tables => "byte_tables",
            Self::colorburn => "colorburn",
            Self::colordodge => "colordodge",
            Self::softlight => "softlight",
            Self::hue => "hue",
            Self::saturation => "saturation",
            Self::color => "color",
            Self::luminosity => "luminosity",
            Self::matrix_3x3 => "matrix_3x3",
            Self::matrix_3x4 => "matrix_3x4",
            Self::matrix_4x5 => "matrix_4x5",
            Self::matrix_4x3 => "matrix_4x3",
            Self::parametric => "parametric",
            Self::gamma_ => "gamma_",
            Self::PQish => "PQish",
            Self::HLGish => "HLGish",
            Self::HLGinvish => "HLGinvish",
            Self::ootf => "ootf",
            Self::rgb_to_hsl => "rgb_to_hsl",
            Self::hsl_to_rgb => "hsl_to_rgb",
            Self::css_lab_to_xyz => "css_lab_to_xyz",
            Self::css_oklab_to_linear_srgb => "css_oklab_to_linear_srgb",
            Self::css_oklab_gamut_map_to_linear_srgb => "css_oklab_gamut_map_to_linear_srgb",
            Self::css_hcl_to_lab => "css_hcl_to_lab",
            Self::css_hsl_to_srgb => "css_hsl_to_srgb",
            Self::css_hwb_to_srgb => "css_hwb_to_srgb",
            Self::gauss_a_to_rgba => "gauss_a_to_rgba",
            Self::mirror_x => "mirror_x",
            Self::repeat_x => "repeat_x",
            Self::mirror_y => "mirror_y",
            Self::repeat_y => "repeat_y",
            Self::negate_x => "negate_x",
            Self::bilerp_clamp_8888_force_highp => "bilerp_clamp_8888_force_highp",
            Self::bicubic_clamp_8888 => "bicubic_clamp_8888",
            Self::bilinear_setup => "bilinear_setup",
            Self::bilinear_nx => "bilinear_nx",
            Self::bilinear_px => "bilinear_px",
            Self::bilinear_ny => "bilinear_ny",
            Self::bilinear_py => "bilinear_py",
            Self::bicubic_setup => "bicubic_setup",
            Self::bicubic_n3x => "bicubic_n3x",
            Self::bicubic_n1x => "bicubic_n1x",
            Self::bicubic_p1x => "bicubic_p1x",
            Self::bicubic_p3x => "bicubic_p3x",
            Self::bicubic_n3y => "bicubic_n3y",
            Self::bicubic_n1y => "bicubic_n1y",
            Self::bicubic_p1y => "bicubic_p1y",
            Self::bicubic_p3y => "bicubic_p3y",
            Self::accumulate => "accumulate",
            Self::perlin_noise => "perlin_noise",
            Self::mipmap_linear_init => "mipmap_linear_init",
            Self::mipmap_linear_update => "mipmap_linear_update",
            Self::mipmap_linear_finish => "mipmap_linear_finish",
            Self::xy_to_2pt_conical_strip => "xy_to_2pt_conical_strip",
            Self::xy_to_2pt_conical_focal_on_circle => "xy_to_2pt_conical_focal_on_circle",
            Self::xy_to_2pt_conical_well_behaved => "xy_to_2pt_conical_well_behaved",
            Self::xy_to_2pt_conical_smaller => "xy_to_2pt_conical_smaller",
            Self::xy_to_2pt_conical_greater => "xy_to_2pt_conical_greater",
            Self::alter_2pt_conical_compensate_focal => "alter_2pt_conical_compensate_focal",
            Self::alter_2pt_conical_unswap => "alter_2pt_conical_unswap",
            Self::mask_2pt_conical_nan => "mask_2pt_conical_nan",
            Self::mask_2pt_conical_degenerates => "mask_2pt_conical_degenerates",
            Self::apply_vector_mask => "apply_vector_mask",
            Self::set_base_pointer => "set_base_pointer",
            Self::init_lane_masks => "init_lane_masks",
            Self::store_device_xy01 => "store_device_xy01",
            Self::exchange_src => "exchange_src",
            Self::load_condition_mask => "load_condition_mask",
            Self::store_condition_mask => "store_condition_mask",
            Self::merge_condition_mask => "merge_condition_mask",
            Self::merge_inv_condition_mask => "merge_inv_condition_mask",
            Self::load_loop_mask => "load_loop_mask",
            Self::store_loop_mask => "store_loop_mask",
            Self::mask_off_loop_mask => "mask_off_loop_mask",
            Self::reenable_loop_mask => "reenable_loop_mask",
            Self::merge_loop_mask => "merge_loop_mask",
            Self::case_op => "case_op",
            Self::continue_op => "continue_op",
            Self::load_return_mask => "load_return_mask",
            Self::store_return_mask => "store_return_mask",
            Self::mask_off_return_mask => "mask_off_return_mask",
            Self::branch_if_all_lanes_active => "branch_if_all_lanes_active",
            Self::branch_if_any_lanes_active => "branch_if_any_lanes_active",
            Self::branch_if_no_lanes_active => "branch_if_no_lanes_active",
            Self::branch_if_no_active_lanes_eq => "branch_if_no_active_lanes_eq",
            Self::jump => "jump",
            Self::bitwise_and_imm_4_ints => "bitwise_and_imm_4_ints",
            Self::bitwise_and_imm_3_ints => "bitwise_and_imm_3_ints",
            Self::bitwise_and_imm_2_ints => "bitwise_and_imm_2_ints",
            Self::bitwise_and_imm_int => "bitwise_and_imm_int",
            Self::bitwise_and_n_ints => "bitwise_and_n_ints",
            Self::bitwise_and_int => "bitwise_and_int",
            Self::bitwise_and_2_ints => "bitwise_and_2_ints",
            Self::bitwise_and_3_ints => "bitwise_and_3_ints",
            Self::bitwise_and_4_ints => "bitwise_and_4_ints",
            Self::bitwise_or_n_ints => "bitwise_or_n_ints",
            Self::bitwise_or_int => "bitwise_or_int",
            Self::bitwise_or_2_ints => "bitwise_or_2_ints",
            Self::bitwise_or_3_ints => "bitwise_or_3_ints",
            Self::bitwise_or_4_ints => "bitwise_or_4_ints",
            Self::bitwise_xor_imm_int => "bitwise_xor_imm_int",
            Self::bitwise_xor_n_ints => "bitwise_xor_n_ints",
            Self::bitwise_xor_int => "bitwise_xor_int",
            Self::bitwise_xor_2_ints => "bitwise_xor_2_ints",
            Self::bitwise_xor_3_ints => "bitwise_xor_3_ints",
            Self::bitwise_xor_4_ints => "bitwise_xor_4_ints",
            Self::cast_to_float_from_int => "cast_to_float_from_int",
            Self::cast_to_float_from_2_ints => "cast_to_float_from_2_ints",
            Self::cast_to_float_from_3_ints => "cast_to_float_from_3_ints",
            Self::cast_to_float_from_4_ints => "cast_to_float_from_4_ints",
            Self::cast_to_float_from_uint => "cast_to_float_from_uint",
            Self::cast_to_float_from_2_uints => "cast_to_float_from_2_uints",
            Self::cast_to_float_from_3_uints => "cast_to_float_from_3_uints",
            Self::cast_to_float_from_4_uints => "cast_to_float_from_4_uints",
            Self::cast_to_int_from_float => "cast_to_int_from_float",
            Self::cast_to_int_from_2_floats => "cast_to_int_from_2_floats",
            Self::cast_to_int_from_3_floats => "cast_to_int_from_3_floats",
            Self::cast_to_int_from_4_floats => "cast_to_int_from_4_floats",
            Self::cast_to_uint_from_float => "cast_to_uint_from_float",
            Self::cast_to_uint_from_2_floats => "cast_to_uint_from_2_floats",
            Self::cast_to_uint_from_3_floats => "cast_to_uint_from_3_floats",
            Self::cast_to_uint_from_4_floats => "cast_to_uint_from_4_floats",
            Self::abs_int => "abs_int",
            Self::abs_2_ints => "abs_2_ints",
            Self::abs_3_ints => "abs_3_ints",
            Self::abs_4_ints => "abs_4_ints",
            Self::floor_float => "floor_float",
            Self::floor_2_floats => "floor_2_floats",
            Self::floor_3_floats => "floor_3_floats",
            Self::floor_4_floats => "floor_4_floats",
            Self::ceil_float => "ceil_float",
            Self::ceil_2_floats => "ceil_2_floats",
            Self::ceil_3_floats => "ceil_3_floats",
            Self::ceil_4_floats => "ceil_4_floats",
            Self::invsqrt_float => "invsqrt_float",
            Self::invsqrt_2_floats => "invsqrt_2_floats",
            Self::invsqrt_3_floats => "invsqrt_3_floats",
            Self::invsqrt_4_floats => "invsqrt_4_floats",
            Self::inverse_mat2 => "inverse_mat2",
            Self::inverse_mat3 => "inverse_mat3",
            Self::inverse_mat4 => "inverse_mat4",
            Self::sin_float => "sin_float",
            Self::cos_float => "cos_float",
            Self::tan_float => "tan_float",
            Self::asin_float => "asin_float",
            Self::acos_float => "acos_float",
            Self::atan_float => "atan_float",
            Self::atan2_n_floats => "atan2_n_floats",
            Self::sqrt_float => "sqrt_float",
            Self::pow_n_floats => "pow_n_floats",
            Self::exp_float => "exp_float",
            Self::exp2_float => "exp2_float",
            Self::log_float => "log_float",
            Self::log2_float => "log2_float",
            Self::refract_4_floats => "refract_4_floats",
            Self::copy_uniform => "copy_uniform",
            Self::copy_2_uniforms => "copy_2_uniforms",
            Self::copy_3_uniforms => "copy_3_uniforms",
            Self::copy_4_uniforms => "copy_4_uniforms",
            Self::copy_constant => "copy_constant",
            Self::splat_2_constants => "splat_2_constants",
            Self::splat_3_constants => "splat_3_constants",
            Self::splat_4_constants => "splat_4_constants",
            Self::copy_slot_masked => "copy_slot_masked",
            Self::copy_2_slots_masked => "copy_2_slots_masked",
            Self::copy_3_slots_masked => "copy_3_slots_masked",
            Self::copy_4_slots_masked => "copy_4_slots_masked",
            Self::copy_from_indirect_unmasked => "copy_from_indirect_unmasked",
            Self::copy_from_indirect_uniform_unmasked => "copy_from_indirect_uniform_unmasked",
            Self::copy_to_indirect_masked => "copy_to_indirect_masked",
            Self::swizzle_copy_to_indirect_masked => "swizzle_copy_to_indirect_masked",
            Self::copy_slot_unmasked => "copy_slot_unmasked",
            Self::copy_2_slots_unmasked => "copy_2_slots_unmasked",
            Self::copy_3_slots_unmasked => "copy_3_slots_unmasked",
            Self::copy_4_slots_unmasked => "copy_4_slots_unmasked",
            Self::copy_immutable_unmasked => "copy_immutable_unmasked",
            Self::copy_2_immutables_unmasked => "copy_2_immutables_unmasked",
            Self::copy_3_immutables_unmasked => "copy_3_immutables_unmasked",
            Self::copy_4_immutables_unmasked => "copy_4_immutables_unmasked",
            Self::swizzle_copy_slot_masked => "swizzle_copy_slot_masked",
            Self::swizzle_copy_2_slots_masked => "swizzle_copy_2_slots_masked",
            Self::swizzle_copy_3_slots_masked => "swizzle_copy_3_slots_masked",
            Self::swizzle_copy_4_slots_masked => "swizzle_copy_4_slots_masked",
            Self::swizzle_1 => "swizzle_1",
            Self::swizzle_2 => "swizzle_2",
            Self::swizzle_3 => "swizzle_3",
            Self::swizzle_4 => "swizzle_4",
            Self::shuffle => "shuffle",
            Self::matrix_multiply_2 => "matrix_multiply_2",
            Self::matrix_multiply_3 => "matrix_multiply_3",
            Self::matrix_multiply_4 => "matrix_multiply_4",
            Self::smoothstep_n_floats => "smoothstep_n_floats",
            Self::dot_2_floats => "dot_2_floats",
            Self::dot_3_floats => "dot_3_floats",
            Self::dot_4_floats => "dot_4_floats",
            Self::add_imm_float => "add_imm_float",
            Self::add_n_floats => "add_n_floats",
            Self::add_float => "add_float",
            Self::add_2_floats => "add_2_floats",
            Self::add_3_floats => "add_3_floats",
            Self::add_4_floats => "add_4_floats",
            Self::add_imm_int => "add_imm_int",
            Self::add_n_ints => "add_n_ints",
            Self::add_int => "add_int",
            Self::add_2_ints => "add_2_ints",
            Self::add_3_ints => "add_3_ints",
            Self::add_4_ints => "add_4_ints",
            Self::sub_n_floats => "sub_n_floats",
            Self::sub_float => "sub_float",
            Self::sub_2_floats => "sub_2_floats",
            Self::sub_3_floats => "sub_3_floats",
            Self::sub_4_floats => "sub_4_floats",
            Self::sub_n_ints => "sub_n_ints",
            Self::sub_int => "sub_int",
            Self::sub_2_ints => "sub_2_ints",
            Self::sub_3_ints => "sub_3_ints",
            Self::sub_4_ints => "sub_4_ints",
            Self::mul_imm_float => "mul_imm_float",
            Self::mul_n_floats => "mul_n_floats",
            Self::mul_float => "mul_float",
            Self::mul_2_floats => "mul_2_floats",
            Self::mul_3_floats => "mul_3_floats",
            Self::mul_4_floats => "mul_4_floats",
            Self::mul_imm_int => "mul_imm_int",
            Self::mul_n_ints => "mul_n_ints",
            Self::mul_int => "mul_int",
            Self::mul_2_ints => "mul_2_ints",
            Self::mul_3_ints => "mul_3_ints",
            Self::mul_4_ints => "mul_4_ints",
            Self::div_n_floats => "div_n_floats",
            Self::div_float => "div_float",
            Self::div_2_floats => "div_2_floats",
            Self::div_3_floats => "div_3_floats",
            Self::div_4_floats => "div_4_floats",
            Self::div_n_ints => "div_n_ints",
            Self::div_int => "div_int",
            Self::div_2_ints => "div_2_ints",
            Self::div_3_ints => "div_3_ints",
            Self::div_4_ints => "div_4_ints",
            Self::div_n_uints => "div_n_uints",
            Self::div_uint => "div_uint",
            Self::div_2_uints => "div_2_uints",
            Self::div_3_uints => "div_3_uints",
            Self::div_4_uints => "div_4_uints",
            Self::max_imm_float => "max_imm_float",
            Self::max_n_floats => "max_n_floats",
            Self::max_float => "max_float",
            Self::max_2_floats => "max_2_floats",
            Self::max_3_floats => "max_3_floats",
            Self::max_4_floats => "max_4_floats",
            Self::max_n_ints => "max_n_ints",
            Self::max_int => "max_int",
            Self::max_2_ints => "max_2_ints",
            Self::max_3_ints => "max_3_ints",
            Self::max_4_ints => "max_4_ints",
            Self::max_n_uints => "max_n_uints",
            Self::max_uint => "max_uint",
            Self::max_2_uints => "max_2_uints",
            Self::max_3_uints => "max_3_uints",
            Self::max_4_uints => "max_4_uints",
            Self::min_imm_float => "min_imm_float",
            Self::min_n_floats => "min_n_floats",
            Self::min_float => "min_float",
            Self::min_2_floats => "min_2_floats",
            Self::min_3_floats => "min_3_floats",
            Self::min_4_floats => "min_4_floats",
            Self::min_n_ints => "min_n_ints",
            Self::min_int => "min_int",
            Self::min_2_ints => "min_2_ints",
            Self::min_3_ints => "min_3_ints",
            Self::min_4_ints => "min_4_ints",
            Self::min_n_uints => "min_n_uints",
            Self::min_uint => "min_uint",
            Self::min_2_uints => "min_2_uints",
            Self::min_3_uints => "min_3_uints",
            Self::min_4_uints => "min_4_uints",
            Self::mod_n_floats => "mod_n_floats",
            Self::mod_float => "mod_float",
            Self::mod_2_floats => "mod_2_floats",
            Self::mod_3_floats => "mod_3_floats",
            Self::mod_4_floats => "mod_4_floats",
            Self::mix_n_floats => "mix_n_floats",
            Self::mix_float => "mix_float",
            Self::mix_2_floats => "mix_2_floats",
            Self::mix_3_floats => "mix_3_floats",
            Self::mix_4_floats => "mix_4_floats",
            Self::mix_n_ints => "mix_n_ints",
            Self::mix_int => "mix_int",
            Self::mix_2_ints => "mix_2_ints",
            Self::mix_3_ints => "mix_3_ints",
            Self::mix_4_ints => "mix_4_ints",
            Self::cmplt_imm_float => "cmplt_imm_float",
            Self::cmplt_n_floats => "cmplt_n_floats",
            Self::cmplt_float => "cmplt_float",
            Self::cmplt_2_floats => "cmplt_2_floats",
            Self::cmplt_3_floats => "cmplt_3_floats",
            Self::cmplt_4_floats => "cmplt_4_floats",
            Self::cmplt_imm_int => "cmplt_imm_int",
            Self::cmplt_n_ints => "cmplt_n_ints",
            Self::cmplt_int => "cmplt_int",
            Self::cmplt_2_ints => "cmplt_2_ints",
            Self::cmplt_3_ints => "cmplt_3_ints",
            Self::cmplt_4_ints => "cmplt_4_ints",
            Self::cmplt_imm_uint => "cmplt_imm_uint",
            Self::cmplt_n_uints => "cmplt_n_uints",
            Self::cmplt_uint => "cmplt_uint",
            Self::cmplt_2_uints => "cmplt_2_uints",
            Self::cmplt_3_uints => "cmplt_3_uints",
            Self::cmplt_4_uints => "cmplt_4_uints",
            Self::cmple_imm_float => "cmple_imm_float",
            Self::cmple_n_floats => "cmple_n_floats",
            Self::cmple_float => "cmple_float",
            Self::cmple_2_floats => "cmple_2_floats",
            Self::cmple_3_floats => "cmple_3_floats",
            Self::cmple_4_floats => "cmple_4_floats",
            Self::cmple_imm_int => "cmple_imm_int",
            Self::cmple_n_ints => "cmple_n_ints",
            Self::cmple_int => "cmple_int",
            Self::cmple_2_ints => "cmple_2_ints",
            Self::cmple_3_ints => "cmple_3_ints",
            Self::cmple_4_ints => "cmple_4_ints",
            Self::cmple_imm_uint => "cmple_imm_uint",
            Self::cmple_n_uints => "cmple_n_uints",
            Self::cmple_uint => "cmple_uint",
            Self::cmple_2_uints => "cmple_2_uints",
            Self::cmple_3_uints => "cmple_3_uints",
            Self::cmple_4_uints => "cmple_4_uints",
            Self::cmpeq_imm_float => "cmpeq_imm_float",
            Self::cmpeq_n_floats => "cmpeq_n_floats",
            Self::cmpeq_float => "cmpeq_float",
            Self::cmpeq_2_floats => "cmpeq_2_floats",
            Self::cmpeq_3_floats => "cmpeq_3_floats",
            Self::cmpeq_4_floats => "cmpeq_4_floats",
            Self::cmpeq_imm_int => "cmpeq_imm_int",
            Self::cmpeq_n_ints => "cmpeq_n_ints",
            Self::cmpeq_int => "cmpeq_int",
            Self::cmpeq_2_ints => "cmpeq_2_ints",
            Self::cmpeq_3_ints => "cmpeq_3_ints",
            Self::cmpeq_4_ints => "cmpeq_4_ints",
            Self::cmpne_imm_float => "cmpne_imm_float",
            Self::cmpne_n_floats => "cmpne_n_floats",
            Self::cmpne_float => "cmpne_float",
            Self::cmpne_2_floats => "cmpne_2_floats",
            Self::cmpne_3_floats => "cmpne_3_floats",
            Self::cmpne_4_floats => "cmpne_4_floats",
            Self::cmpne_imm_int => "cmpne_imm_int",
            Self::cmpne_n_ints => "cmpne_n_ints",
            Self::cmpne_int => "cmpne_int",
            Self::cmpne_2_ints => "cmpne_2_ints",
            Self::cmpne_3_ints => "cmpne_3_ints",
            Self::cmpne_4_ints => "cmpne_4_ints",
            Self::trace_line => "trace_line",
            Self::trace_var => "trace_var",
            Self::trace_enter => "trace_enter",
            Self::trace_exit => "trace_exit",
            Self::trace_scope => "trace_scope",
            Self::label => "label",
            Self::invoke_shader => "invoke_shader",
            Self::invoke_color_filter => "invoke_color_filter",
            Self::invoke_blender => "invoke_blender",
            Self::invoke_to_linear_srgb => "invoke_to_linear_srgb",
            Self::invoke_from_linear_srgb => "invoke_from_linear_srgb",
            _ => "",
        }
    }

    #[inline]
    pub const fn is_single_slot_unary(self) -> bool {
        matches!(
            self,
            Self::acos_float
                | Self::asin_float
                | Self::atan_float
                | Self::cos_float
                | Self::exp_float
                | Self::exp2_float
                | Self::log_float
                | Self::log2_float
                | Self::sin_float
                | Self::sqrt_float
                | Self::tan_float
        )
    }

    #[inline]
    pub const fn is_multi_slot_unary(self) -> bool {
        matches!(
            self,
            Self::abs_int
                | Self::cast_to_float_from_int
                | Self::cast_to_float_from_uint
                | Self::cast_to_int_from_float
                | Self::cast_to_uint_from_float
                | Self::ceil_float
                | Self::floor_float
                | Self::invsqrt_float
        )
    }

    #[inline]
    pub const fn is_n_way_binary(self) -> bool {
        matches!(self, Self::atan2_n_floats | Self::pow_n_floats)
    }

    #[inline]
    pub const fn is_multi_slot_binary(self) -> bool {
        matches!(
            self,
            Self::add_n_floats
                | Self::add_n_ints
                | Self::sub_n_floats
                | Self::sub_n_ints
                | Self::mul_n_floats
                | Self::mul_n_ints
                | Self::div_n_floats
                | Self::div_n_ints
                | Self::div_n_uints
                | Self::bitwise_and_n_ints
                | Self::bitwise_or_n_ints
                | Self::bitwise_xor_n_ints
                | Self::mod_n_floats
                | Self::min_n_floats
                | Self::min_n_ints
                | Self::min_n_uints
                | Self::max_n_floats
                | Self::max_n_ints
                | Self::max_n_uints
                | Self::cmple_n_floats
                | Self::cmple_n_ints
                | Self::cmple_n_uints
                | Self::cmplt_n_floats
                | Self::cmplt_n_ints
                | Self::cmplt_n_uints
                | Self::cmpeq_n_floats
                | Self::cmpeq_n_ints
                | Self::cmpne_n_floats
                | Self::cmpne_n_ints
        )
    }

    #[inline]
    pub const fn is_immediate_binary(self) -> bool {
        matches!(
            self,
            Self::add_imm_float
                | Self::add_imm_int
                | Self::mul_imm_float
                | Self::mul_imm_int
                | Self::bitwise_and_imm_int
                | Self::bitwise_xor_imm_int
                | Self::min_imm_float
                | Self::max_imm_float
                | Self::cmple_imm_float
                | Self::cmple_imm_int
                | Self::cmple_imm_uint
                | Self::cmplt_imm_float
                | Self::cmplt_imm_int
                | Self::cmplt_imm_uint
                | Self::cmpeq_imm_float
                | Self::cmpeq_imm_int
                | Self::cmpne_imm_float
                | Self::cmpne_imm_int
        )
    }

    #[inline]
    pub const fn is_multi_slot_immediate_binary(self) -> bool {
        matches!(self, Self::bitwise_and_imm_int)
    }

    #[inline]
    pub const fn is_n_way_ternary(self) -> bool {
        matches!(self, Self::smoothstep_n_floats)
    }

    #[inline]
    pub const fn is_multi_slot_ternary(self) -> bool {
        matches!(self, Self::mix_n_floats | Self::mix_n_ints)
    }
}

/// Exact mirror of `SkSL::OperatorKind`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OperatorKind {
    PLUS = 0,
    MINUS = 1,
    STAR = 2,
    SLASH = 3,
    PERCENT = 4,
    SHL = 5,
    SHR = 6,
    LOGICALNOT = 7,
    LOGICALAND = 8,
    LOGICALOR = 9,
    LOGICALXOR = 10,
    BITWISENOT = 11,
    BITWISEAND = 12,
    BITWISEOR = 13,
    BITWISEXOR = 14,
    EQ = 15,
    EQEQ = 16,
    NEQ = 17,
    LT = 18,
    GT = 19,
    LTEQ = 20,
    GTEQ = 21,
    PLUSEQ = 22,
    MINUSEQ = 23,
    STAREQ = 24,
    SLASHEQ = 25,
    PERCENTEQ = 26,
    SHLEQ = 27,
    SHREQ = 28,
    BITWISEANDEQ = 29,
    BITWISEOREQ = 30,
    BITWISEXOREQ = 31,
    PLUSPLUS = 32,
    MINUSMINUS = 33,
    COMMA = 34,
}

impl OperatorKind {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::PLUS),
            1 => Some(Self::MINUS),
            2 => Some(Self::STAR),
            3 => Some(Self::SLASH),
            4 => Some(Self::PERCENT),
            5 => Some(Self::SHL),
            6 => Some(Self::SHR),
            7 => Some(Self::LOGICALNOT),
            8 => Some(Self::LOGICALAND),
            9 => Some(Self::LOGICALOR),
            10 => Some(Self::LOGICALXOR),
            11 => Some(Self::BITWISENOT),
            12 => Some(Self::BITWISEAND),
            13 => Some(Self::BITWISEOR),
            14 => Some(Self::BITWISEXOR),
            15 => Some(Self::EQ),
            16 => Some(Self::EQEQ),
            17 => Some(Self::NEQ),
            18 => Some(Self::LT),
            19 => Some(Self::GT),
            20 => Some(Self::LTEQ),
            21 => Some(Self::GTEQ),
            22 => Some(Self::PLUSEQ),
            23 => Some(Self::MINUSEQ),
            24 => Some(Self::STAREQ),
            25 => Some(Self::SLASHEQ),
            26 => Some(Self::PERCENTEQ),
            27 => Some(Self::SHLEQ),
            28 => Some(Self::SHREQ),
            29 => Some(Self::BITWISEANDEQ),
            30 => Some(Self::BITWISEOREQ),
            31 => Some(Self::BITWISEXOREQ),
            32 => Some(Self::PLUSPLUS),
            33 => Some(Self::MINUSMINUS),
            34 => Some(Self::COMMA),
            _ => None,
        }
    }

    #[inline]
    pub const fn is_assignment(self) -> bool {
        matches!(
            self,
            Self::EQ
                | Self::PLUSEQ
                | Self::MINUSEQ
                | Self::STAREQ
                | Self::SLASHEQ
                | Self::PERCENTEQ
                | Self::SHLEQ
                | Self::SHREQ
                | Self::BITWISEANDEQ
                | Self::BITWISEOREQ
                | Self::BITWISEXOREQ
        )
    }

    #[inline]
    pub const fn remove_assignment(self) -> Self {
        match self {
            Self::PLUSEQ => Self::PLUS,
            Self::MINUSEQ => Self::MINUS,
            Self::STAREQ => Self::STAR,
            Self::SLASHEQ => Self::SLASH,
            Self::PERCENTEQ => Self::PERCENT,
            Self::SHLEQ => Self::SHL,
            Self::SHREQ => Self::SHR,
            Self::BITWISEANDEQ => Self::BITWISEAND,
            Self::BITWISEOREQ => Self::BITWISEOR,
            Self::BITWISEXOREQ => Self::BITWISEXOR,
            other => other,
        }
    }
}

/// Exact mirror of `SkSL::Type::TypeKind`.
#[repr(i8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TypeKind {
    Array = 0,
    Atomic = 1,
    Generic = 2,
    Literal = 3,
    Matrix = 4,
    Other = 5,
    Sampler = 6,
    SeparateSampler = 7,
    Scalar = 8,
    Struct = 9,
    Texture = 10,
    Vector = 11,
    Void = 12,
    ColorFilter = 13,
    Shader = 14,
    Blender = 15,
}

impl TypeKind {
    pub const fn from_i8(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::Array),
            1 => Some(Self::Atomic),
            2 => Some(Self::Generic),
            3 => Some(Self::Literal),
            4 => Some(Self::Matrix),
            5 => Some(Self::Other),
            6 => Some(Self::Sampler),
            7 => Some(Self::SeparateSampler),
            8 => Some(Self::Scalar),
            9 => Some(Self::Struct),
            10 => Some(Self::Texture),
            11 => Some(Self::Vector),
            12 => Some(Self::Void),
            13 => Some(Self::ColorFilter),
            14 => Some(Self::Shader),
            15 => Some(Self::Blender),
            _ => None,
        }
    }

    #[inline]
    pub const fn is_effect_child(self) -> bool {
        matches!(self, Self::ColorFilter | Self::Shader | Self::Blender)
    }
}

/// Exact mirror of `SkSL::Type::NumberKind`.
#[repr(i8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NumberKind {
    Float = 0,
    Signed = 1,
    Unsigned = 2,
    Boolean = 3,
    Nonnumeric = 4,
}

impl NumberKind {
    pub const fn from_i8(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::Float),
            1 => Some(Self::Signed),
            2 => Some(Self::Unsigned),
            3 => Some(Self::Boolean),
            4 => Some(Self::Nonnumeric),
            _ => None,
        }
    }
}

/// Exact mirror of `SkSL::Block::Kind`.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlockKind {
    UnbracedBlock = 0,
    BracedScope = 1,
    CompoundStatement = 2,
}

impl BlockKind {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::UnbracedBlock),
            1 => Some(Self::BracedScope),
            2 => Some(Self::CompoundStatement),
            _ => None,
        }
    }
}

/// Exact mirror of `SkSL::Analysis::ReturnComplexity`.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ReturnComplexity {
    SingleSafeReturn = 0,
    ScopedReturns = 1,
    EarlyReturns = 2,
}

impl ReturnComplexity {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::SingleSafeReturn),
            1 => Some(Self::ScopedReturns),
            2 => Some(Self::EarlyReturns),
            _ => None,
        }
    }
}

/// Exact mirror of `SkSL::IntrinsicKind`.
#[repr(i8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IntrinsicKind {
    NotIntrinsic = -1,
    k_abs = 0,
    k_acosh = 1,
    k_acos = 2,
    k_all = 3,
    k_any = 4,
    k_asinh = 5,
    k_asin = 6,
    k_atanh = 7,
    k_atan = 8,
    k_atomicAdd = 9,
    k_atomicLoad = 10,
    k_atomicMax = 11,
    k_atomicMin = 12,
    k_atomicStore = 13,
    k_bitCount = 14,
    k_ceil = 15,
    k_clamp = 16,
    k_cosh = 17,
    k_cos = 18,
    k_cross = 19,
    k_degrees = 20,
    k_determinant = 21,
    k_dFdx = 22,
    k_dFdy = 23,
    k_distance = 24,
    k_dot = 25,
    k_equal = 26,
    k_eval = 27,
    k_exp2 = 28,
    k_exp = 29,
    k_faceforward = 30,
    k_findLSB = 31,
    k_findMSB = 32,
    k_floatBitsToInt = 33,
    k_floatBitsToUint = 34,
    k_floor = 35,
    k_fma = 36,
    k_fract = 37,
    k_frexp = 38,
    k_fromLinearSrgb = 39,
    k_fwidth = 40,
    k_greaterThanEqual = 41,
    k_greaterThan = 42,
    k_intBitsToFloat = 43,
    k_inversesqrt = 44,
    k_inverse = 45,
    k_isinf = 46,
    k_isnan = 47,
    k_ldexp = 48,
    k_length = 49,
    k_lessThanEqual = 50,
    k_lessThan = 51,
    k_log2 = 52,
    k_log = 53,
    k_matrixCompMult = 54,
    k_matrixInverse = 55,
    k_max = 56,
    k_min = 57,
    k_mix = 58,
    k_modf = 59,
    k_mod = 60,
    k_normalize = 61,
    k_notEqual = 62,
    k_not = 63,
    k_outerProduct = 64,
    k_packHalf2x16 = 65,
    k_packSnorm2x16 = 66,
    k_packSnorm4x8 = 67,
    k_packUnorm2x16 = 68,
    k_packUnorm4x8 = 69,
    k_pow = 70,
    k_radians = 71,
    k_reflect = 72,
    k_refract = 73,
    k_roundEven = 74,
    k_round = 75,
    k_sample = 76,
    k_sampleGrad = 77,
    k_sampleLod = 78,
    k_saturate = 79,
    k_sign = 80,
    k_sinh = 81,
    k_sin = 82,
    k_smoothstep = 83,
    k_sqrt = 84,
    k_step = 85,
    k_storageBarrier = 86,
    k_subgroupAdd = 87,
    k_subgroupAll = 88,
    k_subgroupAny = 89,
    k_subgroupBallot = 90,
    k_subgroupBroadcast = 91,
    k_subgroupBroadcastFirst = 92,
    k_subgroupExclusiveAdd = 93,
    k_subgroupInclusiveAdd = 94,
    k_subgroupMax = 95,
    k_subgroupMin = 96,
    k_subgroupShuffle = 97,
    k_subpassLoad = 98,
    k_tanh = 99,
    k_tan = 100,
    k_textureHeight = 101,
    k_textureRead = 102,
    k_textureSize = 103,
    k_textureWidth = 104,
    k_textureWrite = 105,
    k_toLinearSrgb = 106,
    k_transpose = 107,
    k_trunc = 108,
    k_uintBitsToFloat = 109,
    k_unpackHalf2x16 = 110,
    k_unpackSnorm2x16 = 111,
    k_unpackSnorm4x8 = 112,
    k_unpackUnorm2x16 = 113,
    k_unpackUnorm4x8 = 114,
    k_workgroupBarrier = 115,
    k_workgroupUniformLoad = 116,
}

impl IntrinsicKind {
    pub const fn from_i8(v: i8) -> Option<Self> {
        match v {
            -1 => Some(Self::NotIntrinsic),
            0 => Some(Self::k_abs),
            1 => Some(Self::k_acosh),
            2 => Some(Self::k_acos),
            3 => Some(Self::k_all),
            4 => Some(Self::k_any),
            5 => Some(Self::k_asinh),
            6 => Some(Self::k_asin),
            7 => Some(Self::k_atanh),
            8 => Some(Self::k_atan),
            9 => Some(Self::k_atomicAdd),
            10 => Some(Self::k_atomicLoad),
            11 => Some(Self::k_atomicMax),
            12 => Some(Self::k_atomicMin),
            13 => Some(Self::k_atomicStore),
            14 => Some(Self::k_bitCount),
            15 => Some(Self::k_ceil),
            16 => Some(Self::k_clamp),
            17 => Some(Self::k_cosh),
            18 => Some(Self::k_cos),
            19 => Some(Self::k_cross),
            20 => Some(Self::k_degrees),
            21 => Some(Self::k_determinant),
            22 => Some(Self::k_dFdx),
            23 => Some(Self::k_dFdy),
            24 => Some(Self::k_distance),
            25 => Some(Self::k_dot),
            26 => Some(Self::k_equal),
            27 => Some(Self::k_eval),
            28 => Some(Self::k_exp2),
            29 => Some(Self::k_exp),
            30 => Some(Self::k_faceforward),
            31 => Some(Self::k_findLSB),
            32 => Some(Self::k_findMSB),
            33 => Some(Self::k_floatBitsToInt),
            34 => Some(Self::k_floatBitsToUint),
            35 => Some(Self::k_floor),
            36 => Some(Self::k_fma),
            37 => Some(Self::k_fract),
            38 => Some(Self::k_frexp),
            39 => Some(Self::k_fromLinearSrgb),
            40 => Some(Self::k_fwidth),
            41 => Some(Self::k_greaterThanEqual),
            42 => Some(Self::k_greaterThan),
            43 => Some(Self::k_intBitsToFloat),
            44 => Some(Self::k_inversesqrt),
            45 => Some(Self::k_inverse),
            46 => Some(Self::k_isinf),
            47 => Some(Self::k_isnan),
            48 => Some(Self::k_ldexp),
            49 => Some(Self::k_length),
            50 => Some(Self::k_lessThanEqual),
            51 => Some(Self::k_lessThan),
            52 => Some(Self::k_log2),
            53 => Some(Self::k_log),
            54 => Some(Self::k_matrixCompMult),
            55 => Some(Self::k_matrixInverse),
            56 => Some(Self::k_max),
            57 => Some(Self::k_min),
            58 => Some(Self::k_mix),
            59 => Some(Self::k_modf),
            60 => Some(Self::k_mod),
            61 => Some(Self::k_normalize),
            62 => Some(Self::k_notEqual),
            63 => Some(Self::k_not),
            64 => Some(Self::k_outerProduct),
            65 => Some(Self::k_packHalf2x16),
            66 => Some(Self::k_packSnorm2x16),
            67 => Some(Self::k_packSnorm4x8),
            68 => Some(Self::k_packUnorm2x16),
            69 => Some(Self::k_packUnorm4x8),
            70 => Some(Self::k_pow),
            71 => Some(Self::k_radians),
            72 => Some(Self::k_reflect),
            73 => Some(Self::k_refract),
            74 => Some(Self::k_roundEven),
            75 => Some(Self::k_round),
            76 => Some(Self::k_sample),
            77 => Some(Self::k_sampleGrad),
            78 => Some(Self::k_sampleLod),
            79 => Some(Self::k_saturate),
            80 => Some(Self::k_sign),
            81 => Some(Self::k_sinh),
            82 => Some(Self::k_sin),
            83 => Some(Self::k_smoothstep),
            84 => Some(Self::k_sqrt),
            85 => Some(Self::k_step),
            86 => Some(Self::k_storageBarrier),
            87 => Some(Self::k_subgroupAdd),
            88 => Some(Self::k_subgroupAll),
            89 => Some(Self::k_subgroupAny),
            90 => Some(Self::k_subgroupBallot),
            91 => Some(Self::k_subgroupBroadcast),
            92 => Some(Self::k_subgroupBroadcastFirst),
            93 => Some(Self::k_subgroupExclusiveAdd),
            94 => Some(Self::k_subgroupInclusiveAdd),
            95 => Some(Self::k_subgroupMax),
            96 => Some(Self::k_subgroupMin),
            97 => Some(Self::k_subgroupShuffle),
            98 => Some(Self::k_subpassLoad),
            99 => Some(Self::k_tanh),
            100 => Some(Self::k_tan),
            101 => Some(Self::k_textureHeight),
            102 => Some(Self::k_textureRead),
            103 => Some(Self::k_textureSize),
            104 => Some(Self::k_textureWidth),
            105 => Some(Self::k_textureWrite),
            106 => Some(Self::k_toLinearSrgb),
            107 => Some(Self::k_transpose),
            108 => Some(Self::k_trunc),
            109 => Some(Self::k_uintBitsToFloat),
            110 => Some(Self::k_unpackHalf2x16),
            111 => Some(Self::k_unpackSnorm2x16),
            112 => Some(Self::k_unpackSnorm4x8),
            113 => Some(Self::k_unpackUnorm2x16),
            114 => Some(Self::k_unpackUnorm4x8),
            115 => Some(Self::k_workgroupBarrier),
            116 => Some(Self::k_workgroupUniformLoad),
            _ => None,
        }
    }
}

/// Converts an n-way binary op to its immediate-mode equivalent when possible.
/// Exact port of `convert_n_way_op_to_immediate` in `SkSLRasterPipelineBuilder.cpp`.
pub fn convert_n_way_op_to_immediate(op: BuilderOp, slots: i32, constant_value: &mut i32) -> BuilderOp {
    let imm_op = op.offset(-1);
    if imm_op.is_multi_slot_immediate_binary() {
        return imm_op;
    }

    if slots <= 2 {
        if imm_op.is_immediate_binary() {
            return imm_op;
        }
        match op {
            BuilderOp::sub_n_ints => {
                if *constant_value == i32::MIN {
                    return op;
                }
                *constant_value = -*constant_value;
                return BuilderOp::add_imm_int;
            }
            BuilderOp::sub_n_floats => {
                *constant_value = ((*constant_value as u32) ^ 0x8000_0000) as i32;
                return BuilderOp::add_imm_float;
            }
            _ => {}
        }
    }
    op
}

/// Exact port of `slot_ranges_overlap`.
#[inline]
pub const fn slot_ranges_overlap(x: SlotRange, y: SlotRange) -> bool {
    x.index < y.index + y.count && y.index < x.index + x.count
}

/// Exact port of `pack_nybbles` (packs up to 8 elements into nybbles in reverse order).
pub fn pack_nybbles(components: &[i8]) -> i32 {
    let mut packed: u32 = 0;
    for &c in components.iter().rev() {
        debug_assert!((0..=0xF).contains(&c));
        packed <<= 4;
        packed |= (c as u32) & 0xF;
    }
    packed as i32
}

/// Exact port of `unpack_nybbles_to_offsets` for `uint8_t[4]`.
pub fn unpack_nybbles_to_u8(mut components: u32, stride_n: usize) -> [u8; 4] {
    let mut offsets = [0u8; 4];
    let slot_bytes = stride_n * 4;
    for off in &mut offsets {
        *off = ((components & 0xF) as usize * slot_bytes) as u8;
        components >>= 4;
    }
    offsets
}

/// Exact port of `unpack_nybbles_to_offsets` for `uint16_t[4]`.
pub fn unpack_nybbles_to_u16_4(mut components: u32, stride_n: usize) -> [u16; 4] {
    let mut offsets = [0u16; 4];
    let slot_bytes = stride_n * 4;
    for off in &mut offsets {
        *off = ((components & 0xF) as usize * slot_bytes) as u16;
        components >>= 4;
    }
    offsets
}

/// Exact port of `unpack_nybbles_to_offsets` for `uint16_t[8]`.
pub fn unpack_nybbles_to_u16_8(mut components: u32, stride_n: usize) -> [u16; 8] {
    let mut offsets = [0u16; 8];
    let slot_bytes = stride_n * 4;
    for off in &mut offsets {
        *off = ((components & 0xF) as usize * slot_bytes) as u16;
        components >>= 4;
    }
    offsets
}

/// Exact port of `max_packed_nybble`.
pub fn max_packed_nybble(mut components: u32, num_components: usize) -> i32 {
    let mut largest = 0i32;
    for _ in 0..num_components {
        largest = largest.max((components & 0xF) as i32);
        components >>= 4;
    }
    largest
}

/// Exact port of `stack_usage(const Instruction&, SkSafeMath*)`.
/// Returns `None` on signed 32-bit integer overflow (matching `!safe`).
pub fn stack_usage_checked(inst: &Instruction) -> Option<i32> {
    match inst.op {
        BuilderOp::push_condition_mask
        | BuilderOp::push_loop_mask
        | BuilderOp::push_return_mask => Some(1),

        BuilderOp::push_src_rgba | BuilderOp::push_dst_rgba | BuilderOp::push_device_xy01 => {
            Some(4)
        }

        BuilderOp::push_immutable
        | BuilderOp::push_immutable_indirect
        | BuilderOp::push_constant
        | BuilderOp::push_slots
        | BuilderOp::push_slots_indirect
        | BuilderOp::push_uniform
        | BuilderOp::push_uniform_indirect
        | BuilderOp::push_clone
        | BuilderOp::push_clone_from_stack
        | BuilderOp::push_clone_indirect_from_stack
        | BuilderOp::pad_stack => Some(inst.imm_a),

        BuilderOp::pop_condition_mask
        | BuilderOp::pop_loop_mask
        | BuilderOp::pop_and_reenable_loop_mask
        | BuilderOp::pop_return_mask => Some(-1),

        BuilderOp::pop_src_rgba | BuilderOp::pop_dst_rgba => Some(-4),

        op if op.is_n_way_binary()
            || op.is_multi_slot_binary()
            || op == BuilderOp::discard_stack
            || op == BuilderOp::select =>
        {
            0i32.checked_sub(inst.imm_a)
        }

        op if op.is_n_way_ternary() || op.is_multi_slot_ternary() => (-2i32).checked_mul(inst.imm_a),

        BuilderOp::swizzle_1 => 1i32.checked_sub(inst.imm_a),
        BuilderOp::swizzle_2 => 2i32.checked_sub(inst.imm_a),
        BuilderOp::swizzle_3 => 3i32.checked_sub(inst.imm_a),
        BuilderOp::swizzle_4 => 4i32.checked_sub(inst.imm_a),

        BuilderOp::dot_2_floats => Some(-3),
        BuilderOp::dot_3_floats => Some(-5),
        BuilderOp::dot_4_floats => Some(-7),

        BuilderOp::refract_4_floats => Some(-5),

        BuilderOp::matrix_multiply_2
        | BuilderOp::matrix_multiply_3
        | BuilderOp::matrix_multiply_4 => {
            let lhs = inst.imm_a.checked_mul(inst.imm_b)?;
            let rhs = inst.imm_c.checked_mul(inst.imm_d)?;
            let sum = lhs.checked_add(rhs)?;
            0i32.checked_sub(sum)
        }

        BuilderOp::shuffle => inst.imm_b.checked_sub(inst.imm_a),

        _ => Some(0),
    }
}

/// Exact port of `SkChecksum::Mix(uint32_t)` (Murmur3 finalizer).
#[inline]
fn sk_checksum_mix(mut hash: u32) -> u32 {
    hash ^= hash >> 16;
    hash = hash.wrapping_mul(0x85eb_ca6b);
    hash ^= hash >> 13;
    hash = hash.wrapping_mul(0xc2b2_ae35);
    hash ^= hash >> 16;
    hash
}

/// Exact port of `skia_private::THashSet<Slot, SkGoodHash>` so immutable slot
/// deduplication iterates slots in the exact same order as C++ Skia.
#[derive(Clone, Debug, Default)]
pub struct SkSlotHashSet {
    count: usize,
    // Each entry is `(hash, value)` where `hash == 0` means empty.
    slots: Vec<(u32, Slot)>,
}

impl SkSlotHashSet {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn count(&self) -> usize {
        self.count
    }

    #[inline]
    fn hash_key(key: Slot) -> u32 {
        let h = sk_checksum_mix(key as u32);
        if h == 0 { 1 } else { h }
    }

    #[inline]
    fn prev_index(index: usize, cap: usize) -> usize {
        if index == 0 { cap - 1 } else { index - 1 }
    }

    pub fn add(&mut self, val: Slot) {
        if 4 * self.count >= 3 * self.slots.len() {
            let new_cap = if self.slots.is_empty() { 4 } else { self.slots.len() * 2 };
            self.resize(new_cap);
        }
        self.unchecked_set(val);
    }

    fn resize(&mut self, capacity: usize) {
        let old = std::mem::replace(&mut self.slots, vec![(0, 0); capacity]);
        self.count = 0;
        for (h, v) in old {
            if h != 0 {
                self.unchecked_set(v);
            }
        }
    }

    fn unchecked_set(&mut self, val: Slot) {
        let cap = self.slots.len();
        let hash = Self::hash_key(val);
        let mut index = (hash as usize) & (cap - 1);
        for _ in 0..cap {
            let (h, v) = self.slots[index];
            if h == 0 {
                self.slots[index] = (hash, val);
                self.count += 1;
                return;
            }
            if h == hash && v == val {
                self.slots[index] = (hash, val);
                return;
            }
            index = Self::prev_index(index, cap);
        }
        unreachable!("SkSlotHashSet table full");
    }

    pub fn contains(&self, key: Slot) -> bool {
        let cap = self.slots.len();
        if cap == 0 {
            return false;
        }
        let hash = Self::hash_key(key);
        let mut index = (hash as usize) & (cap - 1);
        for _ in 0..cap {
            let (h, v) = self.slots[index];
            if h == 0 {
                return false;
            }
            if h == hash && v == key {
                return true;
            }
            index = Self::prev_index(index, cap);
        }
        false
    }

    pub fn iter(&self) -> impl Iterator<Item = Slot> + '_ {
        self.slots.iter().filter_map(|&(h, v)| if h != 0 { Some(v) } else { None })
    }
}
