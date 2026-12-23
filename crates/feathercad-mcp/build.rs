//! Embute no binário todos os `.fct` de `feathercad/biblioteca/**` (a biblioteca de componentes de fábrica).
//! Basta largar um arquivo novo na pasta e recompilar: nenhuma lista para editar.
//! E carimba a versão com o commit, para dar para ver quando o binário instalado ficou velho.

use std::{env, fs, path::Path, process::Command};

fn coletar(dir: &Path, saida: &mut Vec<(String, String)>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut itens: Vec<_> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
    itens.sort();
    for p in itens {
        if p.is_dir() {
            coletar(&p, saida);
        } else if p.extension().is_some_and(|e| e == "fct") {
            let nome = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            saida.push((nome, p.canonicalize().unwrap_or(p).to_string_lossy().replace('\\', "/")));
        }
    }
}

/// `0.1.0+cd91d4a.2026-12-22` (commit e data dele); fora do git, só a versão do pacote.
fn versao(repo: &Path) -> String {
    let pacote = env::var("CARGO_PKG_VERSION").unwrap();
    // Sem `.git` aqui, o git subiria até o repositório de outro projeto (pacote extraído dentro de um).
    if !repo.join(".git").exists() {
        return pacote;
    }
    let git = |args: &[&str]| {
        let s = Command::new("git").arg("-C").arg(repo).args(args).output().ok().filter(|s| s.status.success())?;
        Some(String::from_utf8_lossy(&s.stdout).trim().to_string()).filter(|s| !s.is_empty())
    };
    // O registro do HEAD muda a cada commit ou troca de ramo.
    if let Some(p) = git(&["rev-parse", "--git-path", "logs/HEAD"]).map(|p| repo.join(p)).filter(|p| p.exists()) {
        println!("cargo:rerun-if-changed={}", p.display());
    }
    git(&["log", "-1", "--no-show-signature", "--format=%h.%cs"]).map_or(pacote.clone(), |c| format!("{pacote}+{c}"))
}

fn main() {
    let repo = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    println!("cargo:rustc-env=FEATHERCAD_MCP_VERSAO={}", versao(&repo));
    let raiz = repo.join("biblioteca");
    println!("cargo:rerun-if-changed={}", raiz.display());
    let mut arquivos = Vec::new();
    coletar(&raiz, &mut arquivos);
    let mut codigo = String::from("pub const FABRICA: &[(&str, &str)] = &[\n");
    for (nome, caminho) in &arquivos {
        codigo.push_str(&format!("    ({nome:?}, include_str!({caminho:?})),\n"));
        println!("cargo:rerun-if-changed={caminho}");
    }
    codigo.push_str("];\n");
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("biblioteca.rs"), codigo).unwrap();
}
