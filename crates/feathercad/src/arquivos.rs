//! Abrir e salvar desenhos e a lista de recentes. A leitura/gravação do DXF e do `.fcdz` é do `feathercad-io` (pela
//! `Ponte`); aqui só há disco e caixas de diálogo.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use feathercad_io::inicio::{self, ItemDeArquivo, Preferencias};
use feathercad_io::Formato;
use serde_json::json;

use crate::motor::{Estado, Motor};

/// A pasta de dados do app: `br.feathercad.app` (a do app antigo, para os recentes de antes continuarem valendo).
pub fn pasta_de_dados() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    };
    Some(base?.join("br.feathercad.app"))
}

fn arquivo_de_preferencias() -> Option<PathBuf> {
    pasta_de_dados().map(|p| p.join("inicio.json"))
}

fn agora_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub fn lembrar(caminho: &Path) {
    alterar(|p| p.adicionar_recente(&caminho.to_string_lossy(), agora_ms()));
}

/// As preferências da página inicial (recentes e pastas de projeto). Na primeira vez, `Documentos/FeatherCAD` já
/// entra em Projetos (pode ser tirada da lista depois).
pub fn preferencias() -> Preferencias {
    let Some(arq) = arquivo_de_preferencias() else { return Preferencias::default() };
    if !arq.exists() {
        if let Some(pasta) = pasta_padrao() {
            mudar_em(&arq, |p| {
                // Outra janela pode ter gravado enquanto esta esperava a vez.
                if *p == Preferencias::default() {
                    p.adicionar_projeto(&pasta.to_string_lossy());
                }
            });
        }
    }
    Preferencias::carregar(&arq)
}

/// Muda e grava as preferências da página inicial.
pub fn alterar(f: impl FnOnce(&mut Preferencias)) {
    if let Some(arq) = arquivo_de_preferencias() {
        mudar_em(&arq, f);
    }
}

/// Lê, muda e grava com a vez presa (`inicio.trava`): duas janelas do app não apagam a mudança uma da outra.
fn mudar_em(arq: &Path, f: impl FnOnce(&mut Preferencias)) {
    if let Some(d) = arq.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    // Sem trava (disco de rede), segue sem ela.
    let _vez = std::fs::File::create(arq.with_extension("trava")).ok().filter(|t| t.lock().is_ok());
    let mut p = Preferencias::carregar(arq);
    f(&mut p);
    let _ = p.gravar(arq);
}

/// `Documentos/FeatherCAD` (criada se não existir); `None` se não há como.
pub fn pasta_padrao() -> Option<PathBuf> {
    let casa = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)?;
    let docs = ["Documentos", "Documents"].iter().map(|d| casa.join(d)).find(|d| d.is_dir()).unwrap_or_else(|| casa.join("Documents"));
    let pasta = docs.join("FeatherCAD");
    std::fs::create_dir_all(&pasta).ok()?;
    Some(pasta)
}

/// Os recentes que ainda existem no disco, do mais novo ao mais antigo, com a hora em que foram abertos.
pub fn recentes() -> Vec<(ItemDeArquivo, u64)> {
    inicio::recentes_existentes(&preferencias())
}

/// A caixa "escolher pasta" (Projetos).
pub async fn escolher_pasta() -> Option<PathBuf> {
    let mut caixa = rfd::AsyncFileDialog::new();
    if let Some(p) = pasta_padrao() {
        caixa = caixa.set_directory(p);
    }
    caixa.pick_folder().await.map(|f| f.path().to_path_buf())
}

/// A miniatura (SVG) de um desenho do disco; vazia se não há o que mostrar. Lê e desenha só aqui, fora do desenho aberto.
pub fn miniatura(caminho: &Path) -> Option<String> {
    let bytes = std::fs::read(caminho).ok()?;
    let aberto = feathercad_io::abrir(&bytes).ok()?;
    feathercad_io::pdf::miniatura_svg(&aberto.doc, 320.0, 200.0)
}

/// Data e hora locais de um instante (ms desde 1970), como o `Intl` do app antigo: "11 de dez. de 2026, 21:14".
pub fn data(ms: u64) -> String {
    let (a, m, d, h, min) = partes_locais(ms);
    let meses = crate::idioma::t("inicio.meses");
    let mes = meses.split_whitespace().nth((m - 1) as usize).unwrap_or_default();
    crate::idioma::tv("inicio.dataHora", &[("dia", &d.to_string()), ("mes", mes), ("ano", &a.to_string()), ("hora", &format!("{h:02}:{min:02}"))])
}

/// (ano, mês, dia, hora, minuto) no fuso do sistema.
#[cfg(unix)]
fn partes_locais(ms: u64) -> (i64, i64, i64, i64, i64) {
    let s = (ms / 1000) as libc::time_t;
    // SAFETY: `tm` é só dados (zerar é válido) e `localtime_r` escreve apenas nele.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&s, &mut tm) }.is_null() {
        return partes_utc(ms);
    }
    (i64::from(tm.tm_year) + 1900, i64::from(tm.tm_mon) + 1, i64::from(tm.tm_mday), i64::from(tm.tm_hour), i64::from(tm.tm_min))
}

/// shortcut: no Windows a data sai em UTC (sem fuso); usar `GetTimeZoneInformation` quando alguém pedir.
#[cfg(not(unix))]
fn partes_locais(ms: u64) -> (i64, i64, i64, i64, i64) {
    partes_utc(ms)
}

fn partes_utc(ms: u64) -> (i64, i64, i64, i64, i64) {
    let s = (ms / 1000) as i64;
    let (dias, resto) = (s.div_euclid(86_400), s.rem_euclid(86_400));
    // Dias desde 1970 → data civil (algoritmo de Howard Hinnant).
    let z = dias + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d, resto / 3600, resto % 3600 / 60)
}

/// Abre o endereço (`https:` ou `mailto:`) no programa do sistema, como um argumento só, sem shell (no Windows, o
/// `cmd /c start` cortaria no `&`). Espera o abridor: `false` = nada abriu.
pub fn abrir_endereco(url: &str) -> bool {
    #[cfg(windows)]
    let r = std::process::Command::new("rundll32").arg("url.dll,FileProtocolHandler").arg(url).status();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(url).status();
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(url).status();
    // xdg-open: 3 é "sem programa para isso" e 4 é "não abriu"; outro número pode ser do próprio navegador ao fechar.
    r.is_ok_and(|s| !matches!(s.code(), Some(3 | 4)))
}

pub fn formato_do_caminho(caminho: &Path) -> Option<Formato> {
    caminho.extension().and_then(|e| e.to_str()).and_then(Formato::da_extensao)
}

fn eh_nuvem_de_pontos(caminho: &Path) -> bool {
    matches!(caminho.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(), Some("xyz" | "pts" | "csv" | "txt"))
}

/// A caixa "Abrir" (fora da thread da interface).
pub async fn escolher_para_abrir(pasta: Option<PathBuf>) -> Option<PathBuf> {
    let mut caixa = rfd::AsyncFileDialog::new()
        .add_filter("Todos os formatos (*.dxf, *.fcdz, *.xyz, *.pts, *.csv, *.txt)", &["dxf", "fcdz", "xyz", "pts", "csv", "txt"])
        .add_filter("Desenhos (DXF, FCDZ)", &["dxf", "fcdz"])
        .add_filter("Nuvem de pontos (XYZ, PTS, CSV, TXT)", &["xyz", "pts", "csv", "txt"]);
    if let Some(p) = pasta {
        caixa = caixa.set_directory(p);
    }
    caixa.pick_file().await.map(|f| f.path().to_path_buf())
}

/// O nome digitado sem extensão ganha a do formato. A caixa do sistema só confirmou o nome que a pessoa viu: se com a
/// extensão ele cai num arquivo que já existe, leva um número em vez de gravar por cima.
pub fn com_extensao(caminho: &Path, extensao: &str) -> PathBuf {
    let nome = caminho.file_name().unwrap_or_default().to_string_lossy();
    let livre = |p: &PathBuf| !p.exists();
    let primeiro = caminho.with_file_name(format!("{nome}.{extensao}"));
    std::iter::once(primeiro).chain((2..).map(|n| caminho.with_file_name(format!("{nome} ({n}).{extensao}")))).find(livre).unwrap_or_default()
}

/// A caixa "Salvar como", com o formato atual na frente. Sem extensão conhecida, ganha a do formato.
pub async fn escolher_para_salvar(atual: Option<PathBuf>, nome: String, padrao: Formato) -> Option<(PathBuf, Formato)> {
    let filtros = [(Formato::Dxf, "DXF"), (Formato::DxfR12, "DXF R12"), (Formato::Fcdz, "FeatherCAD (.fcdz)")];
    let mut caixa = rfd::AsyncFileDialog::new().set_file_name(nome);
    // A caixa não diz qual filtro ficou: com os dois DXF na lista, escolher o outro não valeria. Fica só o que se pediu.
    for (f, n) in filtros.iter().filter(|(f, _)| *f == padrao).chain(filtros.iter().filter(|(f, _)| f.extensao() != padrao.extensao() && *f != Formato::DxfR12)) {
        caixa = caixa.add_filter(*n, &[f.extensao()]);
    }
    if let Some(p) = atual.as_deref().and_then(Path::parent).filter(|p| p.is_dir()) {
        caixa = caixa.set_directory(p);
    }
    let mut caminho = caixa.save_file().await?.path().to_path_buf();
    // O DXF e o DXF R12 têm a mesma extensão: vale o que se pediu.
    let formato = formato_do_caminho(&caminho).filter(|f| f.extensao() != padrao.extensao()).unwrap_or(padrao);
    if formato_do_caminho(&caminho).is_none() {
        caminho = com_extensao(&caminho, padrao.extensao());
    }
    Some((caminho, formato))
}

/// Abre o arquivo no motor. Nuvem de pontos vira um `.dxf` novo ao lado (ainda não salvo).
pub fn abrir(motor: &mut Motor, caminho: &Path) -> Result<Estado, String> {
    let nuvem = eh_nuvem_de_pontos(caminho);
    let formato = formato_do_caminho(caminho);
    if !nuvem && formato.is_none() {
        return Err(format!("\"{}\" não é um desenho .dxf/.fcdz nem uma nuvem de pontos (.xyz, .pts, .csv, .txt).", caminho.display()));
    }
    let bytes = std::fs::read(caminho).map_err(|e| format!("Não consegui ler \"{}\": {e}", caminho.display()))?;
    motor.abrir(&bytes)?;
    // A nuvem vira um desenho sem arquivo: dar a ela o nome `<nome>.dxf` fazia o app recarregar (ou o Ctrl+S
    // sobrescrever) um `.dxf` de mesmo nome que já estivesse na pasta. O Ctrl+S pergunta onde salvar.
    if let (Some(f), false) = (formato, nuvem) {
        motor.estado_de("documento_arquivo_definir", json!({ "caminho": caminho.to_string_lossy(), "formato": f.extensao(), "salvo": false }))?;
        lembrar(caminho);
    }
    motor.estado()
}

/// Regravar este DXF por cima perderia algo: ele abriu com avisos (tudo o que o app não guarda vira aviso).
pub fn dxf_perderia(caminho: &Path, aberto: &Estado) -> bool {
    formato_do_caminho(caminho) == Some(Formato::Dxf) && !aberto.avisos_do_arquivo.is_empty()
}

/// Grava o desenho em `caminho`, sem perguntar o que o DXF perde.
#[cfg(test)]
pub fn gravar(motor: &mut Motor, caminho: &Path, formato: Formato) -> Result<Estado, String> {
    let bytes = motor.gravar(formato.nome())?;
    escrever(motor, caminho, formato, &bytes)
}

/// Põe em `caminho` os bytes que o motor gerou (num `.parcial` e renomeia: uma falha no meio não estraga o arquivo que já existia).
pub fn escrever(motor: &mut Motor, caminho: &Path, formato: Formato, bytes: &[u8]) -> Result<Estado, String> {
    // Um atalho (symlink) é seguido: o renomear trocava o atalho por um arquivo e o original ficava velho.
    let real = std::fs::canonicalize(caminho).ok();
    let destino = real.as_deref().unwrap_or(caminho);
    let parcial = destino.with_extension("parcial");
    let permissoes = std::fs::metadata(destino).map(|m| m.permissions()).ok();
    // Força para o disco antes de trocar: sem isso uma queda de energia logo depois pode deixar o arquivo vazio.
    let r = std::fs::File::create(&parcial).and_then(|mut f| {
        if let Some(p) = permissoes {
            f.set_permissions(p)?;
        }
        std::io::Write::write_all(&mut f, bytes)?;
        f.sync_all()
    });
    if let Err(e) = r.and_then(|()| std::fs::rename(&parcial, destino)) {
        let _ = std::fs::remove_file(&parcial);
        return Err(format!("Não consegui gravar \"{}\": {e}", caminho.display()));
    }
    let e = motor.estado_de("documento_arquivo_definir", json!({ "caminho": caminho.to_string_lossy(), "formato": formato.nome(), "salvo": true }))?;
    lembrar(caminho);
    Ok(e)
}

/// A pasta dos testes no lugar da pasta de dados e da casa do usuário (uma só: o ambiente é do processo inteiro).
#[cfg(test)]
pub fn pasta_de_teste() -> PathBuf {
    static PASTA: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    PASTA
        .get_or_init(|| {
            let pasta = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/target/testes"));
            let _ = std::fs::remove_dir_all(&pasta); // o que sobrou da rodada anterior
            std::fs::create_dir_all(&pasta).unwrap();
            std::env::set_var("XDG_DATA_HOME", &pasta);
            std::env::set_var("HOME", &pasta); // a 1ª vez cria Documentos/FeatherCAD: que seja aqui
            pasta
        })
        .clone()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn extensao_acrescentada_nao_cai_em_cima_de_outro_arquivo() {
        let pasta = pasta_de_teste().join("extensao");
        std::fs::create_dir_all(&pasta).unwrap();
        assert_eq!(com_extensao(&pasta.join("casa.v2"), "dxf"), pasta.join("casa.v2.dxf"), "o ponto do nome fica");
        std::fs::write(pasta.join("casa.dxf"), b"outro").unwrap();
        std::fs::write(pasta.join("casa (2).dxf"), b"outro").unwrap();
        assert_eq!(com_extensao(&pasta.join("casa"), "dxf"), pasta.join("casa (3).dxf"));
    }

    #[test]
    fn mudancas_ao_mesmo_tempo_nao_se_apagam() {
        let arq = pasta_de_teste().join("ao-mesmo-tempo").join("inicio.json");
        std::thread::scope(|s| {
            for i in 0..8 {
                let arq = &arq;
                s.spawn(move || (0..3).for_each(|k| mudar_em(arq, |p| p.adicionar_recente(&format!("{i}-{k}"), 0))));
            }
        });
        assert_eq!(Preferencias::carregar(&arq).recentes.len(), 24);
    }

    #[test]
    fn grava_e_reabre_dxf_e_fcdz() {
        let pasta = pasta_de_teste();
        for (nome, f) in [("a.dxf", Formato::Dxf), ("a.fcdz", Formato::Fcdz)] {
            let mut m = Motor::default();
            m.estado_de("documento_novo", json!({ "unidade": "mm" })).unwrap();
            m.estado_de("linha_criar", json!({ "a": { "x": 0, "y": 0 }, "b": { "x": 10, "y": 0 } })).unwrap();
            let caminho = pasta.join(nome);
            let e = gravar(&mut m, &caminho, f).unwrap();
            assert!(!e.sujo, "gravado = limpo");
            let mut outro = Motor::default();
            let e = abrir(&mut outro, &caminho).unwrap();
            assert_eq!(e.arquivo.unwrap().formato, f.extensao());
        }
        let nos_recentes = |nome: &str| recentes().iter().any(|(r, _)| r.nome == nome);
        assert!(nos_recentes("a.dxf") && nos_recentes("a.fcdz"), "os dois entram nos recentes");
        assert!(miniatura(&pasta.join("a.fcdz")).is_some_and(|s| s.contains("<svg")));
        assert_eq!(partes_utc(0), (1970, 1, 1, 0, 0));
        assert_eq!(partes_utc(1_794_960_000_000), (2026, 11, 18, 0, 0));
        assert!(abrir(&mut Motor::default(), &pasta.join("x.doc")).is_err());
    }
}
