//! Gravação de DXF R12 (AC1009), a opção para programas antigos: sem handles, referências por nome.
//! O DXF padrão do app é o R2004 (`escritor_2004.rs`), que não perde o que este perde.

use std::collections::BTreeSet;
use std::fmt::Write;

use feathercad_core::documento::{AlinhaH, AlinhaV, Camada, Documento, Espaco, Geometria, Propriedades, TipoLinha};
use feathercad_core::geom::{faixas_cheias, triangular, Ponto, Vertice};
use feathercad_core::quadro::{lacos_da_hachura, tracos_do_padrao};
use feathercad_core::sessao::Mensagem;

use super::{codificar_texto, codificar_u};
use crate::aci::{aci_para_rgb, rgb_para_aci};

/// Uma tag: código e valor, cada um na sua linha.
pub(super) fn tag(s: &mut String, codigo: i32, valor: impl std::fmt::Display) {
    let _ = write!(s, "{codigo}\n{valor}\n");
}

/// As cores que o ACI não tem (cada uma conta uma vez, não por objeto).
type Aproximadas = BTreeSet<u32>;

/// O ACI de uma cor RGB e se ela foi aproximada (o R12 só tem ACI).
fn aci_de(rgb: u32, aproximadas: &mut Aproximadas) -> u16 {
    let aci = rgb_para_aci(rgb);
    if aci_para_rgb(aci) != rgb {
        aproximadas.insert(rgb);
    }
    aci
}

fn tabela_de_camadas(doc: &Documento, s: &mut String, aproximadas: &mut Aproximadas) {
    tag(s, 0, "TABLE");
    tag(s, 2, "LAYER");
    tag(s, 70, doc.camadas().len());
    for c in doc.camadas() {
        tag(s, 0, "LAYER");
        tag(s, 2, codificar_u(&c.nome));
        // Bits do R12: 1 = congelada, 4 = bloqueada. (Plotar, espessura e transparência o R12 não tem: só o `.fcdz` guarda.)
        tag(s, 70, i32::from(c.congelada) + 4 * i32::from(c.bloqueada));
        let aci = i32::from(aci_de(c.cor, aproximadas));
        tag(s, 62, if c.ligada { aci } else { -aci });
        tag(s, 6, c.tipo_linha.nome_dxf());
    }
    tag(s, 0, "ENDTAB");
}

/// O traço e o vão de um tipo de linha, em unidades do desenho (vazio = contínua).
pub(super) fn tracos_do_tipo_de_linha(t: TipoLinha) -> &'static [f64] {
    match t {
        TipoLinha::Continua => &[],
        TipoLinha::Tracejada => &[0.5, -0.25],
        TipoLinha::Oculta => &[0.25, -0.125],
        TipoLinha::Eixo => &[1.25, -0.25, 0.25, -0.25],
        TipoLinha::Pontilhada => &[0.0, -0.25],
        TipoLinha::Fantasma => &[1.25, -0.25, 0.25, -0.25, 0.25, -0.25],
    }
}

/// A tabela LTYPE do R12: os tipos de linha conhecidos, com o padrão de traço e vão (em unidades do desenho).
fn tabela_de_tipos_de_linha(s: &mut String) {
    tag(s, 0, "TABLE");
    tag(s, 2, "LTYPE");
    tag(s, 70, TipoLinha::TODOS.len());
    for t in TipoLinha::TODOS {
        let padrao = tracos_do_tipo_de_linha(t);
        tag(s, 0, "LTYPE");
        tag(s, 2, t.nome_dxf());
        tag(s, 70, 0);
        tag(s, 3, if padrao.is_empty() { "Solid line" } else { t.nome_dxf() });
        tag(s, 72, 65);
        tag(s, 73, padrao.len());
        tag(s, 40, padrao.iter().map(|v| v.abs()).sum::<f64>());
        for v in padrao {
            tag(s, 49, v);
        }
    }
    tag(s, 0, "ENDTAB");
}

fn cabecalho_e_tabelas(doc: &Documento, s: &mut String, aproximadas: &mut Aproximadas) {
    for (c, v) in [(0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1009")] {
        tag(s, c, v);
    }
    // O R12 não define $INSUNITS, mas leitor que não o conhece o ignora; quem o conhece (AutoCAD, ezdxf) usa.
    if let Some(u) = doc.unidade() {
        tag(s, 9, "$INSUNITS");
        tag(s, 70, u.codigo_dxf());
    }
    for (c, v) in [(0, "ENDSEC"), (0, "SECTION"), (2, "TABLES")] {
        tag(s, c, v);
    }
    tabela_de_tipos_de_linha(s);
    tabela_de_camadas(doc, s, aproximadas);
    tag(s, 0, "ENDSEC");
}

/// O que toda entidade grava além da forma (do desenho ou de dentro de um bloco).
struct Peca {
    camada: usize,
    cor: Option<u32>,
    tipo_linha: Option<TipoLinha>,
    largura_texto: Option<f32>,
    /// No espaço de papel (`67 1`); sem isso o carimbo do layout voltava em cima do modelo.
    papel: bool,
}

/// O começo comum de toda entidade: tipo, camada e cor própria (se houver).
fn cabeca(doc: &Documento, e: &Peca, tipo: &str, s: &mut String, aproximadas: &mut Aproximadas) {
    tag(s, 0, tipo);
    tag(s, 8, codificar_u(doc.camadas().get(e.camada).map_or("0", |c| c.nome.as_str())));
    if let Some(t) = e.tipo_linha {
        tag(s, 6, t.nome_dxf());
    }
    if let Some(cor) = e.cor {
        tag(s, 62, aci_de(cor, aproximadas));
    }
    if e.papel {
        tag(s, 67, 1);
    }
}

pub(super) fn ponto3d(s: &mut String, base: i32, p: Ponto) {
    tag(s, base, p.x);
    tag(s, base + 10, p.y);
    tag(s, base + 20, p.z);
}

pub(super) fn ponto3(s: &mut String, base: i32, x: f64, y: f64) {
    ponto3d(s, base, Ponto::novo(x, y));
}

/// R12 não tem `LWPOLYLINE`: a polilinha vai como `POLYLINE` + `VERTEX`… + `SEQEND`.
fn polilinha(doc: &Documento, e: &Peca, vertices: &[Vertice], fechada: bool, s: &mut String, aproximadas: &mut Aproximadas) {
    let eh_3d = vertices.iter().any(|v| v.p.z.abs() > 1e-6);
    cabeca(doc, e, "POLYLINE", s, aproximadas);
    tag(s, 66, 1);
    ponto3(s, 10, 0.0, 0.0);
    tag(s, 70, i32::from(fechada) | if eh_3d { 8 } else { 0 });
    let camada = codificar_u(doc.camadas().get(e.camada).map_or("0", |c| c.nome.as_str()));
    for v in vertices {
        tag(s, 0, "VERTEX");
        tag(s, 8, &camada);
        ponto3d(s, 10, v.p);
        if eh_3d {
            tag(s, 70, 32);
        }
        if v.bulge != 0.0 {
            tag(s, 42, v.bulge);
        }
    }
    tag(s, 0, "SEQEND");
    tag(s, 8, camada);
}

/// Os códigos `72` (horizontal) e `73` (vertical) do alinhamento de um `TEXT`.
pub(super) fn alinhamento(h: AlinhaH, v: AlinhaV) -> (i32, i32) {
    let ch = match h {
        AlinhaH::Esquerda => 0,
        AlinhaH::Centro => 1,
        AlinhaH::Direita => 2,
    };
    let cv = match v {
        AlinhaV::Base => 0,
        AlinhaV::Baixo => 1,
        AlinhaV::Meio => 2,
        AlinhaV::Topo => 3,
    };
    (ch, cv)
}

fn texto(doc: &Documento, e: &Peca, g: &Geometria, s: &mut String, aproximadas: &mut Aproximadas) {
    let Geometria::Texto { ponto, altura, rotacao, conteudo, h, v } = g else { return };
    cabeca(doc, e, "TEXT", s, aproximadas);
    ponto3d(s, 10, *ponto);
    tag(s, 40, altura);
    tag(s, 1, codificar_texto(conteudo));
    if *rotacao != 0.0 {
        tag(s, 50, rotacao);
    }
    if let Some(l) = e.largura_texto {
        tag(s, 41, l);
    }
    let (ch, cv) = alinhamento(*h, *v);
    if ch != 0 {
        tag(s, 72, ch);
    }
    if ch != 0 || cv != 0 {
        // Com alinhamento, o ponto que vale é o 11: repete o de inserção.
        ponto3d(s, 11, *ponto);
    }
    if cv != 0 {
        tag(s, 73, cv);
    }
}

/// O que aconteceu com uma entidade ao gravar: o R12 não tem `HATCH` nem `IMAGE`.
#[derive(Clone, Copy, PartialEq)]
enum Destino {
    /// Entrou como é.
    Igual,
    /// Hachura gravada como `SOLID` (área cheia, em pedaços) ou `LINE` (padrão).
    Decomposta,
    /// Hachura com detalhe demais: só o contorno.
    SoContorno,
    /// Imagem: fica de fora.
    Imagem,
    /// Máscara: fica de fora (o R12 não tem WIPEOUT, e uma área cheia esconderia de verdade).
    Mascara,
}

/// O que se conta ao gravar, para virar avisos.
#[derive(Default)]
struct Contas {
    aproximadas: Aproximadas,
    decompostas: usize,
    so_contorno: usize,
    imagens: usize,
    mascaras: usize,
}

impl Contas {
    fn somar(&mut self, d: Destino) {
        match d {
            Destino::Igual => {}
            Destino::Decomposta => self.decompostas += 1,
            Destino::SoContorno => self.so_contorno += 1,
            Destino::Imagem => self.imagens += 1,
            Destino::Mascara => self.mascaras += 1,
        }
    }
}

/// Um `SOLID`: os cantos na ordem do DXF (1, 2, 4, 3, em "Z"); com três, o último se repete.
fn solido(doc: &Documento, e: &Peca, cantos: [Ponto; 4], s: &mut String, aproximadas: &mut Aproximadas) {
    cabeca(doc, e, "SOLID", s, aproximadas);
    for (i, p) in cantos.into_iter().enumerate() {
        ponto3d(s, 10 + i as i32, p);
    }
}

/// Uma hachura como entidades que o R12 conhece: `SOLID` (cheia) ou `LINE` (padrão).
fn hachura(doc: &Documento, e: &Peca, contornos: &[Vec<Vertice>], padrao: &[feathercad_core::documento::LinhaDePadrao], s: &mut String, aproximadas: &mut Aproximadas) -> Destino {
    // Um triângulo ou quadrilátero cheio É um `SOLID` (o próprio app os lê como hachura): vai e volta sem perda.
    if let ([laco], true) = (contornos, padrao.is_empty()) {
        if matches!(laco.len(), 3 | 4) && laco.iter().all(|v| v.bulge == 0.0) {
            solido(doc, e, [laco[0].p, laco[1].p, laco[laco.len() - 1].p, laco[2].p], s, aproximadas);
            return Destino::Igual;
        }
    }
    let (mut min, mut max) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for v in contornos.iter().flatten() {
        min = (min.0.min(v.p.x), min.1.min(v.p.y));
        max = (max.0.max(v.p.x), max.1.max(v.p.y));
    }
    // Arcos por bulge viram cordas a ~1/2000 do tamanho da própria hachura (a maior extensão, X ou Y).
    let tamanho = (max.0 - min.0).max(max.1 - min.1).max(0.0);
    let lacos = lacos_da_hachura(contornos, (tamanho / 2000.0).max(1e-9));
    if padrao.is_empty() {
        let triangulos = match lacos.as_slice() {
            [laco] => triangular(laco),
            _ => None,
        };
        let pedacos = triangulos.map(|t| t.into_iter().map(|[a, b, c]| [a, b, c, c]).collect()).or_else(|| faixas_cheias(&lacos));
        if let Some(pedacos) = pedacos.filter(|p: &Vec<_>| !p.is_empty()) {
            for cantos in pedacos {
                solido(doc, e, cantos, s, aproximadas);
            }
            return Destino::Decomposta;
        }
    } else if let Some(tracos) = tracos_do_padrao(&lacos, padrao).filter(|t| !t.is_empty()) {
        for (a, b) in tracos {
            cabeca(doc, e, "LINE", s, aproximadas);
            ponto3(s, 10, a.x, a.y);
            ponto3(s, 11, b.x, b.y);
        }
        return Destino::Decomposta;
    }
    for laco in contornos.iter().filter(|l| l.len() >= 2) {
        polilinha(doc, e, laco, true, s, aproximadas);
    }
    Destino::SoContorno
}

/// Uma entidade (qualquer geometria), do desenho ou de dentro de um bloco.
fn peca(doc: &Documento, e: &Peca, g: &Geometria, s: &mut String, aproximadas: &mut Aproximadas) -> Destino {
    if g.eh_mascara() {
        return Destino::Mascara;
    }
    if let Geometria::Hachura { contornos, padrao, .. } = g {
        return hachura(doc, e, contornos, padrao, s, aproximadas);
    }
    if let Geometria::Imagem { .. } = g {
        return Destino::Imagem;
    }
    forma(doc, e, g, s, aproximadas);
    Destino::Igual
}

/// As entidades que não são hachura.
fn forma(doc: &Documento, e: &Peca, g: &Geometria, s: &mut String, aproximadas: &mut Aproximadas) {
    match g {
        Geometria::Linha { a, b } => {
            cabeca(doc, e, "LINE", s, aproximadas);
            ponto3d(s, 10, *a);
            ponto3d(s, 11, *b);
        }
        Geometria::Face3D { p1, p2, p3, p4 } => {
            cabeca(doc, e, "3DFACE", s, aproximadas);
            ponto3d(s, 10, *p1);
            ponto3d(s, 11, *p2);
            ponto3d(s, 12, *p3);
            ponto3d(s, 13, *p4);
        }
        Geometria::Polilinha { vertices, fechada } => polilinha(doc, e, vertices, *fechada, s, aproximadas),
        Geometria::Circulo { centro, raio } => {
            cabeca(doc, e, "CIRCLE", s, aproximadas);
            ponto3d(s, 10, *centro);
            tag(s, 40, raio);
        }
        Geometria::Arco { centro, raio, inicio, fim } => {
            cabeca(doc, e, "ARC", s, aproximadas);
            ponto3d(s, 10, *centro);
            tag(s, 40, raio);
            tag(s, 50, inicio);
            tag(s, 51, fim);
        }
        g @ Geometria::Texto { .. } => texto(doc, e, g, s, aproximadas),
        Geometria::Ponto { p } => {
            cabeca(doc, e, "POINT", s, aproximadas);
            ponto3d(s, 10, *p);
        }
        Geometria::Hachura { .. } | Geometria::Imagem { .. } => {}
        Geometria::Insercao { bloco, ponto, escala_x, escala_y, rotacao } => {
            // Bloco que não existe (índice solto) não gera INSERT: o arquivo ficaria inválido.
            let Some(b) = doc.blocos().get(*bloco) else { return };
            cabeca(doc, e, "INSERT", s, aproximadas);
            tag(s, 2, codificar_u(&b.nome));
            ponto3d(s, 10, *ponto);
            tag(s, 41, escala_x);
            tag(s, 42, escala_y);
            tag(s, 43, 1);
            if *rotacao != 0.0 {
                tag(s, 50, rotacao);
            }
        }
    }
}

/// A seção BLOCKS (antes de ENTITIES): cada bloco com o ponto-base e suas entidades.
fn blocos(doc: &Documento, s: &mut String, c: &mut Contas) {
    tag(s, 0, "SECTION");
    tag(s, 2, "BLOCKS");
    for b in doc.blocos() {
        let nome = codificar_u(&b.nome);
        tag(s, 0, "BLOCK");
        tag(s, 8, 0);
        tag(s, 2, &nome);
        tag(s, 70, 0);
        ponto3d(s, 10, b.base);
        tag(s, 3, &nome);
        for n in &b.entidades {
            let h = peca(doc, &Peca { camada: n.camada, cor: n.cor, tipo_linha: n.props.tipo_linha, largura_texto: n.props.largura_texto, papel: false }, &n.geometria, s, &mut c.aproximadas);
            c.somar(h);
        }
        tag(s, 0, "ENDBLK");
        tag(s, 8, 0);
    }
    tag(s, 0, "ENDSEC");
}

fn entidades(doc: &Documento, s: &mut String, c: &mut Contas) {
    tag(s, 0, "SECTION");
    tag(s, 2, "ENTITIES");
    for e in doc.entidades() {
        let h = peca(doc, &Peca { camada: e.camada, cor: e.cor, tipo_linha: e.props.tipo_linha, largura_texto: e.props.largura_texto, papel: matches!(e.espaco, Espaco::Layout(_)) }, &e.geometria, s, &mut c.aproximadas);
        c.somar(h);
    }
    tag(s, 0, "ENDSEC");
    tag(s, 0, "EOF");
}

/// Grava o documento em DXF R12. Devolve os bytes e os avisos do que foi simplificado.
pub fn gravar(doc: &Documento) -> (Vec<u8>, Vec<Mensagem>) {
    let mut s = String::new();
    let mut c = Contas::default();
    cabecalho_e_tabelas(doc, &mut s, &mut c.aproximadas);
    blocos(doc, &mut s, &mut c);
    entidades(doc, &mut s, &mut c);
    (s.into_bytes(), avisos(doc, &c))
}

/// Quantos layouts de papel o DXF não guarda: ele volta com os de fábrica e tudo que é de papel no primeiro.
pub(super) fn papeis_fora(doc: &Documento) -> usize {
    let fabrica = Documento::default();
    let layouts = doc.layouts().iter().filter(|l| !fabrica.layouts().contains(l)).count();
    let em_outro_papel = doc.entidades().iter().any(|e| matches!(&e.espaco, Espaco::Layout(n) if *n != fabrica.layouts()[0].nome));
    layouts.max(usize::from(em_outro_papel))
}

/// O que o R12 não guarda, um aviso por tipo.
fn avisos(doc: &Documento, c: &Contas) -> Vec<Mensagem> {
    let camadas = |f: &dyn Fn(&Camada) -> bool| doc.camadas().iter().filter(|k| f(k)).count();
    let objetos = |f: &dyn Fn(&Propriedades) -> bool| {
        doc.entidades().iter().map(|e| &e.props).chain(doc.blocos().iter().flat_map(|b| &b.entidades).map(|n| &n.props)).filter(|p| f(p)).count()
    };
    let com_espessura = |e: Option<f32>| e.is_some_and(|mm| mm > 0.0);
    let grupos: BTreeSet<u32> = doc.entidades().iter().filter_map(|e| e.props.grupo).collect();
    [
        ("aviso.imagemNaoGravada", c.imagens),
        ("aviso.mascaraNaoGravada", c.mascaras),
        ("aviso.hachuraSoContorno", c.so_contorno),
        ("aviso.hachuraDecomposta", c.decompostas),
        ("aviso.layoutNaoGravado", papeis_fora(doc)),
        ("aviso.grupoNaoGravado", grupos.len()),
        ("aviso.espessuraNaoGravada", camadas(&|k| com_espessura(k.espessura)) + objetos(&|p| com_espessura(p.espessura))),
        ("aviso.camadaNaoGravada", camadas(&|k| !k.plotar || k.transparencia > 0)),
        ("aviso.corAproximada", c.aproximadas.len()),
    ]
    .into_iter()
    .filter(|(_, n)| *n > 0)
    .map(|(chave, n)| Mensagem::nova(chave).com("n", &n.to_string()))
    .collect()
}
