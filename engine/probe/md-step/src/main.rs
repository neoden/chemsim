//! `md-step <molecule> <threads> <reps>`: median time (ms) of one dynamics step, i.e. energy and
//! gradient at the app's SCF accuracy (0.1) without orbitals, over `reps` slightly displaced
//! geometries after one warm-up run. The molecule file: one atom per line, `Z x y z` in bohr.
use axtb::{Calculator, Method, Options};
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let text = std::fs::read_to_string(&args[1]).expect("molecule file");
    let threads: usize = args[2].parse().expect("threads");
    let reps: usize = args[3].parse().expect("reps");
    let (mut numbers, mut pos) = (Vec::new(), Vec::new());
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let v: Vec<f64> = line.split_whitespace().map(|s| s.parse().unwrap()).collect();
        numbers.push(v[0] as usize);
        pos.push([v[1], v[2], v[3]]);
    }
    let mut options = Options::default();
    options.scf.threads = threads;
    options.scf.accuracy = 0.1;
    options.scf.keep_orbitals = false;
    let mut calc = Calculator::new(Method::Gfn2, &numbers, &pos, 0.0, None, options).unwrap();
    calc.singlepoint(&pos, true).unwrap();
    let mut times = Vec::new();
    for step in 1..=reps {
        // the same displacements as wasm-step.mjs, ~0.01 bohr
        let p: Vec<[f64; 3]> = pos
            .iter()
            .enumerate()
            .map(|(i, q)| {
                let mut q = *q;
                for k in 0..3 {
                    q[k] += 0.01 * (1.7 * step as f64 + 2.3 * i as f64 + 0.9 * k as f64).sin();
                }
                q
            })
            .collect();
        let t = Instant::now();
        calc.singlepoint(&p, true).unwrap();
        times.push(t.elapsed().as_secs_f64() * 1e3);
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!("{:.3}", times[times.len() / 2]);
}
