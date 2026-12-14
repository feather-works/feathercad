//! Ler e gravar os arquivos do FeatherCAD: DXF (texto) e `.fcdz`. Nenhum
//! arquivo é confiado: malformado dá erro com mensagem em português, nunca pânico.

pub mod aci;
pub mod dxf;
pub mod fcdz;
pub mod inicio;
pub mod pdf;

use feathercad_core::documento::Documento;
use feathercad_core::sessao::Mensagem;

/// Os formatos de arquivo do app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Formato {
    Dxf,
    Fcdz,
}

impl Formato {
    /// A extensão (sem ponto) que o formato usa.
    pub fn extensao(self) -> &'static str {
        match self {
            Formato::Dxf => "dxf",
            Formato::Fcdz => "fcdz",
        }
    }

    /// O formato de uma extensão (sem ponto, sem diferenciar maiúscula).
    pub fn da_extensao(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "dxf" => Some(Formato::Dxf),
            "fcdz" => Some(Formato::Fcdz),
            _ => None,
        }
    }
}

/// O que se leu: o documento, o que ficou de fora e a versão do DXF (se era DXF).
#[derive(Debug)]
pub struct Aberto {
    pub doc: Documento,
    pub avisos: Vec<Mensagem>,
    pub versao_dxf: Option<String>,
}

/// O que se gravou: os bytes e o que foi simplificado.
#[derive(Debug)]
pub struct Gravado {
    pub bytes: Vec<u8>,
    pub avisos: Vec<Mensagem>,
}

/// Bytes → texto. R2007+ é UTF-8; as versões antigas usam a página de código do
/// arquivo (`$DWGCODEPAGE`), e aqui se assume ANSI_1252 (Latin-1 na prática).
pub(crate) fn decodificar_bytes(bytes: &[u8]) -> String {
    let sem_bom = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(sem_bom) {
        Ok(t) => t.to_string(),
        Err(_) => sem_bom.iter().map(|b| if (0x80..0xA0).contains(b) { CP1252[(*b - 0x80) as usize] } else { char::from(*b) }).collect(),
    }
}

/// Os bytes 0x80–0x9F do ANSI_1252 (no Latin-1 são controles): aspas curvas, travessão, €…
const CP1252: [char; 32] = ['€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}', 'ž', 'Ÿ'];

fn tentar_abrir_nuvem(bytes: &[u8]) -> Option<Result<Aberto, String>> {
    let texto = decodificar_bytes(bytes);
    let inicio = texto.trim_start();
    if inicio.starts_with("0\n") || inicio.starts_with("0\r\n") || inicio.starts_with("999\n") || inicio.starts_with("999\r\n") {
        return None;
    }
    match feathercad_core::topografia::ler_nuvem_pontos(&texto) {
        Ok(pontos) if pontos.len() >= 3 => {
            let mut doc = Documento::default();
            match feathercad_core::topografia::criar_levantamento_topografico(
                &mut doc,
                &pontos,
                &feathercad_core::topografia::OpcoesTopografia::default(),
            ) {
                Ok(resumo) => {
                    let aviso = Mensagem::nova("aviso.nuvemCarregada")
                        .com("pontos", &resumo.total_pontos.to_string())
                        .com("curvas", &resumo.total_curvas.to_string());
                    Some(Ok(Aberto {
                        doc,
                        avisos: vec![aviso],
                        versao_dxf: None,
                    }))
                }
                Err(e) => Some(Err(e)),
            }
        }
        _ => None,
    }
}

/// Abre pelo **conteúdo** (um ZIP é `.fcdz`; nuvem vira levantamento topográfico; o resto é tentado como DXF).
pub fn abrir(bytes: &[u8]) -> Result<Aberto, String> {
    if bytes.starts_with(b"PK") {
        fcdz::ler(bytes)
    } else if let Some(resultado) = tentar_abrir_nuvem(bytes) {
        resultado
    } else {
        dxf::leitor::ler(bytes)
    }
}

/// O `$ACADVER` do cabeçalho não é o do R12 (`AC1009`), o único que se grava: regravar perderia o que o R12 não guarda.
/// Basta o começo do arquivo; sem cabeçalho = R12.
pub fn dxf_mais_novo_que_r12(inicio: &[u8]) -> bool {
    let texto = String::from_utf8_lossy(&inicio[..inicio.len().min(16 * 1024)]);
    let mut linhas = texto.lines().map(str::trim).skip_while(|l| *l != "$ACADVER");
    linhas.nth(2).is_some_and(|v| v != "AC1009")
}

/// Grava no formato pedido.
pub fn gravar(doc: &Documento, formato: Formato) -> Result<Gravado, String> {
    match formato {
        Formato::Dxf => {
            let (bytes, avisos) = dxf::escritor::gravar(doc);
            Ok(Gravado { bytes, avisos })
        }
        Formato::Fcdz => Ok(Gravado { bytes: fcdz::gravar(doc)?, avisos: Vec::new() }),
    }
}
