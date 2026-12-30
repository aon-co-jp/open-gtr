//! Built-in Rust plugins: RFold (always) and candle (`--features candle`).
use rfold::{bifurcation, fold, np::Array};

pub const LIST_CANDLE: &str = if cfg!(feature = "candle") {
    "on      CPU tensor benchmark (gtr bench)"
} else {
    "off     build with: cargo build --release --features candle"
};

const MAX_VARS: usize = 2000;

/// `gtr fit <params in billions> <VRAM GiB> <RAM GiB> [quant]`: capacity only.
/// The 61 layers and 95% expert share describe a DeepSeek style MoE model.
pub fn fit(params_b: f64, vram_gib: f64, ram_gib: f64, quant: &str) -> Result<String, String> {
    fold::report(&fold::Input {
        params_b,
        quant: quant.into(),
        vram_gib,
        ram_gib,
        layers: 61,
        moe_expert_fraction: 0.95,
        ctx: 8192,
        mla: Some((512, 64)),
        mha: (64, 128, 128),
    })
}

/// Reads "i j value" lines as a QUBO matrix (minimise x'Qx).
pub fn parse_qubo(text: &str) -> Result<Array, String> {
    let mut terms = Vec::new();
    let mut n = 0;
    for (line_no, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = || format!("line {}: expected `i j value`", line_no + 1);
        let mut f = line.split_whitespace();
        let (Some(i), Some(j), Some(v), None) = (f.next(), f.next(), f.next(), f.next()) else {
            return Err(bad());
        };
        let i: usize = i.parse().map_err(|_| bad())?;
        let j: usize = j.parse().map_err(|_| bad())?;
        let v: f64 = v.parse().ok().filter(|v: &f64| v.is_finite()).ok_or_else(bad)?;
        if i >= MAX_VARS || j >= MAX_VARS {
            return Err(format!("line {}: index must be below {MAX_VARS}", line_no + 1));
        }
        n = n.max(i + 1).max(j + 1);
        terms.push((i, j, v));
    }
    if n == 0 {
        return Err("no terms".into());
    }
    let mut q = vec![0.0; n * n];
    for (i, j, v) in terms {
        q[i * n + j] += v;
    }
    Array::from_shape_vec(&[n, n], q).map_err(|e| e.to_string())
}

/// Simulated bifurcation (the idea behind Toshiba's machine). A heuristic: not proven optimal.
pub fn optimize(path: &str) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let q = parse_qubo(&text)?;
    let (x, value) = bifurcation::sample_qubo_array(&q, bifurcation::Params::default())?;
    let bits: String = x.as_slice().iter().map(|b| if *b > 0.5 { '1' } else { '0' }).collect();
    Ok(format!("value {value}\nx {bits}"))
}

#[cfg(feature = "candle")]
pub fn bench() -> Result<String, String> {
    use candle_core::{Device, Tensor};
    let run = || -> candle_core::Result<f64> {
        let n = 512;
        let a = Tensor::randn(0f32, 1.0, (n, n), &Device::Cpu)?;
        let start = std::time::Instant::now();
        for _ in 0..5 {
            a.matmul(&a)?;
        }
        Ok(10.0 * (n as f64).powi(3) / start.elapsed().as_secs_f64() / 1e9)
    };
    let gflops = run().map_err(|e| e.to_string())?;
    Ok(format!("candle CPU matmul 512x512: {gflops:.1} GFLOPS"))
}

#[cfg(not(feature = "candle"))]
pub fn bench() -> Result<String, String> {
    Err(format!("candle is {LIST_CANDLE}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optimize_finds_the_small_minimum() {
        let q = parse_qubo("0 0 -3\n1 1 -2\n0 1 5\n").unwrap();
        let (_, v) = bifurcation::sample_qubo_array(&q, bifurcation::Params::default()).unwrap();
        assert_eq!(v, -3.0);
    }

    #[test]
    fn bad_input_is_refused() {
        assert!(parse_qubo("0 0").is_err());
        assert!(parse_qubo("0 999999 1").is_err());
        assert!(parse_qubo("0 0 nan").is_err());
        assert!(fit(70.0, 24.0, 64.0, "zzz").is_err());
        assert!(fit(70.0, 24.0, 64.0, "Q4_K_M").is_ok());
    }

    #[cfg(feature = "candle")]
    #[test]
    fn candle_runs() {
        assert!(bench().unwrap().contains("GFLOPS"));
    }
}
