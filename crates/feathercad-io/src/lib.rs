//! Ler e gravar os arquivos do FeatherCAD: DXF (texto) e `.fcdz`. Nenhum
//! arquivo é confiado: malformado dá erro com mensagem em português, nunca pânico.

pub mod aci;
pub mod dxf;
pub mod fcdz;
pub mod figura;
pub mod inicio;
pub mod pdf;

use feathercad_core::documento::{Documento, Unidade};
use feathercad_core::sessao::Mensagem;

/// Os formatos de arquivo do app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Formato {
    /// O DXF padrão (R2004).
    Dxf,
    /// O DXF R12, para programas antigos.
    DxfR12,
    Fcdz,
}

impl Formato {
    /// A extensão (sem ponto) que o formato usa.
    pub fn extensao(self) -> &'static str {
        match self {
            Formato::Dxf | Formato::DxfR12 => "dxf",
            Formato::Fcdz => "fcdz",
        }
    }

    /// O nome do formato nos pedidos à ponte: a extensão, menos no R12, que divide a do DXF.
    pub fn nome(self) -> &'static str {
        if self == Formato::DxfR12 { "dxf-r12" } else { self.extensao() }
    }

    /// O inverso de `nome` (e aceita extensão).
    pub fn de_nome(nome: &str) -> Option<Self> {
        if nome == "dxf-r12" { Some(Formato::DxfR12) } else { Self::da_extensao(nome) }
    }

    /// É DXF, de qualquer versão.
    pub fn eh_dxf(self) -> bool {
        self != Formato::Fcdz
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

/// Um DXF em pé ou polegada pede para conferir a escala: a marca do arquivo pode estar errada e nada é convertido.
/// Fica fora de `Aberto::avisos`, que são perdas e barram o gravar por cima.
pub fn conferir_unidade(doc: &Documento) -> Option<Mensagem> {
    match doc.unidade()? {
        Unidade::Polegada => Some(Mensagem::nova("aviso.conferirPolegada")),
        Unidade::Pe => Some(Mensagem::nova("aviso.conferirPe")),
        _ => None,
    }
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

/// Grava no formato pedido.
pub fn gravar(doc: &Documento, formato: Formato) -> Result<Gravado, String> {
    match formato {
        Formato::Dxf | Formato::DxfR12 => {
            let (bytes, avisos) = if formato == Formato::Dxf { dxf::escritor_2004::gravar(doc) } else { dxf::escritor::gravar(doc) };
            Ok(Gravado { bytes, avisos })
        }
        Formato::Fcdz => Ok(Gravado { bytes: fcdz::gravar(doc)?, avisos: Vec::new() }),
    }
}
