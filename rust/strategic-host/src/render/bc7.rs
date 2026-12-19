// BC7 one-subset modes. Mode 6 shares a 4-bit index across RGBA, while
// mode 5 gives alpha its own endpoints and index (important on HUD edges).
// Fit endpoints to source samples, then score the actual integer decoder.
pub(crate) fn encode_art_block(pixels: [[u8; 4]; 16]) -> [u8; 16] {
    const W4: [u32; 16] = [0,4,9,13,17,21,26,30,34,38,43,47,51,55,60,64];
    const W2: [u32; 4] = [0,21,43,64];
    let mut best = (u32::MAX, 0u128);
    for separate in [false, true] {
        let channels = if separate { 3 } else { 4 };
        let mut ends = [[0u32; 4]; 2];
        let mut span = 0u32;
        for (i, p) in pixels.iter().enumerate() {
            for q in &pixels[..i] {
                let d = (0..channels).map(|c| i32::from(p[c]).abs_diff(i32::from(q[c])).pow(2)).sum::<u32>();
                if d >= span {
                    span = d;
                    ends = [p.map(u32::from), q.map(u32::from)];
                }
            }
        }
        if separate {
            ends[0][3] = u32::from(pixels.iter().map(|p| p[3]).min().unwrap());
            ends[1][3] = u32::from(pixels.iter().map(|p| p[3]).max().unwrap());
        }
        let weights = if separate { &W2[..] } else { &W4[..] };
        for _ in 0..3 {
            let mut quantized = ends;
            for e in &mut quantized {
                if separate {
                    for v in &mut e[..3] { *v = (*v & 254) | (*v >> 7); }
                } else {
                    let parity = if matches!(e[3], 0 | 255) { e[3] & 1 }
                        else { u32::from(e.iter().filter(|&&v| v & 1 == 1).count() >= 2) };
                    for v in e { *v = (*v & 254) | parity; }
                }
            }
            let mut error = 0;
            let mut codes = [0u128; 2];
            for group in 0..=usize::from(separate) {
                let range = if group == 0 { 0..channels } else { 3..4 };
                let mut indices = [0usize; 16];
                for (i,p) in pixels.iter().enumerate() {
                    let (err,index) = weights.iter().enumerate().map(|(j,&w)| {
                        let err = range.clone().map(|c| {
                            let v = (quantized[0][c]*(64-w)+quantized[1][c]*w+32)>>6;
                            v.abs_diff(u32::from(p[c])).pow(2) * if c==3 { 3 } else { 1 }
                        }).sum::<u32>();
                        (err,j)
                    }).min().unwrap();
                    error += err;
                    indices[i] = index;
                }
                // The first texel omits the most significant index bit.
                if indices[0] >= weights.len()/2 {
                    for c in range.clone() {
                        let [a,b] = &mut quantized;
                        std::mem::swap(&mut a[c], &mut b[c]);
                    }
                    for j in &mut indices { *j = weights.len()-1-*j; }
                }
                let mut aa=0i64; let mut ab=0i64; let mut bb=0i64;
                let mut left=[0i64;4]; let mut right=[0i64;4];
                for (i,&j) in indices.iter().enumerate() {
                    let shift = if separate {2} else {4};
                    codes[group] |= (j as u128) << (i*shift).saturating_sub(1);
                    let b = i64::from(weights[j]);
                    let a = 64-b;
                    aa+=a*a; ab+=a*b; bb+=b*b;
                    for c in range.clone() {
                        let p=i64::from(pixels[i][c])*64;
                        left[c]+=a*p; right[c]+=b*p;
                    }
                }
                let det=aa*bb-ab*ab;
                if det>0 {
                    for c in range {
                        let fit=|v:i64| ((v+det/2)/det).clamp(0,255) as u32;
                        ends[0][c]=fit(bb*left[c]-ab*right[c]);
                        ends[1][c]=fit(aa*right[c]-ab*left[c]);
                    }
                }
            }
            if error < best.0 {
                let mut bits = if separate { 32u128 } else { 64u128 };
                let mut at = if separate { 8 } else { 7 };
                for c in 0..4 {
                    for e in quantized {
                        let full = separate && c == 3;
                        bits |= u128::from(if full {e[c]} else {e[c]>>1}) << at;
                        at += if full {8} else {7};
                    }
                }
                if separate {
                    bits |= (codes[0]<<66) | (codes[1]<<97);
                } else {
                    bits |= (u128::from(quantized[0][0]&1)<<63)
                        | (u128::from(quantized[1][0]&1)<<64) | (codes[0]<<65);
                }
                best=(error,bits);
                if error==0 {return bits.to_le_bytes();}
            }
        }
    }
    best.1.to_le_bytes()
}
