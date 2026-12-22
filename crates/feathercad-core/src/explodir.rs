//! Explodir: bloco e cota viram as suas peças (um nível por vez), polilinha vira linhas e arcos, hachura de padrão vira
//! linhas. O resto já é simples (ou, como o texto e a hachura sólida, o AutoCAD também não explode).

use crate::documento::{Documento, Entidade, Geometria, LinhaDePadrao, Mudanca, NovaEntidade, Propriedades, PROFUNDIDADE_MAXIMA};
use crate::edicao::transformar;
use crate::geom::{amostrar_arco, arco_por_3_pontos, normalizar_graus, segmento_com_bulge, varredura_graus, Ponto, Transf, Vertice};
use crate::quadro::{lacos_da_hachura, tracos_do_padrao};
use crate::sessao::{Ferramenta, Mensagem, Sessao};

/// Quanto a corda se afasta do arco achatado por escala desigual (o motor não tem elipse), em partes do raio.
const ERRO_DO_ACHATADO: f64 = 1.0 / 2000.0;

/// As peças em que a entidade se desfaz; `None` = não se explode.
pub fn explodir(doc: &Documento, e: &Entidade) -> Option<Vec<NovaEntidade>> {
    let com = |geometria: Geometria| NovaEntidade { camada: e.camada, cor: e.cor, geometria, props: Propriedades { grupo: None, ..e.props.clone() }, espaco: e.espaco.clone() };
    let pecas: Vec<NovaEntidade> = match &e.geometria {
        Geometria::Insercao { bloco, .. } => {
            let mut v = pecas_da_insercao(doc, &e.geometria)?;
            // As peças da camada 0 e as PorBloco voltam ao que eram no bloco; as da cota ficam na camada e na cor dela.
            let cota = doc.blocos().get(*bloco).is_some_and(|b| b.nome.starts_with("*D"));
            for n in &mut v {
                n.espaco = e.espaco.clone();
                n.props.grupo = None;
                if cota && doc.camadas().get(n.camada).is_some_and(|c| c.nome == "0") {
                    n.camada = e.camada;
                    n.cor = n.cor.or(e.cor);
                }
            }
            v
        }
        Geometria::Polilinha { vertices, fechada } => trechos(vertices, *fechada).filter_map(|(a, b, bulge)| trecho_solto(a, b, bulge)).map(com).collect(),
        Geometria::Hachura { contornos, padrao, .. } => {
            let (min, max) = crate::edicao::caixa_da_entidade(doc, &e.geometria)?;
            let lacos = lacos_da_hachura(contornos, (min.distancia(max) * ERRO_DO_ACHATADO).max(1e-9));
            tracos_do_padrao(&lacos, padrao)?.into_iter().map(|(a, b)| com(Geometria::Linha { a, b })).collect()
        }
        _ => return None,
    };
    (!pecas.is_empty()).then_some(pecas)
}

/// Os trechos de uma polilinha: ponta, outra ponta e *bulge*.
pub(crate) fn trechos(vertices: &[Vertice], fechada: bool) -> impl Iterator<Item = (Ponto, Ponto, f64)> + '_ {
    let n = vertices.len();
    (0..if fechada { n } else { n.saturating_sub(1) }).map(move |i| (vertices[i].p, vertices[(i + 1) % n].p, vertices[i].bulge))
}

/// O ponto do meio do trecho (sobre o arco, se tem *bulge*).
pub(crate) fn meio_do_trecho(a: Ponto, b: Ponto, bulge: f64) -> Ponto {
    let k = if bulge.is_finite() { bulge / 2.0 } else { 0.0 };
    Ponto::novo3d((a.x + b.x) / 2.0 + (b.y - a.y) * k, (a.y + b.y) / 2.0 - (b.x - a.x) * k, (a.z + b.z) / 2.0)
}

fn trecho_solto(a: Ponto, b: Ponto, bulge: f64) -> Option<Geometria> {
    if a.distancia_3d(b) < 1e-12 {
        return None;
    }
    let meio = meio_do_trecho(a, b, bulge);
    let arco = if bulge.abs() < 1e-9 { None } else { arco_por_3_pontos(a, meio, b) };
    Some(match arco {
        Some(r) => Geometria::Arco { centro: Ponto { z: meio.z, ..r.centro }, raio: r.raio, inicio: r.inicio, fim: r.fim },
        None => Geometria::Linha { a, b },
    })
}

/// O conteúdo do bloco inserido, já no lugar da inserção (um nível só). `None` se a escala é nula ou o bloco não existe.
pub(crate) fn pecas_da_insercao(doc: &Documento, geo: &Geometria) -> Option<Vec<NovaEntidade>> {
    let Geometria::Insercao { bloco, ponto, escala_x, escala_y, rotacao } = geo else { return None };
    let def = doc.blocos().get(*bloco)?;
    let t = Transf::de_insercao(def.base, *ponto, *escala_x, *escala_y, *rotacao);
    t.inversa()?;
    let mut v = Vec::with_capacity(def.entidades.len());
    for n in &def.entidades {
        levar(doc, n, &t, ponto.z - def.base.z, 0, &mut v);
    }
    Some(v)
}

/// Põe em `saida` a peça `n` sob `t`, que pode ter escala desigual (aí círculo e arco viram polilinha), subida de `dz`.
fn levar(doc: &Documento, n: &NovaEntidade, t: &Transf, dz: f64, nivel: u8, saida: &mut Vec<NovaEntidade>) {
    let (kx, ky) = (t.a.hypot(t.b), t.c.hypot(t.d));
    let em_esquadro = |t: &Transf| (t.a * t.c + t.b * t.d).abs() <= 1e-9 * t.a.hypot(t.b) * t.c.hypot(t.d);
    let igual = em_esquadro(t) && (kx - ky).abs() <= 1e-9 * kx.max(ky);
    let reta = |p: Ponto| Vertice { p: t.aplicar(p), bulge: 0.0 };
    // Os arcos viram cordas; o último ponto de cada trecho é o primeiro do seguinte.
    let achatar = |vertices: &[Vertice], fechada: bool| -> Vec<Vertice> {
        let mut v = Vec::new();
        for (a, b, bulge) in trechos(vertices, fechada) {
            let pts = segmento_com_bulge(a, b, bulge, a.distancia(b) * ERRO_DO_ACHATADO);
            v.extend(pts[..pts.len() - 1].iter().map(|p| reta(*p)));
        }
        if !fechada {
            v.extend(vertices.last().map(|u| reta(u.p)));
        }
        v
    };
    let mut geometria = match &n.geometria {
        // Como o quadro mostra: o texto acompanha o giro do bloco, sem espelhar nem achatar as letras.
        Geometria::Texto { ponto, altura, rotacao, conteudo, h, v } => {
            Geometria::Texto { ponto: t.aplicar(*ponto), altura: altura * t.escala_media(), rotacao: normalizar_graus(rotacao + t.rotacao_graus()), conteudo: conteudo.clone(), h: *h, v: *v }
        }
        g if igual => transformar(g, t),
        Geometria::Circulo { centro, raio } => {
            let mut pts = amostrar_arco(*centro, *raio, 0.0, std::f64::consts::TAU, raio * ERRO_DO_ACHATADO);
            pts.pop();
            Geometria::Polilinha { vertices: pts.into_iter().map(reta).collect(), fechada: true }
        }
        Geometria::Arco { centro, raio, inicio, fim } => {
            let pts = amostrar_arco(*centro, *raio, inicio.to_radians(), varredura_graus(*inicio, *fim).to_radians(), raio * ERRO_DO_ACHATADO);
            Geometria::Polilinha { vertices: pts.into_iter().map(reta).collect(), fechada: false }
        }
        Geometria::Polilinha { vertices, fechada } => Geometria::Polilinha { vertices: achatar(vertices, *fechada), fechada: *fechada },
        Geometria::Hachura { contornos, padrao, nome } => Geometria::Hachura {
            contornos: contornos.iter().map(|c| achatar(c, true)).collect(),
            padrao: padrao.iter().map(|l| levar_linha_do_padrao(l, t)).collect(),
            nome: nome.clone(),
        },
        Geometria::Insercao { bloco, ponto, escala_x, escala_y, rotacao } => {
            let Some(def) = doc.blocos().get(*bloco) else { return };
            let total = t.depois_de(&Transf::de_insercao(def.base, *ponto, *escala_x, *escala_y, *rotacao));
            let escala = total.a.hypot(total.b);
            if !em_esquadro(&total) || escala < 1e-12 {
                // Girado dentro de um bloco de escala desigual, fica inclinado: inserção não guarda isso, as peças sim.
                if nivel < PROFUNDIDADE_MAXIMA {
                    def.entidades.iter().for_each(|f| levar(doc, f, &total, dz + ponto.z - def.base.z, nivel + 1, saida));
                }
                return;
            }
            Geometria::Insercao { bloco: *bloco, ponto: t.aplicar(*ponto), escala_x: escala, escala_y: total.determinante() / escala, rotacao: normalizar_graus(total.rotacao_graus()) }
        }
        // Linha, ponto, face e imagem são só pontos: valem com qualquer escala.
        g => transformar(g, t),
    };
    if dz != 0.0 {
        subir(&mut geometria, dz);
    }
    saida.push(NovaEntidade { geometria, ..n.clone() });
}

fn levar_linha_do_padrao(l: &LinhaDePadrao, t: &Transf) -> LinhaDePadrao {
    let (s, c) = l.angulo.to_radians().sin_cos();
    let vetor = |x: f64, y: f64| (t.a * x + t.c * y, t.b * x + t.d * y);
    let ((ux, uy), (dx, dy)) = (vetor(c, s), vetor(l.dx, l.dy));
    LinhaDePadrao { angulo: normalizar_graus(uy.atan2(ux).to_degrees()), base: t.aplicar(l.base), dx, dy, tracos: l.tracos.iter().map(|d| d * ux.hypot(uy)).collect() }
}

fn subir(g: &mut Geometria, dz: f64) {
    match g {
        Geometria::Linha { a, b } => [a, b].into_iter().for_each(|p| p.z += dz),
        Geometria::Face3D { p1, p2, p3, p4 } => [p1, p2, p3, p4].into_iter().for_each(|p| p.z += dz),
        Geometria::Polilinha { vertices, .. } => vertices.iter_mut().for_each(|v| v.p.z += dz),
        Geometria::Hachura { contornos, padrao, .. } => {
            contornos.iter_mut().flatten().for_each(|v| v.p.z += dz);
            padrao.iter_mut().for_each(|l| l.base.z += dz);
        }
        Geometria::Circulo { centro: p, .. } | Geometria::Arco { centro: p, .. } | Geometria::Ponto { p } | Geometria::Insercao { ponto: p, .. } | Geometria::Texto { ponto: p, .. } | Geometria::Imagem { origem: p, .. } => p.z += dz,
    }
}

impl Sessao {
    /// Troca cada objeto selecionado pelas suas peças (um passo de desfazer) e diz quantos ficaram como estavam.
    pub(crate) fn explodir_selecao(&mut self, doc: &mut Documento) {
        let (mut ms, mut feitos, mut fora) = (Vec::new(), 0usize, 0usize);
        for e in self.selecao.iter().filter_map(|id| doc.entidade(*id)) {
            match explodir(doc, e) {
                Some(pecas) => {
                    ms.push(Mudanca::Remover(e.id));
                    ms.extend(pecas.into_iter().map(Mudanca::Novo));
                    feitos += 1;
                }
                None => fora += 1,
            }
        }
        doc.aplicar_mudancas(ms);
        for (chave, n) in [("explodir.feito", feitos), ("explodir.fora", fora)] {
            if n > 0 {
                self.dizer(Mensagem::nova(chave).com("n", &n.to_string()));
            }
        }
        self.limpar_selecao();
        self.ferramenta = Ferramenta::Nenhuma;
    }
}
