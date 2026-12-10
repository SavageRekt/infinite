//! The console's audio DSP (`chad.dll`): streams that convolve blocks of
//! float samples with an impulse response (reverb), or run other block
//! transforms, on a coprocessor.
//!
//! A title connects once with a memory block for the DSP, activates
//! streams, and submits one command per block (gains, an input and an
//! output buffer). Activation hands back a status block whose second word is
//! the ticket of the last completed command and whose fourth is its result;
//! the title checks it one block later and treats a late command as an
//! overrun. Commands complete when submitted here.
//!
//! Mono convolutions of 1024-frame blocks are computed on the CPU ([`conv`]):
//! the only streams the title activates (one wet-only convolution on each
//! channel of its two reverb submixes; four 256-frame mixer blocks make one
//! command, gains 1 and 1, input and output apart). The impulse response is
//! the title's wave asset as stored, in the coprocessor's own layout:
//! 2048-float partitions of interleaved complex bins (a last partition
//! starting with the word 0xFFFFACE1 is a marker, not response), convolved
//! with a ring of the input blocks' spectra. The title's code computes no
//! transform, so the layout is read off the assets, not off the code.
// shortcut: stereo and 512-frame convolutions, and the other block
// transforms, are not computed (the title activates none); their outputs
// are zeros. A command is computed where it is submitted, on the title's
// mixer thread.
#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::c_void;
use std::sync::Mutex;

use super::xasync::E_INVALIDARG;
use super::xgameruntime::{HRESULT, S_OK};
use crate::{HleModule, hle_export};

const E_POINTER: HRESULT = 0x8000_4003_u32 as i32;
const E_OUTOFMEMORY: HRESULT = 0x8007_000E_u32 as i32;

const CONVOLUTION: u32 = 1;
/// Option bits that need a stereo stream, and one convolution refuses.
const STEREO_OPTIONS: u32 = 2 | 8;
const NOT_FOR_CONVOLUTION: u32 = 4;

pub struct Dsp {
    max_streams: u32,
    active: Mutex<u32>,
}

/// What activation describes.
#[repr(C, packed)]
pub struct StreamDesc {
    kind: u32,
    options: u32,
    frames: u32,
    channels: u32,
    ir_floats: u32,
    ir: *const f32,
}

/// The status block a stream's owner polls.
#[repr(C)]
pub struct Status {
    submitted: u32,
    completed: u32,
    reserved: u32,
    result: HRESULT,
}

pub struct Stream {
    dsp: *mut Dsp,
    frames: u32,
    channels: u32,
    status: Box<Status>,
    /// A mono convolution of 1024-frame blocks, computed here ([`conv`]);
    /// `None` for every other stream, whose output is silence.
    conv: Option<conv::Convolver>,
}

/// CPU convolution of mono 1024-frame blocks with a partitioned
/// frequency-domain impulse response.
///
/// The response's layout is that of a 2048-point transform of real samples
/// (bins 0..1024). The same numbers are computed here with one 1024-point
/// complex transform each way, the real samples packed two to a point and
/// split or merged around it, instead of the 2048-point complex transforms of
/// zero imaginary parts the first engine ran (kept in the tests as the
/// reference): half the butterflies and no work on the zero half. The
/// spectra are kept as separate real and imaginary arrays so the per-bin sums
/// over the partitions run as plain vector loops.
pub mod conv {
    use std::sync::OnceLock;

    /// Frames in one block.
    pub const BLOCK: usize = 1024;
    /// The response layout's transform size, and the floats in one impulse
    /// response partition (bins 0..1024, interleaved re/im).
    const N: usize = 2 * BLOCK;
    /// The complex transform's size, and the bins kept per spectrum.
    const M: usize = BLOCK;
    /// The first word of a trailing partition that is not response.
    const MARKER: u32 = 0xFFFF_ACE1;

    struct Tables {
        /// Per butterfly stage of half size `h` (1, 2, 4 .. M/2), at `h - 1`:
        /// cos and sin of 2πj/(2h) for j in 0..h, contiguous.
        stage_cos: Vec<f32>,
        stage_sin: Vec<f32>,
        reversed: Vec<u32>,
        /// cos and sin of 2πk/N for k in 0..M: the split and merge twiddles.
        split_cos: Vec<f32>,
        split_sin: Vec<f32>,
    }

    fn tables() -> &'static Tables {
        static TABLES: OnceLock<Tables> = OnceLock::new();
        TABLES.get_or_init(|| {
            let bits = M.trailing_zeros();
            let mut stage_cos = Vec::with_capacity(M);
            let mut stage_sin = Vec::with_capacity(M);
            let mut h = 1;
            while h < M {
                for j in 0..h {
                    // The angle as the first engine took it, 2πk/N with k = j·N/(2h).
                    let a = 2.0 * std::f64::consts::PI * (j * (N / (2 * h))) as f64 / N as f64;
                    stage_cos.push(a.cos() as f32);
                    stage_sin.push(a.sin() as f32);
                }
                h *= 2;
            }
            let split = |f: fn(f64) -> f64| -> Vec<f32> {
                (0..M).map(|k| f(2.0 * std::f64::consts::PI * k as f64 / N as f64) as f32).collect()
            };
            Tables {
                stage_cos,
                stage_sin,
                reversed: (0..M as u32).map(|i| i.reverse_bits() >> (32 - bits)).collect(),
                split_cos: split(f64::cos),
                split_sin: split(f64::sin),
            }
        })
    }

    impl Tables {
        /// In place, unnormalized, M points: forward with e^(-2πi kn/M),
        /// inverse with e^(+2πi kn/M).
        fn fft(&self, re: &mut [f32], im: &mut [f32], inverse: bool) {
            let (re, im) = (&mut re[..M], &mut im[..M]);
            for i in 0..M {
                let j = self.reversed[i] as usize;
                if i < j {
                    re.swap(i, j);
                    im.swap(i, j);
                }
            }
            let sign = if inverse { 1.0f32 } else { -1.0 };
            let mut h = 1;
            while h < M {
                let c = &self.stage_cos[h - 1..2 * h - 1];
                let s = &self.stage_sin[h - 1..2 * h - 1];
                for (re, im) in re.chunks_exact_mut(2 * h).zip(im.chunks_exact_mut(2 * h)) {
                    let (ar, br) = re.split_at_mut(h);
                    let (ai, bi) = im.split_at_mut(h);
                    for j in 0..h {
                        let (wr, wi) = (c[j], sign * s[j]);
                        let tr = br[j] * wr - bi[j] * wi;
                        let ti = br[j] * wi + bi[j] * wr;
                        let (xr, xi) = (ar[j], ai[j]);
                        ar[j] = xr + tr;
                        ai[j] = xi + ti;
                        br[j] = xr - tr;
                        bi[j] = xi - ti;
                    }
                }
                h *= 2;
            }
        }
    }

    pub struct Convolver {
        /// The response's partitions, `M` bins each, real and imaginary parts.
        ir_re: Vec<f32>,
        ir_im: Vec<f32>,
        /// The last `partitions` input spectra (`M` bins each), the newest at
        /// `pos`.
        ring_re: Vec<f32>,
        ring_im: Vec<f32>,
        pos: usize,
        partitions: usize,
        zr: Vec<f32>,
        zi: Vec<f32>,
        acc_re: Vec<f32>,
        acc_im: Vec<f32>,
    }

    impl Convolver {
        /// From the title's impulse response; `None` if it holds no whole
        /// partition of response.
        pub fn new(ir: &[f32]) -> Option<Self> {
            let mut partitions = ir.len() / N;
            if partitions > 0 && ir[(partitions - 1) * N].to_bits() == MARKER {
                partitions -= 1;
            }
            (partitions > 0).then(|| {
                let ir = &ir[..partitions * N];
                Self {
                    ir_re: ir.iter().step_by(2).copied().collect(),
                    ir_im: ir.iter().skip(1).step_by(2).copied().collect(),
                    ring_re: vec![0.0; partitions * M],
                    ring_im: vec![0.0; partitions * M],
                    pos: 0,
                    partitions,
                    zr: vec![0.0; M],
                    zi: vec![0.0; M],
                    acc_re: vec![0.0; M],
                    acc_im: vec![0.0; M],
                }
            })
        }

        /// One block: `output` is the convolution's newest 1024 samples,
        /// scaled by the gain ramping from `gains[0]` to `gains[1]`.
        pub fn process(&mut self, input: &[f32; BLOCK], gains: [f32; 2], output: &mut [f32]) {
            let t = tables();
            let (zr, zi) = (&mut self.zr[..], &mut self.zi[..]);

            // The block's spectrum: the 2048 real samples (the block, then
            // zeros) as 1024 complex points, transformed, then split into
            // bins 0..1024 of the real transform.
            for (m, pair) in input.chunks_exact(2).enumerate() {
                zr[m] = pair[0];
                zi[m] = pair[1];
            }
            zr[BLOCK / 2..].fill(0.0);
            zi[BLOCK / 2..].fill(0.0);
            t.fft(zr, zi, false);
            let slot_re = &mut self.ring_re[self.pos * M..][..M];
            let slot_im = &mut self.ring_im[self.pos * M..][..M];
            for k in 0..M {
                let mk = (M - k) & (M - 1);
                // Z[k] and conj(Z[M-k]).
                let (ar, ai, br, bi) = (zr[k], zi[k], zr[mk], -zi[mk]);
                // E = (Z[k] + conj Z[M-k]) / 2, O = (Z[k] - conj Z[M-k]) / 2i.
                let (er, ei) = (0.5 * (ar + br), 0.5 * (ai + bi));
                let (or, oi) = (0.5 * (ai - bi), -0.5 * (ar - br));
                // X[k] = E + O·e^(-2πik/N).
                let (c, s) = (t.split_cos[k], t.split_sin[k]);
                slot_re[k] = er + (or * c + oi * s);
                slot_im[k] = ei + (oi * c - or * s);
            }

            // The spectra times the response's partitions, summed per bin.
            let (acc_re, acc_im) = (&mut self.acc_re[..], &mut self.acc_im[..]);
            acc_re.fill(0.0);
            acc_im.fill(0.0);
            for k in 0..self.partitions {
                let r = (self.pos + self.partitions - k) % self.partitions;
                let (xr, xi) = (&self.ring_re[r * M..][..M], &self.ring_im[r * M..][..M]);
                let (hr, hi) = (&self.ir_re[k * M..][..M], &self.ir_im[k * M..][..M]);
                for b in 0..M {
                    acc_re[b] += xr[b] * hr[b] - xi[b] * hi[b];
                    acc_im[b] += xr[b] * hi[b] + xi[b] * hr[b];
                }
            }

            // Back: the real part of the 2048-point inverse of the sums (bins
            // 1..1024 mirrored conjugate, bin 1024 zero), which is the
            // inverse of the same bins with bin 0's imaginary part dropped,
            // merged into 1024 complex points and transformed.
            for k in 0..M {
                let (yr, yi) = if k == 0 { (acc_re[0], 0.0) } else { (acc_re[k], acc_im[k]) };
                // conj(Y[M-k]); Y[M] (bin 1024) is zero.
                let (pr, pi) = if k == 0 { (0.0, 0.0) } else { (acc_re[M - k], -acc_im[M - k]) };
                let (er, ei) = (0.5 * (yr + pr), 0.5 * (yi + pi));
                let (dr, di) = (yr - pr, yi - pi);
                // O = (Y[k] - conj Y[M-k])·e^(+2πik/N) / 2; Z = E + iO.
                let (c, s) = (t.split_cos[k], t.split_sin[k]);
                let (or, oi) = (0.5 * (dr * c - di * s), 0.5 * (dr * s + di * c));
                zr[k] = er - oi;
                zi[k] = ei + or;
            }
            t.fft(zr, zi, true);

            // Samples 1024..2048: sample n is zr[n/2] (even) or zi[n/2] (odd).
            let scale = 2.0 / M as f32;
            let [g0, g1] = gains;
            for (i, out) in output[..BLOCK].iter_mut().enumerate() {
                let g = g0 + (g1 - g0) * i as f32 / BLOCK as f32;
                let m = BLOCK / 2 + i / 2;
                let v = if i & 1 == 0 { zr[m] } else { zi[m] };
                *out = v * scale * g;
            }
            self.pos = (self.pos + 1) % self.partitions;
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{BLOCK, Convolver, MARKER, N};

        /// The first engine: two 2048-point complex transforms a block.
        mod reference {

            use std::sync::OnceLock;

            /// Frames in one block.
            pub const BLOCK: usize = super::super::BLOCK;
            /// The transform's size, and the floats in one impulse response
            /// partition (bins 0..1024, interleaved re/im).
            const N: usize = 2 * BLOCK;
            /// The first word of a trailing partition that is not response.
            const MARKER: u32 = 0xFFFF_ACE1;

            type C = (f32, f32);

            struct Fft {
                /// `(cos, sin)` of 2πk/N for k in 0..N/2.
                twiddles: Vec<C>,
                reversed: Vec<u32>,
            }

            fn fft() -> &'static Fft {
                static FFT: OnceLock<Fft> = OnceLock::new();
                FFT.get_or_init(|| {
                    let bits = N.trailing_zeros();
                    Fft {
                        twiddles: (0..N / 2)
                            .map(|k| {
                                let a = 2.0 * std::f64::consts::PI * k as f64 / N as f64;
                                (a.cos() as f32, a.sin() as f32)
                            })
                            .collect(),
                        reversed: (0..N as u32).map(|i| i.reverse_bits() >> (32 - bits)).collect(),
                    }
                })
            }

            impl Fft {
                /// In place, unnormalized: forward with e^(-2πi kn/N), inverse
                /// with e^(+2πi kn/N).
                fn run(&self, buf: &mut [C], inverse: bool) {
                    for i in 0..N {
                        let j = self.reversed[i] as usize;
                        if i < j {
                            buf.swap(i, j);
                        }
                    }
                    let mut len = 2;
                    while len <= N {
                        let half = len / 2;
                        let step = N / len;
                        for start in (0..N).step_by(len) {
                            for j in 0..half {
                                let (c, s) = self.twiddles[j * step];
                                let (wr, wi) = if inverse { (c, s) } else { (c, -s) };
                                let (br, bi) = buf[start + j + half];
                                let t = (br * wr - bi * wi, br * wi + bi * wr);
                                let a = buf[start + j];
                                buf[start + j] = (a.0 + t.0, a.1 + t.1);
                                buf[start + j + half] = (a.0 - t.0, a.1 - t.1);
                            }
                        }
                        len *= 2;
                    }
                }
            }

            pub struct Convolver {
                /// The response's partitions, `N` floats each.
                ir: Vec<f32>,
                /// The last `partitions` input spectra (bins 0..1024, interleaved),
                /// the newest at `pos`.
                ring: Vec<f32>,
                pos: usize,
                partitions: usize,
                work: Vec<C>,
                acc: Vec<C>,
            }

            impl Convolver {
                /// From the title's impulse response; `None` if it holds no whole
                /// partition of response.
                pub fn new(ir: &[f32]) -> Option<Self> {
                    let mut partitions = ir.len() / N;
                    if partitions > 0 && ir[(partitions - 1) * N].to_bits() == MARKER {
                        partitions -= 1;
                    }
                    (partitions > 0).then(|| Self {
                        ir: ir[..partitions * N].to_vec(),
                        ring: vec![0.0; partitions * N],
                        pos: 0,
                        partitions,
                        work: vec![(0.0, 0.0); N],
                        acc: vec![(0.0, 0.0); BLOCK],
                    })
                }

                /// One block: `output` is the convolution's newest 1024 samples,
                /// scaled by the gain ramping from `gains[0]` to `gains[1]`.
                pub fn process(&mut self, input: &[f32; BLOCK], gains: [f32; 2], output: &mut [f32]) {
                    let fft = fft();
                    let work = &mut self.work;
                    for (w, &x) in work[..BLOCK].iter_mut().zip(input) {
                        *w = (x, 0.0);
                    }
                    work[BLOCK..].fill((0.0, 0.0));
                    fft.run(work, false);
                    let slot = &mut self.ring[self.pos * N..][..N];
                    for (b, &(re, im)) in work[..BLOCK].iter().enumerate() {
                        slot[2 * b] = re;
                        slot[2 * b + 1] = im;
                    }

                    self.acc.fill((0.0, 0.0));
                    for k in 0..self.partitions {
                        let t = (self.pos + self.partitions - k) % self.partitions;
                        let x = &self.ring[t * N..][..N];
                        let h = &self.ir[k * N..][..N];
                        for (b, acc) in self.acc.iter_mut().enumerate() {
                            let (xr, xi) = (x[2 * b], x[2 * b + 1]);
                            let (hr, hi) = (h[2 * b], h[2 * b + 1]);
                            acc.0 += xr * hr - xi * hi;
                            acc.1 += xr * hi + xi * hr;
                        }
                    }

                    work[..BLOCK].copy_from_slice(&self.acc);
                    work[BLOCK] = (0.0, 0.0);
                    for b in 1..BLOCK {
                        let (re, im) = self.acc[b];
                        work[N - b] = (re, -im);
                    }
                    fft.run(work, true);

                    let scale = 2.0 / N as f32;
                    let [g0, g1] = gains;
                    for (i, out) in output[..BLOCK].iter_mut().enumerate() {
                        let g = g0 + (g1 - g0) * i as f32 / BLOCK as f32;
                        *out = work[BLOCK + i].0 * scale * g;
                    }
                    self.pos = (self.pos + 1) % self.partitions;
                }
            }
        }

        fn noise(seed: &mut u64) -> f32 {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            ((*seed >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
        }

        fn response(partitions: usize, marker: bool, seed: &mut u64) -> Vec<f32> {
            let mut ir: Vec<f32> = (0..partitions * N).map(|i| noise(seed) / (1.0 + (i / N) as f32)).collect();
            if marker {
                let mut tail = vec![0.0f32; N];
                tail[0] = f32::from_bits(MARKER);
                ir.extend(tail);
            }
            ir
        }

        #[test]
        fn matches_the_first_engine() {
            let mut seed = 0x2545_F491_4F6C_DD1Du64;
            for &(partitions, marker) in &[(1, false), (2, true), (3, false), (8, true), (33, false), (64, false)] {
                let ir = response(partitions, marker, &mut seed);
                let mut new = Convolver::new(&ir).unwrap();
                let mut old = reference::Convolver::new(&ir).unwrap();
                let (mut a, mut b) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
                for block in 0..(2 * partitions + 5) {
                    let mut input = [0.0f32; BLOCK];
                    input.iter_mut().for_each(|x| *x = noise(&mut seed));
                    let gains = if block % 3 == 0 { [1.0, 1.0] } else { [0.25 + 0.1 * (block % 5) as f32, 0.9] };
                    new.process(&input, gains, &mut a);
                    old.process(&input, gains, &mut b);
                    let peak = b.iter().fold(0.0f32, |m, x| m.max(x.abs())).max(1e-6);
                    let worst = a.iter().zip(&b).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
                    assert!(
                        worst <= 1e-4 * peak,
                        "partitions {partitions} block {block}: off by {worst} against a peak of {peak}"
                    );
                }
            }
        }

        #[test]
        fn a_nan_block_passes_out_of_the_ring() {
            let mut seed = 7u64;
            let partitions = 4;
            let ir = response(partitions, false, &mut seed);
            let mut c = Convolver::new(&ir).unwrap();
            let mut out = vec![0.0f32; BLOCK];
            let mut input = [0.0f32; BLOCK];
            input[5] = f32::NAN;
            c.process(&input, [1.0, 1.0], &mut out);
            assert!(out.iter().any(|x| x.is_nan()));
            let quiet = [0.0f32; BLOCK];
            for _ in 0..partitions {
                c.process(&quiet, [1.0, 1.0], &mut out);
            }
            assert!(out.iter().all(|x| x.is_finite()));
        }

        #[test]
        fn no_whole_partition_is_none() {
            assert!(Convolver::new(&[0.0; N - 1]).is_none());
            let mut marker_only = vec![0.0f32; N];
            marker_only[0] = f32::from_bits(MARKER);
            assert!(Convolver::new(&marker_only).is_none());
        }

        /// Release timing against the first engine: `cargo test -p larp-hle
        /// --release conv_timing -- --ignored --nocapture`.
        #[test]
        #[ignore]
        fn conv_timing() {
            let mut seed = 99u64;
            for partitions in [1usize, 8, 32, 64, 128] {
                let ir = response(partitions, false, &mut seed);
                let mut new = Convolver::new(&ir).unwrap();
                let mut old = reference::Convolver::new(&ir).unwrap();
                let mut input = [0.0f32; BLOCK];
                input.iter_mut().for_each(|x| *x = noise(&mut seed));
                let mut out = vec![0.0f32; BLOCK];
                let rounds = 2000;
                let time = |f: &mut dyn FnMut()| {
                    let t = std::time::Instant::now();
                    for _ in 0..rounds {
                        f();
                    }
                    t.elapsed().as_secs_f64() * 1e6 / rounds as f64
                };
                let (mut o, mut n) = (f64::MAX, f64::MAX);
                for _ in 0..5 {
                    o = o.min(time(&mut || old.process(&input, [1.0, 1.0], &mut out)));
                    n = n.min(time(&mut || new.process(&input, [1.0, 1.0], &mut out)));
                }
                println!("partitions {partitions:4}: first engine {o:8.1} us, this one {n:8.1} us, {:.2}x", o / n);
            }
        }
    }
}

/// One block of work.
#[repr(C)]
pub struct Command {
    gains: [f32; 2],
    input: *const f32,
    output: *mut f32,
    reserved: u64,
}

pub extern "system" fn XDspConnectWithMaximumStreamLimit(
    base: *mut c_void,
    base_length: u32,
    ir_seconds: u32,
    max_streams: u32,
    max_channels: u32,
    out: *mut *mut Dsp,
) -> HRESULT {
    if base.is_null()
        || !(0x1_0000..=0x1F40_0000).contains(&base_length)
        || ir_seconds > 0x80
        || max_streams > 0x100
        || max_channels > 2
    {
        return E_INVALIDARG;
    }
    if out.is_null() {
        return E_POINTER;
    }
    tracing::debug!(
        base_length,
        ir_seconds,
        max_streams,
        max_channels,
        "audio DSP: connected"
    );
    let dsp = Box::new(Dsp {
        max_streams,
        active: Mutex::new(0),
    });
    // SAFETY: checked non-null.
    unsafe { out.write(Box::into_raw(dsp)) };
    S_OK
}

pub extern "system" fn XDspDisconnect(dsp: *mut Dsp) -> HRESULT {
    if dsp.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: made by `XDspConnectWithMaximumStreamLimit`; disconnected
    // once, after its streams.
    drop(unsafe { Box::from_raw(dsp) });
    S_OK
}

fn valid(desc: &StreamDesc) -> bool {
    let (kind, options, frames, channels) = (desc.kind, desc.options, desc.frames, desc.channels);
    let shape = if kind == CONVOLUTION {
        (1..=2).contains(&channels)
            && matches!(frames, 0x200 | 0x400)
            && options & NOT_FOR_CONVOLUTION == 0
    } else {
        channels == 1 && matches!(frames, 0x200 | 0x400 | 0x800)
    };
    shape && (options & STEREO_OPTIONS == 0 || channels == 2)
}

pub extern "system" fn XDspActivate(
    dsp: *mut Dsp,
    desc: *const StreamDesc,
    status: *mut *const Status,
    stream: *mut *mut Stream,
) -> HRESULT {
    if status.is_null() || stream.is_null() {
        return E_POINTER;
    }
    if dsp.is_null() || desc.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: checked non-null; the title passes its description.
    let desc = unsafe { &*desc };
    if !valid(desc) {
        return E_INVALIDARG;
    }
    let (kind, options, frames, channels) = (desc.kind, desc.options, desc.frames, desc.channels);
    tracing::trace!(
        kind,
        options,
        frames,
        channels,
        "audio DSP stream: activated"
    );
    {
        // SAFETY: a connection from `XDspConnectWithMaximumStreamLimit`.
        let dsp = unsafe { &*dsp };
        let mut active = dsp.active.lock().unwrap_or_else(|e| e.into_inner());
        if *active >= dsp.max_streams {
            return E_OUTOFMEMORY;
        }
        *active += 1;
    }
    let conv = if kind == CONVOLUTION && channels == 1 && frames == conv::BLOCK as u32 {
        let (ir, ir_floats) = (desc.ir, desc.ir_floats);
        // SAFETY: the title's impulse response, `ir_floats` floats, read
        // (copied) here at activation as the hardware takes it.
        let ir = (!ir.is_null() && ir_floats != 0)
            .then(|| unsafe { std::slice::from_raw_parts(ir, ir_floats as usize) });
        ir.and_then(conv::Convolver::new)
    } else {
        None
    };
    let new = Box::new(Stream {
        dsp,
        conv,
        frames: desc.frames,
        channels: desc.channels,
        status: Box::new(Status {
            submitted: 0,
            completed: 0,
            reserved: 0,
            result: S_OK,
        }),
    });
    // SAFETY: checked non-null.
    unsafe {
        status.write(&*new.status);
        stream.write(Box::into_raw(new));
    }
    S_OK
}

pub extern "system" fn XDspDeactivate(stream: *mut Stream) -> HRESULT {
    if stream.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: made by `XDspActivate`; deactivated once.
    let stream = unsafe { Box::from_raw(stream) };
    // SAFETY: the connection outlives its streams.
    let dsp = unsafe { &*stream.dsp };
    *dsp.active.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
    S_OK
}

/// Completes the command at once: a mono 1024-frame convolution's output is
/// computed ([`conv`]); any other stream's is silence.
pub extern "system" fn XDspSubmitCommand(
    stream: *mut Stream,
    command: *const Command,
    ticket: *mut u32,
) -> HRESULT {
    if stream.is_null() || command.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: a stream from `XDspActivate`, the title's command.
    let (stream, command) = unsafe { (&mut *stream, &*command) };
    if !command.output.is_null() {
        if let (Some(c), false) = (stream.conv.as_mut(), command.input.is_null()) {
            // SAFETY: the title's input and output buffers each hold one
            // block of the stream (1024 mono frames) and are apart.
            let (input, output) = unsafe {
                (
                    &*command.input.cast::<[f32; conv::BLOCK]>(),
                    std::slice::from_raw_parts_mut(command.output, conv::BLOCK),
                )
            };
            c.process(input, command.gains, output);
        } else {
            let samples = (stream.frames * stream.channels) as usize;
            // SAFETY: the title's output buffer holds one block of the stream.
            unsafe { std::ptr::write_bytes(command.output, 0, samples) };
        }
    }
    // The output is written before the status says the command completed.
    std::sync::atomic::fence(std::sync::atomic::Ordering::Release);
    let status = &mut *stream.status;
    let next = status.submitted.wrapping_add(1);
    // SAFETY: the status block is read by title code on other threads.
    unsafe {
        std::ptr::write_volatile(&mut status.submitted, next);
        std::ptr::write_volatile(&mut status.result, S_OK);
        std::ptr::write_volatile(&mut status.completed, next);
    }
    if !ticket.is_null() {
        // SAFETY: optional out parameter.
        unsafe { ticket.write(next) };
    }
    S_OK
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "dsp",
        dlls: &["chad.dll"],
        exports: vec![
            hle_export!(XDspConnectWithMaximumStreamLimit),
            hle_export!(XDspDisconnect),
            hle_export!(XDspActivate),
            hle_export!(XDspDeactivate),
            hle_export!(XDspSubmitCommand),
        ],
    }
}
