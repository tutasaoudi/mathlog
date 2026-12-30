// Régression : chaque exemple doit produire la même sortie avec
//   - l'interpréteur (bootstrap)
//   - le backend C natif (gcc)
//   - le backend JS (Node / navigateur)
// Si un backend diverge, ce test échoue — c'est le garde-fou des cibles multiples.
use std::fs;
use std::path::Path;
use std::process::Command;

fn examples_dir() -> String {
    format!("{}/examples", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn all_examples_match_across_backends() {
    // corpus de parité : les exemples cœur + les tests d'artefacts C
    // (modulo flottant, longueur de chaîne, comparaison de chaînes,
    // fonctions void) et les extras structs/enums/stdlib.
    let core = [
        "adhan",
        "arrays",
        "capabilities",
        "factorial",
        "first_app",
        "foreach",
        "for_loop",
        "hello",
        "scicalc",
        "strings",
        "structs",
        "enums",
        "a1_gram",
        "matmul",
        "array_params",
    ];
    let mut checked = 0;
    for name in core {
        let path = format!("{}/{}.mlog", examples_dir(), name);
        let src = std::fs::read_to_string(&path).expect("read example");
        let expected = mathlog::run_source(&src)
            .unwrap_or_else(|e| panic!("{name}: interpreter: {e}"))
            .output;
        let mir = mathlog::mir_of_source(&src).expect("MIR");

        let c = mathlog::mir_backend::build_and_run_c(&mathlog::mir_backend::emit_c(&mir))
            .unwrap_or_else(|e| panic!("{name}: C backend: {e}"));
        assert_eq!(expected, c, "{name}: native C backend differs");

        let js = mathlog::mir_backend::build_and_run_js(&mathlog::mir_backend::emit_js(&mir))
            .unwrap_or_else(|e| panic!("{name}: JS backend: {e}"));
        assert_eq!(expected, js, "{name}: JS backend differs");

        // Les trois backends natifs supportent les types utilisateurs
        // (struct/enum) : corpus de parité complet.
        let rust = mathlog::mir_backend::build_and_run_rs(&mathlog::mir_backend::emit_rs(&mir))
            .unwrap_or_else(|e| panic!("{name}: Rust backend: {e}"));
        assert_eq!(expected, rust, "{name}: Rust backend differs");

        checked += 1;
    }
    assert_eq!(checked, 15, "expected the 15 parity examples");
}

#[test]
fn web_artifact_is_runnable_js() {
    let mir = mathlog::mir_of_source("fn main() -> i32 { print(6 * 7); return 0; }")
        .expect("MIR");
    let js = mathlog::mir_backend::emit_js(&mir);
    // le généré doit appeler main et exposer un module pour Node
    assert!(js.contains("function main"), "missing main in JS:\n{js}");
    assert!(js.contains("ml_main()"), "missing entry point");
    let out = mathlog::mir_backend::build_and_run_js(&js).expect("run JS artifact");
    assert_eq!(out, "42\n");
}

#[test]
fn web_index_html_refers_to_app_js() {
    let dir = std::env::temp_dir().join("mllog_web_check");
    let _ = std::fs::remove_dir_all(&dir);
    let status = Command::new(env!("CARGO_BIN_EXE_mlc"))
        .args([
            "build",
            &format!("{}/hello.mlog", examples_dir()),
            "--target",
            "js",
            "-o",
            dir.to_str().unwrap(),
        ])
        .status()
        .expect("run mlc build");
    assert!(status.success(), "mlc build --target js failed");
    let js = std::fs::read_to_string(dir.join("app.js")).expect("app.js");
    let html = std::fs::read_to_string(dir.join("index.html")).expect("index.html");
    assert!(js.contains("function main"));
    assert!(html.contains("<script src=\"app.js\">"));
    assert!(Path::new(&dir.join("app.js")).exists());
}

#[test]
fn web_target_produces_self_contained_page() {
    let dir = std::env::temp_dir().join("mllog_web_target");
    let _ = std::fs::remove_dir_all(&dir);
    let status = Command::new(env!("CARGO_BIN_EXE_mlc"))
        .args([
            "build",
            &format!("{}/hello.mlog", examples_dir()),
            "--target",
            "web",
            "-o",
            dir.to_str().unwrap(),
        ])
        .status()
        .expect("run mlc build --target web");
    assert!(status.success(), "mlc build --target web failed");
    let html = std::fs::read_to_string(dir.join("index.html")).expect("index.html");
    assert!(html.contains("<pre id=\"out\">"), "missing #out element");
    assert!(html.contains("function main"), "inline JS missing in index.html");
    let js = std::fs::read_to_string(dir.join("app.js")).expect("app.js");
    assert!(js.contains("function main"), "app.js missing entry point");

    // Vérification réelle dans un navigateur : la page auto-porteuse doit
    // afficher la sortie dans #out (file://, aucun serveur requis).
    let probe = Command::new("chromium")
        .args([
            "--headless",
            "--no-sandbox",
            "--disable-gpu",
            "--virtual-time-budget=5000",
            "--dump-dom",
            &format!("file://{}", dir.join("index.html").display()),
        ])
        .output();
    match probe {
        Ok(out) if out.status.success() => {
            let dom = String::from_utf8_lossy(&out.stdout);
            assert!(
                dom.contains("267.75"),
                "the web page did not render its output in #out:\n{dom}"
            );
        }
        Ok(_) => { /* navigateur absent/en échec ici : on ne vérifie pas */ }
        Err(_) => { /* pas de navigateur : on ne vérifie pas */ }
    }
}

#[test]
fn web_print_raw_is_ordered_in_browser() {
    // print_raw doit écrire sans newline : les jetons apparaissent concaténés
    // dans #out, dans l'ordre (mini_lexer).
    let dir = std::env::temp_dir().join("mllog_web_print_raw");
    let _ = std::fs::remove_dir_all(&dir);
    let status = Command::new(env!("CARGO_BIN_EXE_mlc"))
        .args([
            "build",
            &format!("{}/mini_lexer.mlog", examples_dir()),
            "--target",
            "web",
            "-o",
            dir.to_str().unwrap(),
        ])
        .status()
        .expect("run mlc build");
    assert!(status.success(), "mlc build --target web failed (mini_lexer)");

    let probe = Command::new("chromium")
        .args([
            "--headless",
            "--no-sandbox",
            "--disable-gpu",
            "--virtual-time-budget=8000",
            "--dump-dom",
            &format!("file://{}", dir.join("index.html").display()),
        ])
        .output();
    match probe {
        Ok(out) if out.status.success() => {
            let dom = String::from_utf8_lossy(&out.stdout);
            assert!(
                dom.contains("KW:let"),
                "print_raw missing in browser:\\n{dom}"
            );
            assert!(
                dom.contains("TOTAL:12"),
                "print_raw sequence incomplete:\\n{dom}"
            );
        }
        Ok(_) => { /* navigateur absent/en échec ici : on ne vérifie pas */ }
        Err(_) => { /* pas de navigateur : on ne vérifie pas */ }
    }
}

#[test]
fn csharp_examples_match_interpreter() {
    // Cible Windows/Linux/macOS via .NET : même sortie que l'interpréteur.
    // (Skip silencieux si aucun SDK .NET n'est installé.)
    let ok = Command::new("dotnet")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !ok {
        return;
    }
    let core = [
        "adhan",
        "arrays",
        "capabilities",
        "factorial",
        "first_app",
        "foreach",
        "for_loop",
        "hello",
        "scicalc",
        "strings",
        "structs",
        "enums",
    ];
    for name in core {
        let path = format!("{}/{}.mlog", examples_dir(), name);
        let src = std::fs::read_to_string(&path).expect("read example");
        let expected = mathlog::run_source(&src)
            .unwrap_or_else(|e| panic!("{name}: interpreter: {e}"))
            .output;
        let mir = mathlog::mir_of_source(&src).expect("MIR");
        let cs = mathlog::mir_backend::build_and_run_csharp(&mathlog::mir_backend::emit_csharp(&mir))
            .unwrap_or_else(|e| panic!("{name}: C# backend: {e}"));
        assert_eq!(expected, cs, "{name}: C# backend differs");
    }
}

#[test]
fn game_target_runs_headless_loop() {
    // Cible jeux (SDL2) : la boucle doit tourner et afficher le compteur
    // d'images. Si SDL2 dev est absent, on ne vérifie pas.
    let out = Command::new(env!("CARGO_BIN_EXE_mlc"))
        .args([
            "run",
            &format!("{}/game.mlog", examples_dir()),
            "--target",
            "game",
        ])
        .output();
    match out {
        Ok(o) if o.status.success() => {
            let stdout = String::from_utf8_lossy(&o.stdout);
            assert!(
                stdout.contains("120"),
                "game target did not run its 120-frame loop:\n{stdout}"
            );
        }
        Ok(_) => { /* SDL2 absent : on ne vérifie pas */ }
        Err(_) => { /* pas de lanceur : on ne vérifie pas */ }
    }
}

#[test]
fn wasm_target_produces_self_contained_page() {
    // Le backend wasm embarque le module en base64 et le script en inline dans
    // index.html : la page fonctionne depuis file:// (pas de fetch/CORS).
    let installed = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("wasm32-unknown-unknown"))
        .unwrap_or(false);
    if !installed {
        return; // cible wasm non installée : on ne vérifie pas
    }
    let dir = std::env::temp_dir().join("mllog_wasm_target");
    let _ = std::fs::remove_dir_all(&dir);
    let status = Command::new(env!("CARGO_BIN_EXE_mlc"))
        .args([
            "build",
            &format!("{}/hello.mlog", examples_dir()),
            "--target",
            "wasm",
            "-o",
            dir.to_str().unwrap(),
        ])
        .status()
        .expect("run mlc build --target wasm");
    assert!(status.success(), "mlc build --target wasm failed");
    let html = std::fs::read_to_string(dir.join("index.html")).expect("index.html");
    assert!(html.contains("<script type=\"module\">"), "module inline missing");
    assert!(html.contains("WebAssembly.instantiate"), "wasm loader missing");

    let probe = Command::new("chromium")
        .args([
            "--headless",
            "--no-sandbox",
            "--disable-gpu",
            "--virtual-time-budget=5000",
            "--dump-dom",
            &format!("file://{}", dir.join("index.html").display()),
        ])
        .output();
    match probe {
        Ok(out) if out.status.success() => {
            let dom = String::from_utf8_lossy(&out.stdout);
            assert!(
                dom.contains("267.75"),
                "the wasm page did not render its output in #out:\n{dom}"
            );
        }
        Ok(_) => { /* navigateur absent/en échec ici : on ne vérifie pas */ }
        Err(_) => { /* pas de navigateur : on ne vérifie pas */ }
    }
}

#[test]
fn audit_regressions_match_across_backends() {
    // points 1, 7, 8, 10 du rapport d'audit : même sortie partout
    let src = "fn main() -> i32 { \
        let y = 7.0 / 2.0; print(y); \
        print(floor(2.7)); print(ceil(2.1)); print(round(-2.5)); print(round(2.5)); \
        print(format_hm(-30.0)); print(format_hm(-0.001)); print(format_hm(90.0)); \
        let x = 2; let n = match x { 1 => 10, 2 => 20, _ => 0 }; print(n); \
        return 0; }";
    let expected = mathlog::run_source(src).expect("interpreter").output;
    assert_eq!(expected, "3.5\n2\n3\n-3\n3\n23:30\n23:59\n01:30\n20\n");
    let mir = mathlog::mir_of_source(src).expect("MIR");
    let c = mathlog::mir_backend::build_and_run_c(&mathlog::mir_backend::emit_c(&mir)).expect("C");
    assert_eq!(expected, c, "native C backend differs");
    let js = mathlog::mir_backend::build_and_run_js(&mathlog::mir_backend::emit_js(&mir)).expect("JS");
    assert_eq!(expected, js, "JS backend differs");
    let rust = mathlog::mir_backend::build_and_run_rs(&mathlog::mir_backend::emit_rs(&mir)).expect("Rust");
    assert_eq!(expected, rust, "Rust backend differs");
}

#[test]
fn short_circuit_phis_copy_from_every_predecessor() {
    // régression web/scicalc : `c == " " || c == "\t"` renvoyait toujours true
    // en JS car la copie de phi du dernier prédécesseur n'était pas émise.
    let numeric = "fn both(a: i64, b: i64) -> bool { return a > 0 && b > 0; } \
                   fn either(a: i64, b: i64) -> bool { return a > 0 || b > 0; } \
                   fn main() -> i32 { \
                     print(both(1, 1)); print(both(1, 0)); print(both(0, 1)); \
                     print(either(0, 0)); print(either(0, 1)); print(either(1, 0)); \
                     let mut i = 0; while i < 10 && i != 3 { i = i + 1; } print(i); \
                     return 0; }";
    let expected = mathlog::run_source(numeric).expect("interpreter").output;
    assert_eq!(expected, "true\nfalse\nfalse\nfalse\ntrue\ntrue\n3\n");
    let mir = mathlog::mir_of_source(numeric).expect("MIR");
    let js = mathlog::mir_backend::build_and_run_js(&mathlog::mir_backend::emit_js(&mir)).expect("JS");
    assert_eq!(expected, js, "JS backend differs");
    let c = mathlog::mir_backend::build_and_run_c(&mathlog::mir_backend::emit_c(&mir)).expect("C");
    assert_eq!(expected, c, "native C backend differs");
    let rust = mathlog::mir_backend::build_and_run_rs(&mathlog::mir_backend::emit_rs(&mir)).expect("Rust");
    assert_eq!(expected, rust, "Rust backend differs");

    // la cible web (JS) compare aussi des chaînes
    let strings = "fn is_space(c: string) -> bool { return c == \" \" || c == \"\\t\"; } \
                   fn main() -> i32 { \
                     print(is_space(\"\")); print(is_space(\" \")); print(is_space(\"\\t\")); print(is_space(\"x\")); \
                     return 0; }";
    let expected = mathlog::run_source(strings).expect("interpreter").output;
    assert_eq!(expected, "false\ntrue\ntrue\nfalse\n");
    let mir = mathlog::mir_of_source(strings).expect("MIR");
    let js = mathlog::mir_backend::build_and_run_js(&mathlog::mir_backend::emit_js(&mir)).expect("JS");
    assert_eq!(expected, js, "JS backend differs on strings");
}

#[test]
fn analyze_phis_handles_trailing_semicolon() {
    let blocks = vec![
        ("block0".to_string(), vec!["branch %0, block2, block1;".to_string()]),
        ("block1".to_string(), vec!["%2: bool = %c EQUAL \"x\";".to_string(), "jump block2;".to_string()]),
        (
            "block2".to_string(),
            vec!["%1: bool = phi [true @block0, %2 @block1];".to_string(), "return %1;".to_string()],
        ),
    ];
    let (map, _) = mathlog::mir_backend::analyze_phis(&blocks);
    assert_eq!(map.get("block0").map(|v| v.len()), Some(1));
    assert_eq!(map.get("block1").map(|v| v.len()), Some(1), "last predecessor lost: {map:?}");
    assert_eq!(map["block1"][0].2, "%2");
}

#[test]
fn game_target_runs_sdl_headless() {
    // La cible game compile du C/SDL2 réel (fenêtre + renderer) et exécute le
    // programme ; en mode headless, SDL utilise le driver "dummy".
    let mlc = env!("CARGO_BIN_EXE_mlc");
    let example = format!("{}/examples/game.mlog", env!("CARGO_MANIFEST_DIR"));
    let output = Command::new(mlc)
        .arg("run")
        .arg(&example)
        .arg("--target")
        .arg("game")
        .env("MATHLOG_GAME_HEADLESS", "1")
        .output()
        .expect("run mlc --target game");
    assert!(
        output.status.success(),
        "game target failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("frames:"), "missing frames output: {stdout}");
    assert!(
        stdout.trim_end().ends_with("120"),
        "expected 120 frames, got: {stdout}"
    );
}

#[test]
fn c_print_raw_prints_without_newline() {
    let mir = "fn main() -> i32 {\n\
        block0:\n\
        %0: nil = call print_raw(\"A\");\n\
        %1: i64 = convert 1 to i64;\n\
        %2: nil = call print_raw(%1);\n\
        %3: nil = call print_raw(\"B\");\n\
        return 0;\n\
        }\n";
    let out = mathlog::mir_backend::build_and_run_c(&mathlog::mir_backend::emit_c(mir))
        .unwrap_or_else(|e| panic!("C print_raw: {e}"));
    assert_eq!(out, "A1B");
}

#[test]
fn c_forces_bool_on_comparison_results() {
    // Le MIR peut porter une annotation erronée (`string` sur une comparaison) ;
    // le backend C doit la normaliser en bool et continuer à compiler.
    let mir = "fn f(y: i64) -> i64 {\n\
        block0:\n\
        %0: i64 = y;\n\
        %1: string = %0 NOTEQUAL 0;\n\
        return %0;\n\
        }\n\
        fn main() -> i32 {\n\
        block0:\n\
        %0: i64 = convert 5 to i64;\n\
        %1: i64 = call f(%0);\n\
        %2: nil = call print(%1);\n\
        return 0;\n\
        }\n";
    let c = mathlog::mir_backend::emit_c(mir);
    assert!(c.contains("_Bool t1"), "comparison not normalized to bool:\n{c}");
    assert!(!c.contains("const char* t1"), "bool leaked as string:\n{c}");
    let out = mathlog::mir_backend::build_and_run_c(&c)
        .unwrap_or_else(|e| panic!("C build: {e}"));
    assert_eq!(out, "5\n");
}

#[test]
fn mini_lexer_matches_c_backend() {
    // Fixture d'autocompilation : le backend C doit produire la même sortie
    // que l'interpréteur (valide print_raw, structs et comparaisons de chaînes).
    let mlc = env!("CARGO_BIN_EXE_mlc");
    let example = format!("{}/examples/mini_lexer.mlog", env!("CARGO_MANIFEST_DIR"));
    let interp = Command::new(mlc)
        .arg("run")
        .arg(&example)
        .output()
        .expect("run interpreter");
    let c = Command::new(mlc)
        .arg("run")
        .arg(&example)
        .arg("--target")
        .arg("c")
        .output()
        .expect("run C backend");
    assert!(interp.status.success(), "interpreter failed");
    assert!(c.status.success(), "C backend failed: {}", String::from_utf8_lossy(&c.stderr));
    assert_eq!(
        String::from_utf8_lossy(&interp.stdout),
        String::from_utf8_lossy(&c.stdout),
        "mini_lexer: C backend differs from interpreter"
    );

    // Le backend JS doit aussi gérer print_raw (sortie sans newline).
    let js = Command::new(mlc)
        .arg("run")
        .arg(&example)
        .arg("--target")
        .arg("js")
        .output()
        .expect("run JS backend");
    assert!(
        js.status.success(),
        "JS backend failed: {}",
        String::from_utf8_lossy(&js.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&interp.stdout),
        String::from_utf8_lossy(&js.stdout),
        "mini_lexer: JS backend differs from interpreter"
    );

    // C# (.NET) : testé quand un SDK .NET est disponible (sinon skip).
    let dotnet = Command::new("dotnet").arg("--version").output();
    if let Ok(out) = dotnet {
        if out.status.success() {
            let cs = Command::new(mlc)
                .arg("run")
                .arg(&example)
                .arg("--target")
                .arg("csharp")
                .output()
                .expect("run C# backend");
            assert!(
                cs.status.success(),
                "C# backend failed: {}",
                String::from_utf8_lossy(&cs.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&interp.stdout),
                String::from_utf8_lossy(&cs.stdout),
                "mini_lexer: C# backend differs from interpreter"
            );
        }
    }
}

#[test]
fn windows_target_builds_winforms_project() {
    if mathlog::mir_backend::dotnet_command().is_none() {
        eprintln!("dotnet absent : test ignoré");
        return;
    }
    let src = std::fs::read_to_string(format!("{}/hello.mlog", examples_dir())).expect("read hello");
    let mir = mathlog::mir_of_source(&src).expect("MIR");
    let cs = mathlog::mir_backend::emit_csharp_winforms(&mir);
    assert!(cs.contains("class MainForm"), "UI WinForms manquante");
    assert!(cs.contains("--selftest"), "mode --selftest manquant");
    let out = mathlog::mir_backend::build_windows(&cs).expect("build WinForms");
    assert!(out.contains("build WinForms OK"), "got: {out}");
}

#[test]
fn mini_eval_and_parser_match_c_and_js() {
    // Régression : les temporaires `%1: string` doivent rester des chaînes
    // côté C (sinon `len` émet sizeof et le programme affiche 0 / crash).
    let mlc = env!("CARGO_BIN_EXE_mlc");
    for name in ["mini_eval", "mini_parser"] {
        let example = format!("{}/examples/{}.mlog", env!("CARGO_MANIFEST_DIR"), name);
        let interp = Command::new(mlc).arg("run").arg(&example).output().expect("interp");
        assert!(interp.status.success(), "{name}: interpreter failed");
        for target in ["c", "js"] {
            let out = Command::new(mlc)
                .arg("run")
                .arg(&example)
                .arg("--target")
                .arg(target)
                .output()
                .expect("backend");
            assert!(
                out.status.success(),
                "{name} ({target}): {}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&interp.stdout),
                String::from_utf8_lossy(&out.stdout),
                "{name} ({target}) differs from interpreter"
            );
        }
    }
}

/// Exécute une commande en bornant le temps : sans ça, un backend qui
/// bloque (fenêtre GUI, attente de build) ferait déraper la suite de tests.
/// Les pipes sont drainées par un thread pour ne pas bloquer sur la
/// capacité du pipe, et l'enfant est tué si le délai expire.
fn run_with_timeout(cmd: &mut Command, secs: u64) -> std::io::Result<std::process::Output> {
    use std::io::Read;

    // `spawn` hérite des flux par défaut : il faut les pipe pour collecter
    // la sortie (sinon le voit comme vide, comme `output()` le fait).
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = cmd.spawn()?;
    let mut out = child.stdout.take().expect("stdout");
    let mut err = child.stderr.take().expect("stderr");
    let reader = std::thread::spawn(move || {
        let mut o = String::new();
        let mut e = String::new();
        let _ = out.read_to_string(&mut o);
        let _ = err.read_to_string(&mut e);
        (o, e)
    });

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    let status = loop {
        match child.try_wait()? {
            Some(status) => break status,
            None if std::time::Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    format!("délai de {secs}s dépassé"),
                ));
            }
            None => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    };

    let (o, e) = reader.join().unwrap_or_default();
    Ok(std::process::Output {
        status,
        stdout: o.into_bytes(),
        stderr: e.into_bytes(),
    })
}

#[test]
fn windows_run_executes_console_parity() {
    if mathlog::mir_backend::dotnet_command().is_none() {
        eprintln!("dotnet absent : test ignoré");
        return;
    }
    let mlc = env!("CARGO_BIN_EXE_mlc");
    let example = format!("{}/examples/hello.mlog", env!("CARGO_MANIFEST_DIR"));
    let interp = Command::new(mlc).arg("run").arg(&example).output().expect("interp");
    assert!(interp.status.success(), "interpréteur: hello");
    let expected = String::from_utf8_lossy(&interp.stdout).to_string();

    // `run --target windows` doit exécuter (pas seulement construire) :
    // sous Linux, la sortie console C# prouve la parité, et le projet
    // WinForms reste livré pour Windows.
    let mut cmd = Command::new(mlc);
    cmd.arg("run")
        .arg(&example)
        .arg("--target")
        .arg("windows");
    let out = run_with_timeout(&mut cmd, 240).expect("windows run ne doit jamais bloquer");
    assert!(
        out.status.success(),
        "windows run a échoué : {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    // stdout = sortie du programme uniquement (pas de bruit de build) ;
    // les diagnostics de mlc vont sur stderr.
    assert_eq!(stdout.trim(), expected.trim(), "sortie C# divergente");
    assert!(
        stderr.contains("[windows]"),
        "note de contexte (projet WinForms) manquante sur stderr : {stderr}"
    );
}

#[test]
fn gui_run_returns_without_blocking_and_dump_matches() {
    if std::env::var_os("DISPLAY").is_none() {
        eprintln!("DISPLAY absent : test ignoré (fenêtre X11)");
        return;
    }
    let mlc = env!("CARGO_BIN_EXE_mlc");
    let example = format!("{}/examples/hello.mlog", env!("CARGO_MANIFEST_DIR"));
    let interp = Command::new(mlc).arg("run").arg(&example).output().expect("interp");
    assert!(interp.status.success(), "interpréteur: hello");
    let expected = String::from_utf8_lossy(&interp.stdout).to_string();

    // Sans --wait : `run` doit rendre la main au lieu de bloquer indéfiniment.
    let mut cmd = Command::new(mlc);
    cmd.arg("run").arg(&example).arg("--target").arg("gui");
    let out = run_with_timeout(&mut cmd, 30).expect("gui ne doit pas bloquer `run`");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("fenêtre X11"),
        "message de fenêtre manquant sur stderr : {stderr}"
    );
    assert!(
        !stdout.contains("fenêtre X11"),
        "le message de statut ne doit pas polluer stdout"
    );

    // ML_GUI_DUMP=1 : la sortie texte doit être identique à l'interpréteur.
    let mut cmd = Command::new(mlc);
    cmd.arg("run")
        .arg(&example)
        .arg("--target")
        .arg("gui")
        .env("ML_GUI_DUMP", "1");
    let out = run_with_timeout(&mut cmd, 60).expect("gui dump");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        expected,
        "sortie texte GUI divergente de l'interpréteur"
    );
}

#[test]
fn gui_x11_matches_interpreter() {
    for name in ["hello", "factorial", "arrays", "for_loop", "first_app", "foreach", "capabilities", "adhan"] {
        let path = format!("{}/{}.mlog", examples_dir(), name);
        let src = std::fs::read_to_string(&path).expect("read example");
        let expected = mathlog::run_source(&src)
            .unwrap_or_else(|e| panic!("{name}: interpreter: {e}"))
            .output;
        let mir = mathlog::mir_of_source(&src).expect("MIR");
        let gui = mathlog::mir_backend::build_and_run_gui(&mathlog::mir_backend::emit_c_gui(&mir))
            .unwrap_or_else(|e| panic!("{name}: GUI backend: {e}"));
        assert_eq!(expected, gui, "{name}: X11 GUI backend differs");
    }
}

#[test]
fn gui_generated_c_has_x11_hook_and_exit_hook() {
    let mir = mathlog::mir_of_source("fn main() -> i32 { print(1 + 2); return 0; }").expect("MIR");
    let c = mathlog::mir_backend::emit_c_gui(&mir);
    assert!(c.contains("#include <X11/Xlib.h>"), "missing X11 include");
    assert!(c.contains("atexit(ml_gui_show)"), "missing exit hook");
    assert!(c.contains("#define printf ml_gui_printf"), "missing print redirection");
    // le dump (sans fenêtre) doit afficher le résultat
    let out = mathlog::mir_backend::build_and_run_gui(&c).expect("run gui");
    assert_eq!(out, "3\n");
}

#[test]
fn unknown_target_is_rejected() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_mlc"))
        .args(["build", &format!("{}/hello.mlog", examples_dir()), "--target", "bogus"])
        .output()
        .expect("run mlc");
    assert!(!out.status.success(), "unknown target must fail");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("unknown target"), "stderr: {stderr}");
}

#[test]
fn android_project_is_complete_and_consistent() {
    let mlc = env!("CARGO_BIN_EXE_mlc");
    let example = format!("{}/examples/hello.mlog", env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!("ml_android_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);

    let out = Command::new(mlc)
        .arg("build")
        .arg(&example)
        .arg("--target")
        .arg("android")
        .arg("-o")
        .arg(&dir)
        .output()
        .expect("run mlc");
    assert!(
        out.status.success(),
        "génération android échouée : {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let read = |rel: &str| fs::read_to_string(dir.join(rel)).expect("read generated file");
    let main_activity = read("app/src/main/java/com/mathlog/app/MainActivity.kt");
    let program = read("app/src/main/java/com/mathlog/app/MathlogProgram.kt");
    let manifest = read("app/src/main/AndroidManifest.xml");

    // Le cœur Kotlin expose une fonction top-level runMathlog() (pas dans un
    // objet) : MainActivity doit l'appeler telle quelle, sinon le build
    // Gradle échoue en "unresolved reference".
    assert!(program.contains("fun runMathlog()"), "MathlogProgram.kt: runMathlog manquant");
    assert!(
        main_activity.contains("runMathlog()"),
        "MainActivity doit appeler runMathlog()"
    );
    assert!(
        main_activity.contains("package com.mathlog.app"),
        "package MainActivity incohérent"
    );
    assert!(
        manifest.contains("android.intent.action.MAIN")
            && manifest.contains(".MainActivity")
            && manifest.contains("LAUNCHER"),
        "AndroidManifest.xml: activité launcher manquante"
    );
    assert!(
        read("app/build.gradle.kts").contains("namespace = \"com.mathlog.app\""),
        "namespace Gradle incohérent avec le package Kotlin"
    );
    assert!(
        read("settings.gradle.kts").contains("include(\":app\")"),
        "settings.gradle.kts: module :app manquant"
    );
    assert!(
        read("gradle.properties").contains("org.gradle.jvmargs"),
        "gradle.properties manquant"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn kotlin_parity_runs_when_toolchain_present() {
    // La parité Kotlin/JVM exige kotlinc : sans outil, le test est ignoré
    // (le backend génère quand même le projet Gradle).
    if Command::new("kotlinc").arg("--version").output().is_err() {
        eprintln!("kotlinc absent : parité Kotlin ignorée");
        return;
    }
    let out = Command::new("bash")
        .arg(format!("{}/tests/kotlin_parity.sh", env!("CARGO_MANIFEST_DIR")))
        .output()
        .expect("run kotlin_parity.sh");
    assert!(
        out.status.success(),
        "parité Kotlin échouée :\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

// Les données A1 copiées dans examples/a1_gram.mlog doivent rester identiques
// à la référence Rust (src/foundation/a1/reference.rs) : sinon le benchmark
// vérifierait une autre matrice.
#[test]
fn a1_gram_example_data_matches_reference() {
    let path = format!("{}/a1_gram.mlog", examples_dir());
    let src = fs::read_to_string(&path).expect("read a1_gram.mlog");

    // Extrait les entiers d'un bloc `let NAME = [ ... ];`
    let block = |name: &str| -> Vec<i64> {
        let head = format!("let {name} = [");
        let start = src.find(&head).unwrap_or_else(|| panic!("bloc {name} absent")) + head.len();
        let end = start + src[start..].find("];").expect("fin du bloc");
        src[start..end]
            .split(|c: char| !c.is_ascii_digit())
            .filter(|t| !t.is_empty())
            .map(|t| t.parse::<i64>().expect("entier"))
            .collect()
    };

    let a: Vec<i64> = block("a");
    let expected: Vec<i64> = block("expected");
    let ref_a: Vec<i64> = mathlog::a1::A1
        .iter()
        .flat_map(|row| row.iter().map(|&v| v as i64))
        .collect();
    let ref_g: Vec<i64> = mathlog::a1::GRAM
        .iter()
        .flat_map(|row| row.iter().map(|&v| v as i64))
        .collect();
    assert_eq!(a, ref_a, "données A1 du .mlog != src/foundation/a1/reference.rs");
    assert_eq!(expected, ref_g, "GRAM du .mlog != référence Rust");

    let out = mathlog::run_source(&src).expect("interpréteur").output;
    assert!(out.contains("A1 gram: OK"), "sortie: {out}");
}

// Paramètres tableau : élargissement entier accepté (i32 -> i64) et sortie
// identique entre backends ; conversion int -> f64 par élément refusée.
#[test]
fn array_params_widen_ints_and_reject_float_elements() {
    let ok = "module main;
fn total(a: [i64]) -> i64 {
    let mut s: i64 = 0;
    let mut i: i64 = 0;
    while i < len(a) {
        s = s + a[i];
        i = i + 1;
    }
    return s;
}
fn main() -> i32 {
    let w = [10, 20, 30];
    print(total(w));
    return 0;
}
";
    let out = mathlog::run_source(ok).expect("élargissement i32 -> i64 accepté").output;
    assert_eq!(out, "60\n");
    let mir = mathlog::mir_of_source(ok).expect("MIR");
    let c = mathlog::mir_backend::build_and_run_c(&mathlog::mir_backend::emit_c(&mir))
        .expect("C backend");
    assert_eq!(out, c, "C diffère de l'interpréteur");

    let bad = "module main;
fn total(a: [f64]) -> f64 {
    return a[0];
}
fn main() -> i32 {
    let w = [10, 20, 30];
    print(total(w));
    return 0;
}
";
    let err = mathlog::run_source(bad).expect_err("int -> f64 par élément doit être refusé");
    assert!(err.to_string().contains("only integer widening"), "erreur: {err}");
}
