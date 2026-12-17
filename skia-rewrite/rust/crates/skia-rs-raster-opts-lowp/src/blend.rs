//! All 20 `lowp` Porter-Duff and separable blend modes matching
//! `src/opts/SkRasterPipeline_opts.h` lines 6377–6447 bit-for-bit.

use crate::math::{div255, div255_accurate, inv};
use crate::ops::LOWP_N;
use crate::pipeline::LowpRegs;

macro_rules! blend_mode_4ch {
    ($fn_name:ident, $ch_fn:ident, |$s:ident, $d:ident, $sa:ident, $da:ident| $body:expr) => {
        #[inline(always)]
        pub const fn $ch_fn($s: u16, $d: u16, $sa: u16, $da: u16) -> u16 {
            $body
        }

        #[inline(always)]
        pub fn $fn_name(regs: &mut LowpRegs) {
            for i in 0..LOWP_N {
                let sa = regs.a[i];
                let da = regs.da[i];
                regs.r[i] = $ch_fn(regs.r[i], regs.dr[i], sa, da);
                regs.g[i] = $ch_fn(regs.g[i], regs.dg[i], sa, da);
                regs.b[i] = $ch_fn(regs.b[i], regs.db[i], sa, da);
                regs.a[i] = $ch_fn(sa, da, sa, da);
            }
        }
    };
}

macro_rules! blend_mode_color_srcover_a {
    ($fn_name:ident, $ch_fn:ident, |$s:ident, $d:ident, $sa:ident, $da:ident| $body:expr) => {
        #[inline(always)]
        pub const fn $ch_fn($s: u16, $d: u16, $sa: u16, $da: u16) -> u16 {
            $body
        }

        #[inline(always)]
        pub fn $fn_name(regs: &mut LowpRegs) {
            for i in 0..LOWP_N {
                let sa = regs.a[i];
                let da = regs.da[i];
                regs.r[i] = $ch_fn(regs.r[i], regs.dr[i], sa, da);
                regs.g[i] = $ch_fn(regs.g[i], regs.dg[i], sa, da);
                regs.b[i] = $ch_fn(regs.b[i], regs.db[i], sa, da);
                regs.a[i] = sa.wrapping_add(div255(da.wrapping_mul(inv(sa))));
            }
        }
    };
}

blend_mode_4ch!(blend_clear, clear_channel, |_s, _d, _sa, _da| 0);

blend_mode_4ch!(blend_srcatop, srcatop_channel, |s, d, sa, da| {
    div255(s.wrapping_mul(da).wrapping_add(d.wrapping_mul(inv(sa))))
});

blend_mode_4ch!(blend_dstatop, dstatop_channel, |s, d, sa, da| {
    div255(d.wrapping_mul(sa).wrapping_add(s.wrapping_mul(inv(da))))
});

blend_mode_4ch!(blend_srcin, srcin_channel, |s, _d, _sa, da| {
    div255_accurate(s.wrapping_mul(da))
});

blend_mode_4ch!(blend_dstin, dstin_channel, |_s, d, sa, _da| {
    div255_accurate(d.wrapping_mul(sa))
});

blend_mode_4ch!(blend_srcout, srcout_channel, |s, _d, _sa, da| {
    div255_accurate(s.wrapping_mul(inv(da)))
});

blend_mode_4ch!(blend_dstout, dstout_channel, |_s, d, sa, _da| {
    div255_accurate(d.wrapping_mul(inv(sa)))
});

blend_mode_4ch!(blend_srcover, srcover_channel, |s, d, sa, _da| {
    s.wrapping_add(div255_accurate(d.wrapping_mul(inv(sa))))
});

blend_mode_4ch!(blend_dstover, dstover_channel, |s, d, _sa, da| {
    d.wrapping_add(div255_accurate(s.wrapping_mul(inv(da))))
});

blend_mode_4ch!(blend_modulate, modulate_channel, |s, d, _sa, _da| {
    div255_accurate(s.wrapping_mul(d))
});

blend_mode_4ch!(blend_multiply, multiply_channel, |s, d, sa, da| {
    div255(
        s.wrapping_mul(inv(da))
            .wrapping_add(d.wrapping_mul(inv(sa)))
            .wrapping_add(s.wrapping_mul(d)),
    )
});

blend_mode_4ch!(blend_plus, plus_channel, |s, d, _sa, _da| {
    let sum = s.wrapping_add(d);
    if sum < 255 {
        sum
    } else {
        255
    }
});

blend_mode_4ch!(blend_screen, screen_channel, |s, d, _sa, _da| {
    s.wrapping_add(d)
        .wrapping_sub(div255_accurate(s.wrapping_mul(d)))
});

blend_mode_4ch!(blend_xor, xor_channel, |s, d, sa, da| {
    div255(
        s.wrapping_mul(inv(da))
            .wrapping_add(d.wrapping_mul(inv(sa))),
    )
});

blend_mode_color_srcover_a!(blend_darken, darken_channel, |s, d, sa, da| {
    let sda = s.wrapping_mul(da);
    let dsa = d.wrapping_mul(sa);
    let m = if sda > dsa { sda } else { dsa };
    s.wrapping_add(d).wrapping_sub(div255(m))
});

blend_mode_color_srcover_a!(blend_lighten, lighten_channel, |s, d, sa, da| {
    let sda = s.wrapping_mul(da);
    let dsa = d.wrapping_mul(sa);
    let m = if sda < dsa { sda } else { dsa };
    s.wrapping_add(d).wrapping_sub(div255(m))
});

blend_mode_color_srcover_a!(blend_difference, difference_channel, |s, d, sa, da| {
    let sda = s.wrapping_mul(da);
    let dsa = d.wrapping_mul(sa);
    let m = if sda < dsa { sda } else { dsa };
    s.wrapping_add(d).wrapping_sub(div255(m).wrapping_mul(2))
});

blend_mode_color_srcover_a!(blend_exclusion, exclusion_channel, |s, d, _sa, _da| {
    s.wrapping_add(d)
        .wrapping_sub(div255(s.wrapping_mul(d)).wrapping_mul(2))
});

blend_mode_color_srcover_a!(blend_hardlight, hardlight_channel, |s, d, sa, da| {
    let term = if s.wrapping_mul(2) <= sa {
        s.wrapping_mul(2).wrapping_mul(d)
    } else {
        sa.wrapping_mul(da).wrapping_sub(
            sa.wrapping_sub(s)
                .wrapping_mul(2)
                .wrapping_mul(da.wrapping_sub(d)),
        )
    };
    div255(
        s.wrapping_mul(inv(da))
            .wrapping_add(d.wrapping_mul(inv(sa)))
            .wrapping_add(term),
    )
});

blend_mode_color_srcover_a!(blend_overlay, overlay_channel, |s, d, sa, da| {
    let term = if d.wrapping_mul(2) <= da {
        s.wrapping_mul(2).wrapping_mul(d)
    } else {
        sa.wrapping_mul(da).wrapping_sub(
            sa.wrapping_sub(s)
                .wrapping_mul(2)
                .wrapping_mul(da.wrapping_sub(d)),
        )
    };
    div255(
        s.wrapping_mul(inv(da))
            .wrapping_add(d.wrapping_mul(inv(sa)))
            .wrapping_add(term),
    )
});
