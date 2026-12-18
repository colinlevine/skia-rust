//! Bit-exact `highp` blend modes matching `src/opts/SkRasterPipeline_opts.h` lines 2530–2713.

use crate::math::{inv_f, mad, max_f, min_f, nmad, sqrt_f, two_f};
use crate::memory::HighpMemory;
use crate::ops::HIGHP_N;

#[inline(always)]
fn apply_all4(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
    f: impl Fn(f32, f32, f32, f32) -> f32,
) {
    for i in 0..HIGHP_N {
        let sa = a[i];
        let d_a = da[i];
        r[i] = f(r[i], dr[i], sa, d_a);
        g[i] = f(g[i], dg[i], sa, d_a);
        b[i] = f(b[i], db[i], sa, d_a);
        a[i] = f(sa, d_a, sa, d_a);
    }
}

#[inline(always)]
fn apply_rgb_srcover_a(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
    f: impl Fn(f32, f32, f32, f32) -> f32,
) {
    for i in 0..HIGHP_N {
        let sa = a[i];
        let d_a = da[i];
        r[i] = f(r[i], dr[i], sa, d_a);
        g[i] = f(g[i], dg[i], sa, d_a);
        b[i] = f(b[i], db[i], sa, d_a);
        a[i] = mad(d_a, inv_f(sa), sa);
    }
}

// ============================================================================
// Separable all-4-channel blend modes
// ============================================================================

#[inline(always)]
pub fn clear(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
) {
    *r = [0.0; HIGHP_N];
    *g = [0.0; HIGHP_N];
    *b = [0.0; HIGHP_N];
    *a = [0.0; HIGHP_N];
}

#[inline(always)]
pub fn srcatop(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        mad(s, d_a, d * inv_f(sa))
    });
}

#[inline(always)]
pub fn dstatop(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        mad(d, sa, s * inv_f(d_a))
    });
}

#[inline(always)]
pub fn srcin(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, _, _, d_a| s * d_a);
}

#[inline(always)]
pub fn dstin(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |_, d, sa, _| d * sa);
}

#[inline(always)]
pub fn srcout(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, _, _, d_a| s * inv_f(d_a));
}

#[inline(always)]
pub fn dstout(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |_, d, sa, _| d * inv_f(sa));
}

#[inline(always)]
pub fn srcover(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, d, sa, _| {
        mad(d, inv_f(sa), s)
    });
}

#[inline(always)]
pub fn dstover(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, d, _, d_a| {
        mad(s, inv_f(d_a), d)
    });
}

#[inline(always)]
pub fn modulate(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, d, _, _| s * d);
}

#[inline(always)]
pub fn multiply(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        mad(s, d, mad(s, inv_f(d_a), d * inv_f(sa)))
    });
}

#[inline(always)]
pub fn plus(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, d, _, _| min_f(s + d, 1.0));
}

#[inline(always)]
pub fn screen(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, d, _, _| nmad(s, d, s + d));
}

#[inline(always)]
pub fn xor(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        mad(s, inv_f(d_a), d * inv_f(sa))
    });
}

// ============================================================================
// Separable RGB + srcover-alpha blend modes
// ============================================================================

#[inline(always)]
pub fn darken(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_rgb_srcover_a(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        s + d - max_f(s * d_a, d * sa)
    });
}

#[inline(always)]
pub fn lighten(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_rgb_srcover_a(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        s + d - min_f(s * d_a, d * sa)
    });
}

#[inline(always)]
pub fn difference(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_rgb_srcover_a(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        s + d - two_f(min_f(s * d_a, d * sa))
    });
}

#[inline(always)]
pub fn exclusion(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_rgb_srcover_a(r, g, b, a, dr, dg, db, da, |s, d, _, _| {
        s + d - two_f(s * d)
    });
}

#[inline(always)]
fn colorburn_ch(s: f32, d: f32, sa: f32, d_a: f32, rcp_s: f32) -> f32 {
    if d == d_a {
        d + s * inv_f(d_a)
    } else if s == 0.0 {
        d * inv_f(sa)
    } else {
        sa * (d_a - min_f(d_a, (d_a - d) * sa * rcp_s)) + s * inv_f(d_a) + d * inv_f(sa)
    }
}

#[inline(always)]
pub fn colorburn<M: HighpMemory>(
    mem: &M,
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    let rcp_r = mem.rcp_fast_8(*r);
    let rcp_g = mem.rcp_fast_8(*g);
    let rcp_b = mem.rcp_fast_8(*b);
    for i in 0..HIGHP_N {
        let sa = a[i];
        let d_a = da[i];
        r[i] = colorburn_ch(r[i], dr[i], sa, d_a, rcp_r[i]);
        g[i] = colorburn_ch(g[i], dg[i], sa, d_a, rcp_g[i]);
        b[i] = colorburn_ch(b[i], db[i], sa, d_a, rcp_b[i]);
        a[i] = mad(d_a, inv_f(sa), sa);
    }
}

#[inline(always)]
fn colordodge_ch(s: f32, d: f32, sa: f32, d_a: f32, rcp_sa_minus_s: f32) -> f32 {
    if d == 0.0 {
        s * inv_f(d_a)
    } else if s == sa {
        s + d * inv_f(sa)
    } else {
        sa * min_f(d_a, (d * sa) * rcp_sa_minus_s) + s * inv_f(d_a) + d * inv_f(sa)
    }
}

#[inline(always)]
pub fn colordodge<M: HighpMemory>(
    mem: &M,
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    let mut sr = [0.0f32; HIGHP_N];
    let mut sg = [0.0f32; HIGHP_N];
    let mut sb = [0.0f32; HIGHP_N];
    for i in 0..HIGHP_N {
        sr[i] = a[i] - r[i];
        sg[i] = a[i] - g[i];
        sb[i] = a[i] - b[i];
    }
    let rcp_r = mem.rcp_fast_8(sr);
    let rcp_g = mem.rcp_fast_8(sg);
    let rcp_b = mem.rcp_fast_8(sb);
    for i in 0..HIGHP_N {
        let sa = a[i];
        let d_a = da[i];
        r[i] = colordodge_ch(r[i], dr[i], sa, d_a, rcp_r[i]);
        g[i] = colordodge_ch(g[i], dg[i], sa, d_a, rcp_g[i]);
        b[i] = colordodge_ch(b[i], db[i], sa, d_a, rcp_b[i]);
        a[i] = mad(d_a, inv_f(sa), sa);
    }
}

#[inline(always)]
pub fn hardlight(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_rgb_srcover_a(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        let mid = if two_f(s) <= sa {
            two_f(s * d)
        } else {
            sa * d_a - two_f((d_a - d) * (sa - s))
        };
        s * inv_f(d_a) + d * inv_f(sa) + mid
    });
}

#[inline(always)]
pub fn overlay(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_rgb_srcover_a(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        let mid = if two_f(d) <= d_a {
            two_f(s * d)
        } else {
            sa * d_a - two_f((d_a - d) * (sa - s))
        };
        s * inv_f(d_a) + d * inv_f(sa) + mid
    });
}

#[inline(always)]
pub fn softlight(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_rgb_srcover_a(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        let m = if d_a > 0.0 { d / d_a } else { 0.0 };
        let s2 = two_f(s);
        let m4 = two_f(two_f(m));
        let dark_src = d * (sa + (s2 - sa) * (1.0 - m));
        let dark_dst = (m4 * m4 + m4) * (m - 1.0) + 7.0 * m;
        let lite_dst = sqrt_f(m) - m;
        let lite_src =
            d * sa + d_a * (s2 - sa) * if two_f(two_f(d)) <= d_a { dark_dst } else { lite_dst };
        s * inv_f(d_a) + d * inv_f(sa) + if s2 <= sa { dark_src } else { lite_src }
    });
}

// ============================================================================
// Non-separable HSL blend modes (hue, saturation, color, luminosity)
// ============================================================================

#[inline(always)]
fn sat(r: f32, g: f32, b: f32) -> f32 {
    max_f(r, max_f(g, b)) - min_f(r, min_f(g, b))
}

#[inline(always)]
fn lum(r: f32, g: f32, b: f32) -> f32 {
    mad(r, 0.30, mad(g, 0.59, b * 0.11))
}

#[inline(always)]
fn set_sat_8<M: HighpMemory>(
    mem: &M,
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    s: &[f32; HIGHP_N],
) {
    let mut mn = [0.0f32; HIGHP_N];
    let mut cur_sat = [0.0f32; HIGHP_N];
    for i in 0..HIGHP_N {
        mn[i] = min_f(r[i], min_f(g[i], b[i]));
        let mx = max_f(r[i], max_f(g[i], b[i]));
        cur_sat[i] = mx - mn[i];
    }
    let rcp_sat = mem.rcp_fast_8(cur_sat);
    for i in 0..HIGHP_N {
        let scale = if cur_sat[i] == 0.0 {
            0.0
        } else {
            s[i] * rcp_sat[i]
        };
        r[i] = (r[i] - mn[i]) * scale;
        g[i] = (g[i] - mn[i]) * scale;
        b[i] = (b[i] - mn[i]) * scale;
    }
}

#[inline(always)]
fn set_lum_8(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    l: &[f32; HIGHP_N],
) {
    for i in 0..HIGHP_N {
        let diff = l[i] - lum(r[i], g[i], b[i]);
        r[i] += diff;
        g[i] += diff;
        b[i] += diff;
    }
}

#[inline(always)]
fn clip_channel(
    mut c: f32,
    l: f32,
    clip_low: bool,
    clip_high: bool,
    mn_scale: f32,
    mx_scale: f32,
) -> f32 {
    if clip_low {
        c = mad(mn_scale, c - l, l);
    }
    if clip_high {
        c = mad(mx_scale, c - l, l);
    }
    max_f(c, 0.0)
}

#[inline(always)]
fn clip_color_8<M: HighpMemory>(
    mem: &M,
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &[f32; HIGHP_N],
) {
    let mut mn = [0.0f32; HIGHP_N];
    let mut mx = [0.0f32; HIGHP_N];
    let mut l = [0.0f32; HIGHP_N];
    let mut d_mn = [0.0f32; HIGHP_N];
    let mut d_mx = [0.0f32; HIGHP_N];
    for i in 0..HIGHP_N {
        mn[i] = min_f(r[i], min_f(g[i], b[i]));
        mx[i] = max_f(r[i], max_f(g[i], b[i]));
        l[i] = lum(r[i], g[i], b[i]);
        d_mn[i] = l[i] - mn[i];
        d_mx[i] = mx[i] - l[i];
    }
    let rcp_mn = mem.rcp_fast_8(d_mn);
    let rcp_mx = mem.rcp_fast_8(d_mx);
    for i in 0..HIGHP_N {
        let mn_scale = l[i] * rcp_mn[i];
        let mx_scale = (a[i] - l[i]) * rcp_mx[i];
        let clip_low = mn[i] < 0.0 && l[i] != mn[i];
        let clip_high = mx[i] > a[i] && l[i] != mx[i];
        r[i] = clip_channel(r[i], l[i], clip_low, clip_high, mn_scale, mx_scale);
        g[i] = clip_channel(g[i], l[i], clip_low, clip_high, mn_scale, mx_scale);
        b[i] = clip_channel(b[i], l[i], clip_low, clip_high, mn_scale, mx_scale);
    }
}

#[inline(always)]
fn finish_hsl_blend(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
    cr: &[f32; HIGHP_N],
    cg: &[f32; HIGHP_N],
    cb: &[f32; HIGHP_N],
) {
    for i in 0..HIGHP_N {
        let sa = a[i];
        let d_a = da[i];
        r[i] = mad(r[i], inv_f(d_a), mad(dr[i], inv_f(sa), cr[i]));
        g[i] = mad(g[i], inv_f(d_a), mad(dg[i], inv_f(sa), cg[i]));
        b[i] = mad(b[i], inv_f(d_a), mad(db[i], inv_f(sa), cb[i]));
        a[i] = sa + nmad(sa, d_a, d_a);
    }
}

#[inline(always)]
pub fn hue<M: HighpMemory>(
    mem: &M,
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    let mut cr = [0.0f32; HIGHP_N];
    let mut cg = [0.0f32; HIGHP_N];
    let mut cb = [0.0f32; HIGHP_N];
    let mut target_s = [0.0f32; HIGHP_N];
    let mut target_l = [0.0f32; HIGHP_N];
    let mut sa_da = [0.0f32; HIGHP_N];
    for i in 0..HIGHP_N {
        let sa = a[i];
        cr[i] = r[i] * sa;
        cg[i] = g[i] * sa;
        cb[i] = b[i] * sa;
        target_s[i] = sat(dr[i], dg[i], db[i]) * sa;
        target_l[i] = lum(dr[i], dg[i], db[i]) * sa;
        sa_da[i] = sa * da[i];
    }
    set_sat_8(mem, &mut cr, &mut cg, &mut cb, &target_s);
    set_lum_8(&mut cr, &mut cg, &mut cb, &target_l);
    clip_color_8(mem, &mut cr, &mut cg, &mut cb, &sa_da);
    finish_hsl_blend(r, g, b, a, dr, dg, db, da, &cr, &cg, &cb);
}

#[inline(always)]
pub fn saturation<M: HighpMemory>(
    mem: &M,
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    let mut cr = [0.0f32; HIGHP_N];
    let mut cg = [0.0f32; HIGHP_N];
    let mut cb = [0.0f32; HIGHP_N];
    let mut target_s = [0.0f32; HIGHP_N];
    let mut target_l = [0.0f32; HIGHP_N];
    let mut sa_da = [0.0f32; HIGHP_N];
    for i in 0..HIGHP_N {
        let sa = a[i];
        let d_a = da[i];
        cr[i] = dr[i] * sa;
        cg[i] = dg[i] * sa;
        cb[i] = db[i] * sa;
        target_s[i] = sat(r[i], g[i], b[i]) * d_a;
        target_l[i] = lum(dr[i], dg[i], db[i]) * sa;
        sa_da[i] = sa * d_a;
    }
    set_sat_8(mem, &mut cr, &mut cg, &mut cb, &target_s);
    set_lum_8(&mut cr, &mut cg, &mut cb, &target_l);
    clip_color_8(mem, &mut cr, &mut cg, &mut cb, &sa_da);
    finish_hsl_blend(r, g, b, a, dr, dg, db, da, &cr, &cg, &cb);
}

#[inline(always)]
pub fn color<M: HighpMemory>(
    mem: &M,
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    let mut cr = [0.0f32; HIGHP_N];
    let mut cg = [0.0f32; HIGHP_N];
    let mut cb = [0.0f32; HIGHP_N];
    let mut target_l = [0.0f32; HIGHP_N];
    let mut sa_da = [0.0f32; HIGHP_N];
    for i in 0..HIGHP_N {
        let sa = a[i];
        let d_a = da[i];
        cr[i] = r[i] * d_a;
        cg[i] = g[i] * d_a;
        cb[i] = b[i] * d_a;
        target_l[i] = lum(dr[i], dg[i], db[i]) * sa;
        sa_da[i] = sa * d_a;
    }
    set_lum_8(&mut cr, &mut cg, &mut cb, &target_l);
    clip_color_8(mem, &mut cr, &mut cg, &mut cb, &sa_da);
    finish_hsl_blend(r, g, b, a, dr, dg, db, da, &cr, &cg, &cb);
}

#[inline(always)]
pub fn luminosity<M: HighpMemory>(
    mem: &M,
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    let mut cr = [0.0f32; HIGHP_N];
    let mut cg = [0.0f32; HIGHP_N];
    let mut cb = [0.0f32; HIGHP_N];
    let mut target_l = [0.0f32; HIGHP_N];
    let mut sa_da = [0.0f32; HIGHP_N];
    for i in 0..HIGHP_N {
        let sa = a[i];
        let d_a = da[i];
        cr[i] = dr[i] * sa;
        cg[i] = dg[i] * sa;
        cb[i] = db[i] * sa;
        target_l[i] = lum(r[i], g[i], b[i]) * d_a;
        sa_da[i] = sa * d_a;
    }
    set_lum_8(&mut cr, &mut cg, &mut cb, &target_l);
    clip_color_8(mem, &mut cr, &mut cg, &mut cb, &sa_da);
    finish_hsl_blend(r, g, b, a, dr, dg, db, da, &cr, &cg, &cb);
}
