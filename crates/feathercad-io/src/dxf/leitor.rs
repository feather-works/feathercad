//! Leitura de DXF: bytes → `Documento`.

use std::collections::{BTreeMap, HashMap};

use feathercad_core::documento::{AlinhaH, AlinhaV, Bloco, Camada, Documento, Espaco, Geometria, InfoLayout, LinhaDePadrao, NovaEntidade, Propriedades, TipoLinha, Unidade, Viewport, MASCARA};
use feathercad_core::edicao::transformar;
use feathercad_core::folha::nome_do_papel;
use feathercad_core::geom::{normalizar_graus, Ponto, Transf, Vertice};
use feathercad_core::sessao::Mensagem;

use super::{decodificar_texto, decodificar_u, plano, Objeto, CAMADA_DAS_JANELAS, FEATHERCAD};
use crate::aci::aci_para_rgb;
use crate::pdf::largura_do_conteudo;
use crate::Aberto;

const BINARIO: &str = "AutoCAD Binary DXF";
/// Tipos que acompanham outra entidade e não contam como entidade solta. `ATTDEF` é só o molde
/// do atributo (não aparece no desenho); o texto que se vê é o `ATTRIB` do INSERT, lido como `TEXT`.
const FILHAS: [&str; 3] = ["VERTEX", "SEQEND", "ATTDEF"];
/// `POLYLINE` de malha (16, 64): não é polilinha. A 3D (8) entra com o Z dos vértices (curvas de nível que o próprio app grava).
const POLYLINE_NAO_2D: i32 = 16 | 64;
/// Vértice de controle de spline numa `POLYLINE` ajustada: não faz parte do traçado.
const VERTICE_DE_CONTROLE: i32 = 16;
/// O aplicativo do XDATA em que o AutoCAD guarda a transparência da camada.
const TRANSPARENCIA_DA_CAMADA: &str = "AcCmTransparency";
/// Objetos que o AutoCAD põe em todo arquivo e que não mudam um desenho 2D: regravar sem eles não perde nada.
/// `LAYOUT`, `GROUP` e `IMAGEDEF` são tratados à parte. Qualquer outro objeto que fica de fora vira aviso.
const OBJETOS_DE_FABRICA: [&str; 21] = [
    "DICTIONARY", "ACDBDICTIONARYWDFLT", "ACDBPLACEHOLDER", "DICTIONARYVAR", "IMAGEDEF", "IMAGEDEF_REACTOR", "RASTERVARIABLES", "WIPEOUTVARIABLES",
    "MLINESTYLE", "MATERIAL", "VISUALSTYLE", "SCALE", "TABLESTYLE", "MLEADERSTYLE", "CELLSTYLEMAP", "SUN", "MENTALRAYRENDERSETTINGS",
    "RAPIDRTRENDERSETTINGS", "ACDBDETAILVIEWSTYLE", "ACDBSECTIONVIEWSTYLE", "FIELDLIST",
];

/// Divide o texto em objetos (cada um começa numa tag `0`). Comentários (`999`)
/// somem aqui, e o miolo de um objeto embutido (`101`), que repete os códigos da entidade com outro sentido,
/// fica à parte; o XDATA (≥ 1000) é da entidade. Erro de formato diz a linha.
fn objetos(texto: &str) -> Result<Vec<Objeto<'_>>, String> {
    let mut linhas = texto.lines();
    let mut lista: Vec<Objeto<'_>> = Vec::new();
    let mut numero = 0usize;
    let mut embutido = false;
    while let Some(codigo) = linhas.next() {
        numero += 2;
        if codigo.trim().is_empty() && linhas.clone().all(|l| l.trim().is_empty()) {
            break;
        }
        let codigo: i32 = codigo.trim().parse().map_err(|_| format!("DXF inválido na linha {}: esperava um código de grupo, achei \"{}\"", numero - 1, codigo.trim()))?;
        let valor = linhas.next().ok_or_else(|| format!("DXF cortado: falta o valor do código {codigo} na linha {numero}"))?;
        match codigo {
            999 => {}
            0 => {
                if valor.trim() == "EOF" {
                    break;
                }
                embutido = false;
                lista.push(Objeto { tipo: valor.trim(), tags: Vec::new(), embutido: Vec::new() });
            }
            101 if valor.trim() == "Embedded Object" => embutido = true,
            _ => {
                if let Some(o) = lista.last_mut() {
                    let onde = if embutido && codigo < 1000 { &mut o.embutido } else { &mut o.tags };
                    onde.push((codigo, valor.trim_end_matches('\r')));
                }
            }
        }
    }
    Ok(lista)
}

fn ponto_3d(o: &Objeto<'_>, x: i32, y: i32, z: i32) -> Option<Ponto> {
    Some(Ponto::novo3d(o.numero(x)?, o.numero(y)?, o.numero(z).unwrap_or(0.0)))
}

fn ponto(o: &Objeto<'_>, x: i32, y: i32) -> Option<Ponto> {
    ponto_3d(o, x, y, x + 20)
}

/// A cor da entidade: `None` = `PorCamada`/`PorBloco`. A cor verdadeira (420) ganha do ACI.
fn cor_da_entidade(o: &Objeto<'_>) -> Option<u32> {
    if let Some(v) = o.numero(420) {
        return Some((v as u32) & 0xFF_FF_FF);
    }
    match o.numero(62)? as i32 {
        n @ 1..=255 => Some(aci_para_rgb(n as u16)),
        _ => None,
    }
}

/// Espessura de linha (`370`, em centésimos de mm; negativo = por camada/bloco/padrão) e tipo de linha (`6`).
fn props_da(o: &Objeto<'_>) -> Propriedades {
    Propriedades {
        espessura: o.numero(370).filter(|e| *e >= 0.0).map(|e| (e / 100.0) as f32),
        tipo_linha: o.primeiro(6).and_then(TipoLinha::de_nome_dxf),
        ..Propriedades::default()
    }
}

/// As propriedades de um texto cuja letra tem `largura` vezes a da fonte (1 não se guarda; fora de 0,01–100 o AutoCAD também recusa).
fn props_do_texto(o: &Objeto<'_>, largura: f64) -> Propriedades {
    let largura_texto = ((0.01..=100.0).contains(&largura) && (largura - 1.0).abs() > 1e-6).then_some(largura as f32);
    Propriedades { largura_texto, ..props_da(o) }
}

/// A tabela LAYER: nome (sem distinção de maiúsculas) → índice.
struct Camadas {
    lista: Vec<Camada>,
    por_nome: BTreeMap<String, usize>,
}

impl Camadas {
    fn indice(&mut self, nome: &str, cor: u32, ligada: bool) -> usize {
        let chave = nome.to_lowercase();
        if let Some(i) = self.por_nome.get(&chave) {
            return *i;
        }
        self.lista.push(Camada { ligada, ..Camada::nova(nome, cor) });
        self.por_nome.insert(chave, self.lista.len() - 1);
        self.lista.len() - 1
    }

    fn da_tabela(&mut self, o: &Objeto<'_>) {
        let Some(nome) = o.primeiro(2) else { return };
        let aci = o.numero(62).unwrap_or(7.0) as i32;
        let congelada = (o.numero(70).unwrap_or(0.0) as i32) & 1 != 0;
        let cor = o.numero(420).map_or_else(|| aci_para_rgb(aci.unsigned_abs().clamp(1, 255) as u16), |v| (v as u32) & 0xFF_FF_FF);
        // Cor negativa = camada desligada.
        let i = self.indice(&decodificar_u(nome), cor, aci >= 0);
        let c = &mut self.lista[i];
        c.cor = cor;
        c.ligada = aci >= 0;
        c.congelada = congelada;
        c.bloqueada = (o.numero(70).unwrap_or(0.0) as i32) & 4 != 0;
        c.plotar = o.numero(290) != Some(0.0);
        c.tipo_linha = o.primeiro(6).and_then(TipoLinha::de_nome_dxf).unwrap_or(TipoLinha::Continua);
        c.espessura = o.numero(370).filter(|e| *e >= 0.0).map(|e| (e / 100.0) as f32);
        // Transparência: `0x02000000 + alfa` (255 = opaca), no XDATA `AcCmTransparency` (alguns programas usam o 440).
        c.transparencia = transparencia_no_xdata(o).or_else(|| o.numero(440)).map_or(0, |v| {
            let v = v as u32;
            if v >> 24 == 2 { (100.0 - f64::from(v & 0xFF) / 255.0 * 100.0).round().clamp(0.0, 90.0) as u8 } else { 0 }
        });
    }
}

/// Foi o FeatherCAD que marcou este objeto (`1001 FEATHERCAD`, `1070 1`)?
fn marca_nossa(o: &Objeto<'_>) -> bool {
    o.tags.windows(2).any(|t| t[0].0 == 1001 && t[0].1.trim() == FEATHERCAD && t[1].0 == 1070 && t[1].1.trim() == "1")
}

/// O `1071` que segue o `1001 AcCmTransparency` de uma LAYER.
fn transparencia_no_xdata(o: &Objeto<'_>) -> Option<f64> {
    let i = o.tags.iter().position(|(c, v)| *c == 1001 && v.trim() == TRANSPARENCIA_DA_CAMADA)?;
    o.tags.get(i + 1).filter(|t| t.0 == 1071).and_then(|t| numero(t.1))
}

fn espaco_do(o: &Objeto<'_>) -> Espaco {
    if o.numero(67).is_some_and(|v| v as i32 == 1) {
        Espaco::Layout("Layout 1".to_string())
    } else {
        Espaco::Modelo
    }
}

/// Uma LINE do modelo, se estiver completa.
fn linha(o: &Objeto<'_>, camadas: &mut Camadas) -> Option<NovaEntidade> {
    let (a, b) = (ponto(o, 10, 20)?, ponto(o, 11, 21)?);
    let camada = camadas.indice(&decodificar_u(o.primeiro(8).unwrap_or("0")), 0xFF_FF_FF, true);
    Some(NovaEntidade { camada, cor: cor_da_entidade(o), geometria: Geometria::Linha { a, b }, props: props_da(o), espaco: espaco_do(o) })
}

/// Cria a camada da entidade (ou acha a que já existe).
fn camada_da(o: &Objeto<'_>, camadas: &mut Camadas) -> usize {
    camadas.indice(&decodificar_u(o.primeiro(8).unwrap_or("0")), 0xFF_FF_FF, true)
}

fn fechada(o: &Objeto<'_>) -> bool {
    o.numero(70).is_some_and(|f| (f as i32) & 1 != 0)
}

/// Uma `LWPOLYLINE`: cada `10` abre um vértice; o `20` é o Y dele e o `42` o *bulge* dele.
fn lwpolilinha(o: &Objeto<'_>, camadas: &mut Camadas) -> Option<NovaEntidade> {
    let mut vertices: Vec<Vertice> = Vec::new();
    let elevacao = o.numero(38).unwrap_or(0.0);
    for (c, v) in &o.tags {
        let n = v.trim().parse::<f64>().ok().filter(|n| n.is_finite());
        match (*c, n, vertices.last_mut()) {
            (10, Some(x), _) => vertices.push(Vertice { p: Ponto::novo3d(x, 0.0, elevacao), bulge: 0.0 }),
            (20, Some(y), Some(u)) => u.p.y = y,
            (42, Some(b), Some(u)) => u.bulge = b,
            _ => {}
        }
    }
    (vertices.len() >= 2).then(|| NovaEntidade { camada: camada_da(o, camadas), cor: cor_da_entidade(o), geometria: Geometria::Polilinha { vertices, fechada: fechada(o) }, props: props_da(o), espaco: espaco_do(o) })
}

/// Uma `POLYLINE` 2D (R12 e depois): os `VERTEX` que a seguem, até o `SEQEND`.
/// Devolve a entidade (se completa) e quantos objetos seguintes foram consumidos.
fn polilinha_pesada(objs: &[Objeto<'_>], i: usize, camadas: &mut Camadas) -> (Option<NovaEntidade>, usize) {
    let o = &objs[i];
    let mut vertices = Vec::new();
    let mut consumidos = 0;
    for v in objs[i + 1..].iter().take_while(|v| v.tipo == "VERTEX") {
        consumidos += 1;
        if v.numero(70).is_some_and(|f| (f as i32) & VERTICE_DE_CONTROLE != 0) {
            continue;
        }
        if let Some(p) = ponto(v, 10, 20) {
            vertices.push(Vertice { p, bulge: v.numero(42).unwrap_or(0.0) });
        }
    }
    if objs.get(i + 1 + consumidos).is_some_and(|f| f.tipo == "SEQEND") {
        consumidos += 1;
    }
    let entidade = (vertices.len() >= 2).then(|| NovaEntidade { camada: camada_da(o, camadas), cor: cor_da_entidade(o), geometria: Geometria::Polilinha { vertices, fechada: fechada(o) }, props: props_da(o), espaco: espaco_do(o) });
    (entidade, consumidos)
}

/// Um `CIRCLE`.
fn circulo(o: &Objeto<'_>, camadas: &mut Camadas) -> Option<NovaEntidade> {
    let centro = ponto(o, 10, 20)?;
    let raio = o.numero(40).filter(|r| *r > 0.0)?;
    Some(NovaEntidade { camada: camada_da(o, camadas), cor: cor_da_entidade(o), geometria: Geometria::Circulo { centro, raio }, props: props_da(o), espaco: espaco_do(o) })
}

/// Um `ARC` (ângulos em graus, anti-horário do `50` ao `51`).
fn arco(o: &Objeto<'_>, camadas: &mut Camadas) -> Option<NovaEntidade> {
    let centro = ponto(o, 10, 20)?;
    let raio = o.numero(40).filter(|r| *r > 0.0)?;
    let (inicio, fim) = (normalizar_graus(o.numero(50)?), normalizar_graus(o.numero(51)?));
    Some(NovaEntidade { camada: camada_da(o, camadas), cor: cor_da_entidade(o), geometria: Geometria::Arco { centro, raio, inicio, fim }, props: props_da(o), espaco: espaco_do(o) })
}

/// Os alinhamentos do `TEXT` (`72` horizontal, `73` vertical).
fn alinhamento(o: &Objeto<'_>) -> (AlinhaH, AlinhaV) {
    let h = o.numero(72).map_or(0, |v| v as i32);
    // No ATTRIB o vertical é o `74`: lá o `73` é o tamanho do campo.
    let v = o.numero(if o.tipo == "ATTRIB" { 74 } else { 73 }).map_or(0, |v| v as i32);
    let alinha_h = match h {
        1 | 4 => AlinhaH::Centro,
        2 => AlinhaH::Direita,
        _ => AlinhaH::Esquerda,
    };
    let alinha_v = match (h, v) {
        (4, _) | (_, 2) => AlinhaV::Meio,
        (_, 1) => AlinhaV::Baixo,
        (_, 3) => AlinhaV::Topo,
        _ => AlinhaV::Base,
    };
    (alinha_h, alinha_v)
}

/// Um `TEXT`. Com alinhamento diferente do padrão, o ponto que vale é o `11`/`21`.
fn texto(o: &Objeto<'_>, camadas: &mut Camadas) -> Option<NovaEntidade> {
    let (h, v) = alinhamento(o);
    let alinhado = h != AlinhaH::Esquerda || v != AlinhaV::Base;
    let ponto = if alinhado { ponto(o, 11, 21).or_else(|| ponto(o, 10, 20)) } else { ponto(o, 10, 20) }?;
    let altura = o.numero(40).filter(|a| *a > 0.0)?;
    let conteudo = decodificar_texto(o.primeiro(1)?);
    Some(NovaEntidade {
        camada: camada_da(o, camadas),
        cor: cor_da_entidade(o),
        geometria: Geometria::Texto { ponto, altura, rotacao: o.numero(50).unwrap_or(0.0), conteudo, h, v }, props: props_do_texto(o, o.numero(41).unwrap_or(1.0)), espaco: espaco_do(o) })
}

/// Um `POINT`.
fn ponto_solto(o: &Objeto<'_>, camadas: &mut Camadas) -> Option<NovaEntidade> {
    Some(NovaEntidade { camada: camada_da(o, camadas), cor: cor_da_entidade(o), geometria: Geometria::Ponto { p: ponto(o, 10, 20)? }, props: props_da(o), espaco: espaco_do(o) })
}

/// Os cantos `10/20`…`13/23` de um `SOLID`/`3DFACE` (o 4º pode faltar ou repetir o 3º).
fn cantos(o: &Objeto<'_>) -> Vec<Ponto> {
    let mut v: Vec<Ponto> = (0..4).filter_map(|i| ponto(o, 10 + i, 20 + i)).collect();
    if v.len() == 4 && v[3] == v[2] {
        v.pop();
    }
    v
}

/// Um `SOLID` (ou `TRACE`): área cheia, sem nome de padrão (é o que a distingue de um `HATCH` cheio ao regravar). A ordem dos cantos no DXF é 1, 2, 4, 3 (em "Z").
fn solido(o: &Objeto<'_>, camadas: &mut Camadas) -> Option<NovaEntidade> {
    let mut c = cantos(o);
    if c.len() < 3 {
        return None;
    }
    if c.len() == 4 {
        c.swap(2, 3);
    }
    let laco = c.into_iter().map(|p| Vertice { p, bulge: 0.0 }).collect();
    Some(NovaEntidade { camada: camada_da(o, camadas), cor: cor_da_entidade(o), geometria: Geometria::Hachura { contornos: vec![laco], padrao: Vec::new(), nome: String::new() }, props: props_da(o), espaco: espaco_do(o) })
}

/// Um `3DFACE`: polígono plano no espaço 3D.
/// Uma `IMAGE`: canto (10), vetor de um pixel em U (11) e em V (12), tamanho em pixels (13) e o `IMAGEDEF` (340)
/// que diz o arquivo. Os vetores de um pixel × o tamanho dão a largura e a altura inteiras.
/// shortcut: caminho relativo fica como está (relativo à pasta de onde o app foi aberto); resolver pela pasta do DXF se aparecer.
fn imagem(o: &Objeto<'_>, arquivos: &BTreeMap<String, String>, camadas: &mut Camadas) -> Option<NovaEntidade> {
    let arquivo = arquivos.get(&o.primeiro(340)?.trim().to_uppercase())?.clone();
    let (largura, altura) = (o.numero(13)?, o.numero(23)?);
    let (pu, pv) = (ponto(o, 11, 21)?, ponto(o, 12, 22)?);
    Some(NovaEntidade {
        camada: camada_da(o, camadas),
        cor: cor_da_entidade(o),
        geometria: Geometria::Imagem {
            origem: ponto(o, 10, 20)?,
            u: Ponto::novo3d(pu.x * largura, pu.y * largura, pu.z * largura),
            v: Ponto::novo3d(pv.x * altura, pv.y * altura, pv.z * altura),
            arquivo,
        },
        props: props_da(o),
        espaco: espaco_do(o),
    })
}

/// O contorno de um `WIPEOUT` no desenho. Ele é uma imagem de mentira: os vetores são de um pixel, e os vértices do recorte
/// contam pixels do centro do primeiro, com o Y para baixo. `None` = não cobre o lado de dentro do contorno: com o
/// recorte desligado ou invertido, sem área.
fn contorno_da_mascara(o: &Objeto<'_>) -> Option<Vec<Vertice>> {
    let inteiro = |c: i32, padrao: i32| o.numero(c).map_or(padrao, |v| v as i32);
    if inteiro(70, 1) & 1 == 0 || inteiro(280, 1) == 0 || inteiro(290, 0) == 1 {
        return None;
    }
    let (origem, u, v, altura) = (ponto(o, 10, 20)?, ponto(o, 11, 21)?, ponto(o, 12, 22)?, o.numero(23)?);
    let todos = |c: i32| o.tags.iter().filter(move |t| t.0 == c).filter_map(|t| numero(t.1));
    let mut pixels: Vec<(f64, f64)> = todos(14).zip(todos(24)).collect();
    if let [(x1, y1), (x2, y2)] = pixels[..] {
        pixels = vec![(x1, y1), (x2, y1), (x2, y2), (x1, y2)];
    }
    if pixels.first() == pixels.last() {
        pixels.pop();
    }
    let area: f64 = (0..pixels.len()).map(|i| (pixels[i], pixels[(i + 1) % pixels.len()])).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum();
    if area * (u.x * v.y - u.y * v.x) == 0.0 {
        return None;
    }
    let no_desenho = |(x, y): (f64, f64)| {
        let (a, b) = (x + 0.5, altura - y - 0.5);
        Ponto::novo3d(origem.x + u.x * a + v.x * b, origem.y + u.y * a + v.y * b, origem.z + u.z * a + v.z * b)
    };
    Some(pixels.into_iter().map(|p| Vertice { p: no_desenho(p), bulge: 0.0 }).collect())
}

/// A ordem de desenho do arquivo (`SORTENTSTABLE`), que as máscaras exigem: numa ordem errada, elas escondem o que
/// deveria aparecer. Quem está na tabela é desenhado na vez do handle que ela dá; quem não está, na do próprio handle.
struct Ordem {
    /// Handle da entidade → o handle de ordenação.
    tabela: HashMap<u64, u64>,
    /// A vez da entidade sendo lida, e se é a tabela que a diz.
    atual: (u64, bool),
    /// A vez de cada entidade do desenho (lista 0) e dos blocos (as seguintes).
    vezes: Vec<Vec<(u64, bool)>>,
}

/// Escondida no arquivo (`60 = 1` na parte comum): é como o bloco dinâmico guarda as peças que não está mostrando. O motor não tem
/// objeto invisível: fica de fora, com aviso.
fn invisivel(o: &Objeto<'_>) -> bool {
    o.tags.iter().take_while(|(c, v)| *c != 100 || v.trim() == "AcDbEntity").any(|(c, v)| *c == 60 && v.trim() == "1")
}

fn handle_de(v: &str) -> Option<u64> {
    u64::from_str_radix(v.trim(), 16).ok()
}

impl Ordem {
    fn nova(objs: &[Objeto<'_>]) -> Self {
        let mut tabela = HashMap::new();
        for o in objs.iter().filter(|o| o.tipo == "SORTENTSTABLE") {
            // O primeiro `5` é o handle da própria tabela, antes da subclasse.
            let mut quem = None;
            for (c, v) in o.tags.iter().skip_while(|(c, _)| *c != 100) {
                match c {
                    331 => quem = handle_de(v),
                    5 => tabela.extend(quem.take().zip(handle_de(v))),
                    _ => {}
                }
            }
        }
        Self { tabela, atual: (0, false), vezes: Vec::new() }
    }

    /// `o` acabou de entrar na `lista`, que agora tem `ate` entidades.
    fn anotar(&mut self, lista: usize, o: &Objeto<'_>, ate: usize) {
        if self.tabela.is_empty() {
            return;
        }
        // O atributo é desenhado com a inserção dele: a máscara de dentro do bloco não o cobre.
        if let Some(h) = o.primeiro(5).and_then(handle_de).filter(|_| o.tipo != "ATTRIB") {
            self.atual = match self.tabela.get(&h) {
                // 0 = por cima de tudo.
                Some(0) => (u64::MAX, true),
                Some(vez) => (*vez, true),
                None => (h, false),
            };
        }
        if self.vezes.len() <= lista {
            self.vezes.resize(lista + 1, Vec::new());
        }
        self.vezes[lista].resize(ate, self.atual);
    }

    /// Ordena o modelo, o papel e cada bloco que a tabela cita. Sem máscara a ordem não é usada, e segue sendo avisada.
    fn aplicar(self, blocos: &mut [Bloco], entidades: &mut Vec<NovaEntidade>, perdas: &mut Perdas, tabelas: usize) {
        let tem_mascara = |v: &[NovaEntidade]| v.iter().any(|e| e.geometria.eh_mascara());
        if !tem_mascara(entidades) && !blocos.iter().any(|b| tem_mascara(&b.entidades)) {
            (0..tabelas).for_each(|_| perdas.definicao("SORTENTSTABLE", true));
            return;
        }
        for (lista, vezes) in std::iter::once(entidades).chain(blocos.iter_mut().map(|b| &mut b.entidades)).zip(&self.vezes) {
            ordenar(lista, vezes);
        }
    }
}

/// Modelo e papel têm cada um a sua tabela: as entidades de um só trocam de lugar entre si.
fn ordenar(entidades: &mut Vec<NovaEntidade>, vezes: &[(u64, bool)]) {
    let mut de: Vec<usize> = (0..entidades.len()).collect();
    for modelo in [true, false] {
        let lugares: Vec<usize> = (0..vezes.len()).filter(|i| (entidades[*i].espaco == Espaco::Modelo) == modelo).collect();
        if lugares.iter().any(|i| vezes[*i].1) {
            let mut em_ordem = lugares.clone();
            em_ordem.sort_by_key(|i| vezes[*i].0);
            lugares.into_iter().zip(em_ordem).for_each(|(lugar, i)| de[lugar] = i);
        }
    }
    let mut antigas: Vec<Option<NovaEntidade>> = entidades.drain(..).map(Some).collect();
    entidades.extend(de.into_iter().filter_map(|i| antigas[i].take()));
}

/// Handle (maiúsculo) de cada `IMAGEDEF` → o arquivo da imagem.
fn arquivos_de_imagem(objs: &[Objeto<'_>]) -> BTreeMap<String, String> {
    objs.iter()
        .filter(|o| o.tipo == "IMAGEDEF")
        .filter_map(|o| Some((o.primeiro(5)?.trim().to_uppercase(), decodificar_u(o.primeiro(1)?.trim()))))
        .collect()
}

fn face3d(o: &Objeto<'_>, camadas: &mut Camadas) -> Option<NovaEntidade> {
    let c = cantos(o);
    if c.len() < 3 {
        return None;
    }
    let p1 = c[0];
    let p2 = c[1];
    let p3 = c[2];
    let p4 = if c.len() >= 4 { c[3] } else { c[2] };
    Some(NovaEntidade {
        camada: camada_da(o, camadas),
        cor: cor_da_entidade(o),
        geometria: Geometria::Face3D { p1, p2, p3, p4 },
        props: props_da(o),
        espaco: espaco_do(o),
    })
}

/// Uma `ELLIPSE`: centro, eixo maior (vetor), razão e parâmetros inicial/final em radianos; vira polilinha.
fn elipse(o: &Objeto<'_>, camadas: &mut Camadas) -> Option<NovaEntidade> {
    let (centro, eixo) = (ponto(o, 10, 20)?, ponto(o, 11, 21)?);
    let razao = o.numero(40).filter(|r| *r > 0.0)?;
    let (inicio, fim) = (o.numero(41).unwrap_or(0.0), o.numero(42).unwrap_or(std::f64::consts::TAU));
    let mut varredura = (fim - inicio).rem_euclid(std::f64::consts::TAU);
    let completa = varredura < 1e-9;
    if completa {
        varredura = std::f64::consts::TAU;
    }
    let n = ((varredura.to_degrees() / 4.0).ceil() as usize).max(8);
    // Numa elipse completa o último ponto repete o primeiro: `fechada` cuida do fecho.
    let passos = if completa { n } else { n + 1 };
    // O eixo menor é a extrusão × o maior: virada para baixo, a elipse corre ao contrário; de lado, ela se achata.
    let [nx, ny, nz] = plano::normal(o);
    let menor = Ponto::novo3d(razao * (ny * eixo.z - nz * eixo.y), razao * (nz * eixo.x - nx * eixo.z), razao * (nx * eixo.y - ny * eixo.x));
    let vertices = (0..passos)
        .map(|k| {
            let (s, c) = (inicio + varredura * k as f64 / n as f64).sin_cos();
            Vertice { p: Ponto::novo3d(centro.x + eixo.x * c + menor.x * s, centro.y + eixo.y * c + menor.y * s, centro.z + eixo.z * c + menor.z * s), bulge: 0.0 }
        })
        .collect();
    Some(NovaEntidade { camada: camada_da(o, camadas), cor: cor_da_entidade(o), geometria: Geometria::Polilinha { vertices, fechada: completa }, props: props_da(o), espaco: espaco_do(o) })
}

/// O ponto da B-spline (racional) em `u`, pelo algoritmo de de Boor. `pesos` = 1 se não racional.
pub(super) fn de_boor(grau: usize, nos: &[f64], controles: &[Ponto], pesos: &[f64], u: f64) -> Ponto {
    let n = controles.len();
    // O intervalo `k` com nos[k] <= u < nos[k+1] (o último intervalo vale para u no fim).
    let k = (grau..n).rev().find(|k| nos[*k] <= u).unwrap_or(grau);
    let mut d: Vec<(f64, f64, f64)> = (0..=grau).map(|j| {
        let i = k + j - grau;
        (controles[i].x * pesos[i], controles[i].y * pesos[i], pesos[i])
    }).collect();
    for r in 1..=grau {
        for j in (r..=grau).rev() {
            let i = k + j - grau;
            let denom = nos[i + grau + 1 - r] - nos[i];
            let a = if denom.abs() < 1e-14 { 0.0 } else { (u - nos[i]) / denom };
            d[j] = ((1.0 - a) * d[j - 1].0 + a * d[j].0, (1.0 - a) * d[j - 1].1 + a * d[j].1, (1.0 - a) * d[j - 1].2 + a * d[j].2);
        }
    }
    let (x, y, w) = d[grau];
    if w.abs() < 1e-14 { Ponto::novo(x, y) } else { Ponto::novo(x / w, y / w) }
}

/// Uma `SPLINE`: a curva B-spline amostrada (sem pontos de controle suficientes, passa pelos pontos de ajuste).
fn spline(o: &Objeto<'_>, camadas: &mut Camadas) -> Option<NovaEntidade> {
    let (mut nos, mut pesos): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
    let (mut controles, mut ajuste): (Vec<Ponto>, Vec<Ponto>) = (Vec::new(), Vec::new());
    for (c, v) in &o.tags {
        let Some(n) = v.trim().parse::<f64>().ok().filter(|n| n.is_finite()) else { continue };
        match (*c, controles.last_mut(), ajuste.last_mut()) {
            (40, ..) => nos.push(n),
            (41, ..) => pesos.push(n),
            (10, ..) => controles.push(Ponto::novo(n, 0.0)),
            (20, Some(p), _) => p.y = n,
            (11, ..) => ajuste.push(Ponto::novo(n, 0.0)),
            (21, _, Some(p)) => p.y = n,
            _ => {}
        }
    }
    let grau = o.numero(71).map_or(3, |g| g as usize).max(1);
    let fechada = o.numero(70).is_some_and(|f| (f as i32) & 1 != 0);
    let n = controles.len();
    let vertices: Vec<Ponto> = if n > grau && nos.len() == n + grau + 1 {
        if pesos.len() != n {
            pesos = vec![1.0; n];
        }
        let (u0, u1) = (nos[grau], nos[n]);
        let amostras = (n * 12).clamp(32, 3000);
        (0..=amostras).map(|k| de_boor(grau, &nos, &controles, &pesos, u0 + (u1 - u0) * k as f64 / amostras as f64 * (1.0 - 1e-12))).collect()
    } else if ajuste.len() >= 2 {
        ajuste
    } else if n >= 2 {
        controles
    } else {
        return None;
    };
    Some(NovaEntidade {
        camada: camada_da(o, camadas),
        cor: cor_da_entidade(o),
        geometria: Geometria::Polilinha { vertices: vertices.into_iter().map(|p| Vertice { p, bulge: 0.0 }).collect(), fechada }, props: props_da(o), espaco: espaco_do(o) })
}

/// O que as pontas de seta das chamadas precisam das tabelas.
#[derive(Default)]
struct Setas {
    /// Handle do `BLOCK_RECORD` → nome (`_Dot`, `_Open30`…).
    blocos: BTreeMap<String, String>,
    /// Nome do `DIMSTYLE` (minúsculo) → tamanho da seta (`41`), escala (`40`) e o bloco da seta das chamadas (`341`).
    estilos: BTreeMap<String, (f64, f64, String)>,
}

impl Setas {
    fn da_tabela(&mut self, o: &Objeto<'_>) {
        let nome = decodificar_u(o.primeiro(2).unwrap_or(""));
        if o.tipo == "BLOCK_RECORD" {
            self.blocos.insert(o.primeiro(5).unwrap_or("").trim().to_uppercase(), nome);
        } else {
            self.estilos.insert(nome.to_lowercase(), (o.numero(41).unwrap_or(0.18), o.numero(40).unwrap_or(1.0), o.primeiro(341).unwrap_or("0").trim().to_string()));
        }
    }

    /// Tamanho e bloco da seta de um `LEADER`: os do estilo, trocados pelos do próprio objeto (XDATA `DSTYLE`: `1070` código, valor).
    fn do_leader(&self, o: &Objeto<'_>) -> Option<(f64, String)> {
        if o.numero(71) == Some(0.0) {
            return None;
        }
        let (mut tamanho, mut escala, mut bloco) = self.estilos.get(&decodificar_u(o.primeiro(3)?).to_lowercase())?.clone();
        let mut dados = o.tags.iter().skip_while(|(c, v)| !(*c == 1000 && v.trim() == "DSTYLE")).filter(|(c, _)| *c != 1000 && *c != 1002);
        while let (Some((1070, codigo)), Some((_, v))) = (dados.next(), dados.next()) {
            match codigo.trim() {
                "40" => escala = numero(v)?,
                "41" => tamanho = numero(v)?,
                "341" => bloco = v.trim().to_string(),
                _ => {}
            }
        }
        // Escala 0 = "pela viewport": no Modelo vale 1.
        Some((tamanho * if escala > 0.0 { escala } else { 1.0 }, bloco))
    }

    /// A ponta em `ponta`, com a linha indo para `de`. Como no AutoCAD, a linha com menos de duas setas de comprimento fica sem ela.
    /// shortcut: os outros blocos (oblíqua, quadrado, próprios) saem como a seta cheia; desenhar o bloco se alguém sentir falta.
    fn ponta(&self, bloco: &str, tamanho: f64, ponta: Ponto, de: Ponto) -> Option<Geometria> {
        let d = ponta.distancia(de);
        if tamanho <= 0.0 || d < 2.0 * tamanho {
            return None;
        }
        let (ux, uy) = ((de.x - ponta.x) / d * tamanho, (de.y - ponta.y) / d * tamanho);
        let v = |ao_longo: f64, ao_lado: f64, bulge: f64| Vertice { p: Ponto::novo(ponta.x + ux * ao_longo - uy * ao_lado, ponta.y + uy * ao_longo + ux * ao_lado), bulge };
        let aberta = |ao_longo: f64, ao_lado: f64| Geometria::Polilinha { vertices: vec![v(ao_longo, ao_lado, 0.0), v(0.0, 0.0, 0.0), v(ao_longo, -ao_lado, 0.0)], fechada: false };
        Some(match self.blocos.get(&bloco.trim().to_uppercase()).map_or(String::new(), |n| n.to_uppercase()).as_str() {
            "_NONE" => return None,
            "_DOT" => Geometria::Hachura { contornos: vec![vec![v(-0.5, 0.0, 1.0), v(0.5, 0.0, 1.0)]], padrao: Vec::new(), nome: "SOLID".into() },
            "_OPEN" => aberta(1.0, 1.0 / 6.0),
            "_OPEN30" => aberta(1.0, 15f64.to_radians().tan()),
            "_OPEN90" => aberta(0.5, 0.5),
            _ => feathercad_core::anotacao::seta(ponta, de, tamanho)?,
        })
    }
}

/// Um `LEADER` (a chamada antiga): os vértices viram uma polilinha, mais a ponta de seta. O texto é outra entidade do arquivo.
/// shortcut: o trajeto spline (`72` = 1) sai reto de vértice a vértice; suavizar quando o motor tiver spline.
fn leader(o: &Objeto<'_>, camadas: &mut Camadas, setas: &Setas) -> Option<Vec<NovaEntidade>> {
    let mut vertices: Vec<Vertice> = Vec::new();
    for (c, v) in &o.tags {
        match (*c, numero(v), vertices.last_mut()) {
            (10, Some(x), _) => vertices.push(Vertice { p: Ponto::novo(x, 0.0), bulge: 0.0 }),
            (20, Some(y), Some(u)) => u.p.y = y,
            (30, Some(z), Some(u)) => u.p.z = z,
            _ => {}
        }
    }
    if vertices.len() < 2 {
        return None;
    }
    let ponta = setas.do_leader(o).and_then(|(tamanho, bloco)| setas.ponta(&bloco, tamanho, vertices[0].p, vertices[1].p));
    let (camada, cor) = (camada_da(o, camadas), cor_da_entidade(o));
    let nova = |geometria| NovaEntidade { camada, cor, geometria, props: props_da(o), espaco: espaco_do(o) };
    Some(std::iter::once(Geometria::Polilinha { vertices, fechada: false }).chain(ponta).map(nova).collect())
}

/// Uma chamada de um `MULTILEADER`: linhas até o ponto de pouso e o pedaço horizontal (dogleg).
#[derive(Default)]
struct Chamada {
    pouso: Option<Ponto>,
    direcao: (f64, f64),
    comprimento: f64,
    linhas: Vec<Vec<Ponto>>,
}

/// O que se coleta de um `MULTILEADER`.
#[derive(Default)]
struct Coleta {
    chamadas: Vec<Chamada>,
    altura: Option<f64>,
    lugar: (Option<f64>, Option<f64>),
    conteudo: Option<String>,
    /// Giro do texto, em radianos (`42`).
    giro: Option<f64>,
    /// De que lado do ponto o texto fica (`171`): 1 esquerda, 2 centro, 3 direita. O ponto é o topo dele.
    alinhamento: Option<f64>,
    /// O tamanho da seta (`140` do contexto: o `42` de fora é o número antes da escala) e o bloco dela (`342`).
    seta: f64,
    bloco_da_seta: String,
}

fn numero(v: &str) -> Option<f64> {
    v.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

/// Uma tag dentro de `LEADER{ … }`, fora das linhas: pouso (`10`/`20`), direção (`11`/`21`), comprimento (`40`).
fn tag_da_chamada(a: &mut Chamada, codigo: i32, v: &str) -> Option<()> {
    let n = numero(v)?;
    match codigo {
        10 => a.pouso = Some(Ponto::novo(n, 0.0)),
        20 => a.pouso.as_mut()?.y = n,
        11 => a.direcao.0 = n,
        21 => a.direcao.1 = n,
        40 => a.comprimento = n,
        _ => {}
    }
    Some(())
}

/// Percorre as tags do `MULTILEADER` (estado: dentro de uma chamada? dentro de uma linha dela?).
fn coletar_multileader(o: &Objeto<'_>) -> Option<Coleta> {
    let mut c = Coleta::default();
    let (mut atual, mut linha): (Option<Chamada>, Option<Vec<Ponto>>) = (None, None);
    for (codigo, v) in &o.tags {
        let v = v.trim();
        match (*codigo, v) {
            (302, "LEADER{") => atual = Some(Chamada::default()),
            (303, _) => c.chamadas.extend(atual.take()),
            (304, "LEADER_LINE{") => linha = Some(Vec::new()),
            (305, _) => {
                if let (Some(l), Some(a)) = (linha.take(), atual.as_mut()) {
                    a.linhas.push(l);
                }
            }
            (10, _) if linha.is_some() => linha.as_mut()?.push(Ponto::novo(numero(v)?, 0.0)),
            (20, _) if linha.is_some() => linha.as_mut()?.last_mut()?.y = numero(v)?,
            (_, _) if atual.is_some() => tag_da_chamada(atual.as_mut()?, *codigo, v)?,
            (41, _) if c.altura.is_none() => c.altura = numero(v),
            (140, _) if c.seta == 0.0 => c.seta = numero(v).unwrap_or(0.0),
            (342, _) => c.bloco_da_seta = v.to_string(),
            (12, _) => c.lugar.0 = numero(v),
            (22, _) => c.lugar.1 = numero(v),
            // Só depois do texto (`304`): fora do contexto os mesmos códigos são outra coisa.
            (42, _) if c.conteudo.is_some() && c.giro.is_none() => c.giro = numero(v),
            (171, _) if c.conteudo.is_some() && c.alinhamento.is_none() => c.alinhamento = numero(v),
            (304, texto) if c.conteudo.is_none() => c.conteudo = Some(texto.to_string()),
            _ => {}
        }
    }
    Some(c)
}

/// Um `MULTILEADER` (chamada): as linhas de cada seta até o ponto de pouso, o dogleg e o texto.
/// Sem estilo; chamada com bloco no lugar do texto só mostra as linhas.
fn multileader(o: &Objeto<'_>, camadas: &mut Camadas, setas: &Setas) -> Option<Vec<NovaEntidade>> {
    let Coleta { chamadas, altura, lugar, conteudo, giro, alinhamento, seta, bloco_da_seta } = coletar_multileader(o)?;
    let camada = camada_da(o, camadas);
    let cor = cor_da_entidade(o);
    let mut feitas = Vec::new();
    for ch in chamadas {
        for mut traco in ch.linhas {
            if let Some(pouso) = ch.pouso {
                traco.push(pouso);
                if ch.comprimento > 0.0 {
                    traco.push(Ponto::novo(pouso.x + ch.direcao.0 * ch.comprimento, pouso.y + ch.direcao.1 * ch.comprimento));
                }
            }
            if traco.len() >= 2 {
                let ponta = setas.ponta(&bloco_da_seta, seta, traco[0], traco[1]);
                let linha = Geometria::Polilinha { vertices: traco.into_iter().map(|p| Vertice { p, bulge: 0.0 }).collect(), fechada: false };
                feitas.extend(std::iter::once(linha).chain(ponta).map(|geometria| NovaEntidade { camada, cor, geometria, props: props_da(o), espaco: espaco_do(o) }));
            }
        }
    }
    if let (Some(texto), Some(altura), (Some(x), Some(y))) = (conteudo, altura.filter(|a| *a > 0.0), lugar) {
        let giro = giro.unwrap_or(0.0);
        let h = match alinhamento.unwrap_or(1.0) as i32 {
            2 => AlinhaH::Centro,
            3 => AlinhaH::Direita,
            _ => AlinhaH::Esquerda,
        };
        let linhas = limpar_mtext(&decodificar_texto(&texto), altura);
        for (abaixo, Linha { texto, altura, largura }) in empilhar(&linhas, AlinhaV::Topo).into_iter().zip(linhas).filter(|(_, l)| !l.texto.trim().is_empty()) {
            feitas.push(NovaEntidade {
                camada,
                cor,
                geometria: Geometria::Texto { ponto: Ponto::novo(x + giro.sin() * abaixo, y - giro.cos() * abaixo), altura, rotacao: giro.to_degrees(), conteudo: texto.replace(SEM_QUEBRA, " "), h, v: AlinhaV::Topo }, props: props_do_texto(o, largura), espaco: espaco_do(o) });
        }
    }
    (!feitas.is_empty()).then_some(feitas)
}

/// Quem lê as tags de um `HATCH` na ordem em que vêm (o DXF repete os mesmos códigos em
/// contextos diferentes, então a leitura é sequencial, não por busca).
struct Leitor<'a, 'b> {
    tags: &'b [(i32, &'a str)],
    i: usize,
}

impl Leitor<'_, '_> {
    /// O próximo valor, se a próxima tag tem este código.
    fn pegar(&mut self, codigo: i32) -> Option<f64> {
        let (c, v) = self.tags.get(self.i)?;
        if *c != codigo {
            return None;
        }
        self.i += 1;
        v.trim().parse::<f64>().ok().filter(|n| n.is_finite())
    }

    fn espiar(&self) -> Option<i32> {
        self.tags.get(self.i).map(|t| t.0)
    }

    /// Avança até a próxima tag com este código (e passa por ela). `None` se não há mais.
    fn ate(&mut self, codigo: i32) -> Option<f64> {
        while self.i < self.tags.len() && self.tags[self.i].0 != codigo {
            self.i += 1;
        }
        self.pegar(codigo)
    }

    fn ponto(&mut self, x: i32, y: i32) -> Option<Ponto> {
        Some(Ponto::novo(self.pegar(x)?, self.pegar(y)?))
    }
}

/// Uma aresta de contorno de hachura: reta, arco (exato, por *bulge*), elipse amostrada ou spline pelo polígono de controle.
fn aresta_da_hachura(r: &mut Leitor<'_, '_>, tipo: i32, pts: &mut Vec<Vertice>) -> Option<()> {
    let mut poe = |p: Ponto| pts.push(Vertice { p, bulge: 0.0 });
    match tipo {
        1 => {
            poe(r.ponto(10, 20)?);
            poe(r.ponto(11, 21)?);
        }
        2 | 3 => {
            let centro = r.ponto(10, 20)?;
            // Círculo é elipse de eixo maior `raio` e razão 1.
            let (eixo, razao) = if tipo == 3 {
                let e = r.ponto(11, 21)?;
                (e, r.pegar(40)?)
            } else {
                (Ponto::novo(r.pegar(40)?, 0.0), 1.0)
            };
            let (mut a1, mut a2) = (r.pegar(50)?, r.pegar(51)?);
            let anti_horario = r.pegar(73) != Some(0.0);
            // No sentido horário o DXF guarda os dois ângulos com o sinal trocado.
            if !anti_horario {
                (a1, a2) = (-a1, -a2);
            }
            let mut varredura = if anti_horario { normalizar_graus(a2 - a1) } else { -normalizar_graus(a1 - a2) };
            if varredura == 0.0 {
                varredura = if anti_horario { 360.0 } else { -360.0 };
            }
            if tipo == 2 {
                // Um *bulge* vai até meia-volta: o arco maior que isso entra em dois pedaços.
                let n = if varredura.abs() > 180.0 { 2 } else { 1 };
                let bulge = (varredura / f64::from(n) / 4.0).to_radians().tan();
                for k in 0..=n {
                    let (s, c) = (a1 + varredura * f64::from(k) / f64::from(n)).to_radians().sin_cos();
                    pts.push(Vertice { p: Ponto::novo(centro.x + eixo.x * c, centro.y + eixo.x * s), bulge: if k < n { bulge } else { 0.0 } });
                }
                return Some(());
            }
            let n = ((varredura.abs() / 5.0).ceil() as usize).max(4);
            for k in 0..=n {
                let ang = (a1 + varredura * k as f64 / n as f64).to_radians();
                let (s, c) = ang.sin_cos();
                poe(Ponto::novo(centro.x + eixo.x * c - razao * eixo.y * s, centro.y + eixo.y * c + razao * eixo.x * s));
            }
        }
        4 => {
            let (nos, controles) = ({ r.pegar(94)?; r.pegar(73)?; r.pegar(74)?; r.pegar(95)? as usize }, r.pegar(96)? as usize);
            for _ in 0..nos {
                r.pegar(40)?;
            }
            for _ in 0..controles {
                poe(r.ponto(10, 20)?);
                r.pegar(42);
            }
            // Pontos de ajuste e tangentes: não usados.
            let ajuste = r.pegar(97).unwrap_or(0.0) as usize;
            for _ in 0..ajuste {
                r.ponto(11, 21)?;
            }
            while matches!(r.espiar(), Some(12 | 22 | 13 | 23)) {
                r.i += 1;
            }
        }
        _ => return None,
    }
    Some(())
}

/// Um `HATCH`: os contornos (par-ímpar) e, se não for sólido, as linhas do padrão.
/// Devolve `None` se o contorno não pôde ser lido.
fn hachura(o: &Objeto<'_>, camadas: &mut Camadas) -> Option<NovaEntidade> {
    let mut r = Leitor { tags: &o.tags, i: 0 };
    let nome = o.primeiro(2).map_or_else(String::new, decodificar_u);
    let solido = o.numero(70).is_some_and(|f| f as i32 == 1);
    let caminhos = r.ate(91)? as usize;
    let mut contornos: Vec<Vec<Vertice>> = Vec::new();
    for _ in 0..caminhos {
        let bandeira = r.pegar(92)? as i32;
        let mut laco: Vec<Vertice> = Vec::new();
        if bandeira & 2 != 0 {
            let com_bulge = r.pegar(72)? != 0.0;
            r.pegar(73);
            let n = r.pegar(93)? as usize;
            for _ in 0..n {
                let p = r.ponto(10, 20)?;
                let bulge = if com_bulge { r.pegar(42).unwrap_or(0.0) } else { 0.0 };
                laco.push(Vertice { p, bulge });
            }
        } else {
            let arestas = r.pegar(93)? as usize;
            for _ in 0..arestas {
                let tipo = r.pegar(72)? as i32;
                aresta_da_hachura(&mut r, tipo, &mut laco)?;
            }
        }
        // Objetos de origem (`97` + `330`…): não usados.
        r.pegar(97);
        while r.espiar() == Some(330) {
            r.i += 1;
        }
        laco.dedup_by(|b, a| {
            let repetido = (a.p.x - b.p.x).abs() < 1e-12 && (a.p.y - b.p.y).abs() < 1e-12 && a.bulge == 0.0;
            if repetido {
                // O ponto que fica é o começo da aresta seguinte: a curva dela vai junto.
                a.bulge = b.bulge;
            }
            repetido
        });
        // Dois vértices com bulge formam um círculo (duas meias-voltas).
        if laco.len() >= 3 || (laco.len() == 2 && laco.iter().any(|v| v.bulge != 0.0)) {
            contornos.push(laco);
        }
    }
    if contornos.is_empty() {
        return None;
    }
    if let Some(z) = o.numero(30).filter(|z| *z != 0.0) {
        contornos.iter_mut().flatten().for_each(|v| v.p.z = z);
    }
    let mut padrao = Vec::new();
    if !solido && r.ate(78).is_some_and(|n| n > 0.0) {
        r.i -= 1;
        let n = r.pegar(78)? as usize;
        for _ in 0..n {
            let angulo = r.pegar(53)?;
            let base = r.ponto(43, 44)?;
            let (dx, dy) = (r.pegar(45)?, r.pegar(46)?);
            let mut tracos = Vec::new();
            for _ in 0..r.pegar(79)? as usize {
                let Some(t) = r.pegar(49) else { break };
                tracos.push(t);
            }
            padrao.push(LinhaDePadrao { angulo, base, dx, dy, tracos });
        }
    }
    Some(NovaEntidade { camada: camada_da(o, camadas), cor: cor_da_entidade(o), geometria: Geometria::Hachura { contornos, padrao, nome }, props: props_da(o), espaco: espaco_do(o) })
}

/// Uma matriz de INSERT (`MINSERT`) tem no máximo tantas cópias (proteção contra arquivo absurdo).
const MATRIZ_MAXIMA: i64 = 5000;
/// Teto de inserções no arquivo inteiro (mil MINSERTs de 5000 não viram 5 milhões de cópias).
const INSERCOES_MAXIMAS: usize = 200_000;

/// Espaço entre linhas de um `MTEXT`, em alturas de texto (o "espaçamento simples" do AutoCAD).
const ENTRELINHA_MTEXT: f64 = 5.0 / 3.0;

/// O espaço de `\~`, onde a linha não quebra.
const SEM_QUEBRA: char = '\u{A0}';

/// Uma linha de um `MTEXT`: a altura e a largura da letra são as do começo dela (`\H`, `\W`).
/// shortcut: o motor tem um tamanho por texto; troca no meio da linha não aparece. Partir a linha se algum desenho precisar.
#[derive(Clone, Debug, PartialEq)]
struct Linha {
    texto: String,
    altura: f64,
    largura: f64,
}

/// O valor de um `\H` ou `\W`: `0.7x` multiplica o `atual`, `3.5` o substitui.
fn trocar_medida(argumento: &str, atual: f64) -> f64 {
    let argumento = argumento.trim();
    let novo = match argumento.strip_suffix(['x', 'X']) {
        Some(vezes) => numero(vezes).map(|n| n * atual),
        None => numero(argumento),
    };
    novo.filter(|n| *n > 0.0).unwrap_or(atual)
}

/// O texto de um `MTEXT` sem os códigos de formatação, uma [`Linha`] por `\P`.
/// Tira fonte/cor (`\f…;`, `\C…;`), sublinhado etc.; fração empilhada `\S1/2;` vira `1/2`. O que muda dentro de `{}` acaba ali.
fn limpar_mtext(bruto: &str, altura: f64) -> Vec<Linha> {
    let nova = |(altura, largura): (f64, f64)| Linha { texto: String::new(), altura, largura };
    let (mut atual, mut fora) = ((altura, 1.0), Vec::new());
    let mut linhas = vec![nova(atual)];
    let mut it = bruto.chars().peekable();
    while let Some(c) = it.next() {
        let linha = linhas.last_mut().expect("sempre há uma linha");
        if linha.texto.trim().is_empty() {
            (linha.altura, linha.largura) = atual;
        }
        match c {
            '{' => fora.push(atual),
            '}' => atual = fora.pop().unwrap_or(atual),
            '\\' => match it.next() {
                Some('P' | 'N') => linhas.push(nova(atual)),
                Some('~') => linha.texto.push(SEM_QUEBRA),
                Some(c @ ('\\' | '{' | '}')) => linha.texto.push(c),
                Some('S') => {
                    let pilha: String = it.by_ref().take_while(|c| *c != ';').collect();
                    linha.texto.push_str(&pilha.replace(['^', '#'], "/"));
                }
                // Códigos com argumento até `;`: fonte, cor, altura, largura, inclinação, espaçamento, alinhamento.
                Some(codigo @ ('f' | 'F' | 'C' | 'c' | 'H' | 'h' | 'W' | 'w' | 'Q' | 'q' | 'T' | 't' | 'A' | 'a' | 'p')) => {
                    let argumento: String = it.by_ref().take_while(|c| *c != ';').collect();
                    match codigo {
                        'H' => atual.0 = trocar_medida(&argumento, atual.0),
                        'W' => atual.1 = trocar_medida(&argumento, atual.1),
                        _ => {}
                    }
                }
                // Liga/desliga (sublinhado, tachado, sobrelinha) e o `\X` de continuação: sem efeito no texto.
                Some('L' | 'l' | 'O' | 'o' | 'K' | 'k' | 'X') => {}
                Some(outro) => {
                    linha.texto.push('\\');
                    linha.texto.push(outro);
                }
                None => {}
            },
            // `^I` é a tabulação (notação com circunflexo): vira espaço.
            '^' if it.peek() == Some(&'I') => {
                it.next();
                linha.texto.push(' ');
            }
            c => linha.texto.push(c),
        }
    }
    linhas
}

/// Quanto cada linha fica abaixo do ponto do bloco, no alinhamento vertical `v`. Uma linha desce a entrelinha da própria altura.
fn empilhar(linhas: &[Linha], v: AlinhaV) -> Vec<f64> {
    let mut base = 0.0;
    let bases: Vec<f64> = linhas
        .iter()
        .enumerate()
        .map(|(i, l)| {
            base += l.altura * if i == 0 { 1.0 } else { ENTRELINHA_MTEXT };
            base
        })
        .collect();
    let parte = match v {
        AlinhaV::Meio => 0.5,
        AlinhaV::Baixo => 0.0,
        _ => 1.0,
    };
    linhas.iter().zip(bases).map(|(l, b)| (b - l.altura * parte) - base * (1.0 - parte)).collect()
}

/// A largura da caixa de um `MTEXT` (`41`), se ele quebra linha. Num texto em colunas (`71` do objeto embutido) vale a de uma.
/// shortcut: as colunas saem uma embaixo da outra; pôr lado a lado se aparecer desenho que precise.
fn largura_da_caixa(o: &Objeto<'_>) -> Option<f64> {
    let embutido = |c: i32| o.embutido.iter().find(|t| t.0 == c).and_then(|t| numero(t.1));
    let coluna = embutido(44).filter(|l| *l > 0.0 && embutido(71).is_some_and(|tipo| tipo != 0.0));
    coluna.or_else(|| o.numero(41)).or_else(|| embutido(40)).filter(|l| *l > 0.0)
}

/// Quebra um parágrafo nos espaços para caber em `largura`; palavra maior que ela fica inteira, como no AutoCAD.
/// A medida é a do texto como o app o desenha, para a linha caber na tela e no PDF.
fn quebrar(paragrafo: &Linha, largura: f64) -> Vec<Linha> {
    let medir = |t: &str| largura_do_conteudo(&t.replace(SEM_QUEBRA, " "), paragrafo.altura) * paragrafo.largura;
    let mut linhas = vec![String::new()];
    let mut usado = 0.0;
    for pedaco in paragrafo.texto.split_inclusive(' ') {
        let palavra = pedaco.trim_end_matches(' ');
        let linha = linhas.last_mut().expect("sempre há uma linha");
        if !palavra.is_empty() && !linha.trim().is_empty() && usado + medir(palavra) > largura * (1.0 + 1e-9) {
            linha.truncate(linha.trim_end().len());
            linhas.push(pedaco.to_string());
            usado = medir(pedaco);
        } else {
            linha.push_str(pedaco);
            usado += medir(pedaco);
        }
    }
    linhas.into_iter().map(|texto| Linha { texto, ..paragrafo.clone() }).collect()
}

/// Um `MTEXT` vira uma entidade `Texto` por linha (o motor só tem texto de uma linha).
/// O ponto de ancoragem (`71`: 1–9) decide como o bloco de linhas se apoia no ponto `10`/`20`.
fn mtext(o: &Objeto<'_>, camadas: &mut Camadas) -> Option<Vec<NovaEntidade>> {
    let (p, altura) = (ponto(o, 10, 20)?, o.numero(40).filter(|a| *a > 0.0)?);
    // O texto vem em pedaços de até 250 letras (`3`, na ordem) e o último em `1`.
    let mut bruto = String::new();
    for (c, v) in &o.tags {
        if *c == 3 || *c == 1 {
            bruto.push_str(v);
        }
    }
    let mut linhas = limpar_mtext(&decodificar_texto(&bruto), altura);
    if let Some(largura) = largura_da_caixa(o) {
        linhas = linhas.iter().flat_map(|l| quebrar(l, largura)).collect();
    }
    let rotacao = o.numero(50).or_else(|| Some(o.numero(21)?.atan2(o.numero(11)?).to_degrees())).unwrap_or(0.0);
    let ancora = (o.numero(71).map_or(1, |a| a as i32) - 1).clamp(0, 8);
    let h = [AlinhaH::Esquerda, AlinhaH::Centro, AlinhaH::Direita][(ancora % 3) as usize];
    let v = [AlinhaV::Topo, AlinhaV::Meio, AlinhaV::Baixo][(ancora / 3) as usize];
    let (seno, cosseno) = rotacao.to_radians().sin_cos();
    let camada = camada_da(o, camadas);
    let cor = cor_da_entidade(o);
    let feitas = empilhar(&linhas, v)
        .into_iter()
        .zip(linhas)
        .filter(|(_, l)| !l.texto.trim().is_empty())
        .map(|(abaixo, Linha { texto, altura, largura })| {
            let conteudo = texto.replace(SEM_QUEBRA, " ");
            // Para baixo do texto = (sen, -cos).
            let ponto = Ponto::novo(p.x + seno * abaixo, p.y - cosseno * abaixo);
            NovaEntidade { camada, cor, geometria: Geometria::Texto { ponto, altura, rotacao, conteudo, h, v }, props: props_do_texto(o, largura), espaco: espaco_do(o) }
        })
        .collect();
    Some(feitas)
}

/// O que foi visto e não entra no documento, para virar aviso.
#[derive(Default)]
struct Ignorados {
    por_tipo: BTreeMap<String, usize>,
    papel: usize,
}

/// O que entra no desenho, mas não inteiro: vira aviso, e regravar o DXF por cima passa a perguntar.
#[derive(Default)]
struct Perdas {
    /// Chave do aviso → quantos objetos.
    por_aviso: BTreeMap<&'static str, usize>,
    /// Entidades que viram outra coisa (`ELLIPSE` → polilinha, `DIMENSION` → bloco…).
    convertidas: BTreeMap<&'static str, usize>,
    /// Há linha que não é contínua (só então o `$LTSCALE` faz diferença).
    tracejado: bool,
    escala_de_linha: bool,
    /// Definições e variáveis do arquivo que não ficam: estilos, tipos de linha, objetos de outros programas…
    definicoes: BTreeMap<String, usize>,
    /// O arquivo pede outra marca para os pontos (`$PDMODE`), o que só importa se houver `POINT`.
    marca_de_ponto: bool,
}

/// As entidades 2D que vivem no OCS: a extrusão `210/220/230` gira ou espelha o que se vê (ver `plano.rs`).
const COM_OCS: [&str; 10] = ["LWPOLYLINE", "POLYLINE", "TEXT", "ATTRIB", "INSERT", "HATCH", "SOLID", "TRACE", "CIRCLE", "ARC"];

impl Perdas {
    fn contar(&mut self, chave: &'static str, houve: bool) {
        if houve {
            *self.por_aviso.entry(chave).or_default() += 1;
        }
    }

    fn definicao(&mut self, tipo: &str, houve: bool) {
        if houve {
            *self.definicoes.entry(tipo.to_string()).or_default() += 1;
        }
    }

    /// As variáveis do cabeçalho que mudam o desenho e o app não guarda.
    fn do_cabecalho(&mut self, o: &Objeto<'_>) {
        let numero_de = |nome: &str, codigo: i32| variavel(o, nome, codigo).and_then(numero);
        self.escala_de_linha = numero_de("$LTSCALE", 40).is_some_and(|v| v != 1.0);
        self.marca_de_ponto = numero_de("$PDMODE", 70).is_some_and(|v| v != 0.0) || numero_de("$PDSIZE", 40).is_some_and(|v| v != 0.0);
        self.definicao("$INSUNITS", numero_de("$INSUNITS", 70).is_some_and(|v| v != 0.0) && unidade_do_cabecalho(o).is_none());
        self.definicao("$CUSTOMPROPERTY", variavel(o, "$CUSTOMPROPERTYTAG", 1).is_some());
    }

    /// Uma linha das tabelas STYLE, DIMSTYLE e LTYPE: os estilos de fábrica não contam, os da pessoa sim.
    fn da_tabela(&mut self, o: &Objeto<'_>) {
        let nome = o.primeiro(2).unwrap_or("").trim().to_uppercase();
        let perde = match o.tipo {
            "LTYPE" => !matches!(nome.as_str(), "BYLAYER" | "BYBLOCK") && TipoLinha::TODOS.iter().all(|t| t.nome_dxf() != nome),
            "DIMSTYLE" => !matches!(nome.as_str(), "STANDARD" | "ANNOTATIVE" | "ISO-25"),
            // Sem nome = arquivo de formas (SHX) de um tipo de linha.
            _ if nome == "STANDARD" => {
                let fonte = o.primeiro(3).unwrap_or("").trim().to_lowercase();
                !matches!(fonte.as_str(), "" | "txt" | "txt.shx") || o.numero(41).is_some_and(|l| l != 1.0) || o.numero(50).is_some_and(|i| i != 0.0)
            }
            _ => nome != "ANNOTATIVE",
        };
        self.definicao(o.tipo, perde);
    }

    /// Um LAYOUT: o conteúdo dele já é contado à parte; aqui, o nome próprio (o `montado` o guarda) e a impressora escolhida.
    fn do_layout(&mut self, o: &Objeto<'_>, montado: bool) {
        let nome = o.tags.iter().skip_while(|(c, v)| !(*c == 100 && v.trim() == "AcDbLayout")).find(|(c, _)| *c == 1).map_or("", |(_, v)| v.trim());
        let numero_do_padrao = nome.strip_prefix("Layout").map(str::trim);
        let de_fabrica = nome == "Model" || numero_do_padrao.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        let impressora = o.tags.iter().take_while(|(_, v)| v.trim() != "AcDbLayout").find(|(c, _)| *c == 2).map_or("", |(_, v)| v.trim());
        let com_impressora = !impressora.is_empty() && !impressora.eq_ignore_ascii_case("none_device");
        self.contar("aviso.layoutIgnorado", !(de_fabrica || montado) || com_impressora);
    }

    /// Um nome de tipo de linha (`6`): só os que o app grava com o mesmo nome voltam iguais.
    fn tipo_de_linha(&mut self, nome: Option<&str>) -> bool {
        let nome = nome.map(|n| n.trim().to_uppercase()).filter(|n| !matches!(n.as_str(), "" | "BYLAYER" | "BYBLOCK" | "CONTINUOUS"));
        self.tracejado |= nome.is_some();
        nome.is_some_and(|n| TipoLinha::TODOS.iter().all(|t| t.nome_dxf() != n))
    }

    /// O que a entidade `objs[i]` tem e o desenho não guarda.
    fn da_entidade(&mut self, objs: &[Objeto<'_>], i: usize, regiao_lida: bool) {
        let o = &objs[i];
        if invisivel(o) {
            return self.contar("aviso.invisivelIgnorado", true);
        }
        let difere = |c: i32, padrao: f64| o.numero(c).is_some_and(|v| (v - padrao).abs() > 1e-9);
        let inteiro = |c: i32| o.numero(c).map_or(0, |v| v as i32);
        let convertida = match o.tipo {
            "MTEXT" | "DIMENSION" | "ARC_DIMENSION" | "LARGE_RADIAL_DIMENSION" | "ACAD_TABLE" | "ELLIPSE" | "SPLINE" | "LEADER" | "MULTILEADER" => true,
            "INSERT" if inteiro(70) > 1 || inteiro(71) > 1 => true,
            "HATCH" if inteiro(450) == 1 || hachura_aproximada(o) => true,
            // Curva ajustada (2) ou spline (4) feita de polilinha: fica só o traçado.
            "POLYLINE" if inteiro(70) & 6 != 0 => true,
            "LINE" | "LWPOLYLINE" | "POLYLINE" | "TEXT" | "ATTRIB" | "CIRCLE" | "ARC" | "INSERT" | "HATCH" | "POINT" | "SOLID" | "TRACE" | "3DFACE" | "IMAGE" => false,
            "WIPEOUT" if contorno_da_mascara(o).is_some() => false,
            // Ficam de fora inteiras, com um aviso próprio que diz o efeito (ver `entidade`).
            "WIPEOUT" => return self.contar("aviso.mascaraIgnorada", true),
            "REGION" if regiao_lida => true,
            "REGION" => return self.contar("aviso.regiaoIgnorada", true),
            "OLE2FRAME" if super::colado::imagem(o).is_some() => true,
            "OLE2FRAME" => return self.contar("aviso.objetoColadoIgnorado", true),
            _ => return, // fica de fora inteira: já é contada em `Ignorados`
        };
        if convertida {
            let nome = ["MTEXT", "ACAD_TABLE", "ELLIPSE", "SPLINE", "LEADER", "MULTILEADER", "INSERT", "HATCH", "POLYLINE", "REGION", "OLE2FRAME"].into_iter().find(|t| *t == o.tipo).unwrap_or("DIMENSION");
            *self.convertidas.entry(nome).or_default() += 1;
        }
        if matches!(o.tipo, "LWPOLYLINE" | "POLYLINE") {
            let largura = |v: &Objeto<'_>| v.tags.iter().any(|(c, n)| matches!(c, 40 | 41 | 43) && numero(n).is_some_and(|n| n != 0.0));
            let vertices = objs[i + 1..].iter().take_while(|v| v.tipo == "VERTEX");
            self.contar("aviso.larguraIgnorada", largura(o) || (o.tipo == "POLYLINE" && vertices.into_iter().any(largura)));
        }
        if matches!(o.tipo, "TEXT" | "ATTRIB") {
            let estilo = o.primeiro(7).is_some_and(|e| !e.trim().eq_ignore_ascii_case("STANDARD"));
            self.contar("aviso.textoSimplificado", estilo || difere(51, 0.0) || inteiro(71) != 0 || matches!(inteiro(72), 3 | 5));
        }
        self.contar("aviso.atributoSolto", o.tipo == "ATTRIB");
        let linha = self.tipo_de_linha(o.primeiro(6));
        self.contar("aviso.linhaTrocada", linha || difere(48, 1.0));
        // A escala em Z que se grava é a de X e Y, se iguais; senão 1.
        let escala_z = o.tipo == "INSERT" && difere(43, 1.0) && difere(43, o.numero(41).unwrap_or(1.0).abs());
        self.contar("aviso.plano3d", difere(39, 0.0) || escala_z || (COM_OCS.contains(&o.tipo) && plano::inclinado(plano::normal(o))));
        let translucida = o.numero(440).is_some_and(|v| (v as u32) >> 24 == 2 && (v as u32) & 0xFF != 0xFF);
        let arestas_ocultas = o.tipo == "3DFACE" && inteiro(70) != 0;
        let nome_de_cor = o.primeiro(430).is_some_and(|n| !n.trim().is_empty());
        self.contar("aviso.aparenciaIgnorada", translucida || arestas_ocultas || nome_de_cor || (o.tipo == "IMAGE" && imagem_ajustada(o)));
        let do_bloco = (inteiro(62) == 0 && o.numero(62).is_some() && o.numero(420).is_none()) || o.primeiro(6).is_some_and(|t| t.trim().eq_ignore_ascii_case("BYBLOCK")) || inteiro(370) < -1;
        self.contar("aviso.porBloco", do_bloco);
        self.contar("aviso.hachuraSolta", o.tipo == "HATCH" && inteiro(71) == 1);
        self.definicao("$PDMODE", o.tipo == "POINT" && self.marca_de_ponto && !self.definicoes.contains_key("$PDMODE"));
        self.contar("aviso.dadosExtras", o.tags.iter().any(|(c, _)| *c >= 1000));
    }

    fn avisos(self) -> impl Iterator<Item = Mensagem> {
        let n: usize = self.convertidas.values().sum();
        let tipos: Vec<String> = self.convertidas.iter().map(|(t, q)| format!("{q} {t}")).collect();
        let convertidas = (n > 0).then(|| Mensagem::nova("aviso.convertidos").com("n", &n.to_string()).com("tipos", &tipos.join(", ")));
        let n: usize = self.definicoes.values().sum();
        let tipos: Vec<String> = self.definicoes.iter().map(|(t, q)| format!("{q} {t}")).collect();
        let definicoes = (n > 0).then(|| Mensagem::nova("aviso.definicoesIgnoradas").com("n", &n.to_string()).com("tipos", &tipos.join(", ")));
        let escala = (self.escala_de_linha && self.tracejado).then(|| Mensagem::nova("aviso.escalaDeLinha"));
        convertidas.into_iter().chain(self.por_aviso.into_iter().map(|(chave, n)| Mensagem::nova(chave).com("n", &n.to_string()))).chain(escala).chain(definicoes)
    }
}

/// O contorno tem elipse ou spline (que viram segmentos), as linhas do padrão faltam, ou as ilhas seguem outra regra
/// que não a par-ímpar (`75`: 1 = só o de fora, 2 = sem ilhas).
fn hachura_aproximada(o: &Objeto<'_>) -> bool {
    let tem = |codigo: i32, valores: &[&str]| o.tags.iter().any(|(c, v)| *c == codigo && valores.contains(&v.trim()));
    let caminhos = o.numero(91).unwrap_or(0.0);
    let sem_linhas = o.numero(70) == Some(0.0) && o.primeiro(53).is_none();
    tem(72, &["3", "4"]) || sem_linhas || (tem(75, &["1"]) && caminhos > 2.0) || (tem(75, &["2"]) && caminhos > 1.0)
}

/// Brilho, contraste ou esmaecido fora do padrão, ou um recorte que não é a imagem inteira.
fn imagem_ajustada(o: &Objeto<'_>) -> bool {
    let difere = |c: i32, padrao: f64| o.numero(c).is_some_and(|v| (v - padrao).abs() > 1e-6);
    let inteira = |c: i32, tamanho: i32| {
        let v: Vec<f64> = o.tags.iter().filter(|t| t.0 == c).filter_map(|t| numero(t.1)).collect();
        let (min, max) = v.iter().fold((f64::MAX, f64::MIN), |(a, b), n| (a.min(*n), b.max(*n)));
        (min + 0.5).abs() < 1e-6 && o.numero(tamanho).is_some_and(|t| (max - t + 0.5).abs() < 1e-6)
    };
    let recortada = o.numero(280) == Some(1.0) && (o.numero(71) == Some(2.0) || !inteira(14, 13) || !inteira(24, 23));
    difere(281, 50.0) || difere(282, 50.0) || difere(283, 0.0) || recortada
}

/// Tudo que a leitura vai acumulando: camadas, o mapa dos blocos e o que foi deixado de fora.
struct Leitura {
    camadas: Camadas,
    /// Nome do bloco (minúsculo) → índice em `Documento::blocos()`.
    blocos: BTreeMap<String, usize>,
    /// Handle do `IMAGEDEF` → arquivo (`IMAGE` aponta para ele pelo código 340).
    imagens: BTreeMap<String, String>,
    setas: Setas,
    /// Handle da `REGION` → os contornos dela, lidos da seção `ACDSDATA`.
    regioes: HashMap<String, Vec<Vec<Vertice>>>,
    ignorados: Ignorados,
    /// O que foi ignorado **dentro** de definições de bloco (aviso à parte).
    ignorados_de_blocos: Ignorados,
    perdas: Perdas,
    vistas: plano::Vistas,
    /// Inserções já criadas (para `INSERCOES_MAXIMAS`).
    insercoes: usize,
}

impl Leitura {
    fn nova(objs: &[Objeto<'_>]) -> Self {
        Self {
            camadas: Camadas { lista: Vec::new(), por_nome: BTreeMap::new() },
            blocos: numerar_blocos(objs),
            imagens: arquivos_de_imagem(objs),
            setas: Setas::default(),
            regioes: super::regiao::regioes(objs),
            ignorados: Ignorados::default(),
            ignorados_de_blocos: Ignorados::default(),
            perdas: Perdas::default(),
            vistas: plano::Vistas::default(),
            insercoes: 0,
        }
    }
}

/// Blocos do próprio espaço modelo/papel: suas entidades já vêm em ENTITIES.
fn bloco_de_espaco(nome: &str) -> bool {
    let n = nome.to_lowercase();
    n.starts_with("*model_space") || n.starts_with("*paper_space") || n == "$model_space" || n == "$paper_space"
}

/// 1ª passada: numera cada `BLOCK` da seção BLOCKS (fora os do espaço modelo/papel),
/// para que um INSERT ache um bloco definido mais adiante.
fn numerar_blocos(objs: &[Objeto<'_>]) -> BTreeMap<String, usize> {
    let mut mapa = BTreeMap::new();
    let (mut secao, mut n) = ("", 0usize);
    for o in objs {
        match o.tipo {
            "SECTION" => secao = o.primeiro(2).unwrap_or(""),
            "ENDSEC" => secao = "",
            "BLOCK" if secao == "BLOCKS" => {
                let nome = decodificar_u(o.primeiro(2).unwrap_or(""));
                if !bloco_de_espaco(&nome) {
                    mapa.entry(nome.to_lowercase()).or_insert(n);
                    n += 1;
                }
            }
            _ => {}
        }
    }
    mapa
}

/// Um `INSERT` (ou o bloco anônimo de uma `DIMENSION`, em `nome` e sem transformação).
fn insercao(o: &Objeto<'_>, l: &mut Leitura, nome: &str, cota: bool) -> Option<NovaEntidade> {
    insercoes(o, l, nome, cota).and_then(|v| v.into_iter().next())
}

/// Uma tabela do AutoCAD: o desenho já vem pronto no bloco anônimo, posto no ponto da tabela.
fn tabela(o: &Objeto<'_>, l: &mut Leitura, nome: &str) -> Option<NovaEntidade> {
    let bloco = *l.blocos.get(&decodificar_u(nome).to_lowercase())?;
    let camada = camada_da(o, &mut l.camadas);
    let ponto = ponto(o, 10, 20).unwrap_or(Ponto::novo(0.0, 0.0));
    Some(NovaEntidade { camada, cor: cor_da_entidade(o), geometria: Geometria::Insercao { bloco, ponto, escala_x: 1.0, escala_y: 1.0, rotacao: 0.0 }, props: props_da(o), espaco: espaco_do(o) })
}

/// O `INSERT` — ou, num `MINSERT` (`70` colunas × `71` linhas, espaços `44`/`45`), a matriz toda.
fn insercoes(o: &Objeto<'_>, l: &mut Leitura, nome: &str, cota: bool) -> Option<Vec<NovaEntidade>> {
    let bloco = *l.blocos.get(&decodificar_u(nome).to_lowercase())?;
    let camada = camada_da(o, &mut l.camadas);
    let cor = cor_da_entidade(o);
    if cota {
        return Some(vec![NovaEntidade { camada, cor, geometria: Geometria::Insercao { bloco, ponto: Ponto::novo(0.0, 0.0), escala_x: 1.0, escala_y: 1.0, rotacao: 0.0 }, props: props_da(o), espaco: espaco_do(o) }]);
    }
    let base = ponto(o, 10, 20).unwrap_or(Ponto::novo(0.0, 0.0));
    let (escala_x, escala_y, rotacao) = (o.numero(41).unwrap_or(1.0), o.numero(42).unwrap_or(1.0), o.numero(50).unwrap_or(0.0));
    let quantas = |c: i32| o.numero(c).map_or(1, |n| (n as i64).max(1));
    let pedidas = quantas(70).saturating_mul(quantas(71));
    let (colunas, linhas) = (quantas(70).min(MATRIZ_MAXIMA), quantas(71).min(MATRIZ_MAXIMA));
    let (espaco_c, espaco_l) = (o.numero(44).unwrap_or(0.0), o.numero(45).unwrap_or(0.0));
    let (seno, cosseno) = rotacao.to_radians().sin_cos();
    let mut v = Vec::new();
    'matriz: for r in 0..linhas {
        for c in 0..colunas {
            if v.len() as i64 >= MATRIZ_MAXIMA || l.insercoes >= INSERCOES_MAXIMAS {
                break 'matriz;
            }
            l.insercoes += 1;
            // O deslocamento acompanha o giro do próprio INSERT.
            let (dx, dy) = (c as f64 * espaco_c, r as f64 * espaco_l);
            let ponto = Ponto::novo3d(base.x + dx * cosseno - dy * seno, base.y + dx * seno + dy * cosseno, base.z);
            if !(ponto.x.is_finite() && ponto.y.is_finite()) {
                break 'matriz;
            }
            v.push(NovaEntidade { camada, cor, geometria: Geometria::Insercao { bloco, ponto, escala_x, escala_y, rotacao }, props: props_da(o), espaco: espaco_do(o) });
        }
    }
    if (v.len() as i64) < pedidas {
        ignorar(&mut l.ignorados, "INSERT (matriz grande demais)");
    }
    Some(v)
}

fn avisos(ig: &Ignorados, de_blocos: &Ignorados) -> Vec<Mensagem> {
    let mut v = Vec::new();
    let nb: usize = de_blocos.por_tipo.values().sum();
    if nb > 0 {
        let tipos: Vec<String> = de_blocos.por_tipo.iter().map(|(t, q)| format!("{q} {t}")).collect();
        v.push(Mensagem::nova("aviso.dentroDeBlocos").com("n", &nb.to_string()).com("tipos", &tipos.join(", ")));
    }
    let n: usize = ig.por_tipo.values().sum();
    if n > 0 {
        let tipos: Vec<String> = ig.por_tipo.iter().map(|(t, q)| format!("{q} {t}")).collect();
        v.push(Mensagem::nova("aviso.entidadesIgnoradas").com("n", &n.to_string()).com("tipos", &tipos.join(", ")));
    }
    if ig.papel > 0 {
        v.push(Mensagem::nova("aviso.espacoPapelIgnorado").com("n", &ig.papel.to_string()));
    }
    v
}

/// O valor de uma variável do cabeçalho (`9 $NOME` e, logo depois, `codigo valor`).
fn variavel<'a>(o: &Objeto<'a>, nome: &str, codigo: i32) -> Option<&'a str> {
    let mut atual = "";
    for (c, v) in &o.tags {
        if *c == 9 {
            atual = v.trim();
        } else if *c == codigo && atual == nome {
            return Some(v.trim());
        }
    }
    None
}

/// O `$INSUNITS` do cabeçalho, se for uma unidade que o app trata (`Unidade`).
fn unidade_do_cabecalho(o: &Objeto<'_>) -> Option<Unidade> {
    variavel(o, "$INSUNITS", 70)?.parse().ok().and_then(Unidade::de_codigo_dxf)
}

fn ignorar(ig: &mut Ignorados, tipo: &str) {
    *ig.por_tipo.entry(tipo.to_string()).or_default() += 1;
}

/// Trata a entidade `objs[i]`: acrescenta ao desenho (ou ao bloco, se `dentro`) ou conta
/// como ignorada. Devolve quantos objetos **seguintes** ela consumiu (os `VERTEX` de uma `POLYLINE`).
fn entidade(objs: &[Objeto<'_>], i: usize, l: &mut Leitura, saida: &mut Vec<NovaEntidade>, dentro: bool) -> usize {
    let antes = saida.len();
    let consumidos = entidade_no_plano_dela(objs, i, l, saida, dentro);
    // A POLYLINE 3D já vem nas coordenadas do desenho.
    let em_3d = objs[i].tipo == "POLYLINE" && objs[i].numero(70).is_some_and(|f| (f as i32) & 8 != 0);
    if COM_OCS.contains(&objs[i].tipo) && !em_3d {
        let lidas = saida.split_off(antes);
        saida.extend(lidas.into_iter().filter_map(|e| l.vistas.por_no_desenho(&objs[i], e)));
    }
    consumidos
}

/// O mesmo, com o que está no OCS ainda nas coordenadas do objeto.
fn entidade_no_plano_dela(objs: &[Objeto<'_>], i: usize, l: &mut Leitura, saida: &mut Vec<NovaEntidade>, dentro: bool) -> usize {
    let o = &objs[i];
    let regiao = if o.tipo == "REGION" { o.primeiro(5).and_then(|h| l.regioes.get(&h.trim().to_uppercase())) } else { None };
    l.perdas.da_entidade(objs, i, regiao.is_some());
    if invisivel(o) {
        // As partes dela (vértices, atributos) vão junto.
        return objs[i + 1..].iter().take_while(|p| matches!(p.tipo, "VERTEX" | "ATTRIB" | "SEQEND")).count();
    }
    let camadas = &mut l.camadas;
    let (feita, consumidos) = match o.tipo {
        "LINE" => (linha(o, camadas), 0),
        "LWPOLYLINE" => (lwpolilinha(o, camadas), 0),
        "TEXT" => (texto(o, camadas), 0),
        "HATCH" => (hachura(o, camadas), 0),
        "MTEXT" => {
            // Sem ponto ou altura é incompleto; texto vazio (coluna em branco) não é erro.
            match mtext(o, camadas) {
                Some(linhas) => saida.extend(linhas),
                None => {
                    let ig = if dentro { &mut l.ignorados_de_blocos } else { &mut l.ignorados };
                    ignorar(ig, "MTEXT (incompleta)");
                }
            }
            return 0;
        }
        // Atributo: o valor já está no mundo (não no bloco), então vira um texto solto. Invisível (70 bit 1) fica de fora.
        "ATTRIB" if o.numero(70).is_some_and(|f| (f as i32) & 1 != 0) => return 0,
        "ATTRIB" => (texto(o, camadas), 0),
        "CIRCLE" => (circulo(o, camadas), 0),
        "ARC" => (arco(o, camadas), 0),
        "INSERT" => match o.primeiro(2).and_then(|nome| insercoes(o, l, nome, false)) {
            Some(v) => {
                saida.extend(v);
                return 0;
            }
            None => {
                let ig = if dentro { &mut l.ignorados_de_blocos } else { &mut l.ignorados };
                ignorar(ig, "INSERT (bloco inexistente)");
                return 0;
            }
        },
        "ACAD_TABLE" => match o.primeiro(2).and_then(|nome| tabela(o, l, nome)) {
            Some(e) => (Some(e), 0),
            None => {
                let ig = if dentro { &mut l.ignorados_de_blocos } else { &mut l.ignorados };
                ignorar(ig, "ACAD_TABLE (sem bloco)");
                return 0;
            }
        },
        "DIMENSION" | "ARC_DIMENSION" | "LARGE_RADIAL_DIMENSION" => match o.primeiro(2).and_then(|nome| insercao(o, l, nome, true)) {
            Some(e) => (Some(e), 0),
            None => {
                let ig = if dentro { &mut l.ignorados_de_blocos } else { &mut l.ignorados };
                ignorar(ig, &format!("{} (sem bloco)", o.tipo));
                return 0;
            }
        },
        "POINT" => (ponto_solto(o, camadas), 0),
        "SOLID" | "TRACE" => (solido(o, camadas), 0),
        "3DFACE" => (face3d(o, camadas), 0),
        "IMAGE" => (imagem(o, &l.imagens, camadas), 0),
        "ELLIPSE" => (elipse(o, camadas), 0),
        "SPLINE" => (spline(o, camadas), 0),
        // Os que ficam de fora já foram contados em `Perdas::da_entidade`.
        "WIPEOUT" => match contorno_da_mascara(o) {
            Some(contorno) => {
                let geometria = Geometria::Hachura { contornos: vec![contorno], padrao: Vec::new(), nome: MASCARA.into() };
                (Some(NovaEntidade { camada: camada_da(o, camadas), cor: cor_da_entidade(o), geometria, props: props_da(o), espaco: espaco_do(o) }), 0)
            }
            None => return 0,
        },
        // Como o AutoCAD mostra: só o contorno de cada laço (a ilha é um contorno a mais).
        "REGION" => {
            for vertices in regiao.into_iter().flatten() {
                let geometria = Geometria::Polilinha { vertices: vertices.clone(), fechada: true };
                saida.push(NovaEntidade { camada: camada_da(o, camadas), cor: cor_da_entidade(o), geometria, props: props_da(o), espaco: espaco_do(o) });
            }
            return 0;
        }
        "OLE2FRAME" => match super::colado::imagem(o) {
            Some(geometria) => (Some(NovaEntidade { camada: camada_da(o, camadas), cor: cor_da_entidade(o), geometria, props: props_da(o), espaco: espaco_do(o) }), 0),
            None => return 0,
        },
        "LEADER" | "MULTILEADER" => {
            match if o.tipo == "LEADER" { leader(o, camadas, &l.setas) } else { multileader(o, camadas, &l.setas) } {
                Some(v) => saida.extend(v),
                None => {
                    let ig = if dentro { &mut l.ignorados_de_blocos } else { &mut l.ignorados };
                    ignorar(ig, &format!("{} (incompleta)", o.tipo));
                }
            }
            return 0;
        }
        "POLYLINE" if o.numero(70).map_or(true, |f| (f as i32) & POLYLINE_NAO_2D == 0) => polilinha_pesada(objs, i, camadas),
        "POLYLINE" => {
            let consumidos = polilinha_pesada(objs, i, camadas).1;
            let ig = if dentro { &mut l.ignorados_de_blocos } else { &mut l.ignorados };
            ignorar(ig, "POLYLINE (3D ou malha)");
            return consumidos;
        }
        outro => {
            let ig = if dentro { &mut l.ignorados_de_blocos } else { &mut l.ignorados };
            ignorar(ig, outro);
            return 0;
        }
    };
    match feita {
        Some(e) => saida.push(e),
        None => {
            let ig = if dentro { &mut l.ignorados_de_blocos } else { &mut l.ignorados };
            ignorar(ig, &format!("{} (incompleta)", o.tipo));
        }
    }
    consumidos
}

/// Trata a entidade `objs[i]` do último bloco; devolve o mesmo que `entidade`.
fn entidade_do_bloco(objs: &[Objeto<'_>], i: usize, l: &mut Leitura, blocos: &mut [Bloco], ordem: &mut Ordem) -> usize {
    let lista = blocos.len();
    let Some(b) = blocos.last_mut() else { return 0 };
    let consumidos = entidade(objs, i, l, &mut b.entidades, true);
    ordem.anotar(lista, &objs[i], b.entidades.len());
    consumidos
}

/// Põe os membros de um `GROUP` (os `340`) no grupo `numero`. `false` se algo dele se perde: o nome, o "não selecionável",
/// ou um membro que já está noutro grupo (aqui cada objeto tem um só).
fn agrupar(o: &Objeto<'_>, numero: u32, por_handle: &BTreeMap<String, std::ops::Range<usize>>, entidades: &mut [NovaEntidade]) -> bool {
    let mut inteiro = o.numero(70) == Some(1.0) && o.numero(71) != Some(0.0);
    for (_, h) in o.tags.iter().filter(|(c, _)| *c == 340) {
        for e in por_handle.get(&h.trim().to_uppercase()).and_then(|r| entidades.get_mut(r.clone())).into_iter().flatten() {
            inteiro &= e.props.grupo.is_none();
            e.props.grupo.get_or_insert(numero);
        }
    }
    inteiro
}

/// O layout do arquivo montado aqui, e o que leva as coordenadas do papel dele para a folha em milímetros.
struct Papel {
    info: InfoLayout,
    para_a_folha: Transf,
    /// O BLOCK_RECORD do espaço dele (maiúsculo).
    bloco: String,
    /// Quais das `viewports` foram gravadas daqui como automáticas.
    automaticas: Vec<usize>,
}

impl Papel {
    /// Uma entidade deste papel: em milímetros da folha e no layout dele.
    fn receber(&self, e: &mut NovaEntidade) {
        e.geometria = transformar(&e.geometria, &self.para_a_folha);
        e.espaco = Espaco::Layout(self.info.nome.clone());
    }
}

/// O dono (o `330` de fora dos reatores) de uma entidade ou de um BLOCK, maiúsculo.
fn dono(o: &Objeto<'_>) -> Option<String> {
    o.tags.iter().take_while(|t| t.0 != 100).filter(|t| t.0 == 330).last().map(|t| t.1.trim().to_uppercase())
}

/// Uma janela de verdade? A de número 1 é a própria folha na tela do AutoCAD; num layout que não é o ativo o número pode
/// faltar, e ela se conhece por mostrar o papel no lugar dele.
fn eh_janela(o: &Objeto<'_>) -> bool {
    let igual = |a: i32, b: i32| o.numero(a).zip(o.numero(b)).is_some_and(|(a, b)| (a - b).abs() < 1e-6);
    match o.numero(69) {
        Some(n) if n >= 1.0 => n != 1.0,
        _ => !(igual(10, 12) && igual(20, 22) && igual(41, 45)),
    }
}

/// Os layouts do arquivo que dá para montar, na ordem das abas, e qual deles é o papel ativo (o dono do que é de papel em
/// ENTITIES; o dos outros está no BLOCK `*Paper_Space0`, `1`… de cada um).
fn montar_papeis(objs: &[Objeto<'_>]) -> (Vec<Papel>, Option<usize>) {
    let unidade = objs.iter().find(|o| o.tipo == "SECTION" && o.primeiro(2) == Some("HEADER")).and_then(unidade_do_cabecalho);
    let nosso = objs.iter().any(|o| o.tipo == "APPID" && o.primeiro(2).is_some_and(|n| n.trim() == FEATHERCAD));
    let janelas: Vec<&Objeto<'_>> = objs.iter().filter(|o| o.tipo == "VIEWPORT" && eh_janela(o)).collect();
    let mut layouts: Vec<&Objeto<'_>> = objs.iter().filter(|o| o.tipo == "LAYOUT").collect();
    // O primeiro `71` da parte AcDbLayout é a ordem da aba.
    layouts.sort_by_key(|o| o.tags.iter().skip_while(|t| !(t.0 == 100 && t.1.trim() == "AcDbLayout")).find(|t| t.0 == 71).and_then(|t| numero(t.1)).map_or(0, |n| n as i64));
    let mut papeis: Vec<Papel> = Vec::new();
    for o in layouts {
        if let Some(p) = montar_layout(o, &janelas, unidade.unwrap_or(Unidade::Milimetro).em_milimetros(), nosso) {
            if papeis.iter().all(|q| q.info.nome.to_lowercase() != p.info.nome.to_lowercase() && q.bloco != p.bloco) {
                papeis.push(p);
            }
        }
    }
    let dos_outros: Vec<String> = objs.iter().filter(|o| o.tipo == "BLOCK" && o.primeiro(2).is_some_and(|n| n.trim().to_lowercase().strip_prefix("*paper_space").is_some_and(|n| !n.is_empty()))).filter_map(dono).collect();
    let ativo = papeis.iter().position(|p| !dos_outros.contains(&p.bloco));
    (papeis, ativo)
}

/// Monta o LAYOUT `o` com as `janelas` (as `VIEWPORT` do arquivo). `None` = nenhuma delas é dele ou dá para mostrar
/// como é (menos num arquivo `nosso`: aí é um layout sem janelas), ou não se sabe onde fica a folha: aí tudo segue como num arquivo sem janelas.
fn montar_layout(o: &Objeto<'_>, janelas: &[&Objeto<'_>], mm_da_unidade: f64, nosso: bool) -> Option<Papel> {
    let (impressao, do_layout) = o.tags.split_at(o.tags.iter().position(|(c, v)| *c == 100 && v.trim() == "AcDbLayout")?);
    let texto = |c: i32| do_layout.iter().find(|t| t.0 == c).map(|t| t.1.trim());
    let n = |tags: &[(i32, &str)], c: i32| tags.iter().find(|t| t.0 == c).and_then(|t| numero(t.1));
    let (nome, bloco) = (decodificar_u(texto(1)?).trim().to_string(), texto(330)?.to_uppercase());
    if nome.is_empty() || nome.eq_ignore_ascii_case("modelo") || nome.eq_ignore_ascii_case("model") {
        return None;
    }
    // O papel (`44`/`45`) vem sempre em mm e sem o giro (`73`); as coordenadas, em polegadas ou mm (`72`).
    let mm = match n(impressao, 72)? as i32 {
        0 => 25.4,
        1 => 1.0,
        _ => return None,
    };
    let (mut largura, mut altura) = (n(impressao, 44)?, n(impressao, 45)?);
    if matches!(n(impressao, 73).map(|g| g as i32), Some(1 | 3)) {
        (largura, altura) = (altura, largura);
    }
    // Os limites do layout são a folha inteira: o canto deles já desconta as margens da impressora.
    let canto = Ponto::novo(n(do_layout, 10)? * mm, n(do_layout, 20)? * mm);
    let (dx, dy) = (n(do_layout, 11)? * mm - canto.x, n(do_layout, 21)? * mm - canto.y);
    if (dx - largura).abs() > 1.0 || (dy - altura).abs() > 1.0 {
        return None;
    }
    let para_a_folha = Transf { a: mm, d: mm, e: -canto.x, f: -canto.y, ..Transf::IDENTIDADE };
    let dele: Vec<&&Objeto<'_>> = janelas.iter().filter(|v| dono(v).is_some_and(|d| d == bloco)).collect();
    let (mut viewports, mut automaticas) = (Vec::new(), Vec::new());
    for v in &dele {
        let Some(j) = janela(v, &para_a_folha, mm_da_unidade) else { continue };
        if marca_nossa(v) {
            automaticas.push(viewports.len());
        }
        viewports.push(j);
    }
    if viewports.is_empty() && !(nosso && dele.is_empty()) {
        return None;
    }
    let viewport_ativa = (!viewports.is_empty()).then_some(1);
    Some(Papel { info: InfoLayout { nome, papel: nome_do_papel(largura, altura).into(), largura_mm: largura, altura_mm: altura, viewports, viewport_ativa }, para_a_folha, bloco, automaticas })
}

/// Bandeiras (`90`) de uma `VIEWPORT` que a daqui não tem: perspectiva, recorte que não é o retângulo e janela desligada.
const JANELA_QUE_NAO_SE_MOSTRA: i64 = 0x1 | 0x1_0000 | 0x2_0000;
/// Escala travada (`90`).
const JANELA_TRAVADA: i64 = 0x4000;

/// Uma `VIEWPORT` vista de cima, sem giro e sem camada congelada só nela (`331`/`341`): o resto mostraria outra coisa.
fn janela(o: &Objeto<'_>, para_a_folha: &Transf, mm_da_unidade: f64) -> Option<Viewport> {
    let n = |c: i32, padrao: f64| o.numero(c).unwrap_or(padrao);
    let bandeiras = n(90, 0.0) as i64;
    let de_cima = n(16, 0.0) == 0.0 && n(26, 0.0) == 0.0 && n(36, 1.0) > 0.0 && n(51, 0.0) == 0.0;
    if !de_cima || bandeiras & JANELA_QUE_NAO_SE_MOSTRA != 0 || n(68, 1.0) == 0.0 || o.tags.iter().any(|t| matches!(t.0, 331 | 341)) {
        return None;
    }
    let (meia_largura, meia_altura) = (o.numero(40)? / 2.0, o.numero(41)? / 2.0);
    let (c, vista) = (ponto(o, 10, 20)?, o.numero(45).filter(|v| *v > 0.0)?);
    let canto = |lado: f64| para_a_folha.aplicar(Ponto::novo(c.x + lado * meia_largura, c.y + lado * meia_altura));
    let mut v = Viewport::nova(0, (canto(-1.0), canto(1.0)));
    // O centro da vista (`12`) conta a partir do alvo (`17`).
    v.centro_modelo = Ponto::novo(n(17, 0.0) + o.numero(12)?, n(27, 0.0) + o.numero(22)?);
    let escala = vista * mm_da_unidade / v.altura_papel;
    // 1:99,9999999 é 1:100 com o arredondamento do arquivo.
    v.escala_modelo = if (escala - escala.round()).abs() < escala * 1e-6 { escala.round() } else { escala };
    v.bloqueada = bandeiras & JANELA_TRAVADA != 0;
    Some(v)
}

/// O documento lido, com os layouts montados; a janela que não deu para mostrar conta como ignorada.
fn montar_documento(l: &mut Leitura, atual: usize, blocos: Vec<Bloco>, entidades: Vec<NovaEntidade>, unidade: Option<Unidade>, (mut papeis, janelas): (Vec<Papel>, usize)) -> Documento {
    let mut doc = Documento::de_partes_com_blocos(std::mem::take(&mut l.camadas.lista), atual, blocos, entidades).com_unidade(unidade);
    let mut montadas = 0;
    for p in &mut papeis {
        for i in &p.automaticas {
            let v = &mut p.info.viewports[*i];
            let solta = Viewport { centro_modelo: Ponto::novo(0.0, 0.0), escala_modelo: 0.0, ..v.clone() };
            let (centro, escala) = doc.enquadramento(&solta);
            // Se o desenho ou a janela mudaram noutro programa, vale o que está lá.
            let folga = 1e-6 * escala * v.largura_papel.max(v.altura_papel);
            if (escala - v.escala_modelo).abs() < 1e-6 * escala && centro.distancia(v.centro_modelo) < folga {
                *v = solta;
            }
        }
    }
    if !papeis.is_empty() {
        doc.receber_layouts(papeis.into_iter().map(|p| p.info).collect(), false);
        montadas = doc.layouts().iter().map(|l| l.viewports.len()).sum();
    }
    (montadas..janelas).for_each(|_| ignorar(&mut l.ignorados, "VIEWPORT"));
    doc
}

/// Lê um DXF de texto.
pub fn ler(bytes: &[u8]) -> Result<Aberto, String> {
    if bytes.starts_with(BINARIO.as_bytes()) {
        return Err("Este é um DXF binário; por enquanto só abro DXF de texto. Salve-o como DXF ASCII no programa de origem.".into());
    }
    let texto = crate::decodificar_bytes(bytes);
    let objs = objetos(&texto)?;
    if objs.is_empty() {
        return Err("O arquivo não parece um DXF (nenhuma seção encontrada).".into());
    }
    let mut l = Leitura::nova(&objs);
    let mut entidades = Vec::new();
    let mut blocos: Vec<Bloco> = Vec::new();
    // Dentro de um BLOCK: `Some(true)` = definição que entra em `blocos`; `Some(false)` = do espaço modelo/papel.
    let mut em_bloco: Option<bool> = None;
    let mut secao = "";
    let mut versao = None;
    let mut unidade = None;
    let mut camada_atual = None;
    // Handle da entidade → o que ela virou em `entidades` (os GROUP dizem os membros pelo handle).
    let com_grupos = objs.iter().any(|o| o.tipo == "GROUP");
    let mut por_handle: BTreeMap<String, std::ops::Range<usize>> = BTreeMap::new();
    let mut ordem = Ordem::nova(&objs);
    let mut tabelas_de_ordem = 0;
    let mut grupos = 0;
    let mut janelas = 0;
    let (papeis, ativo) = montar_papeis(&objs);
    // O papel ativo que não dá para montar, ao lado de outros montados: o que é dele não pode cair no de mesmo nome.
    let sem_layout = (1..).map(|n| format!("Layout {n}")).find(|n| papeis.iter().all(|p| p.info.nome.to_lowercase() != n.to_lowercase())).unwrap_or_default();
    let mut papel_do_bloco: Option<usize> = None;
    let mut i = 0;
    while i < objs.len() {
        let o = &objs[i];
        i += 1;
        match o.tipo {
            "SECTION" => {
                secao = o.primeiro(2).unwrap_or("");
                // O HEADER não tem objetos `0`: suas variáveis (`9 $NOME` + valor) ficam na própria SECTION.
                if secao == "HEADER" {
                    versao = variavel(o, "$ACADVER", 1).map(str::to_string);
                    unidade = unidade_do_cabecalho(o);
                    camada_atual = variavel(o, "$CLAYER", 8).map(|c| decodificar_u(c).to_lowercase());
                    l.perdas.do_cabecalho(o);
                }
            }
            "ENDSEC" => {
                secao = "";
                em_bloco = None;
            }
            "LAYER" if secao == "TABLES" && o.primeiro(2) == Some(CAMADA_DAS_JANELAS) && marca_nossa(o) => {}
            "LAYER" if secao == "TABLES" => {
                l.camadas.da_tabela(o);
                let trocado = l.perdas.tipo_de_linha(o.primeiro(6));
                l.perdas.contar("aviso.linhaTrocada", trocado);
                l.perdas.contar("aviso.dadosExtras", o.tags.iter().any(|(c, v)| *c == 1001 && v.trim() != TRANSPARENCIA_DA_CAMADA));
            }
            "BLOCK_RECORD" if secao == "TABLES" => l.setas.da_tabela(o),
            "STYLE" | "DIMSTYLE" | "LTYPE" if secao == "TABLES" => {
                l.perdas.da_tabela(o);
                if o.tipo == "DIMSTYLE" {
                    l.setas.da_tabela(o);
                }
            }
            t @ ("VIEW" | "UCS") if secao == "TABLES" => ignorar(&mut l.ignorados, t),
            "GROUP" if secao == "OBJECTS" => {
                grupos += 1;
                let inteiro = agrupar(o, grupos, &por_handle, &mut entidades);
                l.perdas.contar("aviso.grupoIgnorado", !inteiro);
            }
            "LAYOUT" if secao == "OBJECTS" => {
                let bloco = o.tags.iter().skip_while(|t| !(t.0 == 100 && t.1.trim() == "AcDbLayout")).find(|t| t.0 == 330).map(|t| t.1.trim().to_uppercase());
                l.perdas.do_layout(o, papeis.iter().any(|p| Some(&p.bloco) == bloco.as_ref()));
            }
            "SORTENTSTABLE" if secao == "OBJECTS" => tabelas_de_ordem += 1,
            t if secao == "OBJECTS" => l.perdas.definicao(t, !OBJETOS_DE_FABRICA.contains(&t)),
            "ATTDEF" => l.perdas.contar("aviso.atributoSolto", secao == "ENTITIES" || em_bloco == Some(true)),
            "BLOCK" if secao == "BLOCKS" => {
                let nome = decodificar_u(o.primeiro(2).unwrap_or(""));
                em_bloco = Some(!bloco_de_espaco(&nome));
                papel_do_bloco = dono(o).and_then(|d| papeis.iter().position(|p| p.bloco == d)).filter(|_| em_bloco == Some(false));
                if em_bloco == Some(true) {
                    if o.numero(70).is_some_and(|f| (f as i32) & 4 != 0) {
                        ignorar(&mut l.ignorados, "XREF");
                    }
                    let base = ponto(o, 10, 20).unwrap_or(Ponto::novo(0.0, 0.0));
                    blocos.push(Bloco { nome, base, entidades: Vec::new() });
                }
            }
            "ENDBLK" if secao == "BLOCKS" => em_bloco = None,
            t if secao == "BLOCKS" && !FILHAS.contains(&t) => {
                if em_bloco == Some(true) {
                    i += entidade_do_bloco(&objs, i - 1, &mut l, &mut blocos, &mut ordem);
                } else if let Some(p) = papel_do_bloco {
                    if t == "VIEWPORT" {
                        janelas += usize::from(eh_janela(o));
                        continue;
                    }
                    let antes = entidades.len();
                    i += entidade(&objs, i - 1, &mut l, &mut entidades, false);
                    entidades[antes..].iter_mut().for_each(|e| papeis[p].receber(e));
                    ordem.anotar(0, o, entidades.len());
                    if let (true, Some(h)) = (com_grupos, o.primeiro(5)) {
                        por_handle.insert(h.trim().to_uppercase(), antes..entidades.len());
                    }
                } else if em_bloco == Some(false) {
                    // Espaço de papel que não é o ativo e não deu para montar: o desenho dele fica de fora, com aviso.
                    l.ignorados.papel += 1;
                }
            }
            "VIEWPORT" if secao == "ENTITIES" => janelas += usize::from(eh_janela(o)),
            t if secao == "ENTITIES" && !FILHAS.contains(&t) => {
                let antes = entidades.len();
                i += entidade(objs.as_slice(), i - 1, &mut l, &mut entidades, false);
                for e in entidades[antes..].iter_mut().filter(|e| e.espaco != Espaco::Modelo) {
                    match ativo {
                        Some(p) => papeis[p].receber(e),
                        None if !papeis.is_empty() => e.espaco = Espaco::Layout(sem_layout.clone()),
                        None => {}
                    }
                }
                ordem.anotar(0, o, entidades.len());
                if let (true, Some(h)) = (com_grupos, o.primeiro(5)) {
                    por_handle.insert(h.trim().to_uppercase(), antes..entidades.len());
                }
            }
            _ => {}
        }
    }
    let atual = camada_atual.and_then(|c| l.camadas.por_nome.get(&c)).or_else(|| l.camadas.por_nome.get("0")).copied().unwrap_or(0);
    ordem.aplicar(&mut blocos, &mut entidades, &mut l.perdas, tabelas_de_ordem);
    std::mem::take(&mut l.vistas).montar(&mut blocos, &mut entidades);
    let doc = montar_documento(&mut l, atual, blocos, entidades, unidade, (papeis, janelas));
    let mut avisos = avisos(&l.ignorados, &l.ignorados_de_blocos);
    avisos.extend(l.perdas.avisos());
    Ok(Aberto { doc, avisos, versao_dxf: versao })
}
