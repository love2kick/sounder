use super::*;
use crate::BLOCK;

const RATE: f32 = 48_000.0;

/// Compile `source` and run it over `inputs` in chunks of `chunk` frames.
/// Give the samples of each output.
fn render(source: &str, inputs: &[Vec<f32>], params: &[f32], chunk: usize) -> Vec<Vec<f32>> {
    let program = CoreProgram::compile(source).unwrap();
    let mut state = CoreState::new(&program, RATE);
    let mut vm = CoreVm::new(&program, RATE);
    render_with(&program, &mut state, &mut vm, inputs, params, chunk)
}

fn render_with(
    program: &CoreProgram,
    state: &mut CoreState,
    vm: &mut CoreVm,
    inputs: &[Vec<f32>],
    params: &[f32],
    chunk: usize,
) -> Vec<Vec<f32>> {
    let frames = inputs.first().map_or(BLOCK, Vec::len);
    let mut outputs = vec![Vec::new(); program.outputs().len()];
    let mut out = vec![0.0; program.outputs().len() * BLOCK];
    let mut start = 0;
    while start < frames {
        let n = chunk.min(frames - start);
        let slices: Vec<&[f32]> = inputs.iter().map(|i| &i[start..start + n]).collect();
        vm.run(program, state, &slices, params, &mut out, n);
        for (port, samples) in outputs.iter_mut().enumerate() {
            samples.extend_from_slice(&out[port * BLOCK..port * BLOCK + n]);
        }
        start += n;
    }
    outputs
}

/// Give the single value of a program `out y; y = <expr>;`.
fn eval(expression: &str) -> f32 {
    render(&format!("out y; y = {expression};"), &[], &[], BLOCK)[0][0]
}

fn error(source: &str) -> (usize, usize, String) {
    let e = CoreProgram::compile(source).unwrap_err();
    (e.line, e.column, e.message)
}

fn ramp(frames: usize) -> Vec<f32> {
    (0..frames).map(|i| (i as f32 * 0.37).sin()).collect()
}

#[test]
fn arithmetic_follows_the_precedence() {
    assert_eq!(eval("1 + 2 * 3"), 7.0);
    assert_eq!(eval("(1 + 2) * 3"), 9.0);
    assert_eq!(eval("10 - 4 - 3"), 3.0);
    assert_eq!(eval("8 / 2 / 2"), 2.0);
    assert_eq!(eval("-7 % 3"), -1.0);
    assert_eq!(eval("-2 * -3"), 6.0);
    assert_eq!(eval("1 + 2 < 4 == 1"), 1.0);
    assert_eq!(eval("1.5e1 + .5"), 15.5);
}

#[test]
fn logic_and_ternary_give_one_or_zero() {
    assert_eq!(eval("2 && 0"), 0.0);
    assert_eq!(eval("2 && -1"), 1.0);
    assert_eq!(eval("0 || 0"), 0.0);
    assert_eq!(eval("0 || 3"), 1.0);
    assert_eq!(eval("!0"), 1.0);
    assert_eq!(eval("!2"), 0.0);
    assert_eq!(eval("3 >= 3"), 1.0);
    assert_eq!(eval("3 > 3"), 0.0);
    assert_eq!(eval("2 <= 1"), 0.0);
    assert_eq!(eval("2 != 1"), 1.0);
    assert_eq!(eval("0 ? 1 : 2"), 2.0);
    assert_eq!(eval("-1 ? 1 : 2"), 1.0);
    assert_eq!(eval("0 ? 1 : 0 ? 2 : 3"), 3.0);
}

#[test]
fn functions_match_the_standard_library() {
    let x = 0.73_f32;
    type Function = fn(f32) -> f32;
    let one: [(&str, Function); 13] = [
        ("sin", f32::sin),
        ("cos", f32::cos),
        ("tan", f32::tan),
        ("tanh", f32::tanh),
        ("exp", f32::exp),
        ("exp2", f32::exp2),
        ("log", f32::ln),
        ("log2", f32::log2),
        ("sqrt", f32::sqrt),
        ("abs", f32::abs),
        ("floor", f32::floor),
        ("ceil", f32::ceil),
        ("round", f32::round),
    ];
    for (name, f) in one {
        assert_eq!(eval(&format!("{name}({x})")), f(x), "{name}");
        assert_eq!(
            eval(&format!("{name}(-{x})")).to_bits(),
            f(-x).to_bits(),
            "{name}"
        );
    }
    assert_eq!(eval("fract(-1.25)"), 0.75);
    assert_eq!(eval("sign(-3)"), -1.0);
    assert_eq!(eval("sign(0)"), 0.0);
    assert_eq!(eval("sign(2)"), 1.0);
    assert_eq!(eval("min(2, -1)"), -1.0);
    assert_eq!(eval("max(2, -1)"), 2.0);
    assert_eq!(eval("pow(2, 10)"), 1024.0);
    assert_eq!(eval("atan2(1, 2)"), 1.0_f32.atan2(2.0));
    assert_eq!(eval("clamp(5, 0, 2)"), 2.0);
    assert_eq!(eval("clamp(-5, 0, 2)"), 0.0);
    assert_eq!(eval("mix(2, 4, 0.25)"), 2.5);
    assert_eq!(eval("pi"), std::f32::consts::PI);
    assert_eq!(eval("sr"), RATE);
}

#[test]
fn noise_stays_in_range_and_voices_differ() {
    let program = CoreProgram::compile("out a, b; a = noise(); b = noise();").unwrap();
    let mut vm = CoreVm::new(&program, RATE);
    let mut first = CoreState::new(&program, RATE);
    let mut second = CoreState::new(&program, RATE);
    second.set_seed(7);
    let a = render_with(&program, &mut first, &mut vm, &[], &[], BLOCK);
    let b = render_with(&program, &mut second, &mut vm, &[], &[], BLOCK);
    assert!(a.iter().flatten().all(|x| (-1.0..=1.0).contains(x)));
    assert_ne!(a[0], a[1]);
    assert_ne!(a[0], b[0]);
    first.reset();
    assert_eq!(
        render_with(&program, &mut first, &mut vm, &[], &[], BLOCK),
        a
    );
}

#[test]
fn inputs_params_and_outputs_keep_their_order() {
    let source = "in a, b; param g = 2 [0, 4]; param h = 0.5; out y, z; y = a * g; z = b + h;";
    let program = CoreProgram::compile(source).unwrap();
    assert_eq!(program.inputs(), ["a", "b"]);
    assert_eq!(program.outputs(), ["y", "z"]);
    assert_eq!(
        program.params()[1],
        CoreParam {
            name: "h".into(),
            default: 0.5,
            min: 0.0,
            max: 1.0
        }
    );
    let inputs = [vec![1.0; 4], vec![3.0; 4]];
    // The default, a value and a clamped value.
    assert_eq!(
        render(source, &inputs, &[], 4),
        [vec![2.0; 4], vec![3.5; 4]]
    );
    assert_eq!(render(source, &inputs, &[3.0, 0.25], 4)[0], vec![3.0; 4]);
    assert_eq!(
        render(source, &inputs, &[9.0, -1.0], 4),
        [vec![4.0; 4], vec![3.0; 4]]
    );
    // A missing input is silence.
    assert_eq!(render(source, &[vec![1.0; 4]], &[], 4)[1], vec![0.5; 4]);
}

#[test]
fn a_one_pole_low_pass_matches_the_reference() {
    let source = "
        in x;
        param cut = 1000 [20, 20000];
        out y;
        state z;
        let k = 1 - exp(-2 * pi * cut / sr);
        z = z + (x - z) * k;
        y = z;
    ";
    let input = ramp(300);
    let output = render(source, std::slice::from_ref(&input), &[2_000.0], BLOCK);
    let k = 1.0 - (-2.0 * std::f32::consts::PI * 2_000.0 / RATE).exp();
    let mut z = 0.0_f32;
    for (x, y) in input.iter().zip(&output[0]) {
        z += (x - z) * k;
        assert!((z - y).abs() < 1e-6, "{z} {y}");
    }
}

#[test]
fn a_unit_delay_and_a_counter_keep_state_across_runs() {
    let delayed = render("in x; out y; state s; y = s; s = x;", &[ramp(100)], &[], 9);
    let input = ramp(100);
    assert_eq!(delayed[0][0], 0.0);
    assert_eq!(delayed[0][1..], input[..99]);
    let count = render(
        "out y; state c = 10; c = c + 1; y = c;",
        &[vec![0.0; 70]],
        &[],
        64,
    );
    assert_eq!(count[0][69], 80.0);
    let phase = render(
        "out y; state p; y = p; p = fract(p + 0.25);",
        &[vec![0.0; 6]],
        &[],
        1,
    );
    assert_eq!(phase[0], [0.0, 0.25, 0.5, 0.75, 0.0, 0.25]);
}

#[test]
fn a_delay_line_gives_the_impulse_later_and_interpolates() {
    let mut impulse = vec![0.0; 40];
    impulse[2] = 1.0;
    let source = "in x; param t = 5 [0, 100]; out y; delay d[0.01]; y = d.read(t); d.write(x);";
    let out = render(source, std::slice::from_ref(&impulse), &[5.0], 7);
    assert_eq!(out[0].iter().position(|v| *v == 1.0), Some(7));
    let half = render(source, std::slice::from_ref(&impulse), &[5.5], 7);
    assert_eq!(half[0][7], 0.5);
    assert_eq!(half[0][8], 0.5);
    // A delay below 1 frame reads the frame before.
    let short = render(source, &[impulse], &[0.0], 7);
    assert_eq!(short[0][3], 1.0);
}

#[test]
fn chunks_of_any_size_give_the_same_output() {
    let source = "
        in x;
        out y, z;
        state s, t;
        delay d[0.002];
        let f = tanh(x * 3) * 0.5;
        s = s * 0.9 + f;
        t = mix(t, s, 0.1);
        y = t + d.read(17.25);
        d.write(y * 0.5 + x);
        z = f * 2;
    ";
    let input = ramp(64 * 5);
    let whole = render(source, std::slice::from_ref(&input), &[], 64);
    for chunk in [1, 7, 56] {
        assert_eq!(
            render(source, std::slice::from_ref(&input), &[], chunk),
            whole
        );
    }
}

#[test]
fn the_phases_split_on_state() {
    let program = CoreProgram::compile(
        "in x; out y, z; state s; let a = x * 2; let b = a + 1; s = s + b; y = s * 0.5; z = b;",
    )
    .unwrap();
    // Block: a, b. Loop: the load, s + b, s * 0.5 and the store.
    assert_eq!((program.block_ops(), program.loop_ops()), (2, 4));
}

#[test]
fn a_non_finite_store_becomes_zero() {
    let mut input = vec![1.0; 10];
    input[0] = 0.0;
    let out = render(
        "in x; out y; state s = 1; s = s / x; y = s + 1;",
        &[input],
        &[],
        BLOCK,
    );
    // The first frame gives inf. The cell keeps 0 and the filter comes back.
    assert_eq!(out[0][0], f32::INFINITY);
    assert!(out[0][1..].iter().all(|v| *v == 1.0), "{:?}", out[0]);
    let tiny = render(
        "out y; state s = 1; s = s * 1e-15; y = s;",
        &[vec![0.0; 3]],
        &[],
        1,
    );
    // The frame gives 1e-30, but the cell keeps 0.
    assert_eq!(tiny[0], [1e-15, 1e-30, 0.0]);
}

#[test]
fn errors_name_the_place() {
    let cases: [(&str, (usize, usize, &str)); 22] = [
        ("out y;\ny = 1 $ 2;", (2, 7, "unexpected character `$`")),
        ("out y; y = 1", (1, 13, "expected `;`")),
        ("out y; y = 1 + ;", (1, 16, "expected a value")),
        ("out y; y = q;", (1, 12, "unknown name `q`")),
        ("in a;\nin a;", (2, 4, "`a` is declared two times")),
        (
            "in a; out y; a = 1; y = a;",
            (1, 14, "cannot assign to the input `a`"),
        ),
        (
            "param p = 1; out y; p = 2; y = p;",
            (1, 21, "cannot assign to the param `p`"),
        ),
        (
            "out y; y = v; v = 1;",
            (1, 12, "`v` is read before its assignment"),
        ),
        (
            "out y, z; y = 1;",
            (1, 8, "the output `z` never gets a value"),
        ),
        ("out y; y = foo(1);", (1, 12, "unknown function `foo`")),
        (
            "out y; y = min(1);",
            (1, 12, "`min` takes 2 arguments, not 1"),
        ),
        (
            "out y; y = sin(1, 2);",
            (1, 12, "`sin` takes 1 argument, not 2"),
        ),
        (
            "in a, b, c, d, e, f, g, h, i; out y; y = a;",
            (1, 28, "more than 8 ports"),
        ),
        (
            "out y; delay d[11]; y = 0;",
            (
                1,
                14,
                "the delay line `d` must be above 0 and at most 10 seconds",
            ),
        ),
        (
            "out y; state s; y = s.read(1);",
            (1, 21, "`s` is not a delay line"),
        ),
        (
            "out y; state s; s.write(1); y = 0;",
            (1, 17, "`s` is not a delay line"),
        ),
        (
            "out y; delay d[1]; y = d;",
            (1, 24, "`d` is a delay line: use `d.read(t)`"),
        ),
        (
            "out y; let pi = 3; y = pi;",
            (1, 12, "`pi` is a reserved name"),
        ),
        ("out y; y = (1;", (1, 14, "expected `)`")),
        (
            "param p = 5 [0, 1]; out y; y = p;",
            (1, 7, "the default of `p` is not in its range"),
        ),
        ("out y; y = 1; 3;", (1, 15, "expected a statement")),
        ("out y; y == 1;", (1, 10, "expected `=`")),
    ];
    for (source, (line, column, message)) in cases {
        assert_eq!(
            error(source),
            (line, column, message.to_owned()),
            "{source}"
        );
    }
    let long = format!("in x; out y; y = x{};", " + x".repeat(MAX_INSTRUCTIONS + 1));
    assert!(error(&long).2.contains("more than 4096 instructions"));
    assert_eq!(
        CoreProgram::compile("out y; y = q;")
            .unwrap_err()
            .to_string(),
        "line 1, column 12: unknown name `q`"
    );
}

#[test]
fn a_vm_of_another_program_gives_silence() {
    let small = CoreProgram::compile("out y; y = 1;").unwrap();
    let big = CoreProgram::compile("out y; state s; s = s + 1; y = s * 2;").unwrap();
    let mut vm = CoreVm::new(&small, RATE);
    let mut state = CoreState::new(&big, RATE);
    let mut out = [5.0; BLOCK];
    vm.run(&big, &mut state, &[], &[], &mut out, BLOCK);
    assert!(out.iter().all(|v| *v == 0.0));
}

/// The cost of the interpreter: run with
/// `cargo test -p sounder-patch --release core_cost -- --ignored --nocapture`.
#[test]
#[ignore = "a timing measurement for release builds"]
fn core_cost_per_instruction_block() {
    use std::time::Instant;
    let terms: String = (0..200)
        .map(|i| format!("let a{i} = x * {i}.5 + a;\n"))
        .collect();
    let block_source = format!("in x; out y; let a = x;\n{terms}y = a199;");
    let loop_source = format!(
        "in x; out y; state a;\n{}y = a;",
        (0..200)
            .map(|i| format!("a = a * 0.5 + x * {i}.5;\n"))
            .collect::<String>()
    );
    for (name, source) in [("block", block_source), ("loop", loop_source)] {
        let program = CoreProgram::compile(&source).unwrap();
        let mut state = CoreState::new(&program, RATE);
        let mut vm = CoreVm::new(&program, RATE);
        let input = ramp(BLOCK);
        let mut out = [0.0; BLOCK];
        let runs = 20_000;
        let start = Instant::now();
        for _ in 0..runs {
            vm.run(&program, &mut state, &[&input], &[], &mut out, BLOCK);
        }
        let nanos = start.elapsed().as_nanos() as f64 / runs as f64;
        let ops = (program.block_ops() + program.loop_ops()) as f64;
        println!(
            "{name}: {ops} ops, {:.1} ns per instruction-block of {BLOCK}, {:.2} ns per instruction-sample",
            nanos / ops,
            nanos / ops / BLOCK as f64
        );
        assert!(out.iter().all(|v| v.is_finite()));
    }
}
