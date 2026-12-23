//! O estado do servidor: o documento aberto e de onde ele veio. Cada chamada de ferramenta age sobre ele.
//! Abre e grava `.dxf`, `.fcdz` e `.fct` (o texto compacto, ver `compacto.rs`).

use std::path::{Path, PathBuf};

use feathercad_core::documento::{Documento, Unidade};
use feathercad_io::Formato;
use serde_json::{json, Value};

use crate::compacto;
use crate::json::Res;
use crate::mutacoes::aplicar_compacto;

#[derive(Default)]
pub struct Agente {
    pub doc: Documento,
    pub arquivo: Option<PathBuf>,
    /// Modo projeto (`cad_modo`): troca os padrões de `cad_ver` por versões baratas em contexto.
    pub projeto: bool,
    /// O tema do aplicativo (fundo claro?), quando o servidor roda ao vivo dentro dele; `None` = isolado.
    pub tema_claro: Option<bool>,
    /// Alinhamentos calculados nesta sessão (nome → alinhamento e passo da estaca), para as ferramentas viárias.
    pub alinhamentos: std::collections::BTreeMap<String, (feathercad_core::viario::alinhamento::Alinhamento, f64)>,
    pub alinhamento_atual: Option<String>,
    /// Feições extraídas de nuvens nesta sessão (nome → pares de trilho e o que se achou de suspeito).
    pub feicoes: std::collections::BTreeMap<String, crate::nuvem_ferramentas::Feicoes>,
    pub nuvens: std::collections::BTreeMap<String, crate::nuvem_ferramentas::Nuvem>,
    pub nuvem_atual: Option<String>,
    pub greides: std::collections::BTreeMap<String, feathercad_core::viario::greide::Greide>,
    /// O DXF aberto perdeu algo ao abrir: regravar por cima apagaria o que não foi lido.
    pub dxf_perderia: bool,
    /// O último `salvar`/`abrir`: o arquivo no disco ficou com menos do que o desenho (o app ao vivo mostra e zera).
    pub incompleto: Option<bool>,
}

#[derive(Clone, Copy, PartialEq)]
enum Fmt {
    Io(u8),
    Compacto,
}

const DXF: Fmt = Fmt::Io(0);
const FCDZ: Fmt = Fmt::Io(1);

fn formato_do_caminho(caminho: &Path) -> Res<Fmt> {
    match caminho.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
        Some("dxf") => Ok(DXF),
        Some("fcdz") => Ok(FCDZ),
        Some("fct") => Ok(Fmt::Compacto),
        Some("xyz" | "pts" | "csv" | "txt") => Ok(DXF),
        _ => Err("só trabalho com `.dxf`, `.fcdz`, `.fct` ou nuvem de pontos (`.xyz`, `.pts`, `.csv`, `.txt`)".into()),
    }
}

fn avisos_de(v: &[feathercad_core::sessao::Mensagem]) -> Vec<String> {
    v.iter().map(|m| format!("{} {:?}", m.chave, m.vars)).collect()
}

/// Lê um arquivo do disco como documento (e os avisos do que ficou de fora).
pub fn carregar(caminho: &str) -> Res<(Documento, Vec<String>)> {
    let p = PathBuf::from(caminho);
    let f = formato_do_caminho(&p)?;
    let bytes = std::fs::read(&p).map_err(|e| format!("não consegui ler `{caminho}`: {e}"))?;
    if f == Fmt::Compacto {
        let texto = String::from_utf8(bytes).map_err(|_| "o `.fct` não é UTF-8")?;
        let lido = compacto::importar(&texto)?;
        let mut doc = Documento::default().com_unidade(lido.unidade.as_deref().and_then(Unidade::de_nome));
        aplicar_compacto(&mut doc, &lido)?;
        doc.marcar_salvo();
        return Ok((doc, Vec::new()));
    }
    let aberto = feathercad_io::abrir(&bytes)?;
    Ok((aberto.doc, avisos_de(&aberto.avisos)))
}

/// O pedido de conferir a escala de um DXF em pé ou polegada; à parte dos avisos de `carregar`, que são perdas.
fn conferir_unidade(caminho: &str, doc: &Documento) -> Vec<String> {
    let dxf = formato_do_caminho(Path::new(caminho)) == Ok(DXF);
    avisos_de(feathercad_io::conferir_unidade(doc).filter(|_| dxf).as_slice())
}

/// Os bytes do documento no formato da extensão de `caminho` (e os avisos do que foi simplificado).
/// `r12`: o `.dxf` sai na versão dos programas antigos, que guarda menos.
pub fn gravar_bytes(doc: &Documento, caminho: &Path, r12: bool) -> Res<(Vec<u8>, Vec<String>)> {
    match caminho.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
        Some("fct") => Ok((compacto::exportar(doc, None, false).0.into_bytes(), Vec::new())),
        Some("dxf") => {
            let g = feathercad_io::gravar(doc, if r12 { Formato::DxfR12 } else { Formato::Dxf })?;
            Ok((g.bytes, avisos_de(&g.avisos)))
        }
        Some("fcdz") => {
            let g = feathercad_io::gravar(doc, Formato::Fcdz)?;
            Ok((g.bytes, avisos_de(&g.avisos)))
        }
        _ => Err("só gravo em `.dxf`, `.fcdz` ou `.fct`".into()),
    }
}

/// Grava num `.parcial` ao lado, força para o disco e só então troca pelo destino: disco cheio ou queda no
/// meio não deixam o arquivo da pessoa cortado (o app já gravava assim).
pub(crate) fn gravar_seguro(destino: &std::path::Path, bytes: &[u8]) -> Res<()> {
    use std::io::Write;
    // Um atalho (symlink) é seguido: o renomear trocava o atalho por um arquivo e o original ficava velho.
    let real = std::fs::canonicalize(destino).ok();
    let destino = real.as_deref().unwrap_or(destino);
    let permissoes = std::fs::metadata(destino).map(|m| m.permissions()).ok();
    let mut nome = destino.as_os_str().to_owned();
    nome.push(".parcial");
    let tmp = PathBuf::from(nome);
    let r = std::fs::File::create(&tmp).and_then(|mut f| {
        if let Some(p) = permissoes {
            f.set_permissions(p)?;
        }
        f.write_all(bytes)?;
        f.sync_all()
    });
    let r = r.and_then(|()| std::fs::rename(&tmp, destino));
    if let Err(e) = r {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("não consegui gravar `{}`: {e}", destino.display()));
    }
    Ok(())
}

/// Estimativa grosseira de tokens: cerca de 3,5 caracteres por token.
fn tokens(bytes: usize) -> usize {
    (bytes as f64 / 3.5).round() as usize
}

/// Converte `origem` em `destino` sem mexer no desenho aberto, contando o quanto cada um pesaria em tokens.
pub fn converter(origem: &str, destino: &str, sobrescrever: bool, r12: bool) -> Res<Value> {
    let d = PathBuf::from(destino);
    if d.exists() && !sobrescrever {
        return Err(format!("`{destino}` já existe; passe `sobrescrever: true` se é isso mesmo"));
    }
    let (doc, avisos) = carregar(origem)?;
    let (bytes, avisos_da_gravacao) = gravar_bytes(&doc, &d, r12)?;
    gravar_seguro(&d, &bytes)?;
    let antes = std::fs::metadata(origem).map_or(0, |m| m.len() as usize);
    let todos_os_avisos: Vec<String> = avisos.into_iter().chain(conferir_unidade(origem, &doc)).chain(avisos_da_gravacao).collect();
    Ok(json!({ "ok": true, "entidades": doc.entidades().len(), "bytes_origem": antes, "bytes_destino": bytes.len(), "tokens_estimados_origem": tokens(antes), "tokens_estimados_destino": tokens(bytes.len()), "avisos": todos_os_avisos }))
}

impl Agente {
    /// Ao vivo o desenho é o da aba aberta: trocá-lo com alteração não salva só com `descartar: true`
    /// (antes `cad_novo`/`cad_abrir` jogavam fora o trabalho da pessoa, sem Ctrl+Z).
    pub(crate) fn pode_trocar_o_desenho(&self, args: &Value) -> Res<()> {
        if self.tema_claro.is_some() && self.doc.sujo() && !args.get("descartar").and_then(Value::as_bool).unwrap_or(false) {
            return Err("o desenho aberto na tela tem alterações não salvas: salve antes (`cad_salvar`) ou passe `descartar: true` para jogar fora".into());
        }
        Ok(())
    }

    /// Um desenho em branco na unidade pedida (`mm`, `cm`, `m`, `in`, `ft`).
    pub fn novo(&mut self, unidade: &str) -> Res<Value> {
        let u = Unidade::de_nome(unidade).ok_or("a unidade tem que ser `mm`, `cm`, `m`, `in` (polegada) ou `ft` (pé)")?;
        self.doc = Documento::default().com_unidade(Some(u));
        self.arquivo = None;
        Ok(json!({ "ok": true, "unidade": unidade, "nota": "desenho em branco; X para a direita, Y para cima, ângulos em graus no sentido anti-horário a partir do eixo X" }))
    }

    /// Abre um arquivo do disco no lugar do desenho atual.
    pub fn abrir(&mut self, caminho: &str) -> Res<Value> {
        let (doc, mut avisos) = carregar(caminho)?;
        self.doc = doc;
        self.arquivo = Some(PathBuf::from(caminho));
        self.incompleto = Some(false);
        self.dxf_perderia = formato_do_caminho(Path::new(caminho)) == Ok(DXF) && !avisos.is_empty();
        avisos.extend(conferir_unidade(caminho, &self.doc));
        Ok(json!({ "ok": true, "arquivo": caminho, "entidades": self.doc.entidades().len(), "unidade": self.doc.unidade().map(Unidade::nome), "avisos": avisos }))
    }

    /// Grava no caminho dado (ou no de onde abriu). Não sobrescreve arquivo existente sem `sobrescrever`.
    /// Se `verificar_checklist` for verdadeiro ou `dominio` for informado, valida o checklist antes de salvar.
    pub fn salvar(&mut self, caminho: Option<&str>, sobrescrever: bool, verificar_checklist: bool, dominio: Option<&str>, r12: bool) -> Res<Value> {
        let destino = match (caminho, &self.arquivo) {
            (Some(c), _) => PathBuf::from(c),
            (None, Some(a)) => a.clone(),
            (None, None) => return Err("diga o `caminho` (.dxf, .fcdz ou .fct): este desenho ainda não tem arquivo".into()),
        };
        let mesmo_arquivo = self.arquivo.as_deref() == Some(destino.as_path());
        if destino.exists() && !sobrescrever && !mesmo_arquivo {
            return Err(format!("`{}` já existe; passe `sobrescrever: true` se é isso mesmo", destino.display()));
        }
        if mesmo_arquivo && self.dxf_perderia && !sobrescrever {
            let nao_lido = carregar(&destino.to_string_lossy()).map(|(_, avisos)| avisos.join("; ")).unwrap_or_default();
            return Err(format!(
                "`{}` tem coisas que o FeatherCAD não guarda, e gravar por cima as apagaria: {nao_lido}. Passe outro `caminho` (ex.: .fcdz) ou `sobrescrever: true` se é isso mesmo",
                destino.display()
            ));
        }

        if let Some(dom) = dominio.or(if verificar_checklist { Some("geral") } else { None }) {
            let chk = crate::consulta::checklist_do_dominio(&self.doc, dom);
            if !chk["aprovado"].as_bool().unwrap_or(true) {
                let pendencias: Vec<String> = chk["checklist"]
                    .as_array()
                    .unwrap_or(&vec![])
                    .iter()
                    .filter(|i| !i["passou"].as_bool().unwrap_or(false))
                    .map(|i| format!("• {}: {}", i["item"].as_str().unwrap_or(""), i["detalhes"].as_str().unwrap_or("")))
                    .collect();
                return Err(format!(
                    "Salvamento Bloqueado! Checklist do domínio `{}` REPROVADO:\n{}\n\nCorrija as pendências acimas antes de salvar.",
                    dom,
                    pendencias.join("\n")
                ));
            }
        }

        let (bytes, avisos) = gravar_bytes(&self.doc, &destino, r12)?;
        if destino.exists() && !sobrescrever && !avisos.is_empty() {
            return Err(format!(
                "gravar `{}` por cima perderia: {}. Passe outro `caminho` (o .fcdz guarda tudo) ou `sobrescrever: true` se é isso mesmo",
                destino.display(),
                avisos.join("; ")
            ));
        }
        gravar_seguro(&destino, &bytes)?;
        self.doc.marcar_salvo();
        self.arquivo = Some(destino.clone());
        self.dxf_perderia = false;
        self.incompleto = Some(!avisos.is_empty());
        Ok(json!({ "ok": true, "arquivo": destino.display().to_string(), "bytes": bytes.len(), "avisos": avisos }))
    }
}

#[cfg(test)]
mod testes_ao_vivo {
    use super::*;

    #[test]
    fn salvar_por_cima_de_dxf_mais_novo_pede_licenca() {
        let pasta = std::env::temp_dir().join(format!("feathercad-perderia-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        let arq = pasta.join("novo.dxf");
        let com = |entidade: &str| format!("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1032\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entidade}0\nENDSEC\n0\nEOF\n");
        // Só ser de versão mais nova não basta: nada se perde, grava direto.
        std::fs::write(&arq, com("0\nPOINT\n8\n0\n10\n1\n20\n1\n")).unwrap();
        let mut ag = Agente::default();
        ag.abrir(arq.to_str().unwrap()).unwrap();
        ag.salvar(None, false, false, None, false).unwrap();
        std::fs::write(&arq, com("0\nXLINE\n8\n0\n10\n0\n20\n0\n11\n1\n21\n0\n")).unwrap();
        let mut ag = Agente::default();
        ag.abrir(arq.to_str().unwrap()).unwrap();
        assert!(ag.salvar(None, false, false, None, false).unwrap_err().contains("XLINE"), "diz o que se perde");
        ag.salvar(None, true, false, None, false).unwrap();
        assert!(!ag.dxf_perderia, "depois de gravado, o que está no disco é o desenho: o próximo salvar não pergunta");
        ag.salvar(None, false, false, None, false).unwrap();
        // Por cima, em R12, com algo que só o DXF novo guarda: pergunta antes, e o arquivo fica como estava.
        let imagem = feathercad_core::documento::Geometria::Imagem { origem: feathercad_core::geom::Ponto::novo(0.0, 0.0), u: feathercad_core::geom::Ponto::novo(1.0, 0.0), v: feathercad_core::geom::Ponto::novo(0.0, 1.0), arquivo: "x.png".into() };
        ag.doc.adicionar_geometria(imagem);
        let antes = std::fs::read(&arq).unwrap();
        assert!(ag.salvar(None, false, false, None, true).unwrap_err().contains("imagemNaoGravada"));
        assert_eq!(std::fs::read(&arq).unwrap(), antes);
        let _ = std::fs::remove_dir_all(&pasta);
    }

    #[test]
    fn dxf_em_pes_pede_para_conferir_a_escala_e_grava_por_cima_sem_perda() {
        let arq = std::env::temp_dir().join(format!("feathercad-pes-{}.dxf", std::process::id()));
        let mut ag = Agente::default();
        ag.novo("ft").unwrap();
        ag.doc.adicionar_linha(feathercad_core::geom::Ponto::novo(0.0, 0.0), feathercad_core::geom::Ponto::novo(1.0, 0.0));
        ag.salvar(arq.to_str(), false, false, None, false).unwrap();
        let r = ag.abrir(arq.to_str().unwrap()).unwrap();
        assert_eq!((&r["unidade"], r["avisos"].as_array().unwrap().len()), (&json!("ft"), 1), "{r}");
        ag.salvar(None, false, false, None, false).unwrap();
        let _ = std::fs::remove_file(&arq);
        assert!(ag.novo("pol").unwrap_err().contains("`in`"));
    }

    #[test]
    fn ao_vivo_nao_troca_desenho_com_alteracao_sem_descartar() {
        let mut ag = Agente { tema_claro: Some(true), ..Agente::default() };
        ag.doc.adicionar_linha(feathercad_core::geom::Ponto::novo(0.0, 0.0), feathercad_core::geom::Ponto::novo(1.0, 0.0));
        assert!(ag.pode_trocar_o_desenho(&json!({})).is_err(), "a aba tem trabalho não salvo");
        assert!(ag.pode_trocar_o_desenho(&json!({ "descartar": true })).is_ok());
        ag.tema_claro = None;
        assert!(ag.pode_trocar_o_desenho(&json!({})).is_ok(), "fora do modo ao vivo o desenho é só do MCP");
    }

    #[cfg(unix)]
    #[test]
    fn gravar_seguro_por_um_atalho_grava_no_original_e_mantem_permissoes() {
        use std::os::unix::fs::PermissionsExt;
        let pasta = std::env::temp_dir().join(format!("fcad-atalho-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        let (real, atalho) = (pasta.join("real.fcdz"), pasta.join("atalho.fcdz"));
        std::fs::write(&real, b"velho").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&real, &atalho).unwrap();
        gravar_seguro(&atalho, b"novo").unwrap();
        let conteudo = std::fs::read(&real).unwrap();
        let link = std::fs::symlink_metadata(&atalho).unwrap().file_type().is_symlink();
        let modo = std::fs::metadata(&real).unwrap().permissions().mode() & 0o777;
        let _ = std::fs::remove_dir_all(&pasta);
        assert_eq!((conteudo.as_slice(), link, modo), (&b"novo"[..], true, 0o600));
    }

    #[test]
    fn gravar_seguro_troca_o_arquivo_inteiro_e_nao_deixa_parcial() {
        let dir = std::env::temp_dir().join(format!("feathercad_gravar_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let alvo = dir.join("a.dxf");
        std::fs::write(&alvo, "antigo").unwrap();
        gravar_seguro(&alvo, b"novo").unwrap();
        assert_eq!(std::fs::read(&alvo).unwrap(), b"novo");
        assert!(!dir.join("a.dxf.parcial").exists());
        assert!(gravar_seguro(&dir.join("nao/existe.dxf"), b"x").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
