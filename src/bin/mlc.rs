use mathlog::mir_backend::{
    build_and_run_c, build_and_run_c_sdl, build_and_run_csharp, build_and_run_js,
    android_project_files, build_and_run_rs, emit_c, emit_c_game, emit_c_gui, emit_csharp,
    emit_csharp_winforms, emit_js, emit_kotlin, emit_rs, windows_csproj,
};
use mathlog::{analyze_program, format_diagnostic, load_program, run_program};
use std::env;
use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode};

fn usage() {
    println!(
        "Mathlog bootstrap driver\n\
         \nUsage:\n\
         \x20 mlc check <file.mlog>              semantic/type check\n\
         \x20 mlc mir   <file.mlog>              print Mathlog IR\n\
         \x20 mlc run   <file.mlog>              execute with the bootstrap interpreter
                  \x20 mlc run   <file.mlog> --target c|js|rust|wasm|web|csharp|game|windows|kotlin|gui  compile and run
                  \x20 mlc build <file.mlog> --target c|js|rust|wasm|web|csharp|game|windows|kotlin|android|gui [-o dir] [--run] [--wait]
         \x20                                       emit artifacts (and run with --run; --wait: bloquer jusqu'à la fermeture de la fenêtre GUI)\n\
         \x20 mlc --help"
    );
}

fn trim_ext(p: &str) -> String {
    Path::new(p)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("app")
        .to_string()
}

/// Compile le C+X11 (fenêtre de bureau) et, si `--run`, l'exécute.
fn build_gui(dir: &str, mir: &str, want_run: bool, wait: bool) -> ExitCode {
    let c = emit_c_gui(mir);
    fs::write(Path::new(dir).join("main.c"), &c).expect("write main.c");
    let ok = Command::new("gcc")
        .arg(Path::new(dir).join("main.c"))
        .arg("-o")
        .arg(Path::new(dir).join("app"))
        .arg("-lX11")
        .arg("-lm")
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        eprintln!("error: gcc compile failed (libX11-dev requis)");
        return ExitCode::FAILURE;
    }
    if want_run {
        let bin = Path::new(dir).join("app");
        if wait {
            match Command::new(&bin).output() {
                Ok(output) => {
                    print!(
                        "{}{}",
                        String::from_utf8_lossy(&output.stdout),
                        String::from_utf8_lossy(&output.stderr)
                    );
                    return ExitCode::SUCCESS;
                }
                Err(error) => {
                    eprintln!("error: {error}");
                    return ExitCode::FAILURE;
                }
            }
        }
        // par défaut : on lance la fenêtre et on rend la main (pas d'attente
        // bloquante, même quand le shell est un TTY ou un cron). La sortie
        // du processus va dans un journal pour ne pas bloquer le pipe de
        // l'appelant (sinon `$(mlc run --target gui)` attendrait l'enfant).
        // ML_GUI_DUMP=1 : mode texte, exécution au premier plan et sortie
        // exactement celle de l'interpréteur (parité headless).
        let dump = std::env::var_os("ML_GUI_DUMP").is_some();
        if dump {
            match Command::new(&bin).output() {
                Ok(output) => {
                    print!(
                        "{}{}",
                        String::from_utf8_lossy(&output.stdout),
                        String::from_utf8_lossy(&output.stderr)
                    );
                    return ExitCode::SUCCESS;
                }
                Err(error) => {
                    eprintln!("error: {error}");
                    return ExitCode::FAILURE;
                }
            }
        }
        let log = Path::new(dir).join("gui.log");
        let file = fs::File::create(&log).expect("create gui.log");
        let err_file = file.try_clone().expect("clone gui.log");
        match Command::new(&bin)
            .stdout(std::process::Stdio::from(file))
            .stderr(std::process::Stdio::from(err_file))
            .spawn()
        {
            Ok(child) => {
                eprintln!(
                    "fenêtre X11 ouverte (PID {}) — --wait pour attendre la fermeture ; \
                     ML_GUI_DUMP=1 {} pour la sortie texte",
                    child.id(),
                    bin.display()
                );
                return ExitCode::SUCCESS;
            }
            Err(error) => {
                eprintln!("error: {error}");
                return ExitCode::FAILURE;
            }
        }
    }
    println!("écrit : {dir}/main.c et {dir}/app (fenêtre X11 ; ./app pour lancer)");
    ExitCode::SUCCESS
}

fn run_js(mir: &str) -> Result<String, String> {
    build_and_run_js(&emit_js(mir))
}

fn run_c(mir: &str) -> Result<String, String> {
    build_and_run_c(&emit_c(mir))
}

/// Écrit un projet WinForms (C#) dans `dir` et le compile avec `dotnet build`.
fn build_windows_project(dir: &Path, mir: &str) -> bool {
    let cs = emit_csharp_winforms(mir);
    fs::write(dir.join("Program.cs"), &cs).expect("write Program.cs");
    fs::write(dir.join("MathlogApp.csproj"), windows_csproj()).expect("write MathlogApp.csproj");
    let mut cmd = match mathlog::mir_backend::dotnet_command() {
        Some(c) => c,
        None => return false,
    };
    let output = cmd
        .current_dir(dir)
        .args(["build", "--nologo", "-v:q", "-o", "out"])
        .output();
    match output {
        Ok(output) if output.status.success() => true,
        Ok(output) => {
            // Le bruit de build va sur stderr : stdout reste la sortie
            // du programme (parité avec l'interpréteur).
            eprint!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            false
        }
        Err(error) => {
            eprintln!("error: {error}");
            false
        }
    }
}

/// Exécute le mode `--selftest` du programme Windows compilé.
fn run_windows(dir: &Path) -> bool {
    match Command::new(Path::new(dir).join("out/MathlogApp"))
        .arg("--selftest")
        .output()
    {
        Ok(output) => {
            print!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            output.status.success()
        }
        Err(error) => {
            eprintln!("error: {error}");
            false
        }
    }
}

fn run_rs(mir: &str) -> Result<String, String> {
    build_and_run_rs(&emit_rs(mir))
}

/// The wasm entry point lives in `src/bin/mlwasm.rs`; it is reused verbatim as
/// the cdylib library of a throwaway crate that depends on this package, so the
/// browser target cannot drift from the interpreter.
fn wasm_crate_source() -> String {
    let entry = fs::read_to_string(format!("{}/src/bin/mlwasm.rs", env!("CARGO_MANIFEST_DIR")))
        .expect("read src/bin/mlwasm.rs");
    format!(
        "{entry}\n\n#[no_mangle]\npub extern \"C\" fn ml_alloc(len: usize) -> *mut u8 {{\n    unsafe {{\n        std::alloc::alloc(std::alloc::Layout::from_size_align(len.max(1), 1).unwrap())\n    }}\n}}\n"
    )
}

fn build_wasm(source_dir: &str) -> Result<String, String> {
    let crate_dir = Path::new(source_dir).join(".wasmcrate");
    fs::create_dir_all(crate_dir.join("src")).map_err(|e| e.to_string())?;
    fs::write(
        crate_dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"mlwasm\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n[dependencies]\nmathlog = {{ path = \"{}\" }}\n",
            env!("CARGO_MANIFEST_DIR")
        ),
    )
    .map_err(|e| e.to_string())?;
    fs::write(crate_dir.join("src/lib.rs"), wasm_crate_source()).map_err(|e| e.to_string())?;
    let status = Command::new("cargo")
        .current_dir(&crate_dir)
        .args(["build", "--target", "wasm32-unknown-unknown", "--release", "--quiet"])
        .status()
        .map_err(|e| format!("cannot run cargo: {e}"))?;
    if !status.success() {
        return Err("wasm build failed".to_string());
    }
    let built = crate_dir.join("target/wasm32-unknown-unknown/release/mlwasm.wasm");
    let dest = Path::new(source_dir).join("mathlog.wasm");
    fs::copy(&built, &dest).map_err(|e| e.to_string())?;
    Ok(dest.display().to_string())
}

fn js_json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Encodage base64 sans dépendance : le widget wasm devient auto-porteur
/// (index.html + app.js, ouvrable depuis file:// sans fetch/CORS).
fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[(n >> 18) as usize % 64] as char);
        out.push(T[(n >> 12) as usize % 64] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize % 64] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize % 64] as char } else { '=' });
    }
    out
}

/// Comme `wasm_app_js`, mais avec le wasm embarqué (base64) au lieu d'un fetch.
fn wasm_app_js_embedded(source: &str, wasm_b64: &str) -> String {
    format!(
        "const SOURCE = {};\n\
         const bytes = Uint8Array.from(atob({}), c => c.charCodeAt(0));\n\
         const {{ instance }} = await WebAssembly.instantiate(bytes, {{}});\n\x20
         const ex = instance.exports;\n\x20
         const cap = 1 << 20;\n\x20
         const inPtr = ex.ml_alloc(SOURCE.length + 1);\n\x20
         new Uint8Array(ex.memory.buffer, inPtr, SOURCE.length).set(new TextEncoder().encode(SOURCE));\n\x20
         const outPtr = ex.ml_alloc(cap);\n\x20
         const n = ex.ml_run(inPtr, SOURCE.length, outPtr, cap);\n\x20
         document.getElementById('out').textContent = n >= 0\n\x20
             ? new TextDecoder().decode(new Uint8Array(ex.memory.buffer, outPtr, n))\n\x20
             : 'error: output buffer too small';\n",
        js_json_string(source),
        js_json_string(wasm_b64)
    )
}

fn run_wasm_node(source: &str, wasm: &str) -> Result<String, String> {
    let dir = env::temp_dir().join(format!("mathlog-wasm-{}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let runner = dir.join("run.js");
    fs::write(
        &runner,
        format!(
            "const fs = require('fs');\n\
             const bytes = fs.readFileSync({});\n\
             const src = fs.readFileSync({});\n\
             (async () => {{\n\
             \x20 const {{ instance }} = await WebAssembly.instantiate(bytes, {{}});\n\
             \x20 const ex = instance.exports;\n\
             \x20 const cap = 1 << 20;\n\
             \x20 const inPtr = ex.ml_alloc(src.length + 1);\n\
             \x20 new Uint8Array(ex.memory.buffer, inPtr, src.length).set(src);\n\
             \x20 const outPtr = ex.ml_alloc(cap);\n\
             \x20 const n = ex.ml_run(inPtr, src.length, outPtr, cap);\n\
             \x20 if (n < 0) {{ console.error('ml_run returned ' + n); process.exit(1); }}\n\
             \x20 process.stdout.write(Buffer.from(new Uint8Array(ex.memory.buffer, outPtr, n)).toString());\n\
             }})().catch(e => {{ console.error(e); process.exit(1); }});\n",
            js_json_string(wasm),
            js_json_string(source)
        ),
    )
    .map_err(|e| e.to_string())?;
    let output = Command::new("node")
        .arg(&runner)
        .output()
        .map_err(|e| format!("cannot run node: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Vérifie qu'un projet Android généré est complet, sans lancer Gradle ni kotlinc :
/// chaque fichier attendu existe sur le disque et n'est pas vide, et le cœur
/// MathlogProgram.kt expose la fonction top-level `runMathlog()` appelée par MainActivity.
fn verify_android_project(dir: &str, files: &[(&str, String)]) -> Result<(), String> {
    for (name, _) in files {
        let p = Path::new(dir).join(name);
        match fs::metadata(&p) {
            Ok(m) if m.is_file() && m.len() > 0 => {}
            Ok(_) => return Err(format!("fichier vide : {}", p.display())),
            Err(_) => return Err(format!("fichier manquant : {}", p.display())),
        }
    }
    let core_path = Path::new(dir).join("app/src/main/java/com/mathlog/app/MathlogProgram.kt");
    let core = fs::read_to_string(&core_path)
        .map_err(|e| format!("lecture de {} impossible : {e}", core_path.display()))?;
    if !core.contains("fun runMathlog()") {
        return Err("MathlogProgram.kt : runMathlog() absente".to_string());
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        usage();
        return ExitCode::FAILURE;
    }
    if args[0] == "--help" || args[0] == "-h" {
        usage();
        return ExitCode::SUCCESS;
    }
    let cmd = args[0].as_str();
    let mut target = String::from("js");
    let mut target_set = false;
    let mut out: Option<String> = None;
    let mut want_run = false;
    let mut wait = false;
    let mut path: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--target" | "-t" => {
                i += 1;
                target = args.get(i).cloned().unwrap_or_default();
                target_set = true;
            }
            "-o" | "--out" => {
                i += 1;
                out = args.get(i).cloned();
            }
            "--run" => want_run = true,
            "--wait" => wait = true,
            other if other.starts_with('-') => {
                eprintln!("error: unknown option '{other}'");
                return ExitCode::FAILURE;
            }
            other => path = Some(other.to_string()),
        }
        i += 1;
    }
    // `run` exige toujours l'exécution ; seul `build` attend --run.
    if cmd == "run" && target_set {
        want_run = true;
    }
    let path = match path {
        Some(p) => p,
        None => {
            usage();
            return ExitCode::FAILURE;
        }
    };
    let source = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(error) => {
            eprintln!("error: cannot read '{path}': {error}");
            return ExitCode::FAILURE;
        }
    };
    // `load_program` expands `use "path";` imports before analysis
    let program = match load_program(&path) {
        Ok(p) => p,
        Err(error) => {
            eprintln!("{}", format_diagnostic(&source, &error));
            return ExitCode::FAILURE;
        }
    };
    let mir = match analyze_program(&program) {
        Ok(analysis) => analysis.mir.render(),
        Err(error) => {
            eprintln!("{}", format_diagnostic(&source, &error));
            return ExitCode::FAILURE;
        }
    };

    const KNOWN_TARGETS: &[&str] = &[
        "c", "js", "rust", "wasm", "web", "csharp", "game", "windows", "kotlin", "android", "gui",
    ];
    if target_set && (cmd == "build" || cmd == "run") && !KNOWN_TARGETS.contains(&target.as_str()) {
        eprintln!("error: unknown target '{target}' (expected: c|js|rust|wasm|web|csharp|game|windows|kotlin|android|gui)");
        return ExitCode::FAILURE;
    }

    match cmd {
        "check" => {
            println!("ok: {path}");
            ExitCode::SUCCESS
        }
        "mir" => {
            print!("{mir}");
            ExitCode::SUCCESS
        }
        "kt" | "kotlin" => {
            print!("{}", emit_kotlin(&mir));
            ExitCode::SUCCESS
        }
        "run" => {
            // sans --target, `run` utilise l'interpréteur (comportement d'origine)
            if !target_set {
                match run_program(&program) {
                    Ok(result) => {
                        print!("{}", result.output);
                        ExitCode::SUCCESS
                    }
                    Err(error) => {
                        eprintln!("{}", format_diagnostic(&source, &error));
                        ExitCode::FAILURE
                    }
                }
            } else if target == "js" {
                match run_js(&mir) {
                    Ok(output) => {
                        print!("{output}");
                        ExitCode::SUCCESS
                    }
                    Err(error) => {
                        eprintln!("{error}");
                        ExitCode::FAILURE
                    }
                }
            } else if target == "rust" {
                match run_rs(&mir) {
                    Ok(output) => {
                        print!("{output}");
                        ExitCode::SUCCESS
                    }
                    Err(error) => {
                        eprintln!("{error}");
                        ExitCode::FAILURE
                    }
                }
            } else if target == "windows" {
                let dir = std::env::temp_dir().join(format!("ml_run_windows_{}", std::process::id()));
                let _ = fs::create_dir_all(&dir);
                if !build_windows_project(&dir, &mir) {
                    eprintln!("error: dotnet build failed (SDK .NET 10 requis)");
                    return ExitCode::FAILURE;
                }
                if want_run {
                    if cfg!(windows) {
                        if !run_windows(Path::new(&dir)) {
                            eprintln!("error: exécution Windows échouée (build réussi)");
                            return ExitCode::FAILURE;
                        }
                    } else {
                        // Le projet WinForms est livré pour Windows ; ici on
                        // prouve l'exécution avec la même entrée console C#,
                        // sinon `run` afficherait un simple « build réussi ».
                        match build_and_run_csharp(&emit_csharp(&mir)) {
                            Ok(output) => {
                                print!("{output}");
                                eprintln!(
                                    "[windows] exécution console C# OK sous Linux ; le projet WinForms est dans {}/Program.cs (lancement Windows)",
                                    dir.display()
                                );
                            }
                            Err(error) => {
                                eprintln!("note: exécution console C# impossible : {error}");
                                eprintln!("note: le projet WinForms est compilé ; l'exécution GUI nécessite Windows");
                            }
                        }
                    }
                }
                eprintln!("écrit : {}/Program.cs, MathlogApp.csproj", dir.display());
                return ExitCode::SUCCESS;
            } else if target == "csharp" {
                match build_and_run_csharp(&emit_csharp(&mir)) {
                    Ok(output) => {
                        print!("{output}");
                        ExitCode::SUCCESS
                    }
                    Err(error) => {
                        eprintln!("{error}");
                        ExitCode::FAILURE
                    }
                }
            } else if target == "wasm" {
                let tmp = env::temp_dir().join(format!("mathlog-wasm-run-{}", std::process::id()));
                let _ = fs::remove_dir_all(&tmp);
                let wasm = match build_wasm(tmp.to_str().unwrap_or("mathlog-wasm-run")) {
                    Ok(wasm) => wasm,
                    Err(error) => {
                        eprintln!("error: {error}");
                        return ExitCode::FAILURE;
                    }
                };
                match run_wasm_node(&path, &wasm) {
                    Ok(output) => {
                        print!("{output}");
                        return ExitCode::SUCCESS;
                    }
                    Err(error) => {
                        eprintln!("error: {error}");
                        return ExitCode::FAILURE;
                    }
                }
            } else if target == "game" {
                match build_and_run_c_sdl(&emit_c_game(&mir)) {
                    Ok(output) => {
                        print!("{output}");
                        ExitCode::SUCCESS
                    }
                    Err(error) => {
                        eprintln!("{error}");
                        ExitCode::FAILURE
                    }
                }
            } else if target == "gui" {
                let tmp = env::temp_dir().join(format!("mathlog-gui-run-{}", std::process::id()));
                let _ = fs::remove_dir_all(&tmp);
                fs::create_dir_all(&tmp).expect("create temp gui dir");
                return build_gui(tmp.to_str().unwrap_or("mathlog-gui-run"), &mir, true, wait);
            } else {
                match run_c(&mir) {
                    Ok(output) => {
                        print!("{output}");
                        ExitCode::SUCCESS
                    }
                    Err(error) => {
                        eprintln!("{error}");
                        ExitCode::FAILURE
                    }
                }
            }
        }
        "build" => {
            let dir = out.unwrap_or_else(|| format!("{}-{target}", trim_ext(&path)));
            if let Err(e) = fs::create_dir_all(&dir) {
                eprintln!("error: cannot create '{dir}': {e}");
                return ExitCode::FAILURE;
            }
            if target == "js" {
                let js = emit_js(&mir);
                fs::write(Path::new(&dir).join("app.js"), &js).expect("write app.js");
                let html = format!(
                    "<!doctype html>\n<meta charset=\"utf-8\">\n<title>Mathlog — {}</title>\n\
                     <style>body{{font-family:system-ui;margin:2rem}}pre{{background:#111;color:#eee;\n\
                     padding:1rem;border-radius:8px;min-height:12rem;white-space:pre-wrap}}</style>\n\
                     <h1>Mathlog</h1>\n<pre id=\"out\"></pre>\n<script src=\"app.js\"></script>\n",
                    trim_ext(&path)
                );
                fs::write(Path::new(&dir).join("index.html"), html).expect("write index.html");
                if want_run {
                    match build_and_run_js(&js) {
                        Ok(output) => {
                            print!("{output}");
                            return ExitCode::SUCCESS;
                        }
                        Err(error) => {
                            eprintln!("{error}");
                            return ExitCode::FAILURE;
                        }
                    }
                }
                println!("écrit : {dir}/app.js et {dir}/index.html");
                return ExitCode::SUCCESS;
            }
            if target == "gui" {
                return build_gui(&dir, &mir, want_run, wait);
            }
            if target == "web" {
                // application web autonome : un seul index.html avec le JS
                // inline (aucun serveur, aucun fichier app.js à charger).
                let js = emit_js(&mir);
                let inline = js.replace("</script", "<\\/script");
                fs::write(Path::new(&dir).join("app.js"), &js).expect("write app.js");
                let html = format!(
                    "<!doctype html>\n<meta charset=\"utf-8\">\n<title>Mathlog — {}</title>\n\
                      <style>body{{font-family:system-ui;margin:2rem}}pre{{background:#111;color:#eee;\n\
                      padding:1rem;border-radius:8px;min-height:12rem;white-space:pre-wrap}}</style>\n\
                      <h1>Mathlog</h1>\n<pre id=\"out\"></pre>\n<script>\n{inline}\n</script>\n",
                    trim_ext(&path)
                );
                fs::write(Path::new(&dir).join("index.html"), html).expect("write index.html");
                if want_run {
                    match build_and_run_js(&js) {
                        Ok(output) => {
                            print!("{output}");
                            return ExitCode::SUCCESS;
                        }
                        Err(error) => {
                            eprintln!("{error}");
                            return ExitCode::FAILURE;
                        }
                    }
                }
                println!("écrit : {dir}/index.html (autonome, JS inline) et {dir}/app.js");
                return ExitCode::SUCCESS;
            }
            if target == "kotlin" || target == "android" {
                // Projet Android (Gradle + Kotlin) généré depuis le MIR ; le
                // cœur MathlogProgram.kt est du Kotlin pur (pas d'import Android)
                // et se compile aussi pour la JVM. Avec --run, on le compile
                // avec kotlinc si disponible et on compare à l'interpréteur.
                let files = android_project_files(&mir);
                for (name, content) in &files {
                    let p = Path::new(&dir).join(name);
                    if let Some(parent) = p.parent() {
                        fs::create_dir_all(parent).ok();
                    }
                    if let Err(e) = fs::write(&p, content) {
                        eprintln!("error: cannot write '{}': {e}", p.display());
                        return ExitCode::FAILURE;
                    }
                }
                // Vérification de présence uniquement (pas de build Gradle) :
                // chaque fichier attendu existe et n'est pas vide, et le cœur
                // Kotlin expose bien runMathlog().
                if let Err(e) = verify_android_project(&dir, &files) {
                    eprintln!("error: projet Android incomplet : {e}");
                    return ExitCode::FAILURE;
                }
                println!(
                    "écrit : {dir} (projet Android Gradle + Kotlin, {} fichiers vérifiés)",
                    files.len()
                );
                if want_run {
                    let core = Path::new(&dir)
                        .join("app/src/main/java/com/mathlog/app/MathlogProgram.kt");
                    let tmp = std::env::temp_dir().join(format!("mlc_android_{}", std::process::id()));
                    let _ = fs::remove_dir_all(&tmp);
                    fs::create_dir_all(&tmp).ok();
                    fs::write(
                        tmp.join("Runner.kt"),
                        "package com.mathlog.app\nfun main() { System.out.print(runMathlog()) }\n",
                    )
                    .ok();
                    let compile = Command::new("kotlinc")
                        .arg("-nowarn")
                        .arg("-include-runtime")
                        .arg("-d")
                        .arg(tmp.join("app.jar"))
                        .arg(&core)
                        .arg(tmp.join("Runner.kt"))
                        .output();
                    match compile {
                        Ok(o) if o.status.success() => {
                            match Command::new("java")
                                .arg("-jar")
                                .arg(tmp.join("app.jar"))
                                .output()
                            {
                                Ok(r) if r.status.success() => {
                                    let got = String::from_utf8_lossy(&r.stdout).to_string();
                                    match run_program(&program) {
                                        Ok(expected) => {
                                            if got == expected.output {
                                                print!("{got}");
                                                println!("[android/jvm] OK — sortie identique à l'interpréteur");
                                                let _ = fs::remove_dir_all(&tmp);
                                                return ExitCode::SUCCESS;
                                            }
                                            eprintln!("[android/jvm] sortie différente\n--- got ---\n{got}\n--- expected ---\n{}", expected.output);
                                            let _ = fs::remove_dir_all(&tmp);
                                            return ExitCode::FAILURE;
                                        }
                                        Err(e) => {
                                            eprintln!("{e}");
                                            let _ = fs::remove_dir_all(&tmp);
                                            return ExitCode::FAILURE;
                                        }
                                    }
                                }
                                Ok(r) => {
                                    eprintln!("{}", String::from_utf8_lossy(&r.stderr));
                                    let _ = fs::remove_dir_all(&tmp);
                                    return ExitCode::FAILURE;
                                }
                                Err(e) => {
                                    eprintln!("cannot run jar: {e}");
                                    let _ = fs::remove_dir_all(&tmp);
                                    return ExitCode::FAILURE;
                                }
                            }
                        }
                        Ok(o) => {
                            eprintln!("kotlinc:\n{}", String::from_utf8_lossy(&o.stderr));
                            let _ = fs::remove_dir_all(&tmp);
                            return ExitCode::FAILURE;
                        }
                        Err(e) => {
                            println!("[android] kotlinc indisponible ({e}) : projet généré, compilation JVM non vérifiée");
                            let _ = fs::remove_dir_all(&tmp);
                        }
                    }
                }
                return ExitCode::SUCCESS;
            }
            if target == "rust" {
                let rs = emit_rs(&mir);
                fs::write(Path::new(&dir).join("main.rs"), &rs).expect("write main.rs");
                let ok = Command::new("rustc")
                    .arg("-O")
                    .arg(Path::new(&dir).join("main.rs"))
                    .arg("-o")
                    .arg(Path::new(&dir).join("app"))
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                if !ok {
                    eprintln!("error: rustc compile failed");
                    return ExitCode::FAILURE;
                }
                if want_run {
                    match Command::new(Path::new(&dir).join("app")).output() {
                        Ok(output) => {
                            print!(
                                "{}{}",
                                String::from_utf8_lossy(&output.stdout),
                                String::from_utf8_lossy(&output.stderr)
                            );
                            return ExitCode::SUCCESS;
                        }
                        Err(error) => {
                            eprintln!("error: {error}");
                            return ExitCode::FAILURE;
                        }
                    }
                }
                println!("écrit : {dir}/main.rs et {dir}/app");
                return ExitCode::SUCCESS;
            }
            if target == "wasm" {
                let wasm = match build_wasm(&dir) {
                    Ok(wasm) => wasm,
                    Err(error) => {
                        eprintln!("error: {error}");
                        return ExitCode::FAILURE;
                    }
                };
                let wasm_bytes = fs::read(&wasm).expect("read mathlog.wasm");
                let b64 = base64_encode(&wasm_bytes);
                let js = wasm_app_js_embedded(&source, &b64);
                fs::write(Path::new(&dir).join("app.js"), &js).expect("write app.js");
                // le module est INLINÉ dans index.html : un <script type="module">
                // externe est bloqué par CORS sur file://, l'inline ne l'est pas.
                let inline = js.replace("</script", "<\\/script");
                let html = format!(
                    "<!doctype html>\n<meta charset=\"utf-8\">\n<title>Mathlog — {}</title>\n\
                      <style>body{{font-family:system-ui;margin:2rem}}pre{{background:#111;color:#eee;\n\
                      padding:1rem;border-radius:8px;min-height:12rem;white-space:pre-wrap}}</style>\n\
                      <h1>Mathlog</h1>\n<pre id=\"out\"></pre>\n<script type=\"module\">\n{inline}\n</script>\n",
                    trim_ext(&path)
                );
                fs::write(Path::new(&dir).join("index.html"), html).expect("write index.html");
                if want_run {
                    match run_wasm_node(&path, &wasm) {
                        Ok(output) => {
                            print!("{output}");
                            return ExitCode::SUCCESS;
                        }
                        Err(error) => {
                            eprintln!("error: {error}");
                            return ExitCode::FAILURE;
                        }
                    }
                }
                println!("écrit : {dir}/mathlog.wasm, app.js et index.html");
                return ExitCode::SUCCESS;
            }
            if target == "windows" {
                if !build_windows_project(Path::new(&dir), &mir) {
                    eprintln!("error: dotnet build failed (SDK .NET 10 requis)");
                    return ExitCode::FAILURE;
                }
                if want_run {
                    if cfg!(windows) {
                        if !run_windows(Path::new(&dir)) {
                            eprintln!("error: exécution Windows échouée (build réussi)");
                            return ExitCode::FAILURE;
                        }
                    } else {
                        // Le projet WinForms est livré pour Windows ; ici on
                        // prouve l'exécution avec la même entrée console C#,
                        // sinon `run` afficherait un simple « build réussi ».
                        match build_and_run_csharp(&emit_csharp(&mir)) {
                            Ok(output) => {
                                print!("{output}");
                                eprintln!(
                                    "[windows] exécution console C# OK sous Linux ; le projet WinForms est dans {}/Program.cs (lancement Windows)",
                                    dir
                                );
                            }
                            Err(error) => {
                                eprintln!("note: exécution console C# impossible : {error}");
                                eprintln!("note: le projet WinForms est compilé ; l'exécution GUI nécessite Windows");
                            }
                        }
                    }
                }
                println!("écrit : {dir}/Program.cs, MathlogApp.csproj (cd {dir} && dotnet run)");
                return ExitCode::SUCCESS;
            }
            if target == "csharp" {
                let cs = emit_csharp(&mir);
                fs::write(Path::new(&dir).join("Program.cs"), &cs).expect("write Program.cs");
                fs::write(
                    Path::new(&dir).join("ML.csproj"),
                    "<Project Sdk=\"Microsoft.NET.Sdk\">\n\
                     \x20 <PropertyGroup>\n\
                     \x20  <OutputType>Exe</OutputType>\n\
                     \x20  <TargetFramework>net10.0</TargetFramework>\n\
                     \x20  <ImplicitUsings>disable</ImplicitUsings>\n\
                     \x20  <Nullable>disable</Nullable>\n\
                     \x20  <AssemblyName>ML</AssemblyName>\n\
                     \x20  <RootNamespace>Mathlog.Generated</RootNamespace>\n\
                     \x20 </PropertyGroup>\n\
                     </Project>\n",
                )
                .expect("write ML.csproj");
                let ok = Command::new("dotnet")
                    .current_dir(&dir)
                    .args(["build", "--nologo", "-v:q", "-o", "out"])
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                if !ok {
                    eprintln!("error: dotnet build failed (SDK .NET 10 requis)");
                    return ExitCode::FAILURE;
                }
                if want_run {
                    let exe = if cfg!(windows) { "out/ML.exe" } else { "out/ML" };
                    match Command::new(Path::new(&dir).join(exe)).output() {
                        Ok(output) => {
                            print!(
                                "{}{}",
                                String::from_utf8_lossy(&output.stdout),
                                String::from_utf8_lossy(&output.stderr)
                            );
                            return ExitCode::SUCCESS;
                        }
                        Err(error) => {
                            eprintln!("error: {error}");
                            return ExitCode::FAILURE;
                        }
                    }
                }
                println!("écrit : {dir}/Program.cs, ML.csproj et out/ML (cd {dir} && dotnet run)");
                return ExitCode::SUCCESS;
            }
            if target == "game" {
                let c = emit_c_game(&mir);
                fs::write(Path::new(&dir).join("main.c"), &c).expect("write main.c");
                let flags = Command::new("pkg-config")
                    .args(["--cflags", "--libs", "sdl2"])
                    .output()
                    .expect("pkg-config sdl2");
                if !flags.status.success() {
                    eprintln!("error: SDL2 dev files missing (pkg-config sdl2)");
                    return ExitCode::FAILURE;
                }
                let flags = String::from_utf8_lossy(&flags.stdout);
                let ok = Command::new("sh")
                    .arg("-c")
                    .arg(format!(
                        "gcc '{}' -o '{}' -lm {}",
                        Path::new(&dir).join("main.c").display(),
                        Path::new(&dir).join("app").display(),
                        flags.trim()
                    ))
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                if !ok {
                    eprintln!("error: gcc compile failed (SDL2)");
                    return ExitCode::FAILURE;
                }
                if want_run {
                    match Command::new(Path::new(&dir).join("app")).output() {
                        Ok(output) => {
                            print!(
                                "{}{}",
                                String::from_utf8_lossy(&output.stdout),
                                String::from_utf8_lossy(&output.stderr)
                            );
                            return ExitCode::SUCCESS;
                        }
                        Err(error) => {
                            eprintln!("error: {error}");
                            return ExitCode::FAILURE;
                        }
                    }
                }
                println!("écrit : {dir}/main.c et {dir}/app (SDL2)");
                return ExitCode::SUCCESS;
            }
            let c = emit_c(&mir);
            fs::write(Path::new(&dir).join("main.c"), &c).expect("write main.c");
            let ok = Command::new("gcc")
                .arg(Path::new(&dir).join("main.c"))
                .arg("-o")
                .arg(Path::new(&dir).join("app"))
                .arg("-lm")
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if !ok {
                eprintln!("error: gcc compile failed");
                return ExitCode::FAILURE;
            }
            if want_run {
                match Command::new(Path::new(&dir).join("app")).output() {
                    Ok(output) => {
                        print!(
                            "{}{}",
                            String::from_utf8_lossy(&output.stdout),
                            String::from_utf8_lossy(&output.stderr)
                        );
                        return ExitCode::SUCCESS;
                    }
                    Err(error) => {
                        eprintln!("error: {error}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            println!("écrit : {dir}/main.c et {dir}/app");
            ExitCode::SUCCESS
        }
        _ => {
            usage();
            ExitCode::FAILURE
        }
    }
}